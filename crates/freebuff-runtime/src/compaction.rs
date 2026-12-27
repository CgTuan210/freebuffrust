use std::collections::BTreeSet;

use freebuff_llm::LlmMessage;
use freebuff_tools::truncate_utf8;

pub const DEFAULT_COMPACT_THRESHOLD_TOKENS: usize = 60_000;
const KEEP_RECENT_MESSAGES: usize = 6;

/// Estimate token count using ~4 chars per token heuristic (safe for mixed ASCII/UTF-8).
pub fn estimate_tokens(messages: &[LlmMessage]) -> usize {
    let chars: usize = messages
        .iter()
        .map(|m| {
            let content_len = m.content.as_deref().map(|s| s.len()).unwrap_or(0);
            let tool_len = m
                .tool_calls
                .as_ref()
                .map(|calls| {
                    calls
                        .iter()
                        .map(|c| c.function.name.len() + c.function.arguments.len())
                        .sum::<usize>()
                })
                .unwrap_or(0);
            content_len + tool_len + 16
        })
        .sum();
    chars.div_ceil(4)
}

/// Compact older turns into a deterministic `<conversation_summary>` while keeping
/// the leading system prompt and most recent turns verbatim.
pub fn compact_messages(messages: &[LlmMessage], max_tokens: usize) -> (Vec<LlmMessage>, String) {
    let before = estimate_tokens(messages);
    if messages.len() <= KEEP_RECENT_MESSAGES + 1 || before <= max_tokens {
        return (
            messages.to_vec(),
            format!("Conversation already compact (~{before} tokens, {} messages).", messages.len()),
        );
    }

    let has_system = messages
        .first()
        .map(|m| m.role == "system")
        .unwrap_or(false);
    let head_end = usize::from(has_system);
    let tail_start = messages.len().saturating_sub(KEEP_RECENT_MESSAGES).max(head_end);

    if tail_start <= head_end {
        return (
            messages.to_vec(),
            format!("Nothing to compact (~{before} tokens)."),
        );
    }

    let mut summary_lines = Vec::new();
    let mut touched_files = BTreeSet::new();

    for msg in &messages[head_end..tail_start] {
        let content = msg.content.as_deref().unwrap_or("");
        collect_file_hints(content, &mut touched_files);
        if let Some(calls) = &msg.tool_calls {
            for c in calls {
                collect_file_hints(&c.function.arguments, &mut touched_files);
            }
        }

        let compact_snippet = content.replace('\n', " ");
        let snippet = truncate_utf8(&compact_snippet, 220);
        if !snippet.trim().is_empty() {
            summary_lines.push(format!("- [{}]: {snippet}", msg.role));
        } else if let Some(calls) = &msg.tool_calls {
            let names: Vec<&str> = calls.iter().map(|c| c.function.name.as_str()).collect();
            summary_lines.push(format!("- [{} tools]: {}", msg.role, names.join(", ")));
        }
    }

    // Cap summary length so compaction always strictly shrinks context.
    if summary_lines.len() > 24 {
        let omitted = summary_lines.len() - 24;
        summary_lines.truncate(24);
        summary_lines.push(format!("- ... ({omitted} earlier turns omitted)"));
    }

    let mut summary_body = String::from("<conversation_summary>\n");
    if !touched_files.is_empty() {
        let files: Vec<String> = touched_files.into_iter().take(20).collect();
        summary_body.push_str(&format!("Referenced files: {}\n", files.join(", ")));
    }
    summary_body.push_str(&summary_lines.join("\n"));
    summary_body.push_str("\n</conversation_summary>");

    let mut out = Vec::with_capacity(head_end + 1 + (messages.len() - tail_start));
    if has_system {
        out.push(messages[0].clone());
    }
    out.push(LlmMessage::user(summary_body));
    out.extend_from_slice(&messages[tail_start..]);

    let after = estimate_tokens(&out);
    let report = format!(
        "Compacted {} -> {} messages (~{before} -> ~{after} tokens).",
        messages.len(),
        out.len()
    );
    (out, report)
}

fn collect_file_hints(text: &str, out: &mut BTreeSet<String>) {
    for tok in text.split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | '{' | '}' | ':' | '(' | ')')) {
        if tok.contains('/') || tok.ends_with(".rs") || tok.ends_with(".ts") || tok.ends_with(".tsx") || tok.ends_with(".js") || tok.ends_with(".py") || tok.ends_with(".go") || tok.ends_with(".toml") || tok.ends_with(".json") {
            let cleaned = tok.trim_matches(|c: char| matches!(c, '`' | '.' | ';'));
            if cleaned.len() >= 3 && cleaned.len() <= 80 && !cleaned.starts_with("http") {
                out.insert(cleaned.to_string());
            }
        }
    }
}
