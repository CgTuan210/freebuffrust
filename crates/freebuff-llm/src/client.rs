use std::collections::BTreeMap;
use std::io::Write;
use std::time::Duration;

use flate2::write::GzEncoder;
use flate2::Compression;
use futures_util::StreamExt;
use reqwest::{Client, StatusCode};
use serde_json::{json, Value};
use tokio::sync::{mpsc, watch};

use crate::sse::{SplitChunk, SseDecoder, ThinkSplitter, XmlToolParser};
use crate::types::{LlmRequest, LlmStreamEvent, ToolCallPayload};

const MAX_RETRIES: u32 = 3;

#[derive(Default)]
struct PartialToolCall {
    id: String,
    name: String,
    args: String,
}

fn is_retryable_status(status: StatusCode) -> bool {
    matches!(
        status.as_u16(),
        408 | 429 | 500 | 502 | 503 | 504
    )
}

fn parse_retry_after(resp: &reqwest::Response) -> Option<Duration> {
    let val = resp.headers().get("retry-after")?.to_str().ok()?;
    let secs = val.trim().parse::<u64>().ok()?;
    Some(Duration::from_secs(secs.min(10)))
}

pub fn build_request_body(req: &LlmRequest) -> Value {
    let mut body = json!({
        "model": req.model,
        "messages": req.messages,
        "stream": true,
    });
    if !req.tools.is_empty() {
        let tools_json: Vec<Value> = req
            .tools
            .iter()
            .map(|t| {
                json!({
                    "type": "function",
                    "function": {
                        "name": t.name,
                        "description": t.description,
                        "parameters": t.parameters,
                    }
                })
            })
            .collect();
        body["tools"] = Value::Array(tools_json);
    }
    if let Some(ref effort) = req.reasoning_effort {
        body["reasoning"] = json!({ "effort": effort });
    }
    if let Some(max_tok) = req.max_tokens {
        body["max_tokens"] = json!(max_tok);
    }
    if let Some(obj) = body.as_object_mut() {
        for (k, v) in &req.extra_body_fields {
            obj.insert(k.clone(), v.clone());
        }
    }
    body
}

const MIN_GZIP_REQUEST_BODY_BYTES: usize = 1024;

pub fn gzip_bytes(raw: &[u8]) -> Result<Vec<u8>, String> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(raw)
        .map_err(|e| format!("gzip write failed: {e}"))?;
    encoder
        .finish()
        .map_err(|e| format!("gzip finish failed: {e}"))
}

/// Stream an OpenAI-compatible chat completion into `tx`, honoring cancellation, body signing, gzip fallback, and retries.
pub async fn stream_chat_completion(
    client: &Client,
    req: LlmRequest,
    tx: mpsc::UnboundedSender<LlmStreamEvent>,
    mut cancel_rx: watch::Receiver<bool>,
) {
    let json_bytes = match serde_json::to_vec(&build_request_body(&req)) {
        Ok(b) => b,
        Err(e) => {
            let _ = tx.send(LlmStreamEvent::Error(format!(
                "Failed to serialize LLM request: {e}"
            )));
            return;
        }
    };

    // Sign the plain serialized JSON bytes before optional gzip (matching model-provider.ts).
    let mut signed_headers = req.extra_headers.clone();
    if let Some(signer) = &req.body_signer {
        signed_headers.extend(signer(&json_bytes));
    }

    let (gz_bytes, mut use_gzip) = if req.compress_gzip && json_bytes.len() >= MIN_GZIP_REQUEST_BODY_BYTES {
        match gzip_bytes(&json_bytes) {
            Ok(gz) => (Some(gz), true),
            Err(_) => (None, false),
        }
    } else {
        (None, false)
    };

    let mut attempt = 0u32;
    let mut retried_plain = false;
    let resp = loop {
        if *cancel_rx.borrow() {
            let _ = tx.send(LlmStreamEvent::Done);
            return;
        }
        let body_to_send = if use_gzip {
            gz_bytes.clone().unwrap_or_else(|| json_bytes.clone())
        } else {
            json_bytes.clone()
        };
        let mut builder = client
            .post(&req.endpoint_url)
            .bearer_auth(&req.api_key)
            .header("content-type", "application/json")
            .header("accept", "text/event-stream")
            .body(body_to_send);
        if use_gzip {
            builder = builder.header("content-encoding", "gzip");
        }
        for (k, v) in &signed_headers {
            builder = builder.header(k, v);
        }

        match builder.send().await {
            Ok(r) if r.status().is_success() => break r,
            Ok(r) if r.status() == StatusCode::BAD_REQUEST && use_gzip && !retried_plain => {
                let text = r.text().await.unwrap_or_default();
                if text.contains("Invalid JSON in request body") {
                    use_gzip = false;
                    retried_plain = true;
                    continue;
                }
                let _ = tx.send(LlmStreamEvent::Error(format!("LLM HTTP 400 Bad Request: {text}")));
                return;
            }
            Ok(r) if is_retryable_status(r.status()) && attempt < MAX_RETRIES => {
                let wait = parse_retry_after(&r)
                    .unwrap_or_else(|| Duration::from_millis(250 * 2u64.pow(attempt)));
                attempt += 1;
                tokio::select! {
                    _ = tokio::time::sleep(wait) => {}
                    _ = cancel_rx.changed() => {
                        let _ = tx.send(LlmStreamEvent::Done);
                        return;
                    }
                }
            }
            Ok(r) => {
                let status = r.status();
                let text = r.text().await.unwrap_or_default();
                let _ = tx.send(LlmStreamEvent::Error(format!("LLM HTTP {status}: {text}")));
                return;
            }
            Err(_e) if attempt < MAX_RETRIES => {
                let wait = Duration::from_millis(250 * 2u64.pow(attempt));
                attempt += 1;
                tokio::select! {
                    _ = tokio::time::sleep(wait) => {}
                    _ = cancel_rx.changed() => {
                        let _ = tx.send(LlmStreamEvent::Done);
                        return;
                    }
                }
            }
            Err(e) => {
                let _ = tx.send(LlmStreamEvent::Error(format!("LLM request failed: {e}")));
                return;
            }
        }
    };

    let mut byte_stream = resp.bytes_stream();
    let mut sse = SseDecoder::new();
    let mut think = ThinkSplitter::new();
    let mut xml = XmlToolParser::new();
    let mut partial_calls: BTreeMap<usize, PartialToolCall> = BTreeMap::new();

    loop {
        let next_chunk = tokio::select! {
            _ = cancel_rx.changed() => {
                if *cancel_rx.borrow() {
                    let _ = tx.send(LlmStreamEvent::Done);
                    return;
                }
                continue;
            }
            item = byte_stream.next() => item,
        };

        let Some(item) = next_chunk else {
            break;
        };
        let bytes = match item {
            Ok(b) => b,
            Err(e) => {
                let _ = tx.send(LlmStreamEvent::Error(format!("Stream read error: {e}")));
                return;
            }
        };

        for data in sse.push(&bytes) {
            if data == "[DONE]" {
                flush_parsers(&mut think, &mut xml, &mut partial_calls, &tx);
                let _ = tx.send(LlmStreamEvent::Done);
                return;
            }
            process_sse_json(&data, &mut think, &mut xml, &mut partial_calls, &tx);
        }
    }

    for data in sse.finish() {
        if data != "[DONE]" {
            process_sse_json(&data, &mut think, &mut xml, &mut partial_calls, &tx);
        }
    }
    flush_parsers(&mut think, &mut xml, &mut partial_calls, &tx);
    let _ = tx.send(LlmStreamEvent::Done);
}

fn process_sse_json(
    data: &str,
    think: &mut ThinkSplitter,
    xml: &mut XmlToolParser,
    partial_calls: &mut BTreeMap<usize, PartialToolCall>,
    tx: &mpsc::UnboundedSender<LlmStreamEvent>,
) {
    let Ok(val) = serde_json::from_str::<Value>(data) else {
        return;
    };
    if let Some(usage) = val.get("usage") {
        let _ = tx.send(LlmStreamEvent::Usage {
            prompt_tokens: usage.get("prompt_tokens").and_then(|v| v.as_u64()),
            completion_tokens: usage.get("completion_tokens").and_then(|v| v.as_u64()),
            cost: usage.get("cost").and_then(|v| v.as_f64()),
        });
    }
    let Some(choice) = val.get("choices").and_then(|c| c.get(0)) else {
        return;
    };
    let Some(delta) = choice.get("delta") else {
        return;
    };

    if let Some(reasoning) = delta
        .get("reasoning_content")
        .or_else(|| delta.get("reasoning"))
        .and_then(|v| v.as_str())
    {
        if !reasoning.is_empty() {
            let _ = tx.send(LlmStreamEvent::ReasoningDelta(reasoning.to_string()));
        }
    }

    if let Some(content) = delta.get("content").and_then(|v| v.as_str()) {
        for piece in think.push(content) {
            match piece {
                SplitChunk::Reasoning(r) => {
                    let _ = tx.send(LlmStreamEvent::ReasoningDelta(r));
                }
                SplitChunk::Text(t) => {
                    let parsed = xml.push(&t);
                    if !parsed.filtered_text.is_empty() {
                        let _ = tx.send(LlmStreamEvent::TextDelta(parsed.filtered_text));
                    }
                    for tc in parsed.tool_calls {
                        let _ = tx.send(LlmStreamEvent::ToolCall(tc));
                    }
                }
            }
        }
    }

    if let Some(tool_calls) = delta.get("tool_calls").and_then(|v| v.as_array()) {
        for tc in tool_calls {
            let idx = tc.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let entry = partial_calls.entry(idx).or_default();
            if let Some(id) = tc.get("id").and_then(|v| v.as_str()) {
                entry.id = id.to_string();
            }
            if let Some(func) = tc.get("function") {
                if let Some(name) = func.get("name").and_then(|v| v.as_str()) {
                    entry.name.push_str(name);
                }
                if let Some(args) = func.get("arguments").and_then(|v| v.as_str()) {
                    entry.args.push_str(args);
                }
            }
        }
    }
}

fn flush_parsers(
    think: &mut ThinkSplitter,
    xml: &mut XmlToolParser,
    partial_calls: &mut BTreeMap<usize, PartialToolCall>,
    tx: &mpsc::UnboundedSender<LlmStreamEvent>,
) {
    for piece in think.finish() {
        match piece {
            SplitChunk::Reasoning(r) => {
                let _ = tx.send(LlmStreamEvent::ReasoningDelta(r));
            }
            SplitChunk::Text(t) => {
                let parsed = xml.push(&t);
                if !parsed.filtered_text.is_empty() {
                    let _ = tx.send(LlmStreamEvent::TextDelta(parsed.filtered_text));
                }
                for tc in parsed.tool_calls {
                    let _ = tx.send(LlmStreamEvent::ToolCall(tc));
                }
            }
        }
    }
    let tail = xml.finish();
    if !tail.filtered_text.is_empty() {
        let _ = tx.send(LlmStreamEvent::TextDelta(tail.filtered_text));
    }
    for tc in tail.tool_calls {
        let _ = tx.send(LlmStreamEvent::ToolCall(tc));
    }
    for (_, call) in std::mem::take(partial_calls) {
        if !call.name.is_empty() {
            let input = serde_json::from_str::<Value>(&call.args).unwrap_or_else(|_| json!({}));
            let id = if call.id.is_empty() {
                format!("tc-{}", uuid::Uuid::new_v4())
            } else {
                call.id
            };
            let _ = tx.send(LlmStreamEvent::ToolCall(ToolCallPayload {
                id,
                name: call.name,
                input,
            }));
        }
    }
}
