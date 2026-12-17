//! One short-lived text store per fixed gateway identity and bearer.
use super::{Answer, App, Failure};
use rmcp::schemars::{self, JsonSchema};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::VecDeque,
    sync::Mutex,
    time::{Duration, Instant},
};

const TTL: Duration = Duration::from_secs(900);
const PREFIX: &str = "@query/";
const CAPACITY: usize = 128;
const MAX_BYTES: usize = 64 * 1024;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Prepare {
    /// Exact inline text only, up to 65536 UTF-8 bytes. Expires after 900 seconds.
    query: String,
}

struct Entry {
    id: String,
    text: String,
    created: Instant,
}

#[derive(Default)]
pub(super) struct Store(Mutex<VecDeque<Entry>>);

fn opaque() -> Result<u128, Failure> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| Failure::new("query_unavailable"))?;
    Ok(u128::from_be_bytes(bytes))
}

impl Store {
    fn insert(
        &self,
        text: String,
        clock: impl FnOnce() -> Instant,
        mut generate: impl FnMut() -> Result<u128, Failure>,
    ) -> Result<String, Failure> {
        if text.len() > MAX_BYTES {
            return Err(Failure::new("report_too_large"));
        }
        if text.trim().is_empty() || text.trim_start().starts_with(PREFIX) || text.contains('\0') {
            return Err(Failure::new("invalid_input"));
        }
        let mut entries = self
            .0
            .lock()
            .map_err(|_| Failure::new("query_unavailable"))?;
        let created = clock();
        entries.retain(|e| created.duration_since(e.created) < TTL);
        for _ in 0..4 {
            let id = format!("{PREFIX}{:032x}", generate()?);
            if entries.iter().any(|e| e.id == id) {
                continue;
            }
            // 128 entries times 64 KiB bounds stored text to 8 MiB.
            if entries.len() == CAPACITY {
                entries.pop_front();
            }
            entries.push_back(Entry {
                id: id.clone(),
                text,
                created,
            });
            return Ok(id);
        }
        Err(Failure::new("query_unavailable"))
    }
    fn lookup(&self, id: &str, clock: impl FnOnce() -> Instant) -> Result<String, Failure> {
        let unavailable = || Failure::new("query_unavailable");
        let mut entries = self.0.lock().map_err(|_| unavailable())?;
        let now = clock();
        entries.retain(|e| now.duration_since(e.created) < TTL);
        entries
            .iter()
            .find(|e| e.id == id)
            .map(|e| e.text.clone())
            .ok_or_else(unavailable)
    }
    pub(super) fn resolve(&self, text: &mut String) -> Result<(), Failure> {
        if text.trim_start().starts_with(PREFIX) {
            *text = self.lookup(text, Instant::now)?;
        }
        Ok(())
    }
}

impl App {
    pub async fn prepare_query(&self, args: Prepare) -> Answer {
        let id = self.queries.insert(args.query, Instant::now, opaque)?;
        Ok(json!({"query_id":id,"expires_in_seconds":TTL.as_secs()}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_text_and_lifecycle() {
        let store = Store::default();
        let start = Instant::now();
        let text = "  ВЫБРАТЬ 1\r\n// точный текст ";
        let id = store.insert(text.into(), || start, || Ok(1)).unwrap();
        let mut ids = [1, 2].into_iter();
        let second = store
            .insert("SELECT 2".into(), || start, || Ok(ids.next().unwrap()))
            .unwrap();
        assert_ne!(id, second);
        assert!(store.insert(id.clone(), || start, opaque).is_err());
        assert!(
            store
                .insert(
                    "X".into(),
                    || start,
                    || Err(Failure::new("query_unavailable"))
                )
                .is_err()
        );
        assert!(Store::default().lookup(&id, || start).is_err());
        assert_eq!(
            store
                .lookup(&id, || start + TTL - Duration::from_secs(1))
                .unwrap(),
            text
        );
        assert!(store.lookup(&id, || start + TTL).is_err());
    }
    #[test]
    fn oldest_evicted() {
        let store = Store::default();
        let first = store
            .insert("SELECT 1".into(), Instant::now, opaque)
            .unwrap();
        assert_eq!(first.len(), PREFIX.len() + 32);
        for _ in 0..CAPACITY {
            store
                .insert("SELECT 1".into(), Instant::now, opaque)
                .unwrap();
        }
        assert!(store.lookup(&first, Instant::now).is_err());
        assert_eq!(store.0.lock().unwrap().len(), CAPACITY);
        assert!(
            store
                .insert("Ю".repeat(MAX_BYTES), Instant::now, opaque)
                .is_err()
        );
    }
}
