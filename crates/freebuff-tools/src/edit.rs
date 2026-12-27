use std::fs;
use std::path::Path;

use serde_json::{json, Value};
use similar::TextDiff;
use uuid::Uuid;

use crate::security::{is_sensitive_file, relative_display, resolve_project_path};

/// Atomically write `contents` to `target` via a sibling temp file + rename.
fn atomic_write(target: &Path, contents: &str) -> Result<(), String> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create parent dir {}: {e}", parent.display()))?;
    }
    let tmp_name = format!(
        ".{}.{}.tmp",
        target
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("freebuff"),
        Uuid::new_v4()
    );
    let tmp_path = target.with_file_name(tmp_name);
    fs::write(&tmp_path, contents.as_bytes())
        .map_err(|e| format!("Failed to write temp file {}: {e}", tmp_path.display()))?;
    fs::rename(&tmp_path, target).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("Failed to rename temp file into {}: {e}", target.display())
    })?;
    Ok(())
}

fn unified_diff(rel_path: &str, old: &str, new: &str) -> String {
    TextDiff::from_lines(old, new)
        .unified_diff()
        .context_radius(3)
        .header(&format!("a/{rel_path}"), &format!("b/{rel_path}"))
        .to_string()
}

pub fn execute_write_file(project_root: &Path, input: &Value) -> Result<Value, String> {
    let path_str = input
        .get("path")
        .and_then(|v| v.as_str())
        .ok_or("write_file requires string field `path`")?;
    let content = input
        .get("content")
        .and_then(|v| v.as_str())
        .ok_or("write_file requires string field `content`")?;

    let full_path = resolve_project_path(project_root, path_str)?;
    if is_sensitive_file(&full_path) {
        return Err(format!("Refusing to write sensitive file: {path_str}"));
    }

    let old = fs::read_to_string(&full_path).unwrap_or_default();
    let rel = relative_display(project_root, &full_path);
    atomic_write(&full_path, content)?;
    let patch = unified_diff(&rel, &old, content);

    Ok(json!({
        "file": rel,
        "message": if old.is_empty() { "Created file" } else { "Updated file" },
        "unifiedDiff": patch,
    }))
}

pub fn execute_str_replace(project_root: &Path, input: &Value) -> Result<Value, String> {
    let path_str = input
        .get("path")
        .and_then(|v| v.as_str())
        .ok_or("str_replace requires string field `path`")?;
    let old_str = input
        .get("old_str")
        .or_else(|| input.get("oldStr"))
        .and_then(|v| v.as_str())
        .ok_or("str_replace requires string field `old_str`")?;
    let new_str = input
        .get("new_str")
        .or_else(|| input.get("newStr"))
        .and_then(|v| v.as_str())
        .ok_or("str_replace requires string field `new_str`")?;
    let allow_multiple = input
        .get("allow_multiple")
        .or_else(|| input.get("allowMultiple"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    if old_str.is_empty() {
        return Err("str_replace `old_str` cannot be empty".to_string());
    }

    let full_path = resolve_project_path(project_root, path_str)?;
    if is_sensitive_file(&full_path) {
        return Err(format!("Refusing to edit sensitive file: {path_str}"));
    }
    let original = fs::read_to_string(&full_path)
        .map_err(|e| format!("Failed to read {path_str}: {e}"))?;
    let rel = relative_display(project_root, &full_path);

    let count = original.matches(old_str).count();
    let updated = if count == 1 {
        original.replacen(old_str, new_str, 1)
    } else if count > 1 && allow_multiple {
        original.replace(old_str, new_str)
    } else if count > 1 {
        return Err(format!(
            "Found {count} occurrences of `old_str` in {rel}; set allow_multiple=true or add context"
        ));
    } else {
        // Fallback: try trimmed-trailing-whitespace fuzzy line matching.
        fuzzy_replace_once(&original, old_str, new_str).ok_or_else(|| {
            format!("`old_str` not found in {rel}")
        })?
    };

    atomic_write(&full_path, &updated)?;
    let patch = unified_diff(&rel, &original, &updated);
    Ok(json!({
        "file": rel,
        "replacements": if count > 0 { count } else { 1 },
        "unifiedDiff": patch,
    }))
}

pub fn execute_change_file(project_root: &Path, input: &Value) -> Result<Value, String> {
    if input.get("old_str").is_some() || input.get("oldStr").is_some() {
        return execute_str_replace(project_root, input);
    }
    execute_write_file(project_root, input)
}

/// Strip optional markdown code fences wrapping a patch string.
fn strip_fences(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some(after_open) = trimmed.strip_prefix("```") {
        let after_lang = after_open
            .find('\n')
            .map(|i| &after_open[i + 1..])
            .unwrap_or(after_open);
        if let Some(idx) = after_lang.rfind("```") {
            return after_lang[..idx].trim();
        }
    }
    trimmed
}

#[derive(Debug)]
enum PatchOp {
    Add { path: String, content: String },
    Delete { path: String },
    Update { path: String, hunks: Vec<PatchHunk> },
}

#[derive(Debug)]
struct PatchHunk {
    old_lines: Vec<String>,
    new_lines: Vec<String>,
}

/// Apply a Freebuff/Codex-style `*** Begin Patch` patch across one or more files.
pub fn execute_apply_patch(project_root: &Path, input: &Value) -> Result<Value, String> {
    let raw_patch = input
        .get("patch")
        .or_else(|| input.get("input"))
        .and_then(|v| v.as_str())
        .ok_or("apply_patch requires string field `patch`")?;

    let ops = parse_patch_ops(strip_fences(raw_patch))?;
    if ops.is_empty() {
        return Err("Patch contained no file operations".to_string());
    }

    let mut applied = Vec::new();
    for op in ops {
        match op {
            PatchOp::Add { path, content } => {
                let full = resolve_project_path(project_root, &path)?;
                if is_sensitive_file(&full) {
                    return Err(format!("Refusing to add sensitive file: {path}"));
                }
                let rel = relative_display(project_root, &full);
                atomic_write(&full, &content)?;
                applied.push(json!({ "action": "add", "file": rel, "unifiedDiff": unified_diff(&rel, "", &content) }));
            }
            PatchOp::Delete { path } => {
                let full = resolve_project_path(project_root, &path)?;
                if is_sensitive_file(&full) {
                    return Err(format!("Refusing to delete sensitive file: {path}"));
                }
                let rel = relative_display(project_root, &full);
                let old = fs::read_to_string(&full).unwrap_or_default();
                if full.exists() {
                    fs::remove_file(&full)
                        .map_err(|e| format!("Failed to delete {rel}: {e}"))?;
                }
                applied.push(json!({ "action": "delete", "file": rel, "unifiedDiff": unified_diff(&rel, &old, "") }));
            }
            PatchOp::Update { path, hunks } => {
                let full = resolve_project_path(project_root, &path)?;
                if is_sensitive_file(&full) {
                    return Err(format!("Refusing to update sensitive file: {path}"));
                }
                let rel = relative_display(project_root, &full);
                let original = fs::read_to_string(&full)
                    .map_err(|e| format!("Failed to read {rel}: {e}"))?;
                let mut current = original.clone();
                for hunk in &hunks {
                    let old_block = hunk.old_lines.join("\n");
                    let new_block = hunk.new_lines.join("\n");
                    if old_block.is_empty() {
                        if !current.is_empty() && !current.ends_with('\n') {
                            current.push('\n');
                        }
                        current.push_str(&new_block);
                        continue;
                    }
                    if let Some(pos) = current.find(&old_block) {
                        current.replace_range(pos..pos + old_block.len(), &new_block);
                    } else if let Some(replaced) = fuzzy_replace_once(&current, &old_block, &new_block)
                    {
                        current = replaced;
                    } else {
                        return Err(format!("Patch hunk did not match in {rel}:\n{old_block}"));
                    }
                }
                atomic_write(&full, &current)?;
                applied.push(json!({
                    "action": "update",
                    "file": rel,
                    "unifiedDiff": unified_diff(&rel, &original, &current),
                }));
            }
        }
    }

    Ok(json!({ "applied": applied }))
}

fn parse_patch_ops(text: &str) -> Result<Vec<PatchOp>, String> {
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    let mut ops = Vec::new();

    while i < lines.len() {
        let line = lines[i];
        if line.starts_with("*** Begin Patch") || line.trim().is_empty() {
            i += 1;
            continue;
        }
        if line.starts_with("*** End Patch") {
            break;
        }
        if let Some(path) = line.strip_prefix("*** Add File:") {
            let path = path.trim().to_string();
            i += 1;
            let mut body = Vec::new();
            while i < lines.len() && !lines[i].starts_with("*** ") {
                if let Some(added) = lines[i].strip_prefix('+') {
                    body.push(added);
                } else {
                    body.push(lines[i]);
                }
                i += 1;
            }
            let mut content = body.join("\n");
            if !content.is_empty() {
                content.push('\n');
            }
            ops.push(PatchOp::Add { path, content });
        } else if let Some(path) = line.strip_prefix("*** Delete File:") {
            ops.push(PatchOp::Delete {
                path: path.trim().to_string(),
            });
            i += 1;
        } else if let Some(path) = line.strip_prefix("*** Update File:") {
            let path = path.trim().to_string();
            i += 1;
            let mut hunks = Vec::new();
            let mut cur_old = Vec::new();
            let mut cur_new = Vec::new();
            let flush = |old_v: &mut Vec<String>, new_v: &mut Vec<String>, out: &mut Vec<PatchHunk>| {
                if !old_v.is_empty() || !new_v.is_empty() {
                    out.push(PatchHunk {
                        old_lines: std::mem::take(old_v),
                        new_lines: std::mem::take(new_v),
                    });
                }
            };
            while i < lines.len() && !lines[i].starts_with("*** ") {
                let l = lines[i];
                if l.starts_with("@@") {
                    flush(&mut cur_old, &mut cur_new, &mut hunks);
                } else if let Some(rest) = l.strip_prefix('+') {
                    cur_new.push(rest.to_string());
                } else if let Some(rest) = l.strip_prefix('-') {
                    cur_old.push(rest.to_string());
                } else if let Some(rest) = l.strip_prefix(' ') {
                    cur_old.push(rest.to_string());
                    cur_new.push(rest.to_string());
                } else {
                    cur_old.push(l.to_string());
                    cur_new.push(l.to_string());
                }
                i += 1;
            }
            flush(&mut cur_old, &mut cur_new, &mut hunks);
            ops.push(PatchOp::Update { path, hunks });
        } else {
            return Err(format!("Unexpected patch header: {line}"));
        }
    }

    Ok(ops)
}

/// Fuzzy match ignoring trailing whitespace on each line, preserving surrounding line endings.
fn fuzzy_replace_once(haystack: &str, needle: &str, replacement: &str) -> Option<String> {
    let hay_lines: Vec<&str> = haystack.split('\n').collect();
    let needle_lines: Vec<&str> = needle.split('\n').collect();
    if needle_lines.is_empty() || needle_lines.len() > hay_lines.len() {
        return None;
    }

    let matches_at = |start: usize| -> bool {
        needle_lines.iter().enumerate().all(|(idx, nl)| {
            hay_lines[start + idx].trim_end() == nl.trim_end()
        })
    };

    let found = (0..=hay_lines.len() - needle_lines.len()).find(|&s| matches_at(s))?;
    let mut result = Vec::with_capacity(hay_lines.len());
    result.extend_from_slice(&hay_lines[..found]);
    result.push(replacement);
    result.extend_from_slice(&hay_lines[found + needle_lines.len()..]);
    Some(result.join("\n"))
}
