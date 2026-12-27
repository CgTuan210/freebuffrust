pub mod chat;
pub mod composer;
pub mod login;
pub mod markdown_view;
pub mod panels;
pub mod project_picker;
pub mod sidebar;

use freebuff_protocol::{AskUserAnswer, PendingAttachment, UiPanel};

use crate::theme::ThemePreset;

/// UI events emitted by pure view functions and executed by `FreebuffApp`.
#[derive(Debug, Clone)]
pub enum UiAction {
    SelectProject(String),
    StartLogin,
    CancelLogin,
    Logout,
    OpenLoginScreen,
    CloseLoginScreen,
    LoginWithToken(String),
    OpenByokSetup,
    RefreshSession,
    SelectModel(String),
    SetReasoningEffort {
        model: String,
        effort: Option<String>,
    },
    ConfirmAdmission,
    EndSession,
    SendMessage {
        content: String,
        attachments: Vec<PendingAttachment>,
    },
    RunSlashCommand(String),
    RunBash(String),
    StopRun,
    RespondAskUser {
        tool_call_id: String,
        answers: Vec<AskUserAnswer>,
        skipped: bool,
    },
    ListHistory,
    ResumeChat(String),
    DeleteChat(String),
    NewChat,
    QueueAdd(String),
    QueueEdit {
        id: String,
        content: String,
    },
    QueueRemove(String),
    QueueMove {
        id: String,
        to_index: usize,
    },
    QueueTogglePause,
    QueueClear,
    GetByokStatus,
    RunByokCommand(String),
    GetReviewDiff,
    GetDiagnostics,
    AdAction {
        action: String,
        target: Option<String>,
    },
    ExportConversation {
        format: String,
    },
    OpenPanel(Option<UiPanel>),
    ToggleSidebar,
    SetThemePreset(ThemePreset),
    ToggleLowCpu,
    CopyText(String),
    OpenUrl(String),
    ToggleCollapse {
        key: String,
        default: bool,
    },
    RemoveAttachment(usize),
    ShowToast(String),
    JumpToBottom,
}
