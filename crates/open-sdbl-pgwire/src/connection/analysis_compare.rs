use crate::engine::EngineSession;
use open_sdbl::query::{CompiledColumn, CompiledQuery, LogicalResultValue};
use open_sdbl_db::{Cell, RowFlow};
use serde_json::{Value, json};

const MAX_ROWS: usize = 10_000;
const MAX_BYTES: usize = 8 * 1024 * 1024;

fn columns_match(a: &[CompiledColumn], b: &[CompiledColumn]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(a, b)| a.label == b.label && a.kind == b.kind)
}

pub fn compatible(a: &CompiledQuery, b: &CompiledQuery) -> bool {
    columns_match(&a.columns, &b.columns)
        && a.logical_projection == b.logical_projection
        && a.service_columns == b.service_columns
        && a.forbidden_row_column == b.forbidden_row_column
        && a.deferred_presentations == b.deferred_presentations
        && a.nested.len() == b.nested.len()
        && a.nested.iter().zip(&b.nested).all(|(a, b)| {
            a.label == b.label && a.position == b.position && columns_match(&a.columns, &b.columns)
        })
}

pub(crate) fn flat(q: &CompiledQuery) -> bool {
    q.nested.is_empty()
        && q.service_columns.is_empty()
        && q.forbidden_row_column.is_none()
        && q.logical_projection.as_ref().is_none_or(|p| {
            p.len() == q.columns.len()
                && p.iter().enumerate().all(
                    |(i, c)| matches!(c.value, LogicalResultValue::Scalar{column} if column==i),
                )
        })
        && q.deferred_presentations.is_empty()
        && !q.columns.is_empty()
}

type Rows = Vec<Vec<u8>>;

// Length delimiters and tags distinguish NULL, text, bytes, numbers and field boundaries.
fn encode(cells: &[Cell], remaining: &mut usize) -> Option<Vec<u8>> {
    let mut row = Vec::new();
    for cell in cells {
        let date;
        let (tag, data): (u8, &[u8]) = match cell {
            Cell::Null => (0, &[]),
            Cell::Text(text) => (1, text.as_bytes()),
            Cell::Bytes(bytes) => (2, bytes),
            Cell::Number(n) => (3, n.as_bytes()),
            Cell::Bool(v) => (4, if *v { &[1] } else { &[0] }),
            Cell::DateTime(parts) => {
                date = parts.to_string();
                (5, date.as_bytes())
            }
            Cell::Uuid(bytes) => (6, bytes),
        };
        *remaining = remaining.checked_sub(5 + data.len())?;
        row.push(tag);
        row.extend_from_slice(&(data.len() as u32).to_le_bytes());
        row.extend_from_slice(data);
    }
    Some(row)
}

async fn read(
    db: &mut impl EngineSession,
    q: &CompiledQuery,
    remaining: &mut usize,
) -> Result<Rows, &'static str> {
    let mut rows = Vec::new();
    let mut limited = false;
    let result = db
        .query_each(&q.sql, q.columns.len(), |cells| {
            if rows.len() < MAX_ROWS
                && let Some(row) = encode(&cells, remaining)
            {
                rows.push(row);
                Ok(RowFlow::Continue)
            } else {
                limited = true;
                Ok(RowFlow::Stop)
            }
        })
        .await;
    if limited {
        return Err("limit_exceeded");
    }
    result.map_err(|_| "read_failed")?;
    Ok(rows)
}

fn outcome(mut left: Rows, mut right: Rows, ordered: bool) -> Value {
    if !ordered {
        left.sort_unstable();
        right.sort_unstable()
    }
    json!({"status":"observed","ordered":ordered,"rows_equal":left==right,
        "original_count":left.len(),"candidate_count":right.len()})
}

pub async fn run(
    db: &mut impl EngineSession,
    a: &CompiledQuery,
    b: &CompiledQuery,
    ordered: bool,
) -> Value {
    let unknown = |reason: &str| json!({"status":reason,"rows_equal":null});
    if !flat(a) || !flat(b) {
        return unknown("unsupported_projection");
    }
    if db.begin().await.is_err() {
        return unknown("transaction_failed");
    }
    let mut remaining = MAX_BYTES;
    let result: Result<_, &str> = async {
        let left = read(db, a, &mut remaining).await?;
        let right = read(db, b, &mut remaining).await?;
        Ok((left, right))
    }
    .await;
    // A stopped TDS stream can invalidate its connection. It is never reused.
    let closed = !db.is_dead() && db.rollback().await.is_ok();
    match result {
        Err(reason) => unknown(reason),
        Ok(_) if !closed => unknown("rollback_failed"),
        Ok((left, right)) => outcome(left, right, ordered),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn duplicates_and_order() {
        let a = vec![vec![1], vec![2], vec![1]];
        let b = vec![vec![2], vec![1], vec![1]];
        assert_eq!(outcome(a.clone(), b.clone(), false)["rows_equal"], true);
        assert_eq!(outcome(a.clone(), b, true)["rows_equal"], false);
        assert_eq!(
            outcome(a, vec![vec![2], vec![1], vec![2]], false)["rows_equal"],
            false
        );
    }

    #[test]
    fn typed_rows_share_one_budget() {
        let mut budget = 15;
        let null = encode(&[Cell::Null], &mut budget).unwrap();
        let text = encode(&[Cell::Text("NULL".into())], &mut budget).unwrap();
        assert_ne!(null, text);
        assert_eq!(budget, 1);
        assert!(encode(&[Cell::Null], &mut budget).is_none());
    }
}
