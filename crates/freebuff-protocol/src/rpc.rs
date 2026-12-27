use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::types::*;

/// Top-level message sent from the Rust Desktop client to the headless bridge over stdin (NDJSON).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RpcRequest {
    pub id: String,
    #[serde(flatten)]
    pub payload: ClientCommand,
}

/// Top-level message sent from the headless bridge to the Rust Desktop client over stdout (NDJSON).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RpcMessage {
    Response {
        id: String,
        ok: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        result: Option<Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    Event {
        event: Box<ServerEvent>,
    },
    ToolRequest {
        id: String,
        tool_name: String,
        #[serde(default)]
        input: Value,
    },
}

/// Commands accepted by the headless Freebuff runtime bridge.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum ClientCommand {
    Initialize {
        #[serde(default)]
        cwd: Option<String>,
        #[serde(default)]
        continue_chat: bool,
        #[serde(default)]
        continue_chat_id: Option<String>,
    },
    SelectProject {
        path: String,
    },
    StartLogin,
    CancelLogin,
    LoginWithToken {
        token: String,
    },
    Logout,
    RefreshSession,
    SelectModel {
        model: String,
    },
    SetReasoningEffort {
        model: String,
        effort: Option<String>,
    },
    ConfirmAdmission,
    EndSession,
    SendMessage {
        content: String,
        #[serde(default)]
        attachments: Vec<PendingAttachment>,
    },
    RunSlashCommand {
        input: String,
    },
    RunBash {
        command: String,
    },
    StopRun,
    RespondAskUser {
        tool_call_id: String,
        answers: Vec<AskUserAnswer>,
        #[serde(default)]
        skipped: bool,
    },
    ListHistory,
    ResumeChat {
        chat_id: String,
    },
    DeleteChat {
        chat_id: String,
    },
    NewChat,
    QueueAdd {
        content: String,
    },
    QueueEdit {
        id: String,
        content: String,
    },
    QueueRemove {
        id: String,
    },
    QueueMove {
        id: String,
        to_index: usize,
    },
    QueueTogglePause,
    QueueClear,
    GetByokStatus,
    RunByokCommand {
        args: String,
    },
    GetReviewDiff,
    GetDiagnostics,
    AdAction {
        action: String,
        #[serde(default)]
        target: Option<String>,
    },
    ExportConversation {
        format: String,
        #[serde(default)]
        path: Option<String>,
    },
    ToolResponse {
        id: String,
        ok: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        result: Option<Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    Shutdown,
}

/// Events pushed by the headless Freebuff runtime bridge to the Rust Desktop client.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum ServerEvent {
    Ready(ReadyPayload),
    AuthUpdated(AuthStatePayload),
    SessionUpdated(SessionStatePayload),
    MessagesSnapshot {
        chat_id: String,
        #[serde(default)]
        title: Option<String>,
        messages: Vec<ChatMessage>,
    },
    MessageAdded {
        message: ChatMessage,
    },
    StreamDelta {
        message_id: String,
        kind: DeltaKind,
        text: String,
        #[serde(default)]
        agent_id: Option<String>,
    },
    BlockUpserted {
        message_id: String,
        #[serde(default)]
        block_index: Option<usize>,
        block: ContentBlock,
        #[serde(default)]
        parent_agent_id: Option<String>,
    },
    MessageCompleted {
        message_id: String,
        is_complete: bool,
        #[serde(default)]
        credits: Option<f64>,
        #[serde(default)]
        error: Option<String>,
    },
    StreamStatusChanged {
        status: StreamStatus,
        #[serde(default)]
        is_retrying: bool,
        #[serde(default)]
        is_capacity_wait: bool,
        #[serde(default)]
        active_subagents: Vec<String>,
    },
    AskUserRequested {
        tool_call_id: String,
        questions: Vec<AskUserQuestion>,
    },
    AskUserCleared,
    QueueUpdated {
        items: Vec<QueuedMessage>,
        paused: bool,
    },
    TodoUpdated {
        items: Vec<TodoItem>,
    },
    HistoryList {
        entries: Vec<ChatHistoryEntry>,
    },
    ReviewDiff {
        files: Vec<DiffFile>,
        raw_diff: String,
    },
    ByokUpdated {
        #[serde(default)]
        selected: Option<ByokSelection>,
        summary: String,
    },
    AdUpdated {
        #[serde(default)]
        banner: Option<AdBanner>,
        #[serde(default)]
        deals_text: Option<String>,
    },
    UiSignal {
        #[serde(default)]
        open_panel: Option<UiPanel>,
        #[serde(default)]
        toast: Option<String>,
        #[serde(default)]
        clipboard_text: Option<String>,
    },
    Diagnostics {
        text: String,
    },
    Error {
        message: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReadyPayload {
    pub cwd: String,
    #[serde(default)]
    pub git_root: Option<String>,
    pub show_project_picker: bool,
    #[serde(default)]
    pub recent_projects: Vec<RecentProject>,
    pub authenticated: bool,
    #[serde(default)]
    pub user: Option<UserInfo>,
    #[serde(default)]
    pub byok: Option<ByokSelection>,
    #[serde(default)]
    pub slash_commands: Vec<SlashCommandInfo>,
    #[serde(default)]
    pub skills: Vec<SkillInfo>,
    #[serde(default)]
    pub agents: Vec<AgentSummary>,
    #[serde(default)]
    pub theme_preset: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AuthStatePayload {
    pub authenticated: bool,
    #[serde(default)]
    pub user: Option<UserInfo>,
    #[serde(default)]
    pub login_url: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SessionStatePayload {
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub active_model: Option<String>,
    #[serde(default)]
    pub selected_model: Option<String>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub expires_at: Option<String>,
    #[serde(default)]
    pub queue_position: Option<u32>,
    #[serde(default)]
    pub refund: Option<f64>,
    #[serde(default)]
    pub catalog_mode: bool,
    #[serde(default)]
    pub models: Vec<ModelCatalogEntry>,
    #[serde(default)]
    pub admission_phase: Option<String>,
    #[serde(default)]
    pub admission_message: Option<String>,
    #[serde(default)]
    pub admission_choose_model: bool,
    #[serde(default)]
    pub failure_message: Option<String>,
    #[serde(default)]
    pub slot_active: bool,
}
