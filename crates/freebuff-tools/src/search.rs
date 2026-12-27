use std::fs;
use std::path::Path;

use globset::{Glob, GlobSetBuilder};
use grep_regex::RegexMatcherBuilder;
use grep_searcher::sinks::UTF8;
use grep_searcher::{Searcher, SearcherBuilder};
use ignore::WalkBuilder;
use serde_json::{json, Value};

use crate::security::{is_sensitive_file, relative_display, resolve_project_path, truncate_utf8};

pub const BLESSED_HIDDEN_DIRS: &[&str] = &[
    ".agents",
    ".claude",
    ".github",
    ".gitlab",
    ".circleci",
    ".husky",
];
pub const DEFAULT_MAX_RESULTS_PER_FILE: usize = 15;
pub const DEFAULT_GLOBAL_MAX_RESULTS: usize = 250;
pub const MAX_OUTPUT_BYTES: usize = 20_000;
pub const DEFAULT_GLOB_LIMIT: usize = 10_000;

struct SearchOptions {
    case_insensitive: bool,
    fixed_strings: bool,
    word_regexp: bool,
    globs: Vec<String>,
    context_lines: usize,
    files_with_matches: bool,
    count_only: bool,
}

fn parse_flags(flags: &str) -> Result<SearchOptions, String> {
    let mut opts = SearchOptions {
        case_insensitive: false,
        fixed_strings: false,
        word_regexp: false,
        globs: Vec::new(),
        context_lines: 0,
        files_with_matches: false,
        count_only: false,
    };

    let tokens: Vec<&str> = flags.split_whitespace().collect();
    let mut i = 0;
    while i < tokens.len() {
        let tok = tokens[i];
        if tok == "--pre" || tok.starts_with("--pre=") || tok == "--hostname-bin" {
            return Err(format!("Flag not allowed for security: {tok}"));
        }
        match tok {
            "-i" | "--ignore-case" => opts.case_insensitive = true,
            "-F" | "--fixed-strings" => opts.fixed_strings = true,
            "-w" | "--word-regexp" => opts.word_regexp = true,
            "-l" | "--files-with-matches" => opts.files_with_matches = true,
            "-c" | "--count" => opts.count_only = true,
            "-g" | "--glob" => {
                if let Some(val) = tokens.get(i + 1) {
                    opts.globs.push((*val).to_string());
                    i += 1;
                }
            }
            "-C" | "--context" => {
                if let Some(val) = tokens.get(i + 1).and_then(|s| s.parse::<usize>().ok()) {
                    opts.context_lines = val.min(10);
                    i += 1;
                }
            }
            other if other.starts_with("-g=") || other.starts_with("--glob=") => {
                if let Some((_, val)) = other.split_once('=') {
                    opts.globs.push(val.to_string());
                }
            }
            other if other.starts_with("-C=") || other.starts_with("--context=") => {
                if let Some((_, val)) = other.split_once('=') {
                    if let Ok(n) = val.parse::<usize>() {
                        opts.context_lines = n.min(10);
                    }
                }
            }
            _ => {}
        }
        i += 1;
    }
    Ok(opts)
}

fn should_descend_hidden(root: &Path, entry_path: &Path) -> bool {
    let rel = entry_path.strip_prefix(root).unwrap_or(entry_path);
    for comp in rel.components() {
        let name = comp.as_os_str().to_string_lossy();
        if name.starts_with('.') && !BLESSED_HIDDEN_DIRS.contains(&name.as_ref()) {
            return false;
        }
    }
    true
}

fn build_globset(patterns: &[String]) -> Option<globset::GlobSet> {
    if patterns.is_empty() {
        return None;
    }
    let mut builder = GlobSetBuilder::new();
    for pat in patterns {
        let cleaned = pat.trim_matches('\'').trim_matches('"');
        if let Ok(g) = Glob::new(cleaned) {
            builder.add(g);
        }
    }
    builder.build().ok()
}

pub fn execute_code_search(project_root: &Path, input: &Value) -> Result<Value, String> {
    let pattern = input
        .get("pattern")
        .and_then(|v| v.as_str())
        .ok_or("code_search requires string field `pattern`")?;
    let cwd_rel = input.get("cwd").and_then(|v| v.as_str()).unwrap_or(".");
    let flags = input.get("flags").and_then(|v| v.as_str()).unwrap_or("");
    let max_results = input
        .get("maxResults")
        .or_else(|| input.get("max_results"))
        .and_then(|v| v.as_u64())
        .map(|n| n as usize)
        .unwrap_or(DEFAULT_MAX_RESULTS_PER_FILE)
        .clamp(1, 200);
    let global_max = input
        .get("globalMaxResults")
        .or_else(|| input.get("global_max_results"))
        .and_then(|v| v.as_u64())
        .map(|n| n as usize)
        .unwrap_or(DEFAULT_GLOBAL_MAX_RESULTS)
        .clamp(1, 1000);

    let opts = parse_flags(flags)?;
    let search_root = resolve_project_path(project_root, cwd_rel)?;
    let globset = build_globset(&opts.globs);

    let matcher = RegexMatcherBuilder::new()
        .case_insensitive(opts.case_insensitive)
        .fixed_strings(opts.fixed_strings)
        .word(opts.word_regexp)
        .build(pattern)
        .map_err(|e| format!("Invalid search pattern `{pattern}`: {e}"))?;

    let mut searcher: Searcher = SearcherBuilder::new()
        .binary_detection(grep_searcher::BinaryDetection::quit(b'\x00'))
        .before_context(opts.context_lines)
        .after_context(opts.context_lines)
        .build();

    let walker = WalkBuilder::new(&search_root)
        .hidden(false)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .filter_entry(move |entry| {
            if entry.depth() == 0 {
                return true;
            }
            if entry.file_name() == ".git" {
                return false;
            }
            if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                return should_descend_hidden(&search_root, entry.path());
            }
            true
        })
        .build();

    let mut out = String::new();
    let mut total_matches = 0usize;
    let mut truncated = false;

    for result in walker.flatten() {
        if total_matches >= global_max || out.len() >= MAX_OUTPUT_BYTES {
            truncated = true;
            break;
        }
        let path = result.path();
        if !path.is_file() || is_sensitive_file(path) {
            continue;
        }
        let rel = relative_display(project_root, path);
        if let Some(gs) = &globset {
            let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if !gs.is_match(&rel) && !gs.is_match(file_name) {
                continue;
            }
        }

        let mut file_hits = 0usize;
        let mut lines = Vec::new();
        let _ = searcher.search_path(
            &matcher,
            path,
            UTF8(|lnum, line| {
                file_hits += 1;
                if file_hits <= max_results && !opts.count_only && !opts.files_with_matches {
                    lines.push(format!("{rel}:{lnum}:{}", line.trim_end_matches('\n')));
                }
                Ok(true)
            }),
        );

        if file_hits == 0 {
            continue;
        }
        if opts.files_with_matches {
            total_matches += 1;
            out.push_str(&rel);
            out.push('\n');
        } else if opts.count_only {
            total_matches += file_hits;
            out.push_str(&format!("{rel}:{file_hits}\n"));
        } else {
            let taken = lines.len().min(global_max.saturating_sub(total_matches));
            for line in lines.into_iter().take(taken) {
                out.push_str(&line);
                out.push('\n');
                total_matches += 1;
                if out.len() >= MAX_OUTPUT_BYTES {
                    truncated = true;
                    break;
                }
            }
            if file_hits > max_results {
                out.push_str(&format!(
                    "... ({} more matches in {rel})\n",
                    file_hits - max_results
                ));
            }
        }
    }

    let stdout = if out.len() > MAX_OUTPUT_BYTES {
        format!(
            "{}\n... [truncated to {} bytes]",
            truncate_utf8(&out, MAX_OUTPUT_BYTES),
            MAX_OUTPUT_BYTES
        )
    } else if truncated {
        format!("{out}... [results capped]")
    } else {
        out
    };

    Ok(json!({
        "stdout": stdout,
        "stderr": "",
        "matchCount": total_matches,
    }))
}

pub fn execute_glob(project_root: &Path, input: &Value) -> Result<Value, String> {
    let pattern = input
        .get("pattern")
        .and_then(|v| v.as_str())
        .ok_or("glob requires string field `pattern`")?;
    let cwd_rel = input.get("cwd").and_then(|v| v.as_str()).unwrap_or(".");
    let limit = input
        .get("limit")
        .and_then(|v| v.as_u64())
        .map(|n| n as usize)
        .unwrap_or(DEFAULT_GLOB_LIMIT)
        .clamp(1, DEFAULT_GLOB_LIMIT);

    let root = resolve_project_path(project_root, cwd_rel)?;
    let glob = Glob::new(pattern)
        .map_err(|e| format!("Invalid glob pattern `{pattern}`: {e}"))?
        .compile_matcher();

    let walker = WalkBuilder::new(&root)
        .hidden(false)
        .git_ignore(true)
        .filter_entry(move |entry| {
            if entry.depth() == 0 {
                return true;
            }
            if entry.file_name() == ".git" {
                return false;
            }
            if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                return should_descend_hidden(&root, entry.path());
            }
            true
        })
        .build();

    let mut files = Vec::new();
    for entry in walker.flatten() {
        if files.len() >= limit {
            break;
        }
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let rel = relative_display(project_root, path);
        if glob.is_match(&rel) {
            files.push(rel);
        }
    }
    files.sort();
    Ok(json!({ "files": files, "count": files.len() }))
}

pub fn execute_list_directory(project_root: &Path, input: &Value) -> Result<Value, String> {
    let rel_path = input.get("path").and_then(|v| v.as_str()).unwrap_or(".");
    let full = resolve_project_path(project_root, rel_path)?;
    if !full.is_dir() {
        return Err(format!("Not a directory: {rel_path}"));
    }

    let mut directories = Vec::new();
    let mut files = Vec::new();
    let rd = fs::read_dir(&full).map_err(|e| format!("Failed to read {rel_path}: {e}"))?;
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == ".git" {
            continue;
        }
        if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            directories.push(name);
        } else {
            files.push(name);
        }
    }
    directories.sort();
    files.sort();

    Ok(json!({
        "path": relative_display(project_root, &full),
        "directories": directories,
        "files": files,
    }))
}
