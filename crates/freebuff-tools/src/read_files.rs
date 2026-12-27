use std::collections::HashMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::security::{is_sensitive_file, relative_display, resolve_project_path, truncate_utf8};

pub const MAX_READ_FILE_BYTES: u64 = 10 * 1024 * 1024;
pub const BINARY_CHECK_BYTES: usize = 4096;
pub const DEFAULT_READ_BUDGET_BYTES: usize = 100_000;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct FileReadWindow {
    #[serde(alias = "startLine")]
    pub start_line: usize,
    #[serde(alias = "endLine")]
    pub end_line: usize,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct ReadFilesInput {
    #[serde(default, alias = "filePaths", alias = "paths")]
    pub file_paths: Vec<String>,
    #[serde(default, alias = "fileWindows")]
    pub file_windows: Option<HashMap<String, Vec<FileReadWindow>>>,
    #[serde(default, alias = "fullContent")]
    pub full_content: bool,
}

pub fn is_probably_binary(bytes: &[u8]) -> bool {
    let sample = &bytes[..bytes.len().min(BINARY_CHECK_BYTES)];
    sample.contains(&0)
}

/// Read multiple files matching Freebuff's `read_files` override contract:
/// returns `path -> Some(content)` or `path -> None` when missing.
pub fn read_files_map(
    project_root: &Path,
    input: &ReadFilesInput,
) -> HashMap<String, Option<String>> {
    let mut results = HashMap::new();
    for raw_path in &input.file_paths {
        let resolved = match resolve_project_path(project_root, raw_path) {
            Ok(p) => p,
            Err(_) => {
                results.insert(raw_path.clone(), Some("[IGNORED]".to_string()));
                continue;
            }
        };

        if is_sensitive_file(&resolved) {
            results.insert(
                raw_path.clone(),
                Some("[IGNORED: sensitive file]".to_string()),
            );
            continue;
        }

        let meta = match fs::metadata(&resolved) {
            Ok(m) => m,
            Err(_) => {
                results.insert(raw_path.clone(), None);
                continue;
            }
        };

        if !meta.is_file() {
            results.insert(raw_path.clone(), Some("[IGNORED: not a regular file]".to_string()));
            continue;
        }

        if meta.len() > MAX_READ_FILE_BYTES {
            results.insert(
                raw_path.clone(),
                Some(format!(
                    "[IGNORED: file exceeds {} bytes ({} bytes)]",
                    MAX_READ_FILE_BYTES,
                    meta.len()
                )),
            );
            continue;
        }

        let bytes = match fs::read(&resolved) {
            Ok(b) => b,
            Err(_) => {
                results.insert(raw_path.clone(), None);
                continue;
            }
        };

        if is_probably_binary(&bytes) {
            results.insert(
                raw_path.clone(),
                Some("[IGNORED: binary file]".to_string()),
            );
            continue;
        }

        let text = String::from_utf8_lossy(&bytes).into_owned();
        let rel_key = relative_display(project_root, &resolved);
        let windows = input.file_windows.as_ref().and_then(|map| {
            map.get(raw_path)
                .or_else(|| map.get(&rel_key))
        });

        let content = if let Some(wins) = windows.filter(|w| !w.is_empty() && !input.full_content) {
            apply_windows(&text, wins)
        } else if !input.full_content && text.len() > DEFAULT_READ_BUDGET_BYTES {
            format!(
                "{}\n... [truncated to {} bytes; pass fullContent or fileWindows to read more]",
                truncate_utf8(&text, DEFAULT_READ_BUDGET_BYTES),
                DEFAULT_READ_BUDGET_BYTES
            )
        } else {
            text
        };

        results.insert(raw_path.clone(), Some(content));
    }
    results
}

/// Format read results for human/LLM tool output JSON.
pub fn format_read_files_json(
    project_root: &Path,
    input: &ReadFilesInput,
) -> Vec<serde_json::Value> {
    let map = read_files_map(project_root, input);
    input
        .file_paths
        .iter()
        .map(|p| {
            let content = match map.get(p) {
                Some(Some(s)) => s.clone(),
                _ => "[DOES_NOT_EXIST]".to_string(),
            };
            serde_json::json!({
                "path": p,
                "content": content,
            })
        })
        .collect()
}

fn apply_windows(text: &str, windows: &[FileReadWindow]) -> String {
    let lines: Vec<&str> = text.lines().collect();
    if lines.is_empty() {
        return String::new();
    }
    let mut parts = Vec::with_capacity(windows.len());
    for w in windows {
        let start = w.start_line.max(1).min(lines.len());
        let end = w.end_line.max(start).min(lines.len());
        let mut section = String::new();
        section.push_str(&format!("# lines {start}-{end} of {}\n", lines.len()));
        for (offset, line) in lines[start - 1..end].iter().enumerate() {
            section.push_str(&format!("{}: {line}\n", start + offset));
        }
        parts.push(section);
    }
    parts.join("\n")
}
