//! Drawn sheets, kept while people look at them (ADR 0195).
//!
//! Memory only. A drawn sheet written to disk would sit outside the
//! ledger's encryption (ADR 0181), and drawing it again takes well under a
//! second. A document's bytes never change, so nothing here goes stale.

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError};

use ses_plan_read::tiles::{self, BLOCK};
use ses_ports::{NodeRef, SesError, SesResult};

/// The most drawn tiles kept, bytes.
const KEEP: usize = 256 * 1024 * 1024;

/// One block of tiles: the blob, without the marks in it or not, the page,
/// the level, and the block's place.
type Key = (NodeRef, bool, u32, u32, [u32; 2]);
type Drawn = Result<Vec<([u32; 2], Arc<Vec<u8>>)>, String>;

struct Entry {
    drawn: Arc<OnceLock<Drawn>>,
    used: u64,
}

#[derive(Default)]
struct Kept {
    blocks: HashMap<Key, Entry>,
    clock: u64,
}

pub struct TileCache {
    kept: Mutex<Kept>,
    keep: usize,
    /// How many more blocks may be drawn at once.
    free: Mutex<usize>,
    freed: Condvar,
}

impl Default for TileCache {
    fn default() -> Self {
        Self::new(KEEP)
    }
}

impl TileCache {
    pub fn new(keep: usize) -> Self {
        // A block uses several threads itself, and saves need some too.
        let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
        Self { kept: Mutex::default(), keep, free: Mutex::new((cores / 2).max(1)), freed: Condvar::new() }
    }

    /// One tile as a PNG. `bytes` is read only when the block is not kept.
    /// People asking for the same block at once wait for one drawing of it.
    pub fn tile(&self, (blob, bare): (NodeRef, bool), page: u32, level: u32, at: [u32; 2], bytes: impl FnOnce() -> SesResult<Vec<u8>>) -> SesResult<Arc<Vec<u8>>> {
        let key = (blob, bare, page, level, at.map(|t| t / BLOCK));
        let cell = {
            let mut kept = lock(&self.kept);
            kept.clock += 1;
            let now = kept.clock;
            let entry = kept.blocks.entry(key).or_insert_with(|| Entry { drawn: Arc::default(), used: now });
            entry.used = now;
            entry.drawn.clone()
        };
        let mut failed = None;
        let drawn = cell.get_or_init(|| {
            let bytes = match bytes() {
                Ok(b) => b,
                Err(e) => {
                    let said = e.to_string();
                    failed = Some(e);
                    return Err(said);
                }
            };
            self.draw(&bytes, key)
        });
        let answer = match drawn {
            Ok(tiles) => tiles.iter().find(|(a, _)| *a == at).map(|(_, png)| png.clone()).ok_or_else(|| SesError::NotFound("That is off the sheet.".into())),
            Err(said) => Err(failed.unwrap_or_else(|| SesError::NotFound(said.clone()))),
        };
        self.tidy(key, drawn.is_err());
        answer
    }

    fn draw(&self, bytes: &[u8], (_, _, page, level, block): Key) -> Drawn {
        {
            let mut free = lock(&self.free);
            while *free == 0 {
                free = self.freed.wait(free).unwrap_or_else(PoisonError::into_inner);
            }
            *free -= 1;
        }
        // A broken PDF must not take a drawing place with it.
        let drawn = std::panic::catch_unwind(|| tiles::block(bytes, page, level, block));
        *lock(&self.free) += 1;
        self.freed.notify_one();
        let drawn = drawn.unwrap_or_else(|_| Err("The sheet could not be drawn.".into()))?;
        Ok(drawn.into_iter().map(|(at, png)| (at, Arc::new(png))).collect())
    }

    /// Forget a failure, and the blocks longest unused once over the limit.
    fn tidy(&self, key: Key, failed: bool) {
        let mut kept = lock(&self.kept);
        if failed {
            kept.blocks.remove(&key);
        }
        let mut sizes: Vec<(u64, Key, usize)> = kept.blocks.iter().filter_map(|(k, e)| Some((e.used, *k, weight(e.drawn.get()?)))).collect();
        let mut total: usize = sizes.iter().map(|s| s.2).sum();
        if total <= self.keep {
            return;
        }
        sizes.sort_unstable_by_key(|s| s.0);
        for (_, k, size) in sizes {
            if total <= self.keep {
                break;
            }
            kept.blocks.remove(&k);
            total -= size;
        }
    }

    #[cfg(test)]
    pub fn blocks(&self) -> usize {
        lock(&self.kept).blocks.len()
    }
}

fn weight(drawn: &Drawn) -> usize {
    drawn.as_ref().map_or(0, |tiles| tiles.iter().map(|(_, png)| png.len()).sum())
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}
