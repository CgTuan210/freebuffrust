use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DeltaKind {
    Text,
    Reasoning,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum StreamStatus {
    #[default]
    Idle,
    Waiting,
    Streaming,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UiPanel {
    History,
    Review,
    Queue,
    Todo,
    Models,
    Byok,
    Feedback,
    Diagnostics,
    Help,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RecentProject {
    pub path: String,
    pub last_opened: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UserInfo {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub name: String,
    pub email: String,
    #[serde(default)]
    pub credits: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ByokSelection {
    pub id: String,
    pub revision: u64,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SlashCommandInfo {
    pub id: String,
    pub label: String,
    pub description: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub is_skill: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SkillInfo {
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentSummary {
    pub id: String,
    pub display_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModelCatalogEntry {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub reasoning_efforts: Vec<String>,
    #[serde(default)]
    pub default_reasoning_effort: Option<String>,
    #[serde(default)]
    pub free: bool,
    #[serde(default)]
    pub available: bool,
    #[serde(default)]
    pub price_label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct QueuedMessage {
    pub id: String,
    pub content: String,
    #[serde(default)]
    pub attachment_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TodoItem {
    pub task: String,
    #[serde(default)]
    pub completed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ChatHistoryEntry {
    pub chat_id: String,
    #[serde(default)]
    pub title: Option<String>,
    pub last_prompt: String,
    pub timestamp_ms: i64,
    pub message_count: usize,
    #[serde(default)]
    pub unreadable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DiffFile {
    pub path: String,
    pub status: String,
    #[serde(default)]
    pub additions: usize,
    #[serde(default)]
    pub deletions: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AdBanner {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub cta_label: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PendingAttachment {
    Image {
        path: String,
        filename: String,
        #[serde(default)]
        size: Option<u64>,
    },
    Text {
        id: String,
        content: String,
        preview: String,
        char_count: usize,
    },
    File {
        id: String,
        path: String,
        filename: String,
        is_directory: bool,
        #[serde(default)]
        content: String,
        #[serde(default)]
        note: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AskUserOption {
    pub label: String,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AskUserQuestion {
    pub question: String,
    #[serde(default)]
    pub header: Option<String>,
    #[serde(default)]
    pub options: Vec<AskUserOption>,
    #[serde(default)]
    pub multi_select: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AskUserAnswer {
    pub question_index: usize,
    #[serde(default)]
    pub selected_option: Option<String>,
    #[serde(default)]
    pub selected_options: Option<Vec<String>>,
    #[serde(default)]
    pub other_text: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChatVariant {
    Ai,
    User,
    Agent,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentMessageMeta {
    pub agent_name: String,
    pub agent_type: String,
    #[serde(default)]
    pub response_count: usize,
    #[serde(default)]
    pub sub_agent_count: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ChatMessage {
    pub id: String,
    pub variant: ChatVariant,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub blocks: Vec<ContentBlock>,
    #[serde(default)]
    pub timestamp: String,
    #[serde(default)]
    pub parent_id: Option<String>,
    #[serde(default)]
    pub agent: Option<AgentMessageMeta>,
    #[serde(default)]
    pub is_completion: bool,
    #[serde(default)]
    pub is_complete: bool,
    #[serde(default)]
    pub credits: Option<f64>,
    #[serde(default)]
    pub user_error: Option<String>,
    #[serde(default)]
    pub attachments: Vec<PendingAttachment>,
    #[serde(default)]
    pub followups: Vec<SuggestedFollowup>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SuggestedFollowup {
    pub prompt: String,
    #[serde(default)]
    pub label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentListItem {
    pub id: String,
    pub display_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum ContentBlock {
    Text {
        content: String,
        #[serde(default)]
        text_type: Option<String>,
        #[serde(default)]
        status: Option<String>,
        #[serde(default)]
        is_collapsed: bool,
        #[serde(default)]
        thinking_id: Option<String>,
    },
    Tool {
        tool_call_id: String,
        tool_name: String,
        #[serde(default)]
        input: Value,
        #[serde(default)]
        output: Option<String>,
        #[serde(default)]
        agent_id: Option<String>,
        #[serde(default)]
        is_collapsed: bool,
    },
    ToolInput {
        input_id: String,
        tool_name: String,
        text: String,
        #[serde(default)]
        agent_id: Option<String>,
    },
    Agent {
        agent_id: String,
        agent_name: String,
        agent_type: String,
        #[serde(default)]
        content: String,
        #[serde(default)]
        status: String,
        #[serde(default)]
        blocks: Vec<ContentBlock>,
        #[serde(default)]
        initial_prompt: Option<String>,
        #[serde(default)]
        is_collapsed: bool,
    },
    AgentList {
        id: String,
        #[serde(default)]
        agents: Vec<AgentListItem>,
        #[serde(default)]
        agents_dir: String,
        #[serde(default)]
        is_collapsed: bool,
    },
    ModeDivider {
        mode: String,
    },
    Plan {
        content: String,
    },
    AskUser {
        tool_call_id: String,
        #[serde(default)]
        questions: Vec<AskUserQuestion>,
        #[serde(default)]
        answers: Vec<AskUserAnswer>,
        #[serde(default)]
        skipped: bool,
    },
    Image {
        #[serde(default)]
        filename: Option<String>,
        #[serde(default)]
        media_type: String,
        #[serde(default)]
        size: Option<u64>,
        #[serde(default)]
        width: Option<u32>,
        #[serde(default)]
        height: Option<u32>,
        #[serde(default)]
        is_collapsed: bool,
    },
    SponsoredProposal {
        target: String,
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        summary: Option<String>,
        #[serde(default)]
        state: Option<String>,
        #[serde(default)]
        answered: bool,
        #[serde(default)]
        busy: bool,
    },
    #[serde(other)]
    Unknown,
}
