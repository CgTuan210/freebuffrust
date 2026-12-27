use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;

use crossbeam_channel::{unbounded, Receiver, Sender};
use ignore::WalkBuilder;

const MAX_INDEXED_FILES: usize = 8_000;

/// Background native Rust file indexer using `ignore::WalkBuilder` (respects `.gitignore`).
pub struct FileIndex {
    tx: Sender<(PathBuf, Vec<String>)>,
    rx: Receiver<(PathBuf, Vec<String>)>,
}

impl FileIndex {
    pub fn new() -> Self {
        let (tx, rx) = unbounded();
        Self { tx, rx }
    }

    pub fn scan(&self, root: PathBuf, on_done: Option<Arc<dyn Fn() + Send + Sync>>) {
        let tx = self.tx.clone();
        let _ = thread::Builder::new()
            .name("freebuff-files".to_string())
            .spawn(move || {
                let files = walk_project_files(&root, MAX_INDEXED_FILES);
                let _ = tx.send((root, files));
                if let Some(cb) = on_done {
                    cb();
                }
            });
    }

    pub fn try_recv(&self) -> Option<(PathBuf, Vec<String>)> {
        let mut latest = None;
        for item in self.rx.try_iter() {
            latest = Some(item);
        }
        latest
    }
}

impl Default for FileIndex {
    fn default() -> Self {
        Self::new()
    }
}

fn walk_project_files(root: &Path, limit: usize) -> Vec<String> {
    let mut files = Vec::new();
    let walker = WalkBuilder::new(root)
        .hidden(false)
        .git_ignore(true)
        .git_global(true)
        .ignore(true)
        .filter_entry(|entry| {
            let name = entry.file_name().to_string_lossy();
            !matches!(name.as_ref(), ".git" | "node_modules" | "target" | ".next" | "dist")
        })
        .build();

    for entry in walker.flatten() {
        if files.len() >= limit {
            break;
        }
        let path = entry.path();
        if path.is_file() {
            if let Ok(rel) = path.strip_prefix(root) {
                files.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    files.sort();
    files
}
