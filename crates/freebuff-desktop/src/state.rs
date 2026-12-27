use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use freebuff_markdown::CacheStats;
use freebuff_markdown::MdBlock;
use freebuff_protocol::{
    AdBanner, AgentSummary, AskUserAnswer, AskUserQuestion, ByokSelection, ChatHistoryEntry,
    ChatMessage, ContentBlock, DeltaKind, DiffFile, ModelCatalogEntry, PendingAttachment,
    QueuedMessage, RecentProject, ServerEvent, SkillInfo, SlashCommandInfo, StreamStatus, TodoItem,
    UiPanel, UserInfo,
};

use crate::theme::{LowCpuSettings, ThemePreset};

#[derive(Debug, Clone)]
pub struct ActiveAskUser {
    pub tool_call_id: String,
    pub questions: Vec<AskUserQuestion>,
    /// Single-select index per question (`None` if unanswered).
    pub single_selected: Vec<Option<usize>>,
    /// Multi-select set per question.
    pub multi_selected: Vec<HashSet<usize>>,
    /// Custom "Other" text per question.
    pub other_text: Vec<String>,
}

impl ActiveAskUser {
    pub fn new(tool_call_id: String, questions: Vec<AskUserQuestion>) -> Self {
        let count = questions.len();
        Self {
            tool_call_id,
            questions,
            single_selected: vec![None; count],
            multi_selected: vec![HashSet::new(); count],
            other_text: vec![String::new(); count],
        }
    }

    pub fn build_answers(&self) -> Vec<AskUserAnswer> {
        let mut answers = Vec::with_capacity(self.questions.len());
        for (idx, q) in self.questions.iter().enumerate() {
            let other = self.other_text.get(idx).map(|s| s.trim().to_string());
            let other_opt = other.filter(|s| !s.is_empty());
            if q.multi_select {
                let mut selected_options = Vec::new();
                if let Some(set) = self.multi_selected.get(idx) {
                    let mut indices: Vec<usize> = set.iter().copied().collect();
                    indices.sort_unstable();
                    for opt_idx in indices {
                        if let Some(opt) = q.options.get(opt_idx) {
                            selected_options.push(opt.label.clone());
                        }
                    }
                }
                answers.push(AskUserAnswer {
                    question_index: idx,
                    selected_option: None,
                    selected_options: Some(selected_options),
                    other_text: other_opt,
                });
            } else {
                let selected_option = self
                    .single_selected
                    .get(idx)
                    .and_then(|s| *s)
                    .and_then(|opt_idx| q.options.get(opt_idx))
                    .map(|o| o.label.clone());
                answers.push(AskUserAnswer {
                    question_index: idx,
                    selected_option,
                    selected_options: None,
                    other_text: other_opt,
                });
            }
        }
        answers
    }
}

#[derive(Debug, Clone)]
pub struct DirEntryItem {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
}

#[derive(Debug)]
pub struct AppState {
    // Bridge / Runtime status
    pub bridge_connected: bool,
    pub bridge_error: Option<String>,
    pub initialized: bool,
    pub backend_label: String,

    // Project & picker
    pub cwd: String,
    pub git_root: Option<String>,
    pub show_project_picker: bool,
    pub recent_projects: Vec<RecentProject>,
    pub dir_browser_path: PathBuf,
    pub dir_browser_input: String,
    pub dir_browser_entries: Vec<DirEntryItem>,
    pub dir_browser_error: Option<String>,

    // Auth
    pub authenticated: bool,
    pub user: Option<UserInfo>,
    pub login_url: Option<String>,
    pub login_status: Option<String>,
    pub login_error: Option<String>,
    pub show_login_screen: bool,
    pub login_dismissed: bool,
    pub login_tab: usize,
    pub login_token_input: String,
    pub byok_quick_provider: String,
    pub byok_quick_model: String,
    pub byok_quick_env_var: String,
    pub byok_quick_base_url: String,

    // Session & Model catalog
    pub session_status: Option<String>,
    pub active_model: Option<String>,
    pub selected_model: Option<String>,
    pub reasoning_effort: Option<String>,
    pub expires_at: Option<String>,
    pub queue_position: Option<u32>,
    pub refund: Option<f64>,
    pub catalog_mode: bool,
    pub models: Vec<ModelCatalogEntry>,
    pub admission_phase: Option<String>,
    pub admission_message: Option<String>,
    pub admission_choose_model: bool,
    pub session_failure: Option<String>,
    pub slot_active: bool,

    // Chat transcript
    pub chat_id: String,
    pub chat_title: Option<String>,
    pub messages: Vec<ChatMessage>,
    pub stream_status: StreamStatus,
    pub is_retrying: bool,
    pub is_capacity_wait: bool,
    pub active_subagents: Vec<String>,
    pub stick_to_bottom: bool,
    pub total_deltas_received: u64,
    pub collapsed_overrides: HashMap<String, bool>,

    // Markdown cache mirror (updated from background freebuff-md thread)
    pub md_blocks: HashMap<String, Arc<Vec<MdBlock>>>,
    pub md_stats: CacheStats,

    // Panels, overlays, interactive state
    pub ask_user: Option<ActiveAskUser>,
    pub queue_items: Vec<QueuedMessage>,
    pub queue_paused: bool,
    pub queue_new_input: String,
    pub queue_edit_id: Option<String>,
    pub queue_edit_text: String,
    pub todos: Vec<TodoItem>,
    pub history: Vec<ChatHistoryEntry>,
    pub history_filter: String,
    pub review_files: Vec<DiffFile>,
    pub review_raw_diff: String,
    pub review_selected_file: Option<String>,
    pub byok_selected: Option<ByokSelection>,
    pub byok_summary: String,
    pub byok_cmd_input: String,
    pub ad_banner: Option<AdBanner>,
    pub deals_text: Option<String>,
    pub diagnostics_text: String,
    pub feedback_text: String,
    pub active_panel: Option<UiPanel>,
    pub sidebar_open: bool,
    pub toast: Option<(String, Instant)>,

    // Composer & autocomplete
    pub input_text: String,
    pub bash_mode: bool,
    pub input_history: Vec<String>,
    pub history_cursor: Option<usize>,
    pub slash_commands: Vec<SlashCommandInfo>,
    pub skills: Vec<SkillInfo>,
    pub agents: Vec<AgentSummary>,
    pub pending_attachments: Vec<PendingAttachment>,
    pub autocomplete_index: usize,
    pub indexed_files: Vec<String>,
    pub file_index_loading: bool,

    // Preferences
    pub theme_preset: ThemePreset,
    pub low_cpu: LowCpuSettings,
}

impl Default for AppState {
    fn default() -> Self {
        let cwd = std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .display()
            .to_string();
        let initial_path = PathBuf::from(&cwd);
        let mut state = Self {
            bridge_connected: false,
            bridge_error: None,
            initialized: false,
            backend_label: "PURE RUST".to_string(),
            cwd: cwd.clone(),
            git_root: None,
            show_project_picker: false,
            recent_projects: Vec::new(),
            dir_browser_path: initial_path.clone(),
            dir_browser_input: cwd,
            dir_browser_entries: Vec::new(),
            dir_browser_error: None,
            authenticated: false,
            user: None,
            login_url: None,
            login_status: None,
            login_error: None,
            show_login_screen: false,
            login_dismissed: false,
            login_tab: 0,
            login_token_input: String::new(),
            byok_quick_provider: "openrouter".to_string(),
            byok_quick_model: "deepseek/deepseek-chat".to_string(),
            byok_quick_env_var: "OPENROUTER_API_KEY".to_string(),
            byok_quick_base_url: String::new(),
            session_status: None,
            active_model: None,
            selected_model: None,
            reasoning_effort: None,
            expires_at: None,
            queue_position: None,
            refund: None,
            catalog_mode: false,
            models: Vec::new(),
            admission_phase: None,
            admission_message: None,
            admission_choose_model: false,
            session_failure: None,
            slot_active: false,
            chat_id: String::new(),
            chat_title: None,
            messages: Vec::new(),
            stream_status: StreamStatus::Idle,
            is_retrying: false,
            is_capacity_wait: false,
            active_subagents: Vec::new(),
            stick_to_bottom: true,
            total_deltas_received: 0,
            collapsed_overrides: HashMap::new(),
            md_blocks: HashMap::new(),
            md_stats: CacheStats::default(),
            ask_user: None,
            queue_items: Vec::new(),
            queue_paused: false,
            queue_new_input: String::new(),
            queue_edit_id: None,
            queue_edit_text: String::new(),
            todos: Vec::new(),
            history: Vec::new(),
            history_filter: String::new(),
            review_files: Vec::new(),
            review_raw_diff: String::new(),
            review_selected_file: None,
            byok_selected: None,
            byok_summary: "Loading BYOK status...".to_string(),
            byok_cmd_input: String::new(),
            ad_banner: None,
            deals_text: None,
            diagnostics_text: String::new(),
            feedback_text: String::new(),
            active_panel: None,
            sidebar_open: true,
            toast: None,
            input_text: String::new(),
            bash_mode: false,
            input_history: Vec::new(),
            history_cursor: None,
            slash_commands: Vec::new(),
            skills: Vec::new(),
            agents: Vec::new(),
            pending_attachments: Vec::new(),
            autocomplete_index: 0,
            indexed_files: Vec::new(),
            file_index_loading: false,
            theme_preset: ThemePreset::Dark,
            low_cpu: LowCpuSettings::default(),
        };
        state.refresh_dir_browser(&initial_path);
        state
    }
}

impl AppState {
    pub fn show_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    pub fn active_toast(&self) -> Option<&str> {
        let (msg, at) = self.toast.as_ref()?;
        if at.elapsed().as_secs() < 5 {
            Some(msg.as_str())
        } else {
            None
        }
    }

    pub fn refresh_dir_browser(&mut self, dir: &Path) {
        self.dir_browser_path = dir.to_path_buf();
        self.dir_browser_input = dir.display().to_string();
        self.dir_browser_entries.clear();
        self.dir_browser_error = None;
        match std::fs::read_dir(dir) {
            Ok(read_dir) => {
                let mut entries: Vec<DirEntryItem> = read_dir
                    .flatten()
                    .filter_map(|e| {
                        let path = e.path();
                        let name = e.file_name().to_string_lossy().to_string();
                        if name.starts_with('.') {
                            return None;
                        }
                        let is_dir = path.is_dir();
                        if is_dir {
                            Some(DirEntryItem { name, path, is_dir })
                        } else {
                            None
                        }
                    })
                    .collect();
                entries.sort_by_key(|a| a.name.to_lowercase());
                self.dir_browser_entries = entries;
            }
            Err(err) => {
                self.dir_browser_error = Some(err.to_string());
            }
        }
    }

    pub fn push_input_history(&mut self, entry: &str) {
        let trimmed = entry.trim();
        if trimmed.is_empty() {
            return;
        }
        if self.input_history.last().map(|s| s.as_str()) != Some(trimmed) {
            self.input_history.push(trimmed.to_string());
            if self.input_history.len() > 200 {
                self.input_history.remove(0);
            }
        }
        self.history_cursor = None;
    }

    pub fn history_prev(&mut self) {
        if self.input_history.is_empty() {
            return;
        }
        let next = match self.history_cursor {
            None => self.input_history.len() - 1,
            Some(0) => 0,
            Some(i) => i - 1,
        };
        self.history_cursor = Some(next);
        self.input_text = self.input_history[next].clone();
    }

    pub fn history_next(&mut self) {
        let Some(cur) = self.history_cursor else {
            return;
        };
        if cur + 1 < self.input_history.len() {
            let next = cur + 1;
            self.history_cursor = Some(next);
            self.input_text = self.input_history[next].clone();
        } else {
            self.history_cursor = None;
            self.input_text.clear();
        }
    }

    pub fn active_slash_query(&self) -> Option<&str> {
        if self.bash_mode {
            return None;
        }
        let trimmed = self.input_text.trim_start();
        if !trimmed.starts_with('/') {
            return None;
        }
        let after = &trimmed[1..];
        if after.contains(char::is_whitespace) {
            return None;
        }
        Some(after)
    }

    pub fn filtered_slash_commands(&self) -> Vec<&SlashCommandInfo> {
        let Some(query) = self.active_slash_query() else {
            return Vec::new();
        };
        let q = query.to_ascii_lowercase();
        self.slash_commands
            .iter()
            .filter(|cmd| {
                q.is_empty()
                    || cmd.id.to_ascii_lowercase().contains(&q)
                    || cmd.label.to_ascii_lowercase().contains(&q)
                    || cmd.description.to_ascii_lowercase().contains(&q)
                    || cmd
                        .aliases
                        .iter()
                        .any(|a| a.to_ascii_lowercase().contains(&q))
            })
            .take(12)
            .collect()
    }

    pub fn apply_slash_completion(&mut self, cmd_id: &str) {
        self.input_text = format!("/{cmd_id} ");
        self.autocomplete_index = 0;
    }

    pub fn active_mention_query(&self) -> Option<&str> {
        if self.bash_mode {
            return None;
        }
        let token = self.input_text.split_whitespace().last()?;
        let query = token.strip_prefix('@')?;
        Some(query)
    }

    pub fn filtered_file_mentions(&self) -> Vec<&str> {
        let Some(query) = self.active_mention_query() else {
            return Vec::new();
        };
        let q = query.to_ascii_lowercase();
        self.indexed_files
            .iter()
            .map(|s| s.as_str())
            .filter(|path| q.is_empty() || path.to_ascii_lowercase().contains(&q))
            .take(12)
            .collect()
    }

    pub fn apply_file_mention(&mut self, file_path: &str) {
        if let Some(pos) = self.input_text.rfind('@') {
            self.input_text.truncate(pos);
        }
        self.input_text.push('@');
        self.input_text.push_str(file_path);
        self.input_text.push(' ');
        self.autocomplete_index = 0;
    }

    pub fn is_collapsed(&self, key: &str, default: bool) -> bool {
        self.collapsed_overrides.get(key).copied().unwrap_or(default)
    }

    pub fn toggle_collapsed(&mut self, key: String, default: bool) {
        let current = self.is_collapsed(&key, default);
        self.collapsed_overrides.insert(key, !current);
    }

    pub fn apply_event(&mut self, event: ServerEvent) {
        match event {
            ServerEvent::Ready(payload) => {
                self.bridge_connected = true;
                self.bridge_error = None;
                self.initialized = true;
                self.cwd = payload.cwd.clone();
                self.git_root = payload.git_root;
                self.show_project_picker = payload.show_project_picker;
                self.recent_projects = payload.recent_projects;
                self.authenticated = payload.authenticated;
                self.user = payload.user;
                self.byok_selected = payload.byok;
                self.slash_commands = payload.slash_commands;
                self.skills = payload.skills;
                self.agents = payload.agents;
                if let Some(preset) = payload.theme_preset {
                    self.theme_preset = ThemePreset::from_id(&preset);
                }
                self.show_login_screen = !self.show_project_picker
                    && !self.authenticated
                    && self.byok_selected.is_none()
                    && !self.login_dismissed;
                let p = PathBuf::from(&payload.cwd);
                self.refresh_dir_browser(&p);
            }
            ServerEvent::AuthUpdated(auth) => {
                self.authenticated = auth.authenticated;
                self.user = auth.user;
                self.login_url = auth.login_url;
                self.login_status = auth.status;
                self.login_error = auth.error;
                if self.authenticated {
                    self.show_login_screen = false;
                    self.login_dismissed = false;
                    self.login_token_input.clear();
                }
            }
            ServerEvent::SessionUpdated(s) => {
                self.session_status = s.status;
                self.active_model = s.active_model;
                self.selected_model = s.selected_model;
                self.reasoning_effort = s.reasoning_effort;
                self.expires_at = s.expires_at;
                self.queue_position = s.queue_position;
                self.refund = s.refund;
                self.catalog_mode = s.catalog_mode;
                self.models = s.models;
                self.admission_phase = s.admission_phase;
                self.admission_message = s.admission_message;
                self.admission_choose_model = s.admission_choose_model;
                self.session_failure = s.failure_message;
                self.slot_active = s.slot_active;
            }
            ServerEvent::MessagesSnapshot {
                chat_id,
                title,
                messages,
            } => {
                self.chat_id = chat_id;
                self.chat_title = title;
                self.messages = messages;
                self.md_blocks.clear();
                self.stick_to_bottom = true;
            }
            ServerEvent::MessageAdded { message } => {
                if !self.messages.iter().any(|m| m.id == message.id) {
                    self.messages.push(message);
                }
            }
            ServerEvent::StreamDelta {
                message_id,
                kind,
                text,
                agent_id,
            } => {
                self.total_deltas_received += 1;
                if let Some(msg) = self.messages.iter_mut().find(|m| m.id == message_id) {
                    append_delta(&mut msg.blocks, kind, &text, agent_id.as_deref());
                }
            }
            ServerEvent::BlockUpserted {
                message_id,
                block_index,
                block,
                parent_agent_id,
            } => {
                if let Some(msg) = self.messages.iter_mut().find(|m| m.id == message_id) {
                    upsert_block(
                        &mut msg.blocks,
                        block_index,
                        block,
                        parent_agent_id.as_deref(),
                    );
                }
            }
            ServerEvent::MessageCompleted {
                message_id,
                is_complete,
                credits,
                error,
            } => {
                if let Some(msg) = self.messages.iter_mut().find(|m| m.id == message_id) {
                    msg.is_complete = is_complete;
                    if credits.is_some() {
                        msg.credits = credits;
                    }
                    if error.is_some() {
                        msg.user_error = error;
                    }
                }
            }
            ServerEvent::StreamStatusChanged {
                status,
                is_retrying,
                is_capacity_wait,
                active_subagents,
            } => {
                self.stream_status = status;
                self.is_retrying = is_retrying;
                self.is_capacity_wait = is_capacity_wait;
                self.active_subagents = active_subagents;
            }
            ServerEvent::AskUserRequested {
                tool_call_id,
                questions,
            } => {
                self.ask_user = Some(ActiveAskUser::new(tool_call_id, questions));
            }
            ServerEvent::AskUserCleared => {
                self.ask_user = None;
            }
            ServerEvent::QueueUpdated { items, paused } => {
                self.queue_items = items;
                self.queue_paused = paused;
            }
            ServerEvent::TodoUpdated { items } => {
                self.todos = items;
            }
            ServerEvent::HistoryList { entries } => {
                self.history = entries;
            }
            ServerEvent::ReviewDiff { files, raw_diff } => {
                self.review_files = files;
                self.review_raw_diff = raw_diff;
                if self.review_selected_file.is_none() {
                    self.review_selected_file = self.review_files.first().map(|f| f.path.clone());
                }
            }
            ServerEvent::ByokUpdated { selected, summary } => {
                self.byok_selected = selected;
                self.byok_summary = summary;
            }
            ServerEvent::AdUpdated { banner, deals_text } => {
                self.ad_banner = banner;
                self.deals_text = deals_text;
            }
            ServerEvent::UiSignal {
                open_panel,
                toast,
                clipboard_text: _,
            } => {
                if let Some(panel) = open_panel {
                    self.active_panel = Some(panel);
                }
                if let Some(t) = toast {
                    self.show_toast(t);
                }
            }
            ServerEvent::Diagnostics { text } => {
                self.diagnostics_text = text;
            }
            ServerEvent::Error { message } => {
                self.show_toast(format!("Error: {message}"));
            }
        }
    }
}

fn append_delta(
    blocks: &mut Vec<ContentBlock>,
    kind: DeltaKind,
    text: &str,
    agent_id: Option<&str>,
) {
    if text.is_empty() {
        return;
    }
    if let Some(target_agent) = agent_id {
        if let Some(agent_blocks) = find_agent_blocks_mut(blocks, target_agent) {
            append_delta(agent_blocks, kind, text, None);
            return;
        }
    }

    let want_reasoning = kind == DeltaKind::Reasoning;
    if let Some(ContentBlock::Text {
        content, text_type, ..
    }) = blocks.last_mut()
    {
        let is_reasoning = text_type.as_deref() == Some("reasoning");
        if is_reasoning == want_reasoning {
            content.push_str(text);
            return;
        }
    }

    blocks.push(ContentBlock::Text {
        content: text.to_string(),
        text_type: if want_reasoning {
            Some("reasoning".to_string())
        } else {
            Some("text".to_string())
        },
        status: Some("running".to_string()),
        is_collapsed: want_reasoning,
        thinking_id: None,
    });
}

fn find_agent_blocks_mut<'a>(
    blocks: &'a mut [ContentBlock],
    target_id: &str,
) -> Option<&'a mut Vec<ContentBlock>> {
    for block in blocks {
        if let ContentBlock::Agent {
            agent_id,
            blocks: children,
            ..
        } = block
        {
            if agent_id == target_id {
                return Some(children);
            }
            if let Some(found) = find_agent_blocks_mut(children, target_id) {
                return Some(found);
            }
        }
    }
    None
}

fn block_stable_key(block: &ContentBlock) -> Option<(&'static str, &str)> {
    match block {
        ContentBlock::Tool { tool_call_id, .. } => Some(("tool", tool_call_id)),
        ContentBlock::ToolInput { input_id, .. } => Some(("tool-input", input_id)),
        ContentBlock::Agent { agent_id, .. } => Some(("agent", agent_id)),
        ContentBlock::AgentList { id, .. } => Some(("agent-list", id)),
        ContentBlock::AskUser { tool_call_id, .. } => Some(("ask-user", tool_call_id)),
        ContentBlock::SponsoredProposal { target, .. } => Some(("sponsored", target)),
        _ => None,
    }
}

fn upsert_block(
    blocks: &mut Vec<ContentBlock>,
    block_index: Option<usize>,
    block: ContentBlock,
    parent_agent_id: Option<&str>,
) {
    if let Some(parent_id) = parent_agent_id {
        if let Some(children) = find_agent_blocks_mut(blocks, parent_id) {
            upsert_block(children, block_index, block, None);
            return;
        }
    }

    if let Some(idx) = block_index {
        if idx < blocks.len() {
            let same_discriminant =
                std::mem::discriminant(&blocks[idx]) == std::mem::discriminant(&block);
            let same_key = match (block_stable_key(&blocks[idx]), block_stable_key(&block)) {
                (Some(a), Some(b)) => a == b,
                (None, None) => same_discriminant,
                _ => false,
            };
            if same_discriminant && same_key {
                blocks[idx] = block;
                return;
            }
        }
    }

    if let Some(key) = block_stable_key(&block) {
        if let Some(existing) = blocks.iter_mut().find(|b| block_stable_key(b) == Some(key)) {
            *existing = block;
            return;
        }
    }

    if let Some(idx) = block_index {
        if idx == blocks.len() {
            blocks.push(block);
            return;
        }
    }
    blocks.push(block);
}

#[cfg(test)]
mod tests {
    use super::*;
    use freebuff_protocol::{AskUserOption, ChatVariant};
    use serde_json::json;

    fn empty_ai_msg(id: &str) -> ChatMessage {
        ChatMessage {
            id: id.to_string(),
            variant: ChatVariant::Ai,
            content: String::new(),
            blocks: Vec::new(),
            timestamp: String::new(),
            parent_id: None,
            agent: None,
            is_completion: false,
            is_complete: false,
            credits: None,
            user_error: None,
            attachments: Vec::new(),
            followups: Vec::new(),
        }
    }

    #[test]
    fn stream_delta_coalesces_root_and_nested_agent_text() {
        let mut state = AppState::default();
        state.apply_event(ServerEvent::MessageAdded {
            message: empty_ai_msg("ai-1"),
        });
        state.apply_event(ServerEvent::StreamDelta {
            message_id: "ai-1".into(),
            kind: DeltaKind::Reasoning,
            text: "Plan ".into(),
            agent_id: None,
        });
        state.apply_event(ServerEvent::StreamDelta {
            message_id: "ai-1".into(),
            kind: DeltaKind::Reasoning,
            text: "first".into(),
            agent_id: None,
        });
        state.apply_event(ServerEvent::StreamDelta {
            message_id: "ai-1".into(),
            kind: DeltaKind::Text,
            text: "Hello ".into(),
            agent_id: None,
        });
        state.apply_event(ServerEvent::StreamDelta {
            message_id: "ai-1".into(),
            kind: DeltaKind::Text,
            text: "world".into(),
            agent_id: None,
        });
        state.apply_event(ServerEvent::BlockUpserted {
            message_id: "ai-1".into(),
            block_index: Some(2),
            block: ContentBlock::Agent {
                agent_id: "ag-1".into(),
                agent_name: "Explorer".into(),
                agent_type: "file-explorer".into(),
                content: String::new(),
                status: "running".into(),
                blocks: Vec::new(),
                initial_prompt: None,
                is_collapsed: false,
            },
            parent_agent_id: None,
        });
        state.apply_event(ServerEvent::StreamDelta {
            message_id: "ai-1".into(),
            kind: DeltaKind::Text,
            text: "Found files".into(),
            agent_id: Some("ag-1".into()),
        });

        let blocks = &state.messages[0].blocks;
        assert_eq!(blocks.len(), 3);
        match &blocks[0] {
            ContentBlock::Text { content, text_type, .. } => {
                assert_eq!(content, "Plan first");
                assert_eq!(text_type.as_deref(), Some("reasoning"));
            }
            other => panic!("expected reasoning block, got {other:?}"),
        }
        match &blocks[1] {
            ContentBlock::Text { content, text_type, .. } => {
                assert_eq!(content, "Hello world");
                assert_eq!(text_type.as_deref(), Some("text"));
            }
            other => panic!("expected text block, got {other:?}"),
        }
        match &blocks[2] {
            ContentBlock::Agent { blocks: inner, .. } => {
                assert_eq!(inner.len(), 1);
                match &inner[0] {
                    ContentBlock::Text { content, .. } => assert_eq!(content, "Found files"),
                    other => panic!("expected inner text, got {other:?}"),
                }
            }
            other => panic!("expected agent block, got {other:?}"),
        }
    }

    #[test]
    fn block_upserted_replaces_tool_by_id_or_index() {
        let mut state = AppState::default();
        state.apply_event(ServerEvent::MessageAdded {
            message: empty_ai_msg("ai-2"),
        });
        state.apply_event(ServerEvent::BlockUpserted {
            message_id: "ai-2".into(),
            block_index: Some(0),
            block: ContentBlock::Tool {
                tool_call_id: "tc-1".into(),
                tool_name: "run_terminal_command".into(),
                input: json!({"command": "echo hi"}),
                output: Some("...".into()),
                agent_id: None,
                is_collapsed: false,
            },
            parent_agent_id: None,
        });
        state.apply_event(ServerEvent::BlockUpserted {
            message_id: "ai-2".into(),
            block_index: None,
            block: ContentBlock::Tool {
                tool_call_id: "tc-1".into(),
                tool_name: "run_terminal_command".into(),
                input: json!({"command": "echo hi"}),
                output: Some("hi\n".into()),
                agent_id: None,
                is_collapsed: false,
            },
            parent_agent_id: None,
        });
        assert_eq!(state.messages[0].blocks.len(), 1);
        match &state.messages[0].blocks[0] {
            ContentBlock::Tool { output, .. } => assert_eq!(output.as_deref(), Some("hi\n")),
            other => panic!("expected tool block, got {other:?}"),
        }
    }

    #[test]
    fn slash_and_mention_autocomplete_and_history() {
        let mut state = AppState {
            slash_commands: vec![
                SlashCommandInfo {
                    id: "help".into(),
                    label: "help".into(),
                    description: "Show shortcuts".into(),
                    aliases: vec!["h".into()],
                    is_skill: false,
                },
                SlashCommandInfo {
                    id: "history".into(),
                    label: "history".into(),
                    description: "Browse chats".into(),
                    aliases: vec!["chats".into()],
                    is_skill: false,
                },
            ],
            indexed_files: vec!["src/main.rs".into(), "src/app.rs".into()],
            ..AppState::default()
        };

        state.input_text = "/hi".into();
        let matched = state.filtered_slash_commands();
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].id, "history");
        state.apply_slash_completion("history");
        assert_eq!(state.input_text, "/history ");

        state.input_text = "review @main".into();
        let files = state.filtered_file_mentions();
        assert_eq!(files, vec!["src/main.rs"]);
        state.apply_file_mention("src/main.rs");
        assert_eq!(state.input_text, "review @src/main.rs ");

        state.push_input_history("first");
        state.push_input_history("second");
        state.history_prev();
        assert_eq!(state.input_text, "second");
        state.history_prev();
        assert_eq!(state.input_text, "first");
        state.history_next();
        assert_eq!(state.input_text, "second");
        state.history_next();
        assert_eq!(state.input_text, "");
    }

    #[test]
    fn ask_user_builds_single_and_multi_answers() {
        let mut state = AppState::default();
        state.apply_event(ServerEvent::AskUserRequested {
            tool_call_id: "ask-9".into(),
            questions: vec![
                AskUserQuestion {
                    question: "Pick framework".into(),
                    header: None,
                    options: vec![
                        AskUserOption {
                            label: "egui".into(),
                            description: None,
                        },
                        AskUserOption {
                            label: "iced".into(),
                            description: None,
                        },
                    ],
                    multi_select: false,
                },
                AskUserQuestion {
                    question: "Features".into(),
                    header: None,
                    options: vec![
                        AskUserOption {
                            label: "Low-CPU".into(),
                            description: None,
                        },
                        AskUserOption {
                            label: "Diff".into(),
                            description: None,
                        },
                    ],
                    multi_select: true,
                },
            ],
        });
        let ask = state.ask_user.as_mut().unwrap();
        ask.single_selected[0] = Some(0);
        ask.multi_selected[1].insert(1);
        ask.multi_selected[1].insert(0);
        ask.other_text[1] = "Custom".into();
        let answers = ask.build_answers();
        assert_eq!(answers[0].selected_option.as_deref(), Some("egui"));
        assert_eq!(
            answers[1].selected_options.as_deref(),
            Some(&["Low-CPU".to_string(), "Diff".to_string()][..])
        );
        assert_eq!(answers[1].other_text.as_deref(), Some("Custom"));
    }
}
