//! Comparative access costs, separate from native optimizer evidence.
use super::{Context, IndexFinding, SearchRole, StageField, TableFacts};

pub(super) struct Probes {
    rows: f64,
    repetitions: f64,
    hash_words: f64,
}

impl Context<'_> {
    /// Each non-null outer key initiates one lookup, including repeated keys.
    pub(super) fn probes(&self, local: &StageField, other: &StageField) -> Option<Probes> {
        let domain = self.projected.get(&other.occurrence)?;
        let key = self.projected_column(other)?;
        let rows = domain.rows * (1. - key.null_fraction?);
        let keys = key.distinct?;
        let local_keys = self.column(local)?.distinct?;
        if rows <= 0. || keys <= 0. || local_keys <= 0. {
            return None;
        }
        // Approximate hashing work in machine words of the local key.
        let (source, _) = self.sources.get(&local.occurrence)?;
        let hash_words = self
            .catalog
            .get(source.storage.first()?)?
            .postgres
            .as_ref()
            .and_then(|pg| pg.widths.get(local.columns.first()?))
            .filter(|width| width.is_finite() && **width > 0.)
            .map_or(1., |bytes| (bytes / 8.).ceil());
        Some(Probes {
            hash_words,
            rows,
            repetitions: (rows / keys.max(1.)).max(1.),
        })
    }
}

/// Compare complete access alternatives for a single source, excluding common
/// subquery preparation, final projection and aggregation costs.
pub(super) fn rank(table: &TableFacts, lines: &mut Vec<IndexFinding>, join: Option<&Probes>) {
    let (Some(pg), Some(rows)) = (&table.postgres, table.rows) else {
        return;
    };
    if ![rows, pg.pages, pg.cache_pages, pg.seq_page, pg.random_page]
        .iter()
        .all(|v| v.is_finite() && *v > 0.)
        || ![pg.cpu_tuple, pg.cpu_index_tuple, pg.cpu_operator]
            .iter()
            .all(|v| v.is_finite() && *v >= 0.)
    {
        return;
    }
    let hash = |n: f64| {
        join.map_or(0., |j| {
            pg.cpu_operator * j.hash_words * (j.rows + n) + pg.cpu_tuple * j.rows
        })
    };
    let seq = pg.pages * pg.seq_page + rows * pg.cpu_tuple + hash(rows);
    let mut paths = vec![(seq, None, false, 1., pg.pages, None)];
    for finding in lines.iter() {
        let IndexFinding::Candidate {
            name,
            prefix,
            matched,
            estimated_rows: Some(n),
            ..
        } = finding
        else {
            continue;
        };
        let parameterized = matched
            .iter()
            .any(|(_, role)| *role == SearchRole::JoinEquality);
        let (scans, repetitions) = match (parameterized, join) {
            (true, Some(probes)) => (probes.rows.ceil(), probes.repetitions),
            (true, None) => continue,
            _ => (1., 1.),
        };
        let Some(&size) = pg
            .index_pages
            .get(name)
            .filter(|n| n.is_finite() && **n > 0.)
        else {
            continue;
        };
        // A low-diversity key may have only frequent values and no correlation.
        let correlation = prefix
            .first()
            .and_then(|k| pg.correlation.get(k))
            .copied()
            .filter(|n| n.abs() <= 1.);
        let corr = correlation.unwrap_or(0.);
        let tuples = (*n as f64).min(rows) * repetitions;
        // Uniform random page occupancy plus revisits beyond the cache share.
        let unique = -pg.pages * (-tuples / pg.pages).exp_m1();
        let miss = (1. - pg.cache_pages / (pg.pages + size)).clamp(0., 1.);
        let random = unique + (tuples - unique) * miss;
        let ordered = (pg.pages * tuples / rows)
            .ceil()
            .max(scans.min(tuples))
            .min(tuples);
        let starts = scans.min(ordered);
        let ordered_io = starts * pg.random_page + (ordered - starts) * pg.seq_page;
        let weight = corr * corr;
        let heap_pages = random * (1. - weight) + ordered * weight;
        let heap_io = random * pg.random_page * (1. - weight) + ordered_io * weight;
        // Charge random starts and range traversal separately.
        let index_io = scans * pg.random_page + (size * tuples / rows).ceil() * pg.seq_page;
        let cpu =
            tuples * (pg.cpu_index_tuple + pg.cpu_tuple + pg.cpu_operator * prefix.len() as f64);
        let cost = index_io
            + heap_io
            + cpu
            + if parameterized {
                pg.cpu_operator * tuples
            } else {
                hash(tuples)
            };
        if cost.is_finite() {
            paths.push((
                cost,
                Some(name.clone()),
                parameterized,
                scans,
                heap_pages,
                correlation,
            ));
        }
    }
    if paths.len() < 2 || !seq.is_finite() {
        return;
    }
    paths.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (best, _, _, best_scans, best_pages, best_corr) = paths[0];
    let start = lines
        .iter()
        .position(|line| matches!(line, IndexFinding::Candidate { .. }))
        .expect("at least one costed index");
    let mut candidates = std::collections::BTreeMap::new();
    for (i, (cost, index, parameterized, scans, heap_pages, correlation)) in
        paths.into_iter().enumerate()
    {
        let mut reasons = Vec::new();
        if cost > best {
            if parameterized && scans > best_scans {
                reasons.push("more index probes");
            }
            if let Some((c, b)) = correlation.zip(best_corr)
                && c.abs() < b.abs()
            {
                reasons.push("lower absolute correlation");
            }
            if heap_pages > best_pages {
                reasons.push("more heap page fetches");
            }
            if index.is_none() {
                reasons.push("full table scan");
            }
            if reasons.is_empty() {
                reasons.push("higher combined I/O and CPU cost");
            }
        }
        let model = crate::AccessCost {
            rank: i + 1,
            correlation: correlation.map(|n| (1000. * n).round() as i16),
            parameterized,
            joined: join.is_some(),
            scans: scans as u64,
            heap_pages: heap_pages.round() as u64,
            cost: cost.round() as u64,
            ratio: (best > 0.).then(|| (100. * cost / best).round() as u64),
            reasons,
        };
        if let Some(name) = index {
            candidates.insert(name, model);
        } else {
            lines.insert(start, IndexFinding::Sequential(model));
        }
    }
    let mut end = start;
    for line in &mut lines[start..] {
        match line {
            IndexFinding::Candidate { name, model, .. } => *model = candidates.remove(name),
            IndexFinding::Sequential(_) => {}
            _ => break,
        }
        end += 1;
    }
    lines[start..end].sort_by_key(|line| match line {
        IndexFinding::Candidate {
            model: Some(cost), ..
        }
        | IndexFinding::Sequential(cost) => cost.rank,
        _ => usize::MAX,
    });
}
