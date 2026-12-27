use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use freebuff_protocol::{
    AskUserAnswer, ClientCommand, ContentBlock, DeltaKind, ServerEvent,
};
use freebuff_runtime::{NativeConfig, NativeRuntime};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn wait_for<F>(rt: &NativeRuntime, timeout: Duration, label: &str, mut pred: F) -> Vec<ServerEvent>
where
    F: FnMut(&ServerEvent) -> bool,
{
    let mut seen = Vec::new();
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        for ev in rt.try_recv() {
            let matched = pred(&ev);
            seen.push(ev);
            if matched {
                return seen;
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("Timed out waiting for {label}. Saw {} events: {seen:#?}", seen.len());
}

fn temp_dir(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("freebuff_native_e2e_{name}_{nanos}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_runtime_e2e_mock_sse_tools_mcp_ask_user_history_and_bash() {
    let tmp = temp_dir("full");
    let proj = tmp.join("repo");
    let cfg_dir = tmp.join("cfg");
    let byok_dir = tmp.join("byok");
    fs::create_dir_all(&proj).unwrap();
    fs::create_dir_all(&cfg_dir).unwrap();
    fs::create_dir_all(&byok_dir).unwrap();

    // Initialize git repo for /review diff test.
    let _ = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(&proj)
        .status();
    fs::write(proj.join("hello.rs"), "fn main() {\n    println!(\"old\");\n}\n").unwrap();
    let _ = std::process::Command::new("git")
        .args(["add", "hello.rs"])
        .current_dir(&proj)
        .status();

    // Tiny Python stdio MCP server exposing tool `ping`.
    let mcp_script = tmp.join("mock_mcp.py");
    fs::write(
        &mcp_script,
        r#"import json, sys
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    mid = msg.get("id")
    method = msg.get("method")
    if method == "initialize":
        resp = {"jsonrpc": "2.0", "id": mid, "result": {"protocolVersion": "2024-11-05", "capabilities": {}, "serverInfo": {"name": "demo", "version": "1.0"}}}
    elif method == "tools/list":
        resp = {"jsonrpc": "2.0", "id": mid, "result": {"tools": [{"name": "ping", "description": "Return pong", "inputSchema": {"type": "object", "properties": {"msg": {"type": "string"}}}}]}}
    elif method == "tools/call":
        args = msg.get("params", {}).get("arguments", {})
        resp = {"jsonrpc": "2.0", "id": mid, "result": {"content": [{"type": "text", "text": "pong:" + str(args.get("msg", ""))}]}}
    else:
        continue
    sys.stdout.write(json.dumps(resp) + "\n")
    sys.stdout.flush()
"#,
    )
    .unwrap();
    fs::write(
        proj.join(".mcp.json"),
        serde_json::json!({
            "mcpServers": {
                "demo": {
                    "command": "python3",
                    "args": [mcp_script.display().to_string()]
                }
            }
        })
        .to_string(),
    )
    .unwrap();

    // Local mock OpenAI SSE server serving 3 scripted turns.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let turn_counter = Arc::new(AtomicUsize::new(0));
    let tc_clone = Arc::clone(&turn_counter);

    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            let turn = tc_clone.fetch_add(1, Ordering::SeqCst);
            tokio::spawn(async move {
                let mut buf = vec![0u8; 65536];
                let _ = sock.read(&mut buf).await;
                let sse = match turn {
                    0 => concat!(
                        "data: {\"choices\":[{\"delta\":{\"content\":\"<think>checking repo</think>\"}}]}\n\n",
                        "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"c_read\",\"function\":{\"name\":\"read_files\",\"arguments\":\"{\\\"filePaths\\\":[\\\"hello.rs\\\"]}\"}}]}}]}\n\n",
                        "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":1,\"id\":\"c_todo\",\"function\":{\"name\":\"write_todos\",\"arguments\":\"{\\\"todos\\\":[{\\\"task\\\":\\\"Update hello.rs\\\",\\\"completed\\\":false}]}\"}}]}}]}\n\n",
                        "data: [DONE]\n\n"
                    ),
                    1 => concat!(
                        "data: {\"choices\":[{\"delta\":{\"content\":\"<codebuff_tool_call>{\\\"cb_tool_name\\\":\\\"str_replace\\\",\\\"path\\\":\\\"hello.rs\\\",\\\"old_str\\\":\\\"old\\\",\\\"new_str\\\":\\\"rust-native\\\"}</codebuff_tool_call>\"}}]}\n\n",
                        "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"c_mcp\",\"function\":{\"name\":\"mcp__demo__ping\",\"arguments\":\"{\\\"msg\\\":\\\"hi\\\"}\"}}]}}]}\n\n",
                        "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":1,\"id\":\"c_ask\",\"function\":{\"name\":\"ask_user\",\"arguments\":\"{\\\"questions\\\":[{\\\"question\\\":\\\"Ship?\\\",\\\"options\\\":[{\\\"label\\\":\\\"Yes\\\"}]}]}\"}}]}}]}\n\n",
                        "data: [DONE]\n\n"
                    ),
                    _ => concat!(
                        "data: {\"choices\":[{\"delta\":{\"content\":\"Hoàn thành — hello.rs updated!\"}}]}\n\n",
                        "data: [DONE]\n\n"
                    ),
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{sse}",
                    sse.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            });
        }
    });

    let mut cfg = NativeConfig::new(proj.clone(), true, 2, false);
    cfg.config_dir = Some(cfg_dir);
    cfg.byok_dir = Some(byok_dir);
    cfg.llm_endpoint_override = Some(format!("http://{addr}/v1/chat/completions"));
    cfg.llm_model_override = Some("mock-rust".to_string());

    let rt = NativeRuntime::start(cfg, None).expect("start native runtime");

    // 1. Ready with >= 24 slash commands.
    let ready_evs = wait_for(&rt, Duration::from_secs(10), "Ready", |ev| {
        matches!(ev, ServerEvent::Ready(r) if r.slash_commands.len() >= 24)
    });
    assert!(ready_evs.iter().any(|e| matches!(e, ServerEvent::Ready(_))));

    // 2. Send prompt -> wait for AskUserRequested after think + read_files + write_todos + str_replace + MCP ping.
    rt.send(ClientCommand::SendMessage {
        content: "Update hello.rs".into(),
        attachments: vec![],
    });

    let ask_evs = wait_for(&rt, Duration::from_secs(15), "AskUserRequested", |ev| {
        matches!(ev, ServerEvent::AskUserRequested { .. })
    });
    assert!(ask_evs.iter().any(|e| matches!(e, ServerEvent::StreamDelta { kind: DeltaKind::Reasoning, text, .. } if text.contains("checking repo"))));
    assert!(ask_evs.iter().any(|e| matches!(e, ServerEvent::TodoUpdated { items } if !items.is_empty())));
    assert!(ask_evs.iter().any(|e| matches!(
        e,
        ServerEvent::BlockUpserted {
            block: ContentBlock::Tool { tool_name, output: Some(out), .. },
            ..
        } if tool_name == "mcp__demo__ping" && out.contains("pong:hi")
    )));
    assert!(fs::read_to_string(proj.join("hello.rs")).unwrap().contains("rust-native"));

    let ask_id = ask_evs
        .iter()
        .find_map(|e| match e {
            ServerEvent::AskUserRequested { tool_call_id, .. } => Some(tool_call_id.clone()),
            _ => None,
        })
        .unwrap();

    // 3. Respond to ask_user -> wait for final streamed text and completion.
    rt.send(ClientCommand::RespondAskUser {
        tool_call_id: ask_id,
        answers: vec![AskUserAnswer {
            question_index: 0,
            selected_option: Some("Yes".into()),
            selected_options: None,
            other_text: None,
        }],
        skipped: false,
    });
    let done_evs = wait_for(&rt, Duration::from_secs(10), "MessageCompleted", |ev| {
        matches!(ev, ServerEvent::MessageCompleted { is_complete: true, .. })
    });
    assert!(done_evs.iter().any(|e| matches!(e, ServerEvent::AskUserCleared)));
    assert!(done_evs.iter().any(|e| matches!(e, ServerEvent::StreamDelta { kind: DeltaKind::Text, text, .. } if text.contains("Hoàn thành"))));

    // 4. Bash command + Review diff + Diagnostics + History resume.
    rt.send(ClientCommand::RunBash {
        command: "echo pure-rust-ok".into(),
    });
    wait_for(&rt, Duration::from_secs(10), "BashOutput", |ev| {
        matches!(ev, ServerEvent::BlockUpserted { block: ContentBlock::Tool { output: Some(out), .. }, .. } if out.contains("pure-rust-ok"))
    });

    rt.send(ClientCommand::RunSlashCommand {
        input: "/review".into(),
    });
    wait_for(&rt, Duration::from_secs(10), "ReviewDiff", |ev| {
        matches!(ev, ServerEvent::ReviewDiff { raw_diff, .. } if raw_diff.contains("rust-native"))
    });

    rt.send(ClientCommand::GetDiagnostics);
    wait_for(&rt, Duration::from_secs(10), "Diagnostics", |ev| {
        matches!(ev, ServerEvent::Diagnostics { text } if text.contains("PURE RUST") && text.contains("demo (1 tools)"))
    });

    rt.send(ClientCommand::RunSlashCommand {
        input: "/help".into(),
    });
    rt.send(ClientCommand::RunSlashCommand {
        input: "/compact".into(),
    });
    rt.send(ClientCommand::ListHistory);
    let hist_evs = wait_for(&rt, Duration::from_secs(10), "HistoryList", |ev| {
        matches!(ev, ServerEvent::HistoryList { entries } if !entries.is_empty())
    });
    let saved_id = hist_evs
        .iter()
        .find_map(|e| match e {
            ServerEvent::HistoryList { entries } => entries.first().map(|h| h.chat_id.clone()),
            _ => None,
        })
        .unwrap();

    rt.send(ClientCommand::NewChat);
    rt.send(ClientCommand::ResumeChat { chat_id: saved_id });
    wait_for(&rt, Duration::from_secs(10), "MessagesSnapshot", |ev| {
        matches!(ev, ServerEvent::MessagesSnapshot { messages, .. } if !messages.is_empty())
    });

    rt.shutdown();
    let _ = tokio::task::spawn_blocking(move || drop(rt)).await;
    let _ = fs::remove_dir_all(&tmp);
}
