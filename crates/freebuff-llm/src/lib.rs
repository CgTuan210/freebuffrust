pub mod client;
pub mod sse;
pub mod types;

pub use client::{build_request_body, gzip_bytes, stream_chat_completion};
pub use sse::{SplitChunk, SseDecoder, ThinkSplitter, XmlParseOutput, XmlToolParser};
pub use types::{
    BodySigner, LlmMessage, LlmRequest, LlmStreamEvent, LlmToolDef, OpenAiFunctionCall,
    OpenAiToolCall, ToolCallPayload,
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio::sync::{mpsc, watch};

    #[test]
    fn sse_decoder_preserves_split_multibyte_utf8() {
        let mut dec = SseDecoder::new();
        let line = "data: {\"text\":\"xin chào Việt Nam\"}\n\n".as_bytes();
        let mut events = Vec::new();
        // Feed 1 byte at a time to force splits inside UTF-8 codepoints.
        for b in line {
            events.extend(dec.push(std::slice::from_ref(b)));
        }
        assert_eq!(events, vec!["{\"text\":\"xin chào Việt Nam\"}"]);
    }

    #[test]
    fn think_splitter_and_xml_parser_handle_chunk_boundaries() {
        let mut splitter = ThinkSplitter::new();
        let mut text = String::new();
        let mut reasoning = String::new();
        for ch in ["Hel", "lo <thi", "nk>plan", "ning</th", "ink> wor", "ld!"] {
            for part in splitter.push(ch) {
                match part {
                    SplitChunk::Text(t) => text.push_str(&t),
                    SplitChunk::Reasoning(r) => reasoning.push_str(&r),
                }
            }
        }
        for part in splitter.finish() {
            match part {
                SplitChunk::Text(t) => text.push_str(&t),
                SplitChunk::Reasoning(r) => reasoning.push_str(&r),
            }
        }
        assert_eq!(reasoning, "planning");
        assert_eq!(text, "Hello  world!");

        let mut xml = XmlToolParser::new();
        let mut vis = String::new();
        let mut calls = Vec::new();
        let input = "Before <codebuff_tool_call>{\"cb_tool_name\":\"read_files\",\"filePaths\":[\"a.rs\"]}</codebuff_tool_call> After";
        for chunk in input.as_bytes().chunks(7) {
            let out = xml.push(std::str::from_utf8(chunk).unwrap());
            vis.push_str(&out.filtered_text);
            calls.extend(out.tool_calls);
        }
        vis.push_str(&xml.finish().filtered_text);
        assert_eq!(vis, "Before  After");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].name, "read_files");
        assert_eq!(calls[0].input["filePaths"][0], "a.rs");
    }

    #[tokio::test]
    async fn streams_sse_with_think_xml_and_native_tool_calls() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let captured_req = Arc::new(Mutex::new(String::new()));
        let req_clone = Arc::clone(&captured_req);

        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 8192];
            let n = sock.read(&mut buf).await.unwrap_or(0);
            *req_clone.lock().unwrap() = String::from_utf8_lossy(&buf[..n]).into_owned();
            let sse = concat!(
                "data: {\"choices\":[{\"delta\":{\"content\":\"<think>deep</think>\"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{\"content\":\"Hi <codebuff_tool_call>{\\\"cb_tool_name\\\":\\\"glob\\\",\\\"pattern\\\":\\\"*.rs\\\"}</codebuff_tool_call>\"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"function\":{\"name\":\"list_directory\",\"arguments\":\"{\\\"path\\\":\\\".\\\"}\"}}]}}]}\n\n",
                "data: {\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":5}}\n\n",
                "data: [DONE]\n\n"
            );
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{sse}",
                sse.len()
            );
            let _ = sock.write_all(resp.as_bytes()).await;
        });

        let signed_bytes = Arc::new(Mutex::new(Vec::<u8>::new()));
        let sb_clone = Arc::clone(&signed_bytes);
        let client = reqwest::Client::new();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (_cancel_tx, cancel_rx) = watch::channel(false);
        let req = LlmRequest {
            endpoint_url: format!("http://{addr}/v1/chat/completions"),
            api_key: "test".into(),
            model: "test-model".into(),
            messages: vec![LlmMessage::user("hi")],
            tools: Vec::new(),
            reasoning_effort: Some("high".into()),
            max_tokens: None,
            compress_gzip: false,
            extra_headers: Vec::new(),
            extra_body_fields: vec![(
                "codebuff_metadata".into(),
                serde_json::json!({ "surface": "cli", "cost_mode": "free" }),
            )],
            body_signer: Some(Arc::new(move |bytes| {
                *sb_clone.lock().unwrap() = bytes.to_vec();
                vec![("x-test-sig".into(), "sig-ok".into())]
            })),
        };
        stream_chat_completion(&client, req, tx, cancel_rx).await;

        let mut reasoning = String::new();
        let mut text = String::new();
        let mut tools = Vec::new();
        let mut saw_done = false;
        while let Some(ev) = rx.recv().await {
            match ev {
                LlmStreamEvent::ReasoningDelta(r) => reasoning.push_str(&r),
                LlmStreamEvent::TextDelta(t) => text.push_str(&t),
                LlmStreamEvent::ToolCall(tc) => tools.push(tc),
                LlmStreamEvent::Done => saw_done = true,
                _ => {}
            }
        }
        assert!(saw_done);
        assert_eq!(reasoning, "deep");
        assert_eq!(text, "Hi ");
        assert_eq!(tools.len(), 2);
        assert_eq!(tools[0].name, "glob");
        assert_eq!(tools[1].name, "list_directory");
        let signed = String::from_utf8(signed_bytes.lock().unwrap().clone()).unwrap();
        assert!(signed.contains("codebuff_metadata"));
        assert!(captured_req.lock().unwrap().to_ascii_lowercase().contains("x-test-sig: sig-ok"));
    }
}
