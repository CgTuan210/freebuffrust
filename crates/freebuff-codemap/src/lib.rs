pub mod languages;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};
use tree_sitter::{Parser, Query, QueryCursor, StreamingIterator};

pub use languages::SupportedLanguage;

pub const IGNORE_TOKENS: &[&str] = &["__init__", "__post_init__", "__call__", "constructor"];
pub const MAX_CALLERS: usize = 25;
pub const MAX_PARSE_FILES: usize = 10_000;
pub const MAX_PARSE_FILE_BYTES: usize = 1_000_000;
pub const MAX_TOTAL_PARSE_BYTES: usize = 500_000_000;

/// Cached per-file parsed token result. Depends only on file text and grammar.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ParsedSource {
    pub num_lines: usize,
    pub identifiers: Vec<String>,
    pub calls: Vec<String>,
    pub bytes: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CacheEntry {
    mtime_ns: u128,
    len: u64,
    parsed: ParsedSource,
}

/// Thread-safe incremental parse cache keyed by relative file path + `(mtime_ns, len)`.
#[derive(Debug, Default)]
pub struct ParseCache {
    entries: Mutex<HashMap<String, CacheEntry>>,
}

impl ParseCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, rel_path: &str, mtime_ns: u128, len: u64) -> Option<ParsedSource> {
        let guard = self.entries.lock().ok()?;
        let entry = guard.get(rel_path)?;
        if entry.mtime_ns == mtime_ns && entry.len == len {
            Some(entry.parsed.clone())
        } else {
            None
        }
    }

    pub fn set(&self, rel_path: String, mtime_ns: u128, len: u64, parsed: ParsedSource) {
        if let Ok(mut guard) = self.entries.lock() {
            guard.insert(
                rel_path,
                CacheEntry {
                    mtime_ns,
                    len,
                    parsed,
                },
            );
        }
    }

    pub fn len(&self) -> usize {
        self.entries.lock().map(|g| g.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn clear(&self) {
        if let Ok(mut guard) = self.entries.lock() {
            guard.clear();
        }
    }
}

/// Output matching Freebuff's `FileTokenData` contract.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct FileTokenData {
    pub token_scores: HashMap<String, HashMap<String, f64>>,
    pub token_callers: HashMap<String, HashMap<String, Vec<String>>>,
}

#[derive(Debug)]
struct CompiledQueries {
    rust: Option<Query>,
    typescript: Option<Query>,
    tsx: Option<Query>,
    javascript: Option<Query>,
    python: Option<Query>,
    go: Option<Query>,
}

impl CompiledQueries {
    fn get(&self, lang: SupportedLanguage) -> Option<&Query> {
        match lang {
            SupportedLanguage::Rust => self.rust.as_ref(),
            SupportedLanguage::TypeScript => self.typescript.as_ref(),
            SupportedLanguage::Tsx => self.tsx.as_ref(),
            SupportedLanguage::JavaScript => self.javascript.as_ref(),
            SupportedLanguage::Python => self.python.as_ref(),
            SupportedLanguage::Go => self.go.as_ref(),
        }
    }
}

fn compiled_queries() -> &'static CompiledQueries {
    static QUERIES: OnceLock<CompiledQueries> = OnceLock::new();
    QUERIES.get_or_init(|| CompiledQueries {
        rust: SupportedLanguage::Rust.compile_query().ok(),
        typescript: SupportedLanguage::TypeScript.compile_query().ok(),
        tsx: SupportedLanguage::Tsx.compile_query().ok(),
        javascript: SupportedLanguage::JavaScript.compile_query().ok(),
        python: SupportedLanguage::Python.compile_query().ok(),
        go: SupportedLanguage::Go.compile_query().ok(),
    })
}

/// Parse source text directly using the native tree-sitter grammar for `lang`.
pub fn parse_source(lang: SupportedLanguage, source: &str) -> Option<ParsedSource> {
    let bytes = source.len();
    if bytes > MAX_PARSE_FILE_BYTES {
        return None;
    }
    let query = compiled_queries().get(lang)?;
    let mut parser = Parser::new();
    parser.set_language(&lang.ts_language()).ok()?;
    let tree = parser.parse(source, None)?;

    let mut id_capture: Option<u32> = None;
    let mut call_capture: Option<u32> = None;
    for (idx, name) in query.capture_names().iter().enumerate() {
        match *name {
            "identifier" => id_capture = Some(idx as u32),
            "call.identifier" => call_capture = Some(idx as u32),
            _ => {}
        }
    }

    let mut cursor = QueryCursor::new();
    let mut seen_ids = HashSet::new();
    let mut identifiers = Vec::new();
    let mut seen_calls = HashSet::new();
    let mut calls = Vec::new();

    let src_bytes = source.as_bytes();
    let mut captures = cursor.captures(query, tree.root_node(), src_bytes);
    while let Some((mat, capture_index)) = captures.next() {
        let capture = &mat.captures[*capture_index];
        let Ok(text) = capture.node.utf8_text(src_bytes) else {
            continue;
        };
        if Some(capture.index) == id_capture {
            if seen_ids.insert(text) {
                identifiers.push(text.to_string());
            }
        } else if Some(capture.index) == call_capture && seen_calls.insert(text) {
            calls.push(text.to_string());
        }
    }

    let num_lines = source.bytes().filter(|&b| b == b'\n').count() + 1;
    Some(ParsedSource {
        num_lines,
        identifiers,
        calls,
        bytes,
    })
}

fn file_stamp(path: &Path) -> Option<(u128, u64)> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let mtime_ns = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    Some((mtime_ns, meta.len()))
}

enum ParseOutcome {
    Parsed {
        rel_path: String,
        full_path: std::path::PathBuf,
        parsed: ParsedSource,
    },
    Failed {
        rel_path: String,
        full_path: std::path::PathBuf,
    },
    Skipped,
}

/// Build token scores and caller graph for `rel_paths` under `project_root`.
/// Bounded parallelism: `max_threads` is clamped to `1..=4` (pass `1` in Low-CPU Mode).
pub fn get_file_token_scores(
    project_root: &Path,
    rel_paths: &[String],
    max_threads: usize,
    cache: Option<&ParseCache>,
) -> FileTokenData {
    // Filter to supported files up to MAX_PARSE_FILES first.
    let candidates: Vec<(&String, SupportedLanguage, std::path::PathBuf)> = rel_paths
        .iter()
        .filter_map(|rel| {
            let full = project_root.join(rel);
            let lang = SupportedLanguage::from_path(&full)?;
            Some((rel, lang, full))
        })
        .take(MAX_PARSE_FILES)
        .collect();

    let threads = max_threads.clamp(1, 4).min(candidates.len().max(1));
    let mut outcomes: Vec<ParseOutcome> = Vec::with_capacity(candidates.len());

    if threads <= 1 || candidates.len() < 4 {
        for (rel, lang, full) in &candidates {
            outcomes.push(parse_one(rel, *lang, full, cache));
        }
    } else {
        let chunk_size = candidates.len().div_ceil(threads);
        let chunks: Vec<_> = candidates.chunks(chunk_size).collect();
        std::thread::scope(|s| {
            let handles: Vec<_> = chunks
                .into_iter()
                .map(|chunk| {
                    s.spawn(move || {
                        let mut local = Vec::with_capacity(chunk.len());
                        for (rel, lang, full) in chunk {
                            local.push(parse_one(rel, *lang, full, cache));
                        }
                        local
                    })
                })
                .collect();
            for handle in handles {
                if let Ok(local) = handle.join() {
                    outcomes.extend(local);
                }
            }
        });
    }

    let mut token_scores: HashMap<String, HashMap<String, f64>> = HashMap::new();
    let mut external_calls: HashMap<String, usize> = HashMap::new();
    let mut file_calls_map: HashMap<String, Vec<String>> = HashMap::new();
    let mut total_parsed_bytes: usize = 0;

    for outcome in outcomes {
        let (rel_path, full_path, parsed) = match outcome {
            ParseOutcome::Parsed {
                rel_path,
                full_path,
                parsed,
            } => {
                if parsed.bytes > MAX_PARSE_FILE_BYTES
                    || total_parsed_bytes.saturating_add(parsed.bytes) > MAX_TOTAL_PARSE_BYTES
                {
                    continue;
                }
                total_parsed_bytes += parsed.bytes;
                (rel_path, full_path, parsed)
            }
            ParseOutcome::Failed {
                rel_path,
                full_path,
            } => (
                rel_path,
                full_path,
                ParsedSource {
                    num_lines: 0,
                    identifiers: Vec::new(),
                    calls: Vec::new(),
                    bytes: 0,
                },
            ),
            ParseOutcome::Skipped => continue,
        };

        let scores = score_file_tokens(&full_path, &parsed);
        for call in &parsed.calls {
            if !scores.contains_key(call) {
                *external_calls.entry(call.clone()).or_insert(0) += 1;
            }
        }
        token_scores.insert(rel_path.clone(), scores);
        file_calls_map.insert(rel_path, parsed.calls);
    }

    let token_callers = build_token_callers(&token_scores, &file_calls_map);
    boost_scores_by_external_calls(&mut token_scores, &external_calls);

    FileTokenData {
        token_scores,
        token_callers,
    }
}

fn parse_one(
    rel: &str,
    lang: SupportedLanguage,
    full_path: &Path,
    cache: Option<&ParseCache>,
) -> ParseOutcome {
    let Some((mtime_ns, len)) = file_stamp(full_path) else {
        return ParseOutcome::Failed {
            rel_path: rel.to_string(),
            full_path: full_path.to_path_buf(),
        };
    };
    if len as usize > MAX_PARSE_FILE_BYTES {
        return ParseOutcome::Skipped;
    }
    if let Some(c) = cache {
        if let Some(hit) = c.get(rel, mtime_ns, len) {
            return ParseOutcome::Parsed {
                rel_path: rel.to_string(),
                full_path: full_path.to_path_buf(),
                parsed: hit,
            };
        }
    }
    let Ok(source) = fs::read_to_string(full_path) else {
        return ParseOutcome::Failed {
            rel_path: rel.to_string(),
            full_path: full_path.to_path_buf(),
        };
    };
    let Some(parsed) = parse_source(lang, &source) else {
        return ParseOutcome::Failed {
            rel_path: rel.to_string(),
            full_path: full_path.to_path_buf(),
        };
    };
    if let Some(c) = cache {
        c.set(rel.to_string(), mtime_ns, len, parsed.clone());
    }
    ParseOutcome::Parsed {
        rel_path: rel.to_string(),
        full_path: full_path.to_path_buf(),
        parsed,
    }
}

fn score_file_tokens(full_path: &Path, parsed: &ParsedSource) -> HashMap<String, f64> {
    let depth = full_path
        .parent()
        .map(|p| p.components().count())
        .unwrap_or(1)
        .max(1);
    let base_score =
        0.8_f64.powi(depth as i32) * ((parsed.num_lines as f64) / (parsed.identifiers.len() + 1) as f64).sqrt();

    let mut scores = HashMap::with_capacity(parsed.identifiers.len());
    for id in &parsed.identifiers {
        if !IGNORE_TOKENS.contains(&id.as_str()) {
            scores.insert(id.clone(), base_score);
        }
    }
    scores
}

fn build_token_callers(
    token_scores: &HashMap<String, HashMap<String, f64>>,
    file_calls_map: &HashMap<String, Vec<String>>,
) -> HashMap<String, HashMap<String, Vec<String>>> {
    let mut token_def: HashMap<&str, &str> = HashMap::new();
    let mut highest: HashMap<&str, f64> = HashMap::new();

    // Deterministic tie-breaking by sorting file paths.
    let mut files: Vec<&String> = token_scores.keys().collect();
    files.sort();
    for file in files {
        if let Some(scores) = token_scores.get(file) {
            for (token, &score) in scores {
                let cur = highest.get(token.as_str()).copied().unwrap_or(f64::NEG_INFINITY);
                if score > cur {
                    highest.insert(token.as_str(), score);
                    token_def.insert(token.as_str(), file.as_str());
                }
            }
        }
    }

    let mut callers: HashMap<String, HashMap<String, Vec<String>>> = HashMap::new();
    let mut calling_files: Vec<&String> = file_calls_map.keys().collect();
    calling_files.sort();
    for calling in calling_files {
        if let Some(calls) = file_calls_map.get(calling) {
            for call in calls {
                let Some(&defining) = token_def.get(call.as_str()) else {
                    continue;
                };
                if calling.as_str() == defining {
                    continue;
                }
                let list = callers
                    .entry(defining.to_string())
                    .or_default()
                    .entry(call.clone())
                    .or_default();
                if list.len() < MAX_CALLERS && !list.iter().any(|f| f == calling) {
                    list.push(calling.clone());
                }
            }
        }
    }
    callers
}

fn boost_scores_by_external_calls(
    token_scores: &mut HashMap<String, HashMap<String, f64>>,
    external_calls: &HashMap<String, usize>,
) {
    for scores in token_scores.values_mut() {
        for (token, score) in scores.iter_mut() {
            let num_calls = external_calls.get(token).copied().unwrap_or(0) as f64;
            *score *= 1.0 + (1.0 + num_calls).ln();
            *score = (*score * 1000.0).round() / 1000.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_dir(name: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("freebuff_codemap_{name}_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parses_all_six_languages() {
        let samples = [
            (
                SupportedLanguage::Rust,
                "struct Alpha; fn beta() { gamma(); Alpha; }",
                "beta",
                "gamma",
            ),
            (
                SupportedLanguage::TypeScript,
                "export class Greeter { constructor() {} greet() { helper(); } }",
                "Greeter",
                "helper",
            ),
            (
                SupportedLanguage::Tsx,
                "export function Card() { return <div>{formatTitle()}</div>; }",
                "Card",
                "formatTitle",
            ),
            (
                SupportedLanguage::JavaScript,
                "export function runTask() { executeNow(); }",
                "runTask",
                "executeNow",
            ),
            (
                SupportedLanguage::Python,
                "class Worker:\n    def __init__(self):\n        pass\n    def run(self):\n        compute_val()\n",
                "Worker",
                "compute_val",
            ),
            (
                SupportedLanguage::Go,
                "package main\ntype Server struct{}\nfunc start() { boot() }\n",
                "start",
                "boot",
            ),
        ];

        for (lang, src, expected_id, expected_call) in samples {
            let parsed = parse_source(lang, src).unwrap_or_else(|| panic!("failed for {lang:?}"));
            assert!(
                parsed.identifiers.iter().any(|i| i == expected_id),
                "{lang:?} missing id {expected_id} in {:?}",
                parsed.identifiers
            );
            assert!(
                parsed.calls.iter().any(|c| c == expected_call),
                "{lang:?} missing call {expected_call} in {:?}",
                parsed.calls
            );
        }
    }

    #[test]
    fn skips_files_above_one_megabyte() {
        let huge = "fn big() {}\n".repeat(100_000);
        assert!(huge.len() > MAX_PARSE_FILE_BYTES);
        assert!(parse_source(SupportedLanguage::Rust, &huge).is_none());
    }

    #[test]
    fn builds_caller_graph_boosts_scores_and_uses_cache() {
        let dir = make_temp_dir("graph");
        fs::write(
            dir.join("lib.rs"),
            "pub fn shared_helper() -> i32 { 42 }\npub fn unused_fn() {}\n",
        )
        .unwrap();
        fs::write(
            dir.join("main.rs"),
            "fn main() { let _ = shared_helper(); }\n",
        )
        .unwrap();

        let files = vec!["lib.rs".to_string(), "main.rs".to_string()];
        let cache = ParseCache::new();
        let data1 = get_file_token_scores(&dir, &files, 2, Some(&cache));
        assert_eq!(cache.len(), 2);

        let callers = data1
            .token_callers
            .get("lib.rs")
            .and_then(|m| m.get("shared_helper"))
            .expect("expected caller for shared_helper");
        assert_eq!(callers, &vec!["main.rs".to_string()]);

        let lib_scores = &data1.token_scores["lib.rs"];
        assert!(lib_scores["shared_helper"] > lib_scores["unused_fn"]);

        // Second call hits cache and matches scores identically.
        let data2 = get_file_token_scores(&dir, &files, 1, Some(&cache));
        assert_eq!(data1, data2);

        // Ignored tokens (__init__, constructor) never appear in scores.
        let py = dir.join("worker.py");
        fs::write(&py, "class W:\n    def __init__(self):\n        pass\n").unwrap();
        let data3 = get_file_token_scores(&dir, &["worker.py".to_string()], 1, Some(&cache));
        assert!(!data3.token_scores["worker.py"].contains_key("__init__"));

        let _ = fs::remove_dir_all(&dir);
    }
}
