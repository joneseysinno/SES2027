//! The port an AI index plugs into.
//!
//! The drafting suite never talks to ruvector directly. It hands vectors to
//! a `ShapeIndex` and asks for neighbours. `MemoryIndex` (exact, brute force)
//! is enough for one office's drawings and for tests; a ruvector-backed
//! implementation (HNSW, graph neural reranking) can replace it behind the
//! same trait without touching the suite. The index is always rebuildable
//! from the fields, so losing it loses nothing.

use std::collections::BTreeMap;
use std::sync::RwLock;

use crate::fingerprint::cosine;

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub key: String,
    pub score: f32,
}

pub trait ShapeIndex: Send + Sync {
    /// Store or replace one vector. `kind` keeps families apart
    /// ("part", "joint").
    fn upsert(&self, key: &str, kind: &str, vector: Vec<f32>);
    fn remove(&self, key: &str);
    /// The `k` most similar vectors of `kind`, best first.
    fn nearest(&self, kind: &str, vector: &[f32], k: usize) -> Vec<Hit>;
    fn len(&self) -> usize;
}

#[derive(Default)]
pub struct MemoryIndex {
    rows: RwLock<BTreeMap<String, (String, Vec<f32>)>>,
}

impl ShapeIndex for MemoryIndex {
    fn upsert(&self, key: &str, kind: &str, vector: Vec<f32>) {
        if let Ok(mut rows) = self.rows.write() {
            rows.insert(key.to_string(), (kind.to_string(), vector));
        }
    }

    fn remove(&self, key: &str) {
        if let Ok(mut rows) = self.rows.write() {
            rows.remove(key);
        }
    }

    fn nearest(&self, kind: &str, vector: &[f32], k: usize) -> Vec<Hit> {
        let Ok(rows) = self.rows.read() else {
            return Vec::new();
        };
        let mut hits: Vec<Hit> = rows
            .iter()
            .filter(|(_, (kd, _))| kd == kind)
            .map(|(key, (_, v))| Hit {
                key: key.clone(),
                score: cosine(vector, v),
            })
            .collect();
        hits.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.key.cmp(&b.key)));
        hits.truncate(k);
        hits
    }

    fn len(&self) -> usize {
        self.rows.read().map(|r| r.len()).unwrap_or(0)
    }
}
