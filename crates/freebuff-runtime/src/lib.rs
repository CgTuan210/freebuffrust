pub mod agent_loop;
pub mod agents;
pub mod commands;
pub mod compaction;
pub mod mcp;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use crossbeam_channel::{unbounded, Receiver, Sender};
use freebuff_llm::LlmMessage;
use freebuff_protocol::{
    AuthStatePayload, ChatMessage, ChatVariant, ClientCommand, ContentBlock, DiffFile,
    ModelCatalogEntry, PendingAttachment, QueuedMessage, ReadyPayload, ServerEvent,
    SessionStatePayload, StreamStatus, TodoItem, UiPanel,
};
use freebuff_session::{
    byok_dir, clear_credentials, config_dir, delete_chat,
    fallback_models, format_byok_summary, list_history, load_chat, load_connections,
    load_credentials, load_recent_projects, load_settings, project_data_dir, save_chat,
    save_connections, save_credentials, save_recent_project, save_settings,
    should_show_project_picker, validate_env_ref, ByokConnection, DeviceSigner,
    FreebuffCloudClient, FreebuffSessionInfo, Settings, StoredByokSelection, StoredUser,
    DEFAULT_API_BASE_URL,
};
use freebuff_tools::ToolExecutor;
use serde_json::{json, Value};
use tokio::process::Command;
use tokio::runtime::Runtime;
use tokio::sync::{mpsc, watch, Mutex};
use uuid::Uuid;

use crate::agent_loop::{run_root_turn, AgentRunContext, AskUserWaiters, LlmTarget, TurnOutcome};
use crate::agents::{builtin_agent_summaries, discover_skills, LoadedSkill};
use crate::commands::{build_slash_commands, expand_prompt_command, parse_slash_command};
use crate::compaction::{compact_messages, DEFAULT_COMPACT_THRESHOLD_TOKENS};
use crate::mcp::McpManager;

#[derive(Debug, Clone)]
pub struct NativeConfig {
    pub cwd: PathBuf,
    pub low_cpu: bool,
    pub max_io_threads: usize,
    pub continue_chat: bool,
    pub continue_chat_id: Option<String>,
    pub api_base_url: Option<String>,
    pub config_dir: Option<PathBuf>,
    pub byok_dir: Option<PathBuf>,
    /// Test/custom OpenAI-compatible SSE endpoint override.
    pub llm_endpoint_override: Option<String>,
    pub llm_api_key_override: Option<String>,
    pub llm_model_override: Option<String>,
}

impl NativeConfig {
    pub fn new(cwd: PathBuf, low_cpu: bool, max_io_threads: usize, continue_chat: bool) -> Self {
        Self {
            cwd,
            low_cpu,
            max_io_threads: max_io_threads.clamp(1, 2),
            continue_chat,
            continue_chat_id: None,
            api_base_url: None,
            config_dir: None,
            byok_dir: None,
            llm_endpoint_override: None,
            llm_api_key_override: None,
            llm_model_override: None,
        }
    }
}

/// Pure Rust standalone Freebuff runtime (zero Bun process required).
pub struct NativeRuntime {
    _rt: Runtime,
    cmd_tx: mpsc::UnboundedSender<ClientCommand>,
    event_rx: Receiver<ServerEvent>,
    shutdown_done: Arc<StdMutex<bool>>,
}

impl NativeRuntime {
    pub fn start(
        cfg: NativeConfig,
        on_event: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Result<Self, String> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(cfg.max_io_threads.clamp(1, 2))
            .thread_name("freebuff-native-io")
            .enable_all()
            .build()
            .map_err(|e| format!("Failed to start native Tokio runtime: {e}"))?;

        let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<ClientCommand>();
        let (internal_msg_tx, mut internal_msg_rx) = mpsc::unbounded_channel::<InternalMsg>();
        let (event_tx, event_rx): (Sender<ServerEvent>, Receiver<ServerEvent>) = unbounded();
        let shutdown_done = Arc::new(StdMutex::new(false));
        let shutdown_flag = Arc::clone(&shutdown_done);
        let init_cwd = cfg.cwd.display().to_string();
        let continue_chat = cfg.continue_chat;
        let continue_chat_id = cfg.continue_chat_id.clone();

        rt.spawn(async move {
            let mut controller =
                RuntimeController::new(cfg, event_tx, on_event, internal_msg_tx);
            loop {
                tokio::select! {
                    cmd = cmd_rx.recv() => {
                        match cmd {
                            Some(ClientCommand::Shutdown) | None => {
                                controller.shutdown().await;
                                break;
                            }
                            Some(cmd) => controller.handle(cmd).await,
                        }
                    }
                    msg = internal_msg_rx.recv() => {
                        if let Some(msg) = msg {
                            controller.handle_internal(msg).await;
                        }
                    }
                }
            }
            if let Ok(mut done) = shutdown_flag.lock() {
                *done = true;
            }
        });

        let runtime = Self {
            _rt: rt,
            cmd_tx,
            event_rx,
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
            std::thread::sleep(Duration::from_millis(15));
        }
    }
}

impl Drop for NativeRuntime {
    fn drop(&mut self) {
        self.shutdown();
    }
}

enum InternalMsg {
    LoginSucceeded(StoredUser),
    LoginFailed(String),
    SessionPolled(FreebuffSessionInfo),
    TurnFinished(TurnOutcome),
}

#[derive(Debug, Clone)]
struct QueueEntry {
    id: String,
    content: String,
    attachments: Vec<PendingAttachment>,
}

struct RuntimeController {
    cfg: NativeConfig,
    config_root: PathBuf,
    byok_root: PathBuf,
    cwd: PathBuf,
    event_tx: Sender<ServerEvent>,
    on_event: Option<Arc<dyn Fn() + Send + Sync>>,
    internal_msg_tx: mpsc::UnboundedSender<InternalMsg>,
    http: reqwest::Client,
    cloud: Option<FreebuffCloudClient>,
    signer: Option<Arc<StdMutex<DeviceSigner>>>,
    tool_executor: ToolExecutor,
    mcp: Arc<Mutex<McpManager>>,
    ask_waiters: AskUserWaiters,
    steering: Arc<Mutex<Vec<String>>>,

    user: Option<StoredUser>,
    settings: Settings,
    models: Vec<ModelCatalogEntry>,
    catalog_mode: bool,
    session_status: Option<String>,
    active_model: Option<String>,
    instance_id: Option<String>,
    slot_active: bool,
    expires_at: Option<String>,
    queue_position: Option<u32>,
    refund: Option<f64>,
    admission_message: Option<String>,
    session_failure: Option<String>,
    byok_list: Vec<ByokConnection>,
    skills: Vec<LoadedSkill>,

    chat_id: String,
    chat_title: Option<String>,
    messages: Vec<ChatMessage>,
    llm_messages: Vec<LlmMessage>,
    todos: Vec<TodoItem>,
    queue: Vec<QueueEntry>,
    queue_paused: bool,

    active_cancel: Option<watch::Sender<bool>>,
    is_running: Arc<AtomicBool>,
    login_cancel: Option<watch::Sender<bool>>,
    heartbeat_cancel: Option<watch::Sender<bool>>,
}

impl RuntimeController {
    fn new(
        cfg: NativeConfig,
        event_tx: Sender<ServerEvent>,
        on_event: Option<Arc<dyn Fn() + Send + Sync>>,
        internal_msg_tx: mpsc::UnboundedSender<InternalMsg>,
    ) -> Self {
        let config_root = cfg.config_dir.clone().unwrap_or_else(config_dir);
        let byok_root = cfg.byok_dir.clone().unwrap_or_else(byok_dir);
        let cwd = cfg.cwd.clone();
        let tool_threads = if cfg.low_cpu { 1 } else { 2 };
        let api_base = cfg
            .api_base_url
            .clone()
            .or_else(|| std::env::var("NEXT_PUBLIC_CODEBUFF_APP_URL").ok())
            .unwrap_or_else(|| DEFAULT_API_BASE_URL.to_string());

        let signer = DeviceSigner::load_or_create(&config_root)
            .ok()
            .map(|s| Arc::new(StdMutex::new(s)));
        let cloud = FreebuffCloudClient::new(api_base, signer.clone()).ok();
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(120))
            .build()
            .unwrap_or_default();

        Self {
            cfg,
            config_root,
            byok_root,
            cwd: cwd.clone(),
            event_tx,
            on_event,
            internal_msg_tx,
            http,
            cloud,
            signer,
            tool_executor: ToolExecutor::new(cwd, tool_threads),
            mcp: Arc::new(Mutex::new(McpManager::new())),
            ask_waiters: Arc::new(Mutex::new(HashMap::new())),
            steering: Arc::new(Mutex::new(Vec::new())),
            user: None,
            settings: Settings::default(),
            models: fallback_models(),
            catalog_mode: false,
            session_status: None,
            active_model: None,
            instance_id: None,
            slot_active: false,
            expires_at: None,
            queue_position: None,
            refund: None,
            admission_message: None,
            session_failure: None,
            byok_list: Vec::new(),
            skills: Vec::new(),
            chat_id: format!("chat-{}", Uuid::new_v4()),
            chat_title: None,
            messages: Vec::new(),
            llm_messages: Vec::new(),
            todos: Vec::new(),
            queue: Vec::new(),
            queue_paused: false,
            active_cancel: None,
            is_running: Arc::new(AtomicBool::new(false)),
            login_cancel: None,
            heartbeat_cancel: None,
        }
    }

    fn emit(&self, ev: ServerEvent) {
        let _ = self.event_tx.send(ev);
        if let Some(cb) = &self.on_event {
            cb();
        }
    }

    fn apply_session_info(&mut self, info: FreebuffSessionInfo) {
        if info.instance_id.is_some() && self.instance_id.is_none() {
            self.instance_id = info.instance_id;
        }
        self.session_status = info.status;
        self.active_model = info.active_model;
        self.slot_active = info.slot_active;
        self.expires_at = info.expires_at;
        self.queue_position = info.queue_position;
        self.refund = info.refund;
        self.admission_message = info.message;
    }

    fn stop_heartbeat(&mut self) {
        if let Some(cancel) = self.heartbeat_cancel.take() {
            let _ = cancel.send(true);
        }
    }

    fn spawn_heartbeat(&mut self) {
        self.stop_heartbeat();
        let (Some(cloud), Some(user), Some(instance_id)) =
            (&self.cloud, &self.user, &self.instance_id)
        else {
            return;
        };
        let Some(tok) = user.auth_token.clone() else {
            return;
        };
        let cloud = cloud.clone();
        let user_id = user.id.clone();
        let instance_id = instance_id.clone();
        let tx = self.internal_msg_tx.clone();
        let mut queued = self.session_status.as_deref() == Some("queued");
        let (cancel_tx, mut cancel_rx) = watch::channel(false);
        self.heartbeat_cancel = Some(cancel_tx);

        tokio::spawn(async move {
            loop {
                let delay = if queued {
                    Duration::from_secs(4)
                } else {
                    Duration::from_secs(45)
                };
                tokio::select! {
                    _ = tokio::time::sleep(delay) => {}
                    _ = cancel_rx.changed() => return,
                }
                if let Ok(info) = cloud
                    .get_session(&tok, user_id.as_deref(), Some(&instance_id))
                    .await
                {
                    queued = info.status.as_deref() == Some("queued");
                    let keep_polling = info.slot_active || queued;
                    let _ = tx.send(InternalMsg::SessionPolled(info));
                    if !keep_polling {
                        return;
                    }
                }
            }
        });
    }

    async fn handle_internal(&mut self, msg: InternalMsg) {
        match msg {
            InternalMsg::LoginSucceeded(user) => {
                let _ = save_credentials(&self.config_root, &user);
                self.user = Some(user);
                self.login_cancel = None;
                self.emit_auth();
                self.refresh_session().await;
                self.emit(ServerEvent::UiSignal {
                    open_panel: None,
                    toast: Some("Signed in to Freebuff Cloud".to_string()),
                    clipboard_text: None,
                });
            }
            InternalMsg::LoginFailed(err) => {
                self.login_cancel = None;
                self.emit(ServerEvent::AuthUpdated(AuthStatePayload {
                    authenticated: self.user.is_some(),
                    user: self.user.as_ref().map(|u| u.to_user_info()),
                    login_url: None,
                    status: Some("error".to_string()),
                    error: Some(err),
                }));
            }
            InternalMsg::SessionPolled(info) => {
                let became_active = !self.slot_active && info.slot_active;
                self.apply_session_info(info);
                if became_active {
                    self.session_failure = None;
                }
                self.emit_session();
            }
            InternalMsg::TurnFinished(outcome) => {
                self.llm_messages = outcome.llm_messages;
                self.messages.push(outcome.ai_message);
                self.todos = outcome.todos;
                self.active_cancel = None;
                self.is_running.store(false, Ordering::SeqCst);
                if !self.queue_paused && !self.queue.is_empty() {
                    let next = self.queue.remove(0);
                    self.emit_queue();
                    self.start_agent_turn(next.content, next.attachments).await;
                }
            }
        }
    }

    fn data_dir(&self) -> PathBuf {
        project_data_dir(&self.config_root, &self.cwd)
    }

    async fn handle(&mut self, cmd: ClientCommand) {
        match cmd {
            ClientCommand::Initialize {
                cwd,
                continue_chat,
                continue_chat_id,
            } => {
                if let Some(p) = cwd {
                    let candidate = PathBuf::from(p);
                    if candidate.is_dir() {
                        self.cwd = candidate;
                        self.tool_executor.with_project_root(self.cwd.clone());
                    }
                }
                self.user = load_credentials(&self.config_root);
                self.settings = load_settings(&self.config_root);
                self.byok_list = load_connections(&self.byok_root);
                self.skills = discover_skills(&self.cwd);
                let _ = save_recent_project(&self.config_root, &self.cwd);

                let data_dir = self.data_dir();
                if let Some(id) = continue_chat_id {
                    let _ = self.restore_chat(&data_dir, &id);
                } else if continue_chat {
                    if let Some(first) = list_history(&data_dir, 1).into_iter().next() {
                        if !first.unreadable {
                            let _ = self.restore_chat(&data_dir, &first.chat_id);
                        }
                    }
                }

                // Connect MCP servers for this project without blocking startup forever if none exist.
                let secrets = self.active_byok_secrets();
                self.mcp.lock().await.connect_all(&self.cwd, &secrets).await;

                self.emit_ready().await;
                self.emit_auth();
                self.emit_session();
                self.emit_byok();
                self.emit_queue();
                self.emit(ServerEvent::HistoryList {
                    entries: list_history(&data_dir, 200),
                });
                if !self.messages.is_empty() {
                    self.emit(ServerEvent::MessagesSnapshot {
                        chat_id: self.chat_id.clone(),
                        title: self.chat_title.clone(),
                        messages: self.messages.clone(),
                    });
                }
                if self.user.is_some() {
                    self.refresh_session().await;
                }
            }
            ClientCommand::SelectProject { path } => {
                let resolved = PathBuf::from(&path);
                if !resolved.is_dir() {
                    self.emit(ServerEvent::Error {
                        message: format!("Project directory does not exist: {path}"),
                    });
                    return;
                }
                self.stop_run();
                self.cwd = resolved;
                self.tool_executor.with_project_root(self.cwd.clone());
                let _ = save_recent_project(&self.config_root, &self.cwd);
                self.skills = discover_skills(&self.cwd);
                self.chat_id = format!("chat-{}", Uuid::new_v4());
                self.chat_title = None;
                self.messages.clear();
                self.llm_messages.clear();
                self.todos.clear();
                let secrets = self.active_byok_secrets();
                self.mcp.lock().await.connect_all(&self.cwd, &secrets).await;
                self.emit_ready().await;
                self.emit(ServerEvent::MessagesSnapshot {
                    chat_id: self.chat_id.clone(),
                    title: None,
                    messages: Vec::new(),
                });
                self.emit(ServerEvent::HistoryList {
                    entries: list_history(&self.data_dir(), 200),
                });
            }
            ClientCommand::StartLogin => self.start_login().await,
            ClientCommand::CancelLogin => {
                if let Some(cancel) = self.login_cancel.take() {
                    let _ = cancel.send(true);
                }
                self.emit(ServerEvent::AuthUpdated(AuthStatePayload {
                    authenticated: self.user.is_some(),
                    user: self.user.as_ref().map(|u| u.to_user_info()),
                    login_url: None,
                    status: Some("cancelled".to_string()),
                    error: None,
                }));
            }
            ClientCommand::LoginWithToken { token } => self.login_with_token(token).await,
            ClientCommand::Logout => {
                self.stop_heartbeat();
                if let Some(user) = self.user.take() {
                    if let (Some(cloud), Some(tok)) = (&self.cloud, &user.auth_token) {
                        let _ = cloud.logout(tok).await;
                    }
                }
                let _ = clear_credentials(&self.config_root);
                self.instance_id = None;
                self.slot_active = false;
                self.active_model = None;
                self.queue_position = None;
                self.expires_at = None;
                self.admission_message = None;
                self.session_status = None;
                self.emit_auth();
                self.emit_session();
            }
            ClientCommand::RefreshSession => self.refresh_session().await,
            ClientCommand::SelectModel { model } => {
                if self.catalog_mode {
                    self.settings.freebuff_model_key = Some(model.clone());
                } else {
                    self.settings.freebuff_model = Some(model.clone());
                }
                let _ = save_settings(&self.config_root, &self.settings);
                self.emit_session();
            }
            ClientCommand::SetReasoningEffort { model, effort } => {
                if let Some(eff) = effort {
                    if self.catalog_mode {
                        self.settings
                            .freebuff_catalog_reasoning_efforts
                            .insert(model, eff);
                    } else {
                        self.settings.freebuff_reasoning_efforts.insert(model, eff);
                    }
                } else if self.catalog_mode {
                    self.settings
                        .freebuff_catalog_reasoning_efforts
                        .remove(&model);
                } else {
                    self.settings.freebuff_reasoning_efforts.remove(&model);
                }
                let _ = save_settings(&self.config_root, &self.settings);
                self.emit_session();
            }
            ClientCommand::ConfirmAdmission => self.confirm_admission().await,
            ClientCommand::EndSession => {
                self.stop_heartbeat();
                if let (Some(cloud), Some(user)) = (&self.cloud, &self.user) {
                    if let Some(tok) = &user.auth_token {
                        let _ = cloud
                            .end_session(tok, user.id.as_deref(), self.instance_id.as_deref())
                            .await;
                    }
                }
                self.instance_id = None;
                self.slot_active = false;
                self.active_model = None;
                self.queue_position = None;
                self.session_status = Some("ended".to_string());
                self.emit_session();
            }
            ClientCommand::SendMessage {
                content,
                attachments,
            } => {
                let trimmed = content.trim();
                if trimmed.starts_with('/') {
                    self.handle_slash_command(trimmed).await;
                    return;
                }
                if let Some(cmd_str) = trimmed.strip_prefix('!') {
                    if !cmd_str.trim().is_empty() {
                        self.run_bash(cmd_str.trim()).await;
                        return;
                    }
                }
                let effective = format_prompt_with_attachments(&content, &attachments);
                if self.is_running.load(Ordering::SeqCst) {
                    // Queue message while active turn finishes.
                    self.queue.push(QueueEntry {
                        id: format!("q-{}", Uuid::new_v4()),
                        content: effective,
                        attachments,
                    });
                    self.emit_queue();
                    self.emit(ServerEvent::UiSignal {
                        open_panel: None,
                        toast: Some("Added message to queue".to_string()),
                        clipboard_text: None,
                    });
                    return;
                }
                self.start_agent_turn(effective, attachments).await;
            }
            ClientCommand::RunSlashCommand { input } => {
                self.handle_slash_command(&input).await;
            }
            ClientCommand::RunBash { command } => {
                self.run_bash(&command).await;
            }
            ClientCommand::StopRun => self.stop_run(),
            ClientCommand::RespondAskUser {
                tool_call_id,
                answers,
                skipped,
            } => {
                let tx = {
                    let mut g = self.ask_waiters.lock().await;
                    g.remove(&tool_call_id)
                };
                if let Some(sender) = tx {
                    let _ = sender.send((answers, skipped));
                }
            }
            ClientCommand::ListHistory => {
                self.emit(ServerEvent::HistoryList {
                    entries: list_history(&self.data_dir(), 200),
                });
            }
            ClientCommand::ResumeChat { chat_id } => {
                self.stop_run();
                match self.restore_chat(&self.data_dir(), &chat_id) {
                    Ok(()) => {
                        self.emit(ServerEvent::MessagesSnapshot {
                            chat_id: self.chat_id.clone(),
                            title: self.chat_title.clone(),
                            messages: self.messages.clone(),
                        });
                    }
                    Err(e) => {
                        self.emit(ServerEvent::Error { message: e });
                    }
                }
            }
            ClientCommand::DeleteChat { chat_id } => {
                let _ = delete_chat(&self.data_dir(), &chat_id);
                if self.chat_id == chat_id {
                    self.new_chat();
                }
                self.emit(ServerEvent::HistoryList {
                    entries: list_history(&self.data_dir(), 200),
                });
            }
            ClientCommand::NewChat => self.new_chat(),
            ClientCommand::QueueAdd { content } => {
                if !content.trim().is_empty() {
                    self.queue.push(QueueEntry {
                        id: format!("q-{}", Uuid::new_v4()),
                        content: content.trim().to_string(),
                        attachments: Vec::new(),
                    });
                    self.emit_queue();
                }
            }
            ClientCommand::QueueEdit { id, content } => {
                if let Some(item) = self.queue.iter_mut().find(|q| q.id == id) {
                    item.content = content;
                    self.emit_queue();
                }
            }
            ClientCommand::QueueRemove { id } => {
                self.queue.retain(|q| q.id != id);
                self.emit_queue();
            }
            ClientCommand::QueueMove { id, to_index } => {
                if let Some(pos) = self.queue.iter().position(|q| q.id == id) {
                    let item = self.queue.remove(pos);
                    let dest = to_index.min(self.queue.len());
                    self.queue.insert(dest, item);
                    self.emit_queue();
                }
            }
            ClientCommand::QueueTogglePause => {
                self.queue_paused = !self.queue_paused;
                self.emit_queue();
            }
            ClientCommand::QueueClear => {
                self.queue.clear();
                self.emit_queue();
            }
            ClientCommand::GetByokStatus => self.emit_byok(),
            ClientCommand::RunByokCommand { args } => self.handle_byok_command(&args),
            ClientCommand::GetReviewDiff => self.emit_review_diff().await,
            ClientCommand::GetDiagnostics => self.emit_diagnostics().await,
            ClientCommand::AdAction { action, target } => {
                let msg = match action.as_str() {
                    "off" => "Sponsored offers hidden for this session.".to_string(),
                    "use" => format!("Opening deal: {}", target.unwrap_or_default()),
                    _ => "No active sponsored offers in pure Rust mode.".to_string(),
                };
                self.emit(ServerEvent::AdUpdated {
                    banner: None,
                    deals_text: Some(msg),
                });
            }
            ClientCommand::ExportConversation { format, path } => {
                self.export_conversation(&format, path.as_deref());
            }
            ClientCommand::ToolResponse { .. } => {
                // Only used by the Bun bridge reverse-RPC backend.
            }
            ClientCommand::Shutdown => {}
        }
    }

    async fn emit_ready(&self) {
        let git_root = find_git_root(&self.cwd).await;
        let slash_commands = build_slash_commands(&self.skills);
        let skills = self.skills.iter().map(|s| s.to_info()).collect();
        let selected_byok = self.selected_byok().map(|b| b.to_selection());

        self.emit(ServerEvent::Ready(ReadyPayload {
            cwd: self.cwd.display().to_string(),
            git_root,
            show_project_picker: should_show_project_picker(&self.cwd),
            recent_projects: load_recent_projects(&self.config_root),
            authenticated: self.user.is_some(),
            user: self.user.as_ref().map(|u| u.to_user_info()),
            byok: selected_byok,
            slash_commands,
            skills,
            agents: builtin_agent_summaries(),
            theme_preset: self.settings.theme.clone(),
        }));
    }

    fn emit_auth(&self) {
        self.emit(ServerEvent::AuthUpdated(AuthStatePayload {
            authenticated: self.user.is_some(),
            user: self.user.as_ref().map(|u| u.to_user_info()),
            login_url: None,
            status: Some(if self.user.is_some() {
                "authenticated".to_string()
            } else {
                "signed_out".to_string()
            }),
            error: None,
        }));
    }

    fn selected_model_id(&self) -> Option<String> {
        if self.catalog_mode {
            self.settings
                .freebuff_model_key
                .clone()
                .or_else(|| self.models.first().map(|m| m.id.clone()))
        } else {
            self.settings
                .freebuff_model
                .clone()
                .or_else(|| self.models.first().map(|m| m.id.clone()))
        }
    }

    fn selected_effort(&self, model_id: Option<&str>) -> Option<String> {
        let id = model_id?;
        if self.catalog_mode {
            self.settings.freebuff_catalog_reasoning_efforts.get(id).cloned()
        } else {
            self.settings.freebuff_reasoning_efforts.get(id).cloned()
        }
    }

    fn emit_session(&self) {
        let selected_model = self.selected_model_id();
        let reasoning_effort = self.selected_effort(selected_model.as_deref());
        self.emit(ServerEvent::SessionUpdated(SessionStatePayload {
            status: self.session_status.clone(),
            active_model: self.active_model.clone(),
            selected_model,
            reasoning_effort,
            expires_at: self.expires_at.clone(),
            queue_position: self.queue_position,
            refund: self.refund,
            catalog_mode: self.catalog_mode,
            models: self.models.clone(),
            admission_phase: self.session_status.clone(),
            admission_message: self.admission_message.clone(),
            admission_choose_model: false,
            failure_message: self.session_failure.clone(),
            slot_active: self.slot_active,
        }));
    }

    fn emit_queue(&self) {
        self.emit(ServerEvent::QueueUpdated {
            items: self
                .queue
                .iter()
                .map(|q| QueuedMessage {
                    id: q.id.clone(),
                    content: q.content.clone(),
                    attachment_count: q.attachments.len(),
                })
                .collect(),
            paused: self.queue_paused,
        });
    }

    fn selected_byok(&self) -> Option<&ByokConnection> {
        let sel = self.settings.byok_connection.as_ref()?;
        self.byok_list.iter().find(|c| c.id == sel.id)
    }

    fn active_byok_secrets(&self) -> Vec<String> {
        let mut secrets = Vec::new();
        if let Some(conn) = self.selected_byok() {
            if let Ok(key) = conn.resolve_api_key() {
                secrets.push(key);
            }
        }
        if let Some(tok) = self.user.as_ref().and_then(|u| u.auth_token.clone()) {
            secrets.push(tok);
        }
        secrets
    }

    fn emit_byok(&self) {
        let selected = self.selected_byok().map(|b| b.to_selection());
        let summary = format_byok_summary(&self.byok_list, selected.as_ref());
        self.emit(ServerEvent::ByokUpdated { selected, summary });
    }

    async fn start_login(&mut self) {
        if let Some(cancel) = self.login_cancel.take() {
            let _ = cancel.send(true);
        }
        let Some(cloud) = self.cloud.clone() else {
            self.emit(ServerEvent::AuthUpdated(AuthStatePayload {
                authenticated: false,
                user: None,
                login_url: None,
                status: Some("error".into()),
                error: Some("Cloud client unavailable".into()),
            }));
            return;
        };

        self.emit(ServerEvent::AuthUpdated(AuthStatePayload {
            authenticated: false,
            user: None,
            login_url: None,
            status: Some("Requesting sign-in URL...".into()),
            error: None,
        }));

        let fp_id = Uuid::new_v4().to_string();
        match cloud.start_login_code(&fp_id).await {
            Ok(resp) => {
                #[cfg(not(test))]
                if self.cfg.llm_endpoint_override.is_none() {
                    let _ = open::that(&resp.login_url);
                }
                self.emit(ServerEvent::AuthUpdated(AuthStatePayload {
                    authenticated: false,
                    user: None,
                    login_url: Some(resp.login_url.clone()),
                    status: Some("waiting".into()),
                    error: None,
                }));
                let (cancel_tx, mut cancel_rx) = watch::channel(false);
                self.login_cancel = Some(cancel_tx);
                let msg_tx = self.internal_msg_tx.clone();
                let expires = resp.expires_at.unwrap_or_default();
                let poll_fp_id = resp.fingerprint_id.unwrap_or(fp_id);
                let fp_hash = resp.fingerprint_hash;

                tokio::spawn(async move {
                    let deadline = tokio::time::Instant::now() + Duration::from_secs(900);
                    while tokio::time::Instant::now() < deadline {
                        tokio::select! {
                            _ = tokio::time::sleep(Duration::from_millis(2500)) => {}
                            _ = cancel_rx.changed() => return,
                        }
                        if let Ok(Some(user)) = cloud
                            .poll_login_status(&poll_fp_id, &fp_hash, &expires)
                            .await
                        {
                            let _ = msg_tx.send(InternalMsg::LoginSucceeded(user));
                            return;
                        }
                    }
                    let _ = msg_tx.send(InternalMsg::LoginFailed(
                        "Sign-in code expired. Please try again.".to_string(),
                    ));
                });
            }
            Err(err) => {
                self.emit(ServerEvent::AuthUpdated(AuthStatePayload {
                    authenticated: false,
                    user: None,
                    login_url: None,
                    status: Some("error".into()),
                    error: Some(err),
                }));
            }
        }
    }

    async fn login_with_token(&mut self, token: String) {
        let trimmed = token.trim();
        if trimmed.is_empty() {
            self.emit(ServerEvent::AuthUpdated(AuthStatePayload {
                authenticated: false,
                user: None,
                login_url: None,
                status: Some("error".into()),
                error: Some("API token cannot be empty.".into()),
            }));
            return;
        }
        let Some(cloud) = self.cloud.clone() else {
            self.emit(ServerEvent::AuthUpdated(AuthStatePayload {
                authenticated: false,
                user: None,
                login_url: None,
                status: Some("error".into()),
                error: Some("Cloud client unavailable".into()),
            }));
            return;
        };
        if let Some(cancel) = self.login_cancel.take() {
            let _ = cancel.send(true);
        }
        match cloud.fetch_me(trimmed).await {
            Ok(me) => {
                let id = me.get("id").and_then(|v| v.as_str()).map(String::from);
                let email = me
                    .get("email")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or("account@freebuff.com")
                    .to_string();
                let name = me
                    .get("name")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(String::from);
                let user = StoredUser {
                    id,
                    name,
                    email,
                    auth_token: Some(trimmed.to_string()),
                    token_store: Some("token".to_string()),
                    fingerprint_id: None,
                    fingerprint_hash: None,
                    credits: None,
                };
                let _ = save_credentials(&self.config_root, &user);
                self.user = Some(user);
                self.emit_auth();
                self.refresh_session().await;
                self.emit(ServerEvent::UiSignal {
                    open_panel: None,
                    toast: Some("Signed in with API token".to_string()),
                    clipboard_text: None,
                });
            }
            Err(e) => {
                let friendly = if e.contains("401") || e.contains("403") {
                    "Invalid or expired Freebuff token.".to_string()
                } else {
                    e
                };
                self.emit(ServerEvent::AuthUpdated(AuthStatePayload {
                    authenticated: self.user.is_some(),
                    user: self.user.as_ref().map(|u| u.to_user_info()),
                    login_url: None,
                    status: Some("error".into()),
                    error: Some(friendly),
                }));
            }
        }
    }

    async fn refresh_session(&mut self) {
        self.user = load_credentials(&self.config_root);
        let (Some(cloud), Some(user)) = (&self.cloud, &self.user) else {
            self.models = fallback_models();
            self.catalog_mode = false;
            self.emit_session();
            return;
        };
        let Some(tok) = user.auth_token.as_deref() else {
            self.emit_session();
            return;
        };
        match cloud.fetch_model_catalog(tok, user.id.as_deref()).await {
            Ok((_cat, entries)) if !entries.is_empty() => {
                self.models = entries;
                self.catalog_mode = true;
                self.session_failure = None;
            }
            Ok(_) => {
                self.models = fallback_models();
                self.catalog_mode = false;
            }
            Err(e) => {
                self.models = fallback_models();
                self.catalog_mode = false;
                self.session_failure = Some(e);
            }
        }
        if let Ok(info) = cloud
            .get_session(tok, user.id.as_deref(), self.instance_id.as_deref())
            .await
        {
            self.apply_session_info(info);
        }
        if self.instance_id.is_some()
            && (self.slot_active || self.session_status.as_deref() == Some("queued"))
        {
            self.spawn_heartbeat();
        }
        self.emit_session();
    }

    async fn confirm_admission(&mut self) {
        let (Some(cloud), Some(user)) = (&self.cloud, &self.user) else {
            self.session_failure = Some("Sign in first to start a cloud session.".into());
            self.emit_session();
            return;
        };
        let Some(tok) = user.auth_token.as_deref() else {
            return;
        };
        let model = self
            .selected_model_id()
            .unwrap_or_else(|| "deepseek/deepseek-v4-flash".to_string());
        let instance_id = self
            .instance_id
            .get_or_insert_with(|| format!("cli:{}", Uuid::new_v4()))
            .clone();
        match cloud
            .start_session(tok, user.id.as_deref(), &model, &instance_id)
            .await
        {
            Ok(info) => {
                let keep_alive = info.slot_active || info.status.as_deref() == Some("queued");
                self.apply_session_info(info);
                self.session_failure = None;
                if keep_alive {
                    self.spawn_heartbeat();
                } else {
                    self.stop_heartbeat();
                }
            }
            Err(e) => {
                self.session_failure = Some(e);
            }
        }
        self.emit_session();
    }

    fn resolve_llm_target(&self) -> Result<LlmTarget, String> {
        // Explicit override (used by local E2E mock servers and custom gateways).
        if let Some(endpoint) = &self.cfg.llm_endpoint_override {
            return Ok(LlmTarget {
                endpoint_url: endpoint.clone(),
                api_key: self
                    .cfg
                    .llm_api_key_override
                    .clone()
                    .unwrap_or_else(|| "mock-key".to_string()),
                model: self
                    .cfg
                    .llm_model_override
                    .clone()
                    .or_else(|| self.selected_model_id())
                    .unwrap_or_else(|| "mock-model".to_string()),
                reasoning_effort: self.settings.byok_reasoning_effort.clone(),
                compress_gzip: false,
                extra_headers: Vec::new(),
                extra_body_fields: Vec::new(),
                body_signer: None,
            });
        }

        // BYOK direct inference (plain JSON, no gzip).
        if let Some(conn) = self.selected_byok() {
            let api_key = conn.resolve_api_key()?;
            return Ok(LlmTarget {
                endpoint_url: format!("{}/chat/completions", conn.effective_base_url()),
                api_key,
                model: conn.model.clone(),
                reasoning_effort: self.settings.byok_reasoning_effort.clone(),
                compress_gzip: false,
                extra_headers: Vec::new(),
                extra_body_fields: Vec::new(),
                body_signer: None,
            });
        }

        // Freebuff Cloud signed completions (gzip when >= 1 KB, Ed25519 signs plain JSON body).
        if let (Some(cloud), Some(user)) = (&self.cloud, &self.user) {
            if let Some(tok) = user.auth_token.as_deref() {
                let model_key = self
                    .active_model
                    .clone()
                    .or_else(|| self.selected_model_id())
                    .unwrap_or_else(|| "deepseek/deepseek-v4-flash".to_string());
                let wire_model = cloud.resolve_model_handle(&model_key);
                let path = "/api/v1/chat/completions";
                let mut metadata = json!({
                    "run_id": Uuid::new_v4().to_string(),
                    "client_id": self.chat_id,
                    "cost_mode": "free",
                    "freebuff_multi_session": "1",
                    "surface": "cli",
                });
                if let Some(inst) = &self.instance_id {
                    if let Some(obj) = metadata.as_object_mut() {
                        obj.insert("freebuff_instance_id".to_string(), Value::String(inst.clone()));
                    }
                }
                let mut extra_headers = vec![
                    ("x-freebuff-sse-gzip-recovery".to_string(), "1".to_string()),
                    ("x-freebuff-client".to_string(), "cli".to_string()),
                ];
                if let Some(inst) = &self.instance_id {
                    extra_headers.push(("x-freebuff-instance-id".to_string(), inst.clone()));
                }
                let cloud_clone = cloud.clone();
                let tok_owned = tok.to_string();
                let uid_owned = user.id.clone();
                let body_signer: freebuff_llm::BodySigner = Arc::new(move |body_bytes: &[u8]| {
                    cloud_clone.completion_request_headers(
                        &tok_owned,
                        uid_owned.as_deref(),
                        path,
                        body_bytes,
                    )
                });
                return Ok(LlmTarget {
                    endpoint_url: format!("{}{}", cloud.base_url(), path),
                    api_key: tok.to_string(),
                    model: wire_model,
                    reasoning_effort: self.selected_effort(Some(&model_key)),
                    compress_gzip: true,
                    extra_headers,
                    extra_body_fields: vec![("codebuff_metadata".to_string(), metadata)],
                    body_signer: Some(body_signer),
                });
            }
        }

        Err("Not signed in and no BYOK provider configured. Sign in or run `/byok` to configure an API key (env:VAR_NAME).".to_string())
    }

    async fn start_agent_turn(&mut self, prompt: String, attachments: Vec<PendingAttachment>) {
        if self.cfg.llm_endpoint_override.is_none()
            && self.selected_byok().is_none()
            && self.user.is_some()
            && !self.slot_active
        {
            self.confirm_admission().await;
            if !self.slot_active {
                let user_msg = make_user_message(prompt.clone(), attachments);
                let msg = self
                    .session_failure
                    .clone()
                    .or_else(|| self.admission_message.clone())
                    .unwrap_or_else(|| match self.session_status.as_deref() {
                        Some("queued") => format!(
                            "Waiting in Freebuff Cloud queue{}. Your message can be sent once admitted.",
                            self.queue_position
                                .map(|p| format!(" (#{p})"))
                                .unwrap_or_default()
                        ),
                        other => format!(
                            "Freebuff Cloud session is not active (status: {}). Open Models & Session to retry.",
                            other.unwrap_or("none")
                        ),
                    });
                let err_msg = make_error_message(msg);
                self.messages.push(user_msg.clone());
                self.messages.push(err_msg.clone());
                self.emit(ServerEvent::MessageAdded { message: user_msg });
                self.emit(ServerEvent::MessageAdded { message: err_msg });
                return;
            }
        }

        let llm = match self.resolve_llm_target() {
            Ok(t) => t,
            Err(msg) => {
                let user_msg = make_user_message(prompt.clone(), attachments);
                let err_msg = make_error_message(msg);
                self.messages.push(user_msg.clone());
                self.messages.push(err_msg.clone());
                self.emit(ServerEvent::MessageAdded { message: user_msg });
                self.emit(ServerEvent::MessageAdded { message: err_msg });
                return;
            }
        };

        let user_msg = make_user_message(prompt.clone(), attachments);
        self.messages.push(user_msg.clone());
        self.emit(ServerEvent::MessageAdded { message: user_msg });

        let (cancel_tx, cancel_rx) = watch::channel(false);
        self.active_cancel = Some(cancel_tx);
        self.is_running.store(true, Ordering::SeqCst);

        let mut exec = self.tool_executor.clone();
        exec.extra_scrub_secrets = self.active_byok_secrets();

        let ctx = AgentRunContext {
            http: self.http.clone(),
            tool_executor: exec,
            mcp: Arc::clone(&self.mcp),
            event_tx: self.event_tx.clone(),
            on_event: self.on_event.clone(),
            ask_waiters: Arc::clone(&self.ask_waiters),
            steering: Arc::clone(&self.steering),
            cancel_rx,
            project_data_dir: self.data_dir(),
            chat_id: self.chat_id.clone(),
            llm,
        };

        let history = self.llm_messages.clone();
        let transcript = self.messages.clone();
        let todos = self.todos.clone();
        let msg_tx = self.internal_msg_tx.clone();

        tokio::spawn(async move {
            let outcome =
                run_root_turn(ctx, "base3", history, transcript, todos, prompt).await;
            let _ = msg_tx.send(InternalMsg::TurnFinished(outcome));
        });
    }

    async fn run_bash(&mut self, command: &str) {
        let user_msg = make_user_message(format!("!{command}"), Vec::new());
        self.messages.push(user_msg.clone());
        self.emit(ServerEvent::MessageAdded { message: user_msg });

        let ai_id = format!("bash-{}", Uuid::new_v4());
        let call_id = format!("tc-{}", Uuid::new_v4());
        let input = json!({ "command": command });
        let mut ai_msg = ChatMessage {
            id: ai_id.clone(),
            variant: ChatVariant::Ai,
            content: String::new(),
            blocks: vec![ContentBlock::Tool {
                tool_call_id: call_id.clone(),
                tool_name: "run_terminal_command".to_string(),
                input: input.clone(),
                output: None,
                agent_id: None,
                is_collapsed: false,
            }],
            timestamp: chrono::Utc::now().to_rfc3339(),
            parent_id: None,
            agent: None,
            is_completion: false,
            is_complete: false,
            credits: None,
            user_error: None,
            attachments: Vec::new(),
            followups: Vec::new(),
        };
        self.emit(ServerEvent::MessageAdded {
            message: ai_msg.clone(),
        });

        let mut exec = self.tool_executor.clone();
        exec.extra_scrub_secrets = self.active_byok_secrets();
        let output = match exec.execute("run_terminal_command", input.clone()).await {
            Ok(val) => {
                let stdout = val.get("stdout").and_then(|v| v.as_str()).unwrap_or("");
                let stderr = val.get("stderr").and_then(|v| v.as_str()).unwrap_or("");
                let code = val.get("exitCode").and_then(|v| v.as_i64()).unwrap_or(-1);
                let mut combined = String::new();
                if !stdout.is_empty() {
                    combined.push_str(stdout);
                }
                if !stderr.is_empty() {
                    if !combined.is_empty() {
                        combined.push('\n');
                    }
                    combined.push_str(stderr);
                }
                if code != 0 {
                    combined.push_str(&format!("\n[exit code {code}]"));
                }
                if combined.is_empty() {
                    "(no output)".to_string()
                } else {
                    combined
                }
            }
            Err(err) => format!("Error: {err}"),
        };

        let done_block = ContentBlock::Tool {
            tool_call_id: call_id,
            tool_name: "run_terminal_command".to_string(),
            input,
            output: Some(output),
            agent_id: None,
            is_collapsed: false,
        };
        ai_msg.blocks = vec![done_block.clone()];
        ai_msg.is_complete = true;
        self.messages.push(ai_msg);
        let _ = save_chat(&self.data_dir(), &self.chat_id, self.chat_title.as_deref(), &self.messages);

        self.emit(ServerEvent::BlockUpserted {
            message_id: ai_id.clone(),
            block_index: Some(0),
            block: done_block,
            parent_agent_id: None,
        });
        self.emit(ServerEvent::MessageCompleted {
            message_id: ai_id,
            is_complete: true,
            credits: None,
            error: None,
        });
    }

    async fn handle_slash_command(&mut self, input: &str) {
        let Some(parsed) = parse_slash_command(input) else {
            return;
        };

        if let Some(prompt) = expand_prompt_command(&parsed, &self.skills) {
            self.start_agent_turn(prompt, Vec::new()).await;
            return;
        }

        match parsed.command.as_str() {
            "help" => self.emit(ServerEvent::UiSignal {
                open_panel: Some(UiPanel::Help),
                toast: None,
                clipboard_text: None,
            }),
            "diagnostics" => {
                self.emit_diagnostics().await;
                self.emit(ServerEvent::UiSignal {
                    open_panel: Some(UiPanel::Diagnostics),
                    toast: None,
                    clipboard_text: None,
                });
            }
            "review" => {
                self.emit_review_diff().await;
                self.emit(ServerEvent::UiSignal {
                    open_panel: Some(UiPanel::Review),
                    toast: None,
                    clipboard_text: None,
                });
            }
            "compact" => {
                let (next, report) =
                    compact_messages(&self.llm_messages, DEFAULT_COMPACT_THRESHOLD_TOKENS / 4);
                self.llm_messages = next;
                self.emit(ServerEvent::UiSignal {
                    open_panel: None,
                    toast: Some(report),
                    clipboard_text: None,
                });
            }
            "queue" => {
                self.emit_queue();
                self.emit(ServerEvent::UiSignal {
                    open_panel: Some(UiPanel::Queue),
                    toast: None,
                    clipboard_text: None,
                });
            }
            "todo" => {
                self.emit(ServerEvent::TodoUpdated {
                    items: self.todos.clone(),
                });
                self.emit(ServerEvent::UiSignal {
                    open_panel: Some(UiPanel::Todo),
                    toast: None,
                    clipboard_text: None,
                });
            }
            "new" => self.new_chat(),
            "history" => {
                self.emit(ServerEvent::HistoryList {
                    entries: list_history(&self.data_dir(), 200),
                });
                self.emit(ServerEvent::UiSignal {
                    open_panel: Some(UiPanel::History),
                    toast: None,
                    clipboard_text: None,
                });
            }
            "copy" => {
                let md = format_conversation_markdown(&self.messages);
                self.emit(ServerEvent::UiSignal {
                    open_panel: None,
                    toast: Some("Conversation copied to clipboard".to_string()),
                    clipboard_text: Some(md),
                });
            }
            "export" => {
                let fmt = if parsed.args.eq_ignore_ascii_case("json") {
                    "json"
                } else {
                    "md"
                };
                self.export_conversation(fmt, None);
            }
            "feedback" => {
                if !parsed.args.is_empty() {
                    if let Some(cloud) = &self.cloud {
                        let tok = self.user.as_ref().and_then(|u| u.auth_token.as_deref());
                        let _ = cloud.submit_feedback(tok, &parsed.args, "general").await;
                    }
                    self.emit(ServerEvent::UiSignal {
                        open_panel: None,
                        toast: Some("Feedback sent".to_string()),
                        clipboard_text: None,
                    });
                } else {
                    self.emit(ServerEvent::UiSignal {
                        open_panel: Some(UiPanel::Feedback),
                        toast: None,
                        clipboard_text: None,
                    });
                }
            }
            "bash" => {
                if !parsed.args.is_empty() {
                    self.run_bash(&parsed.args).await;
                } else {
                    self.emit(ServerEvent::UiSignal {
                        open_panel: None,
                        toast: Some("Prefix command with `!` to run bash".to_string()),
                        clipboard_text: None,
                    });
                }
            }
            "byok" => {
                if !parsed.args.is_empty() {
                    self.handle_byok_command(&parsed.args);
                }
                self.emit_byok();
                self.emit(ServerEvent::UiSignal {
                    open_panel: Some(UiPanel::Byok),
                    toast: None,
                    clipboard_text: None,
                });
            }
            "model" => {
                self.emit_session();
                self.emit(ServerEvent::UiSignal {
                    open_panel: Some(UiPanel::Models),
                    toast: None,
                    clipboard_text: None,
                });
            }
            "reasoning" => {
                if !parsed.args.is_empty() {
                    self.settings.byok_reasoning_effort = Some(parsed.args.clone());
                    if let Some(model) = self.selected_model_id() {
                        if self.catalog_mode {
                            self.settings
                                .freebuff_catalog_reasoning_efforts
                                .insert(model, parsed.args.clone());
                        } else {
                            self.settings
                                .freebuff_reasoning_efforts
                                .insert(model, parsed.args.clone());
                        }
                    }
                    let _ = save_settings(&self.config_root, &self.settings);
                    self.emit_session();
                    self.emit(ServerEvent::UiSignal {
                        open_panel: None,
                        toast: Some(format!("Reasoning effort set to {}", parsed.args)),
                        clipboard_text: None,
                    });
                } else {
                    self.emit(ServerEvent::UiSignal {
                        open_panel: Some(UiPanel::Models),
                        toast: None,
                        clipboard_text: None,
                    });
                }
            }
            "deals" => {
                self.emit(ServerEvent::AdUpdated {
                    banner: None,
                    deals_text: Some("No active sponsored offers.".to_string()),
                });
            }
            "end-session" => {
                self.stop_heartbeat();
                if let (Some(cloud), Some(user)) = (&self.cloud, &self.user) {
                    if let Some(tok) = &user.auth_token {
                        let _ = cloud
                            .end_session(tok, user.id.as_deref(), self.instance_id.as_deref())
                            .await;
                    }
                }
                self.instance_id = None;
                self.slot_active = false;
                self.active_model = None;
                self.queue_position = None;
                self.session_status = Some("ended".to_string());
                self.emit_session();
            }
            "dashboard" => {
                self.emit(ServerEvent::UiSignal {
                    open_panel: None,
                    toast: Some("Dashboard: https://freebuff.com/dashboard".to_string()),
                    clipboard_text: None,
                });
            }
            "import" => {
                self.emit(ServerEvent::UiSignal {
                    open_panel: None,
                    toast: Some(format!(
                        "Loaded {} skills and MCP servers from project/.agents",
                        self.skills.len()
                    )),
                    clipboard_text: None,
                });
            }
            "logout" => {
                self.stop_heartbeat();
                let _ = clear_credentials(&self.config_root);
                self.user = None;
                self.instance_id = None;
                self.slot_active = false;
                self.active_model = None;
                self.queue_position = None;
                self.expires_at = None;
                self.admission_message = None;
                self.session_status = None;
                self.emit_auth();
                self.emit_session();
            }
            "exit" => {
                self.shutdown().await;
            }
            other => {
                self.emit(ServerEvent::UiSignal {
                    open_panel: None,
                    toast: Some(format!("Unknown slash command: /{other}")),
                    clipboard_text: None,
                });
            }
        }
    }

    fn handle_byok_command(&mut self, args: &str) {
        let tokens: Vec<&str> = args.split_whitespace().collect();
        let sub = tokens.first().copied().unwrap_or("list");
        match sub {
            "clear" | "off" => {
                self.settings.byok_connection = None;
                let _ = save_settings(&self.config_root, &self.settings);
                self.emit_byok();
            }
            "use" => {
                if let Some(target) = tokens.get(1) {
                    if let Some(conn) = self
                        .byok_list
                        .iter()
                        .find(|c| c.id == *target || c.name.eq_ignore_ascii_case(target))
                    {
                        self.settings.byok_connection = Some(StoredByokSelection {
                            id: conn.id.clone(),
                            revision: conn.revision as u32,
                            provider: Some(conn.provider.clone()),
                            model: Some(conn.model.clone()),
                        });
                        let _ = save_settings(&self.config_root, &self.settings);
                        self.emit_byok();
                    }
                }
            }
            "effort" => {
                self.settings.byok_reasoning_effort = tokens.get(1).map(|s| (*s).to_string());
                let _ = save_settings(&self.config_root, &self.settings);
                self.emit_byok();
            }
            "rm" | "remove" => {
                if let Some(target) = tokens.get(1) {
                    self.byok_list.retain(|c| c.id != *target);
                    let _ = save_connections(&self.byok_root, &self.byok_list);
                    if self
                        .settings
                        .byok_connection
                        .as_ref()
                        .map(|s| s.id == *target)
                        .unwrap_or(false)
                    {
                        self.settings.byok_connection = None;
                        let _ = save_settings(&self.config_root, &self.settings);
                    }
                    self.emit_byok();
                }
            }
            "add" => {
                // /byok add <openrouter|openai-compatible> <model> env:<VAR_NAME> [baseUrl]
                if tokens.len() < 4 {
                    self.emit(ServerEvent::Error {
                        message: "Usage: /byok add <openrouter|openai-compatible> <model> env:<VAR_NAME> [baseUrl]".to_string(),
                    });
                    return;
                }
                let provider = tokens[1].to_string();
                let model = tokens[2].to_string();
                let cred_ref = tokens[3].to_string();
                if let Err(err) = validate_env_ref(&cred_ref) {
                    self.emit(ServerEvent::Error { message: err });
                    return;
                }
                let base_url = tokens.get(4).map(|s| (*s).to_string());
                let now = chrono::Utc::now().to_rfc3339();
                let conn = ByokConnection {
                    id: Uuid::new_v4().to_string(),
                    revision: 1,
                    name: format!("{provider}:{model}"),
                    provider,
                    model,
                    base_url,
                    context_window: None,
                    max_output_tokens: None,
                    credential_ref: cred_ref,
                    created_at: now.clone(),
                    updated_at: now,
                };
                self.settings.byok_connection = Some(StoredByokSelection {
                    id: conn.id.clone(),
                    revision: conn.revision as u32,
                    provider: Some(conn.provider.clone()),
                    model: Some(conn.model.clone()),
                });
                self.byok_list.push(conn);
                let _ = save_connections(&self.byok_root, &self.byok_list);
                let _ = save_settings(&self.config_root, &self.settings);
                self.emit_byok();
            }
            _ => self.emit_byok(),
        }
    }

    fn stop_run(&mut self) {
        if let Some(cancel) = self.active_cancel.take() {
            let _ = cancel.send(true);
        }
        self.is_running.store(false, Ordering::SeqCst);
        self.emit(ServerEvent::StreamStatusChanged {
            status: StreamStatus::Idle,
            is_retrying: false,
            is_capacity_wait: false,
            active_subagents: Vec::new(),
        });
    }

    fn new_chat(&mut self) {
        self.stop_run();
        self.chat_id = format!("chat-{}", Uuid::new_v4());
        self.chat_title = None;
        self.messages.clear();
        self.llm_messages.clear();
        self.todos.clear();
        self.emit(ServerEvent::MessagesSnapshot {
            chat_id: self.chat_id.clone(),
            title: None,
            messages: Vec::new(),
        });
        self.emit(ServerEvent::TodoUpdated { items: Vec::new() });
    }

    fn restore_chat(&mut self, data_dir: &Path, chat_id: &str) -> Result<(), String> {
        let (msgs, title) = load_chat(data_dir, chat_id)?;
        self.chat_id = chat_id.to_string();
        self.chat_title = title;
        self.llm_messages = msgs
            .iter()
            .filter(|m| !m.content.is_empty())
            .map(|m| match m.variant {
                ChatVariant::User => LlmMessage::user(m.content.clone()),
                _ => LlmMessage::assistant_text(m.content.clone()),
            })
            .collect();
        self.messages = msgs;
        Ok(())
    }

    async fn emit_review_diff(&self) {
        let status_out = Command::new("git")
            .args(["status", "--porcelain"])
            .current_dir(&self.cwd)
            .output()
            .await
            .ok();
        let numstat_out = Command::new("git")
            .args(["diff", "--numstat"])
            .current_dir(&self.cwd)
            .output()
            .await
            .ok();
        let diff_out = Command::new("git")
            .args(["diff"])
            .current_dir(&self.cwd)
            .output()
            .await
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default();

        let mut stats: HashMap<String, (usize, usize)> = HashMap::new();
        if let Some(ns) = numstat_out {
            let text = String::from_utf8_lossy(&ns.stdout);
            for line in text.lines() {
                let parts: Vec<&str> = line.split('\t').collect();
                if parts.len() >= 3 {
                    let add = parts[0].parse::<usize>().unwrap_or(0);
                    let del = parts[1].parse::<usize>().unwrap_or(0);
                    stats.insert(parts[2].to_string(), (add, del));
                }
            }
        }

        let mut files = Vec::new();
        if let Some(st) = status_out {
            let text = String::from_utf8_lossy(&st.stdout);
            for line in text.lines() {
                if line.len() < 4 {
                    continue;
                }
                let (Some(raw_code), Some(raw_path)) = (line.get(..2), line.get(3..)) else {
                    continue;
                };
                let code = raw_code.trim();
                let status = if code == "??" { "??" } else { code }.to_string();
                let path = raw_path.trim().to_string();
                let (additions, deletions) = stats.get(&path).copied().unwrap_or((0, 0));
                files.push(DiffFile {
                    path,
                    status,
                    additions,
                    deletions,
                });
            }
        }

        self.emit(ServerEvent::ReviewDiff {
            files,
            raw_diff: diff_out,
        });
    }

    async fn emit_diagnostics(&self) {
        let mcp_summary = self.mcp.lock().await.status_summary();
        let mode = if self.cfg.llm_endpoint_override.is_some() {
            "custom/mock override"
        } else if self.selected_byok().is_some() {
            "BYOK direct"
        } else if self.user.is_some() {
            "Freebuff Cloud (signed)"
        } else {
            "offline (not signed in)"
        };
        let api_host = self
            .cloud
            .as_ref()
            .map(|c| c.base_url().to_string())
            .unwrap_or_else(|| "unavailable".to_string());
        let user_email = self
            .user
            .as_ref()
            .map(|u| u.email.as_str())
            .unwrap_or("none");
        let sess_status = self.session_status.as_deref().unwrap_or("none");
        let inst_id = self.instance_id.as_deref().unwrap_or("none");
        let cat_label = if self.catalog_mode {
            "live catalog"
        } else {
            "fallback"
        };
        let git_root = find_git_root(&self.cwd).await.unwrap_or_else(|| "none".into());
        let text = format!(
            "Freebuff Pure Rust runtime process diagnostics:\n\
             - PID: {}\n\
             - Runtime Backend: PURE RUST (zero Bun process)\n\
             - Tokio I/O workers: {}\n\
             - Low-CPU Mode: {}\n\
             - Inference Mode: {mode}\n\
             - Cloud API Host: {api_host}\n\
             - Signed-in User: {user_email}\n\
             - Catalog Mode: {cat_label} ({} models)\n\
             - Session Status: {sess_status} (slot_active={})\n\
             - Instance ID: {inst_id}\n\
             - Codemap cache entries: {}\n\
             - MCP servers: {mcp_summary}\n\
             - Loaded skills: {}\n\
             - CWD: {}\n\
             - Git root: {git_root}",
            std::process::id(),
            self.cfg.max_io_threads.clamp(1, 2),
            self.cfg.low_cpu,
            self.models.len(),
            self.slot_active,
            self.tool_executor.codemap_cache.len(),
            self.skills.len(),
            self.cwd.display(),
        );
        self.emit(ServerEvent::Diagnostics { text });
    }

    fn export_conversation(&self, format: &str, out_path: Option<&str>) {
        let ext = if format == "json" { "json" } else { "md" };
        let target = if let Some(p) = out_path {
            self.cwd.join(p)
        } else {
            let ts = chrono::Utc::now().timestamp();
            self.cwd.join(format!("freebuff-chat-{ts}.{ext}"))
        };
        let payload = if ext == "json" {
            serde_json::to_string_pretty(&self.messages).unwrap_or_else(|_| "[]".to_string())
        } else {
            format_conversation_markdown(&self.messages)
        };
        match std::fs::write(&target, payload) {
            Ok(()) => self.emit(ServerEvent::UiSignal {
                open_panel: None,
                toast: Some(format!("Exported conversation to {}", target.display())),
                clipboard_text: None,
            }),
            Err(e) => self.emit(ServerEvent::Error {
                message: format!("Export failed: {e}"),
            }),
        }
    }

    async fn shutdown(&mut self) {
        self.stop_run();
        self.stop_heartbeat();
        if let Some(cancel) = self.login_cancel.take() {
            let _ = cancel.send(true);
        }
        self.mcp.lock().await.shutdown().await;
        if !self.messages.is_empty() {
            let _ = save_chat(
                &self.data_dir(),
                &self.chat_id,
                self.chat_title.as_deref(),
                &self.messages,
            );
        }
        let _ = &self.signer;
    }
}

async fn find_git_root(cwd: &Path) -> Option<String> {
    let out = Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .current_dir(cwd)
        .output()
        .await
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

fn format_prompt_with_attachments(prompt: &str, attachments: &[PendingAttachment]) -> String {
    if attachments.is_empty() {
        return prompt.to_string();
    }
    let mut blocks = Vec::new();
    for att in attachments {
        match att {
            PendingAttachment::File {
                path,
                is_directory: false,
                content,
                ..
            } if !content.is_empty() => {
                blocks.push(format!("<attached_file path=\"{path}\">\n{content}\n</attached_file>"));
            }
            PendingAttachment::File {
                path,
                is_directory: true,
                ..
            } => {
                blocks.push(format!("<attached_directory path=\"{path}\" />"));
            }
            PendingAttachment::Text { content, .. } if !content.is_empty() => {
                blocks.push(format!("<attached_text>\n{content}\n</attached_text>"));
            }
            PendingAttachment::Image { path, filename, .. } => {
                blocks.push(format!(
                    "<attached_image path=\"{path}\" name=\"{filename}\" />"
                ));
            }
            _ => {}
        }
    }
    if blocks.is_empty() {
        prompt.to_string()
    } else {
        format!("{prompt}\n\n{}", blocks.join("\n\n"))
    }
}

fn format_conversation_markdown(messages: &[ChatMessage]) -> String {
    messages
        .iter()
        .map(|m| {
            let role = match m.variant {
                ChatVariant::User => "USER",
                ChatVariant::Ai => "AI",
                ChatVariant::Agent => "AGENT",
                ChatVariant::Error => "ERROR",
            };
            format!("## {role}\n\n{}\n", m.content)
        })
        .collect::<Vec<_>>()
        .join("\n---\n\n")
}

fn make_user_message(content: String, attachments: Vec<PendingAttachment>) -> ChatMessage {
    ChatMessage {
        id: format!("user-{}", Uuid::new_v4()),
        variant: ChatVariant::User,
        content,
        blocks: Vec::new(),
        timestamp: chrono::Utc::now().to_rfc3339(),
        parent_id: None,
        agent: None,
        is_completion: false,
        is_complete: true,
        credits: None,
        user_error: None,
        attachments,
        followups: Vec::new(),
    }
}

fn make_error_message(message: String) -> ChatMessage {
    ChatMessage {
        id: format!("err-{}", Uuid::new_v4()),
        variant: ChatVariant::Error,
        content: message.clone(),
        blocks: Vec::new(),
        timestamp: chrono::Utc::now().to_rfc3339(),
        parent_id: None,
        agent: None,
        is_completion: false,
        is_complete: true,
        credits: None,
        user_error: Some(message),
        attachments: Vec::new(),
        followups: Vec::new(),
    }
}
