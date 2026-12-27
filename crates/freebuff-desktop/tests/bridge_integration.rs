use std::path::PathBuf;
use std::time::{Duration, Instant};

use freebuff_desktop::runtime::{BridgeConfig, BridgeRuntime};
use freebuff_desktop::state::AppState;
use freebuff_protocol::{ClientCommand, ContentBlock, ServerEvent};

fn wait_for_event<F>(
    rt: &BridgeRuntime,
    state: &mut AppState,
    timeout: Duration,
    label: &str,
    mut pred: F,
) where
    F: FnMut(&AppState, &ServerEvent) -> bool,
{
    let mut seen = Vec::new();
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        for ev in rt.try_recv() {
            let matched = pred(state, &ev);
            seen.push(format!("{ev:?}"));
            state.apply_event(ev);
            if matched {
                return;
            }
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("Timed out waiting for {label}. Saw {} events: {seen:#?}", seen.len());
}

#[test]
fn rust_runtime_communicates_with_real_bun_bridge() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    let bridge_script = repo_root.join("cli/src/bridge/server.ts");
    let cli_dir = repo_root.join("cli");

    let unique = format!(
        "freebuff-rs-bridge-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let tmp_root = std::env::temp_dir().join(unique);
    let project_dir = tmp_root.join("proj");
    let config_dir = tmp_root.join("cfg");
    std::fs::create_dir_all(&project_dir).unwrap();
    std::fs::create_dir_all(&config_dir).unwrap();

    let cfg = BridgeConfig {
        cwd: project_dir.clone(),
        cli_dir,
        bridge_script,
        bun_bin: "bun".to_string(),
        low_cpu: true,
        max_io_threads: 2,
        continue_chat: false,
        continue_chat_id: None,
        env_overrides: vec![
            (
                "CODEBUFF_CONFIG_DIR".to_string(),
                config_dir.display().to_string(),
            ),
            (
                "XDG_CONFIG_HOME".to_string(),
                config_dir.display().to_string(),
            ),
            ("HOME".to_string(), config_dir.display().to_string()),
        ],
    };

    let rt = BridgeRuntime::start(cfg, None).expect("start real bun bridge");
    let mut state = AppState::default();

    // 1. Handshake -> Ready with >= 24 slash commands
    wait_for_event(&rt, &mut state, Duration::from_secs(15), "Ready", |_, ev| {
        matches!(ev, ServerEvent::Ready(r) if r.slash_commands.len() >= 24)
    });
    assert!(state.bridge_connected);
    assert!(state.slash_commands.len() >= 24);

    // 2. Diagnostics
    rt.send(ClientCommand::GetDiagnostics);
    wait_for_event(
        &rt,
        &mut state,
        Duration::from_secs(10),
        "Diagnostics",
        |_, ev| matches!(ev, ServerEvent::Diagnostics { text } if text.contains("process diagnostics")),
    );

    // 3. Queue add / edit / move / clear
    rt.send(ClientCommand::QueueAdd {
        content: "task A".to_string(),
    });
    rt.send(ClientCommand::QueueAdd {
        content: "task B".to_string(),
    });
    wait_for_event(
        &rt,
        &mut state,
        Duration::from_secs(5),
        "QueueUpdated(2)",
        |_, ev| matches!(ev, ServerEvent::QueueUpdated { items, .. } if items.len() == 2),
    );
    let id_b = state.queue_items[1].id.clone();
    rt.send(ClientCommand::QueueEdit {
        id: id_b.clone(),
        content: "task B edited".to_string(),
    });
    rt.send(ClientCommand::QueueMove {
        id: id_b.clone(),
        to_index: 0,
    });
    wait_for_event(
        &rt,
        &mut state,
        Duration::from_secs(5),
        "QueueMoved",
        |_, ev| {
            matches!(ev, ServerEvent::QueueUpdated { items, .. }
                if items.first().map(|i| i.content.as_str()) == Some("task B edited"))
        },
    );
    rt.send(ClientCommand::QueueClear);
    wait_for_event(
        &rt,
        &mut state,
        Duration::from_secs(5),
        "QueueCleared",
        |_, ev| matches!(ev, ServerEvent::QueueUpdated { items, .. } if items.is_empty()),
    );

    // 4. Bash command execution -> run_terminal_command output
    rt.send(ClientCommand::RunBash {
        command: "echo rust-bridge-ok".to_string(),
    });
    wait_for_event(
        &rt,
        &mut state,
        Duration::from_secs(10),
        "BashOutput",
        |_, ev| match ev {
            ServerEvent::BlockUpserted {
                block: ContentBlock::Tool { output: Some(out), .. },
                ..
            } => out.contains("rust-bridge-ok"),
            _ => false,
        },
    );

    // 5. Slash commands + Review Diff + History
    rt.send(ClientCommand::RunSlashCommand {
        input: "/help".to_string(),
    });
    rt.send(ClientCommand::RunSlashCommand {
        input: "/queue".to_string(),
    });
    rt.send(ClientCommand::RunSlashCommand {
        input: "/todo".to_string(),
    });
    rt.send(ClientCommand::RunSlashCommand {
        input: "/new".to_string(),
    });
    rt.send(ClientCommand::GetReviewDiff);
    wait_for_event(
        &rt,
        &mut state,
        Duration::from_secs(10),
        "ReviewDiff",
        |_, ev| matches!(ev, ServerEvent::ReviewDiff { .. }),
    );
    rt.send(ClientCommand::ListHistory);
    wait_for_event(
        &rt,
        &mut state,
        Duration::from_secs(10),
        "HistoryList",
        |_, ev| matches!(ev, ServerEvent::HistoryList { .. }),
    );

    rt.shutdown();
    let _ = std::fs::remove_dir_all(&tmp_root);
}

#[test]
fn test_native_tool_roundtrip() {
    let unique = format!(
        "freebuff-rs-native-tool-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let tmp_root = std::env::temp_dir().join(unique);
    let project_dir = tmp_root.join("proj");
    std::fs::create_dir_all(&project_dir).unwrap();
    std::fs::write(project_dir.join("note.txt"), "hello from native tool\n").unwrap();

    // Fake bridge script that requests read_files, code_search, and apply_patch over reverse-RPC.
    let fake_script = tmp_root.join("fake_bridge.ts");
    std::fs::write(
        &fake_script,
        r#"
import { createInterface } from 'readline'
const rl = createInterface({ input: process.stdin, crlfDelay: Infinity })
const send = (obj: unknown) => process.stdout.write(JSON.stringify(obj) + '\n')
const responses = new Map<string, any>()
rl.on('line', (line) => {
  const msg = JSON.parse(line)
  if (msg.method === 'initialize') {
    send({ kind: 'response', id: msg.id, ok: true })
    send({
      kind: 'event',
      event: {
        type: 'ready',
        data: {
          cwd: msg.params.cwd,
          show_project_picker: false,
          recent_projects: [],
          authenticated: false,
          slash_commands: [],
          skills: [],
          agents: [],
        },
      },
    })
    send({ kind: 'tool_request', id: 'tr-1', tool_name: 'read_files', input: { filePaths: ['note.txt'] } })
    send({ kind: 'tool_request', id: 'tr-2', tool_name: 'code_search', input: { pattern: 'native tool', flags: '-F' } })
    send({
      kind: 'tool_request',
      id: 'tr-3',
      tool_name: 'apply_patch',
      input: { patch: '*** Begin Patch\n*** Add File: created.rs\n+pub fn ok() {}\n*** End Patch' },
    })
  } else if (msg.method === 'tool_response') {
    responses.set(msg.params.id, msg.params)
    if (responses.size === 3) {
      send({
        kind: 'event',
        event: {
          type: 'diagnostics',
          data: { text: JSON.stringify(Object.fromEntries(responses)) },
        },
      })
    }
  } else if (msg.method === 'shutdown') {
    send({ kind: 'response', id: msg.id, ok: true })
    process.exit(0)
  }
})
"#,
    )
    .unwrap();

    let cfg = BridgeConfig {
        cwd: project_dir.clone(),
        cli_dir: tmp_root.clone(),
        bridge_script: fake_script,
        bun_bin: "bun".to_string(),
        low_cpu: true,
        max_io_threads: 1,
        continue_chat: false,
        continue_chat_id: None,
        env_overrides: Vec::new(),
    };

    let rt = BridgeRuntime::start(cfg, None).expect("start fake bridge");
    let mut state = AppState::default();
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut diag_json: Option<serde_json::Value> = None;
    while Instant::now() < deadline {
        for ev in rt.try_recv() {
            if let ServerEvent::Diagnostics { ref text } = ev {
                diag_json = serde_json::from_str(text).ok();
            }
            state.apply_event(ev);
        }
        if diag_json.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }

    let diag = diag_json.expect("expected diagnostics JSON with tool responses");
    assert_eq!(diag["tr-1"]["ok"], true);
    assert!(diag["tr-1"]["result"]["note.txt"]
        .as_str()
        .unwrap()
        .contains("hello from native tool"));
    assert_eq!(diag["tr-2"]["ok"], true);
    assert!(diag["tr-2"]["result"]["stdout"]
        .as_str()
        .unwrap()
        .contains("note.txt"));
    assert_eq!(diag["tr-3"]["ok"], true);
    assert!(std::fs::read_to_string(project_dir.join("created.rs"))
        .unwrap()
        .contains("pub fn ok() {}"));

    rt.shutdown();
    let _ = std::fs::remove_dir_all(&tmp_root);
}

