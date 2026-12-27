use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crossbeam_channel::{unbounded, Receiver, Sender};
use freebuff_protocol::{ClientCommand, RpcMessage, RpcRequest, ServerEvent};
pub use freebuff_runtime::{NativeConfig, NativeRuntime};
use freebuff_tools::ToolExecutor;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::runtime::Runtime;
use tokio::sync::{mpsc, RwLock};

/// Unified backend interface: Pure Rust native runtime (default, zero Bun) or legacy Bun bridge.
pub enum RuntimeBackend {
    Native(NativeRuntime),
    Bridge(BridgeRuntime),
}

impl RuntimeBackend {
    pub fn send(&self, cmd: ClientCommand) {
        match self {
            Self::Native(rt) => rt.send(cmd),
            Self::Bridge(rt) => rt.send(cmd),
        }
    }

    pub fn try_recv(&self) -> Vec<ServerEvent> {
        match self {
            Self::Native(rt) => rt.try_recv().collect(),
            Self::Bridge(rt) => rt.try_recv().collect(),
        }
    }

    pub fn shutdown(&self) {
        match self {
            Self::Native(rt) => rt.shutdown(),
            Self::Bridge(rt) => rt.shutdown(),
        }
    }

    pub fn backend_label(&self) -> &'static str {
        match self {
            Self::Native(_) => "PURE RUST",
            Self::Bridge(_) => "BUN BRIDGE",
        }
    }
}

#[derive(Debug, Clone)]
pub struct BridgeConfig {
    pub cwd: PathBuf,
    pub cli_dir: PathBuf,
    pub bridge_script: PathBuf,
    pub bun_bin: String,
    pub low_cpu: bool,
    pub max_io_threads: usize,
    pub continue_chat: bool,
    pub continue_chat_id: Option<String>,
    pub env_overrides: Vec<(String, String)>,
}

impl BridgeConfig {
    pub fn discover(
        cwd: PathBuf,
        explicit_script: Option<PathBuf>,
        low_cpu: bool,
        max_io_threads: usize,
        continue_chat: bool,
    ) -> Result<Self, String> {
        let bridge_script = if let Some(p) = explicit_script {
            p
        } else if let Ok(env_p) = std::env::var("FREEBUFF_BRIDGE_SCRIPT") {
            PathBuf::from(env_p)
        } else {
            discover_bridge_script(&cwd)?
        };

        let bridge_script = std::fs::canonicalize(&bridge_script).unwrap_or(bridge_script);
        // Expected layout: <repo>/cli/src/bridge/server.ts
        let cli_dir = bridge_script
            .parent()
            .and_then(|p| p.parent())
            .and_then(|p| p.parent())
            .ok_or_else(|| {
                format!(
                    "Cannot derive cli/ directory from bridge script: {}",
                    bridge_script.display()
                )
            })?
            .to_path_buf();

        Ok(Self {
            cwd,
            cli_dir,
            bridge_script,
            bun_bin: std::env::var("FREEBUFF_BUN_BIN").unwrap_or_else(|_| "bun".to_string()),
            low_cpu,
            max_io_threads: max_io_threads.clamp(1, 2),
            continue_chat,
            continue_chat_id: None,
            env_overrides: Vec::new(),
        })
    }
}

fn discover_bridge_script(start_cwd: &Path) -> Result<PathBuf, String> {
    let candidates = [
        Some(start_cwd.to_path_buf()),
        std::env::current_dir().ok(),
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf())),
    ];

    for base in candidates.into_iter().flatten() {
        for ancestor in base.ancestors().take(6) {
            let candidate = ancestor.join("cli/src/bridge/server.ts");
            if candidate.exists() {
                return Ok(candidate);
            }
        }
    }

    Err(
        "Could not locate cli/src/bridge/server.ts. Pass --bridge-script <path> or set FREEBUFF_BRIDGE_SCRIPT."
            .to_string(),
    )
}

/// Coalesces repaint notifications so streaming token storms never force > max_stream_fps redraws.
pub struct RepaintCoalescer {
    min_interval_ms: AtomicU64,
    last_repaint: Mutex<Instant>,
    ctx: egui::Context,
}

impl RepaintCoalescer {
    pub fn new(ctx: egui::Context, min_interval: Duration) -> Arc<Self> {
        Arc::new(Self {
            min_interval_ms: AtomicU64::new(min_interval.as_millis() as u64),
            last_repaint: Mutex::new(Instant::now() - min_interval),
            ctx,
        })
    }

    pub fn set_min_interval(&self, min_interval: Duration) {
        self.min_interval_ms
            .store(min_interval.as_millis() as u64, Ordering::Relaxed);
    }

    pub fn request(&self) {
        let min_interval = Duration::from_millis(self.min_interval_ms.load(Ordering::Relaxed));
        if let Ok(mut last) = self.last_repaint.lock() {
            let now = Instant::now();
            let elapsed = now.saturating_duration_since(*last);
            if elapsed >= min_interval {
                *last = now;
                self.ctx.request_repaint();
            } else {
                let remaining = min_interval - elapsed;
                self.ctx.request_repaint_after(remaining);
            }
        }
    }
}

/// Bounded Tokio I/O runtime hosting the headless Bun Freebuff bridge process.
pub struct BridgeRuntime {
    _rt: Runtime,
    cmd_tx: mpsc::UnboundedSender<ClientCommand>,
    event_rx: Receiver<ServerEvent>,
    seq: AtomicU64,
    shutdown_done: Arc<Mutex<bool>>,
}

impl BridgeRuntime {
    pub fn start(
        cfg: BridgeConfig,
        on_event: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Result<Self, String> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(cfg.max_io_threads.clamp(1, 2))
            .thread_name("freebuff-io")
            .enable_all()
            .build()
            .map_err(|e| format!("Failed to start Tokio runtime: {e}"))?;

        let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<ClientCommand>();
        let (event_tx, event_rx): (Sender<ServerEvent>, Receiver<ServerEvent>) = unbounded();
        let shutdown_done = Arc::new(Mutex::new(false));
        let shutdown_flag = Arc::clone(&shutdown_done);

        let init_cwd = cfg.cwd.display().to_string();
        let continue_chat = cfg.continue_chat;
        let continue_chat_id = cfg.continue_chat_id.clone();
        let tool_threads = if cfg.low_cpu { 1 } else { 2 };
        let tool_executor = Arc::new(RwLock::new(ToolExecutor::new(
            cfg.cwd.clone(),
            tool_threads,
        )));
        let exec_for_reader = Arc::clone(&tool_executor);
        let resp_tx = cmd_tx.clone();

        rt.spawn(async move {
            let mut command = build_bridge_command(&cfg);
            let mut child = match command.spawn() {
                Ok(c) => c,
                Err(e) => {
                    let _ = event_tx.send(ServerEvent::Error {
                        message: format!("Failed to spawn Bun bridge: {e}"),
                    });
                    if let Some(cb) = &on_event {
                        cb();
                    }
                    return;
                }
            };

            let Some(mut stdin) = child.stdin.take() else {
                let _ = event_tx.send(ServerEvent::Error {
                    message: "Bridge stdin unavailable".to_string(),
                });
                return;
            };
            let Some(stdout) = child.stdout.take() else {
                let _ = event_tx.send(ServerEvent::Error {
                    message: "Bridge stdout unavailable".to_string(),
                });
                return;
            };

            if let Some(stderr) = child.stderr.take() {
                tokio::spawn(async move {
                    let mut lines = BufReader::new(stderr).lines();
                    while let Ok(Some(line)) = lines.next_line().await {
                        tracing::debug!(target: "bridge_stderr", "{line}");
                    }
                });
            }

            let writer_tx = event_tx.clone();
            let writer_cb = on_event.clone();
            let writer_handle = tokio::spawn(async move {
                let mut next_id: u64 = 1;
                while let Some(cmd) = cmd_rx.recv().await {
                    let is_shutdown = matches!(cmd, ClientCommand::Shutdown);
                    let req = RpcRequest {
                        id: format!("rs-{next_id}"),
                        payload: cmd,
                    };
                    next_id += 1;
                    match serde_json::to_string(&req) {
                        Ok(mut line) => {
                            line.push('\n');
                            if stdin.write_all(line.as_bytes()).await.is_err() {
                                break;
                            }
                            let _ = stdin.flush().await;
                        }
                        Err(e) => {
                            let _ = writer_tx.send(ServerEvent::Error {
                                message: format!("Failed to encode RPC request: {e}"),
                            });
                            if let Some(cb) = &writer_cb {
                                cb();
                            }
                        }
                    }
                    if is_shutdown {
                        break;
                    }
                }
            });

            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                match serde_json::from_str::<RpcMessage>(trimmed) {
                    Ok(RpcMessage::Event { event }) => {
                        if let ServerEvent::Ready(ref ready) = *event {
                            let mut guard = exec_for_reader.write().await;
                            guard.with_project_root(PathBuf::from(&ready.cwd));
                        }
                        let _ = event_tx.send(*event);
                        if let Some(cb) = &on_event {
                            cb();
                        }
                    }
                    Ok(RpcMessage::ToolRequest {
                        id,
                        tool_name,
                        input,
                    }) => {
                        let exec_clone = exec_for_reader.read().await.clone();
                        let reply_tx = resp_tx.clone();
                        tokio::spawn(async move {
                            let resp = match exec_clone.execute(&tool_name, input).await {
                                Ok(result) => ClientCommand::ToolResponse {
                                    id,
                                    ok: true,
                                    result: Some(result),
                                    error: None,
                                },
                                Err(error) => ClientCommand::ToolResponse {
                                    id,
                                    ok: false,
                                    result: None,
                                    error: Some(error),
                                },
                            };
                            let _ = reply_tx.send(resp);
                        });
                    }
                    Ok(RpcMessage::Response {
                        id,
                        ok,
                        result: _,
                        error,
                    }) => {
                        if !ok {
                            let msg = error.unwrap_or_else(|| format!("RPC {id} failed"));
                            let _ = event_tx.send(ServerEvent::Error { message: msg });
                            if let Some(cb) = &on_event {
                                cb();
                            }
                        }
                    }
                    Err(e) => {
                        tracing::warn!("Malformed NDJSON line from bridge: {e} ({trimmed})");
                    }
                }
            }

            let _ = tokio::time::timeout(Duration::from_millis(400), child.wait()).await;
            let _ = child.kill().await;
            writer_handle.abort();
            if let Ok(mut done) = shutdown_flag.lock() {
                *done = true;
            }
        });

        let runtime = Self {
            _rt: rt,
            cmd_tx,
            event_rx,
            seq: AtomicU64::new(0),
            shutdown_done,
        };

        runtime.send(ClientCommand::Initialize {
            cwd: Some(init_cwd),
            continue_chat,
            continue_chat_id,
        });

        Ok(runtime)
    }

    pub fn send(&self, cmd: ClientCommand) {
        self.seq.fetch_add(1, Ordering::Relaxed);
        let _ = self.cmd_tx.send(cmd);
    }

    pub fn try_recv(&self) -> impl Iterator<Item = ServerEvent> + '_ {
        self.event_rx.try_iter()
    }

    pub fn shutdown(&self) {
        let _ = self.cmd_tx.send(ClientCommand::Shutdown);
        let deadline = Instant::now() + Duration::from_millis(600);
        while Instant::now() < deadline {
            if let Ok(done) = self.shutdown_done.lock() {
                if *done {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for BridgeRuntime {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn build_bridge_command(cfg: &BridgeConfig) -> Command {
    #[cfg(unix)]
    let use_nice = cfg.low_cpu && Path::new("/usr/bin/nice").exists();
    #[cfg(not(unix))]
    let use_nice = false;

    let mut cmd = if use_nice {
        let mut c = Command::new("/usr/bin/nice");
        c.arg("-n")
            .arg("5")
            .arg(&cfg.bun_bin)
            .arg("run")
            .arg(&cfg.bridge_script);
        c
    } else {
        let mut c = Command::new(&cfg.bun_bin);
        c.arg("run").arg(&cfg.bridge_script);
        c
    };

    // CRITICAL: run Bun inside cli/ so @codebuff/* workspace symlinks resolve cleanly.
    cmd.current_dir(&cfg.cli_dir)
        .env("FREEBUFF_NATIVE_TOOLS", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    for (k, v) in &cfg.env_overrides {
        cmd.env(k, v);
    }
    cmd
}
