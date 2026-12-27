use serde_json::{json, Map, Value};
use uuid::Uuid;

use crate::types::ToolCallPayload;

const THINK_OPEN: &str = "<think>";
const THINK_CLOSE: &str = "</think>";
const TOOL_OPEN: &str = "<codebuff_tool_call>";
const TOOL_CLOSE: &str = "</codebuff_tool_call>";

/// Byte-buffered SSE decoder so multi-byte UTF-8 characters split across TCP chunks never corrupt.
#[derive(Debug, Default)]
pub struct SseDecoder {
    buf: Vec<u8>,
    data_lines: Vec<String>,
}

impl SseDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed raw bytes and return complete SSE event payloads (`data: ...`).
    pub fn push(&mut self, bytes: &[u8]) -> Vec<String> {
        self.buf.extend_from_slice(bytes);
        let mut events = Vec::new();
        while let Some(pos) = self.buf.iter().position(|&b| b == b'\n') {
            let mut line_bytes: Vec<u8> = self.buf.drain(..=pos).collect();
            if line_bytes.ends_with(b"\n") {
                line_bytes.pop();
            }
            if line_bytes.ends_with(b"\r") {
                line_bytes.pop();
            }
            let line = String::from_utf8_lossy(&line_bytes);
            if line.is_empty() {
                if !self.data_lines.is_empty() {
                    events.push(self.data_lines.join("\n"));
                    self.data_lines.clear();
                }
            } else if let Some(rest) = line.strip_prefix("data:") {
                self.data_lines.push(rest.trim_start().to_string());
            }
        }
        events
    }

    pub fn finish(&mut self) -> Vec<String> {
        if !self.buf.is_empty() {
            let tail = String::from_utf8_lossy(&self.buf).trim_end_matches('\r').to_string();
            self.buf.clear();
            if let Some(rest) = tail.strip_prefix("data:") {
                self.data_lines.push(rest.trim_start().to_string());
            }
        }
        if !self.data_lines.is_empty() {
            vec![std::mem::take(&mut self.data_lines).join("\n")]
        } else {
            Vec::new()
        }
    }
}

/// Stateful splitter separating `<think>...</think>` blocks from visible text across chunk boundaries.
#[derive(Debug, Default)]
pub struct ThinkSplitter {
    buf: String,
    in_think: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SplitChunk {
    Text(String),
    Reasoning(String),
}

impl ThinkSplitter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, chunk: &str) -> Vec<SplitChunk> {
        self.buf.push_str(chunk);
        let mut out = Vec::new();
        loop {
            let tag = if self.in_think { THINK_CLOSE } else { THINK_OPEN };
            if let Some(idx) = self.buf.find(tag) {
                if idx > 0 {
                    let piece = self.buf[..idx].to_string();
                    out.push(if self.in_think {
                        SplitChunk::Reasoning(piece)
                    } else {
                        SplitChunk::Text(piece)
                    });
                }
                self.buf.drain(..idx + tag.len());
                self.in_think = !self.in_think;
            } else {
                let hold = trailing_prefix_len(&self.buf, tag);
                let emit_len = self.buf.len() - hold;
                if emit_len > 0 {
                    let piece = self.buf[..emit_len].to_string();
                    self.buf.drain(..emit_len);
                    out.push(if self.in_think {
                        SplitChunk::Reasoning(piece)
                    } else {
                        SplitChunk::Text(piece)
                    });
                }
                break;
            }
        }
        out
    }

    pub fn finish(&mut self) -> Vec<SplitChunk> {
        if self.buf.is_empty() {
            return Vec::new();
        }
        let rest = std::mem::take(&mut self.buf);
        vec![if self.in_think {
            SplitChunk::Reasoning(rest)
        } else {
            SplitChunk::Text(rest)
        }]
    }
}

/// Stateful XML tool call parser matching Freebuff's `<codebuff_tool_call>...</codebuff_tool_call>` contract.
#[derive(Debug, Default)]
pub struct XmlToolParser {
    buf: String,
    in_tool: bool,
    tool_body: String,
}

#[derive(Debug, Default)]
pub struct XmlParseOutput {
    pub filtered_text: String,
    pub tool_calls: Vec<ToolCallPayload>,
}

impl XmlToolParser {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, chunk: &str) -> XmlParseOutput {
        self.buf.push_str(chunk);
        let mut out = XmlParseOutput::default();
        loop {
            if self.in_tool {
                if let Some(end_idx) = self.buf.find(TOOL_CLOSE) {
                    self.tool_body.push_str(&self.buf[..end_idx]);
                    self.buf.drain(..end_idx + TOOL_CLOSE.len());
                    self.in_tool = false;
                    let body = std::mem::take(&mut self.tool_body);
                    if let Some(tc) = parse_tool_call_body(&body) {
                        out.tool_calls.push(tc);
                    }
                } else {
                    let hold = trailing_prefix_len(&self.buf, TOOL_CLOSE);
                    let take = self.buf.len() - hold;
                    if take > 0 {
                        self.tool_body.push_str(&self.buf[..take]);
                        self.buf.drain(..take);
                    }
                    break;
                }
            } else if let Some(start_idx) = self.buf.find(TOOL_OPEN) {
                if start_idx > 0 {
                    out.filtered_text.push_str(&self.buf[..start_idx]);
                }
                self.buf.drain(..start_idx + TOOL_OPEN.len());
                self.in_tool = true;
                self.tool_body.clear();
            } else {
                let hold = trailing_prefix_len(&self.buf, TOOL_OPEN);
                let emit = self.buf.len() - hold;
                if emit > 0 {
                    out.filtered_text.push_str(&self.buf[..emit]);
                    self.buf.drain(..emit);
                }
                break;
            }
        }
        out
    }

    pub fn finish(&mut self) -> XmlParseOutput {
        let mut out = XmlParseOutput::default();
        if !self.in_tool && !self.buf.is_empty() {
            out.filtered_text = std::mem::take(&mut self.buf);
        } else {
            self.buf.clear();
            self.tool_body.clear();
            self.in_tool = false;
        }
        out
    }
}

fn trailing_prefix_len(haystack: &str, tag: &str) -> usize {
    let max_check = (tag.len() - 1).min(haystack.len());
    for len in (1..=max_check).rev() {
        let start = haystack.len() - len;
        if haystack.is_char_boundary(start) && tag.starts_with(&haystack[start..]) {
            return len;
        }
    }
    0
}

fn parse_tool_call_body(raw: &str) -> Option<ToolCallPayload> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Format 1: JSON body inside <codebuff_tool_call>{...}</codebuff_tool_call>
    if let Ok(mut val) = serde_json::from_str::<Value>(trimmed) {
        if let Some(obj) = val.as_object_mut() {
            let name = obj
                .remove("cb_tool_name")
                .or_else(|| obj.remove("name"))
                .or_else(|| obj.remove("tool_name"))
                .and_then(|v| v.as_str().map(String::from))?;
            let input = if let Some(args) = obj.remove("input").or_else(|| obj.remove("arguments")) {
                args
            } else {
                Value::Object(std::mem::take(obj))
            };
            return Some(ToolCallPayload {
                id: format!("xml-{}", Uuid::new_v4()),
                name,
                input,
            });
        }
    }

    // Format 2: <cb_tool_name>foo</cb_tool_name><param>val</param>
    let mut name: Option<String> = None;
    let mut map = Map::new();
    let mut cursor = trimmed;
    while let Some(open_lt) = cursor.find('<') {
        let after_lt = &cursor[open_lt + 1..];
        let Some(open_gt) = after_lt.find('>') else {
            break;
        };
        let tag_name = after_lt[..open_gt].trim();
        if tag_name.is_empty() || tag_name.starts_with('/') {
            cursor = &after_lt[open_gt + 1..];
            continue;
        }
        let close_tag = format!("</{tag_name}>");
        let content_start = &after_lt[open_gt + 1..];
        let Some(close_idx) = content_start.find(&close_tag) else {
            break;
        };
        let inner = content_start[..close_idx].trim();
        if tag_name == "cb_tool_name" {
            name = Some(inner.to_string());
        } else {
            let val = serde_json::from_str::<Value>(inner).unwrap_or_else(|_| json!(inner));
            map.insert(tag_name.to_string(), val);
        }
        cursor = &content_start[close_idx + close_tag.len()..];
    }

    name.map(|n| ToolCallPayload {
        id: format!("xml-{}", Uuid::new_v4()),
        name: n,
        input: Value::Object(map),
    })
}
