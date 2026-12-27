use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

use crossbeam_channel::{unbounded, Receiver, Sender};
use freebuff_markdown::{CacheStats, IncrementalMarkdownCache, MdBlock};

pub type MdResult = (String, Arc<Vec<MdBlock>>, CacheStats);

struct SharedQueue {
    /// Latest text per document key; overwrites older pending text automatically
    /// so slow CPUs never accumulate a stale parsing backlog during streaming.
    pending: HashMap<String, String>,
    clear_requested: bool,
    shutdown: bool,
}

fn hash_text(text: &str) -> (usize, u64) {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    (text.len(), hasher.finish())
}

/// Dedicated single background OS thread owning `IncrementalMarkdownCache`.
pub struct MarkdownWorker {
    shared: Arc<(Mutex<SharedQueue>, Condvar)>,
    submitted_hashes: Mutex<HashMap<String, (usize, u64)>>,
    result_rx: Receiver<MdResult>,
    handle: Option<JoinHandle<()>>,
}

impl MarkdownWorker {
    pub fn spawn(on_ready: Option<Arc<dyn Fn() + Send + Sync>>) -> Self {
        let shared = Arc::new((
            Mutex::new(SharedQueue {
                pending: HashMap::new(),
                clear_requested: false,
                shutdown: false,
            }),
            Condvar::new(),
        ));
        let (result_tx, result_rx): (Sender<MdResult>, Receiver<MdResult>) = unbounded();
        let worker_shared = Arc::clone(&shared);

        let handle = thread::Builder::new()
            .name("freebuff-md".to_string())
            .spawn(move || {
                let mut cache = IncrementalMarkdownCache::new();
                let (lock, cv) = &*worker_shared;
                loop {
                    let (jobs, do_clear) = {
                        let mut guard = match lock.lock() {
                            Ok(g) => g,
                            Err(_) => return,
                        };
                        while guard.pending.is_empty() && !guard.clear_requested && !guard.shutdown
                        {
                            guard = match cv.wait(guard) {
                                Ok(g) => g,
                                Err(_) => return,
                            };
                        }
                        if guard.shutdown {
                            return;
                        }
                        let do_clear = std::mem::take(&mut guard.clear_requested);
                        let jobs: Vec<(String, String)> = guard.pending.drain().collect();
                        (jobs, do_clear)
                    };

                    if do_clear {
                        cache.clear();
                    }
                    let mut sent_any = false;
                    for (key, text) in jobs {
                        let blocks = cache.update(&key, &text);
                        let stats = cache.stats().clone();
                        if result_tx.send((key, blocks, stats)).is_ok() {
                            sent_any = true;
                        }
                    }
                    if sent_any {
                        if let Some(cb) = &on_ready {
                            cb();
                        }
                    }
                }
            })
            .expect("spawn freebuff-md worker thread");

        Self {
            shared,
            submitted_hashes: Mutex::new(HashMap::new()),
            result_rx,
            handle: Some(handle),
        }
    }

    /// Submit text for background parsing. Returns immediately with zero String allocation
    /// and zero worker wakeup if `(len, hash)` matches the last submitted text for `key`.
    pub fn submit(&self, key: &str, text: &str) {
        let sig = hash_text(text);
        if let Ok(mut seen) = self.submitted_hashes.lock() {
            if seen.get(key) == Some(&sig) {
                return;
            }
            seen.insert(key.to_string(), sig);
        }
        let (lock, cv) = &*self.shared;
        if let Ok(mut guard) = lock.lock() {
            guard.pending.insert(key.to_string(), text.to_string());
            cv.notify_one();
        }
    }

    pub fn clear(&self) {
        if let Ok(mut seen) = self.submitted_hashes.lock() {
            seen.clear();
        }
        let (lock, cv) = &*self.shared;
        if let Ok(mut guard) = lock.lock() {
            guard.pending.clear();
            guard.clear_requested = true;
            cv.notify_one();
        }
    }

    pub fn try_recv(&self) -> impl Iterator<Item = MdResult> + '_ {
        self.result_rx.try_iter()
    }
}

impl Drop for MarkdownWorker {
    fn drop(&mut self) {
        let (lock, cv) = &*self.shared;
        if let Ok(mut guard) = lock.lock() {
            guard.shutdown = true;
            cv.notify_all();
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn coalesces_rapid_jobs_and_returns_parsed_blocks() {
        let worker = MarkdownWorker::spawn(None);
        let start = Instant::now();
        let mut text = String::from("# Streaming\n\n");
        for i in 0..2_000 {
            if i % 100 == 0 {
                text.push_str("\n\n");
            }
            text.push_str("word ");
            worker.submit("msg-1", &text);
        }

        let deadline = Instant::now() + Duration::from_secs(5);
        let mut last = None;
        while Instant::now() < deadline {
            for res in worker.try_recv() {
                last = Some(res);
            }
            if let Some((_, ref blocks, _)) = last {
                if !blocks.is_empty() && blocks.len() >= 20 {
                    break;
                }
            }
            thread::sleep(Duration::from_millis(10));
        }

        let (key, blocks, _stats) = last.expect("expected parsed markdown output");
        assert_eq!(key, "msg-1");
        assert!(blocks.len() >= 2);
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn skips_redundant_submissions_with_same_content() {
        let worker = MarkdownWorker::spawn(None);
        let doc = "# Hello\n\nUnchanged paragraph across frames.";
        for _ in 0..1_000 {
            worker.submit("same", doc);
        }
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut results = Vec::new();
        while Instant::now() < deadline {
            results.extend(worker.try_recv());
            if !results.is_empty() {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        thread::sleep(Duration::from_millis(30));
        results.extend(worker.try_recv());
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].2.tail_parses, 1);
    }
}
