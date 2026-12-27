use std::path::PathBuf;
use std::sync::Arc;

use egui::{CornerRadius, Frame, Key, Margin, RichText, Stroke};
use freebuff_protocol::{ClientCommand, PendingAttachment, ServerEvent, StreamStatus, UiPanel};

use crate::file_index::FileIndex;
use crate::fonts::install_platform_fonts;
use crate::markdown_worker::MarkdownWorker;
use crate::runtime::{RepaintCoalescer, RuntimeBackend};
use crate::state::AppState;
use crate::theme::{apply_theme, ThemeTokens};
use crate::ui_kit::animate_spring;
use crate::views::chat::{render_chat_header, render_chat_messages};
use crate::views::composer::render_composer;
use crate::views::login::render_login;
use crate::views::panels::render_inspector_panel;
use crate::views::project_picker::render_project_picker;
use crate::views::sidebar::{render_sidebar, render_sidebar_rail};
use crate::views::UiAction;

pub struct FreebuffApp {
    pub state: AppState,
    runtime: Option<RuntimeBackend>,
    md_worker: MarkdownWorker,
    file_index: FileIndex,
    tokens: ThemeTokens,
    theme_dirty: bool,
    fonts_installed: bool,
    indexed_root: Option<PathBuf>,
    repaint_coalescer: Option<Arc<RepaintCoalescer>>,
}

impl FreebuffApp {
    pub fn new(
        cc: Option<&eframe::CreationContext<'_>>,
        runtime: Option<RuntimeBackend>,
        low_cpu_enabled: bool,
    ) -> Self {
        let mut state = AppState::default();
        state.low_cpu.enabled = low_cpu_enabled;
        if let Some(ref rt) = runtime {
            state.backend_label = rt.backend_label().to_string();
        }

        let repaint_coalescer = cc.map(|c| {
            RepaintCoalescer::new(c.egui_ctx.clone(), state.low_cpu.repaint_interval())
        });
        let md_cb = repaint_coalescer.as_ref().map(|rc| {
            let rc = Arc::clone(rc);
            Arc::new(move || rc.request()) as Arc<dyn Fn() + Send + Sync>
        });

        let md_worker = MarkdownWorker::spawn(md_cb);
        let file_index = FileIndex::new();
        let tokens = ThemeTokens::for_preset(state.theme_preset);

        Self {
            state,
            runtime,
            md_worker,
            file_index,
            tokens,
            theme_dirty: true,
            fonts_installed: false,
            indexed_root: None,
            repaint_coalescer,
        }
    }

    /// Headless-friendly frame entry point used by both `eframe::App::update` and unit UI tests.
    pub fn render_ui(&mut self, ctx: &egui::Context) {
        if !self.fonts_installed {
            install_platform_fonts(ctx);
            self.fonts_installed = true;
        }

        self.drain_background_channels();

        if self.theme_dirty {
            self.tokens = apply_theme(ctx, self.state.theme_preset);
            self.theme_dirty = false;
        }

        self.handle_shortcuts_and_drops(ctx);

        let mut actions: Vec<UiAction> = Vec::new();
        let tokens = self.tokens;

        if self.state.show_project_picker {
            egui::CentralPanel::default()
                .frame(Frame::new().fill(tokens.page).inner_margin(Margin::same(16)))
                .show(ctx, |ui| {
                    render_project_picker(ui, &mut self.state, &tokens, &mut actions);
                });
        } else if self.state.show_login_screen {
            egui::CentralPanel::default()
                .frame(Frame::new().fill(tokens.page).inner_margin(Margin::same(16)))
                .show(ctx, |ui| {
                    render_login(ui, &mut self.state, &tokens, &mut actions);
                });
        } else {
            let target_w = if self.state.sidebar_open { 252.0 } else { 58.0 };
            let anim_w = animate_spring(
                ctx,
                egui::Id::new("freebuff_sidebar_width"),
                target_w,
                self.state.low_cpu.enabled,
            );
            let show_expanded = anim_w > 110.0;
            egui::SidePanel::left("freebuff_sidebar")
                .exact_width(anim_w)
                .resizable(false)
                .frame(
                    Frame::new()
                        .fill(tokens.surface)
                        .stroke(Stroke::new(1.0_f32, tokens.line))
                        .inner_margin(if show_expanded {
                            Margin::symmetric(10, 8)
                        } else {
                            Margin::symmetric(6, 8)
                        }),
                )
                .show(ctx, |ui| {
                    if show_expanded {
                        render_sidebar(ui, &mut self.state, &tokens, &mut actions);
                    } else {
                        render_sidebar_rail(ui, &mut self.state, &tokens, &mut actions);
                    }
                });

            if let Some(panel) = self.state.active_panel {
                egui::SidePanel::right("freebuff_inspector")
                    .default_width(356.0)
                    .width_range(280.0..=540.0)
                    .frame(
                        Frame::new()
                            .fill(tokens.surface)
                            .stroke(Stroke::new(1.0_f32, tokens.line))
                            .inner_margin(Margin::symmetric(14, 10)),
                    )
                    .show(ctx, |ui| {
                        render_inspector_panel(ui, panel, &mut self.state, &tokens, &mut actions);
                    });
            }

            egui::TopBottomPanel::top("freebuff_header")
                .frame(
                    Frame::new()
                        .fill(tokens.surface)
                        .stroke(Stroke::new(1.0_f32, tokens.line))
                        .inner_margin(Margin::symmetric(16, 9)),
                )
                .show(ctx, |ui| {
                    render_chat_header(ui, &self.state, &tokens, &mut actions);
                });

            egui::TopBottomPanel::bottom("freebuff_composer")
                .frame(
                    Frame::new()
                        .fill(tokens.page)
                        .inner_margin(Margin::symmetric(16, 12)),
                )
                .show(ctx, |ui| {
                    render_composer(ui, &mut self.state, &tokens, &mut actions);
                });

            egui::CentralPanel::default()
                .frame(Frame::new().fill(tokens.page).inner_margin(Margin::symmetric(16, 8)))
                .show(ctx, |ui| {
                    render_chat_messages(ui, &mut self.state, &self.md_worker, &tokens, &mut actions);
                });
        }

        // Toast notification pill
        if let Some(msg) = self.state.active_toast().map(|s| s.to_string()) {
            egui::Area::new(egui::Id::new("freebuff_toast"))
                .anchor(egui::Align2::CENTER_TOP, [0.0, 56.0])
                .show(ctx, |ui| {
                    Frame::new()
                        .fill(tokens.surface_3)
                        .stroke(Stroke::new(1.0_f32, tokens.accent))
                        .corner_radius(CornerRadius::same(14))
                        .inner_margin(Margin::symmetric(14, 8))
                        .show(ui, |ui| {
                            ui.label(RichText::new(msg).size(12.5).color(tokens.ink));
                        });
                });
        }

        for action in actions {
            self.dispatch_action(action, ctx);
        }
    }

    fn drain_background_channels(&mut self) {
        if let Some(runtime) = &self.runtime {
            let events: Vec<ServerEvent> = runtime.try_recv();
            for event in events {
                let is_snapshot = matches!(event, ServerEvent::MessagesSnapshot { .. });
                if let ServerEvent::UiSignal {
                    clipboard_text: Some(ref text),
                    ..
                } = event
                {
                    if let Ok(mut cb) = arboard::Clipboard::new() {
                        let _ = cb.set_text(text.clone());
                    }
                }
                self.state.apply_event(event);
                if is_snapshot {
                    self.md_worker.clear();
                }
            }
        }

        for (key, blocks, stats) in self.md_worker.try_recv() {
            self.state.md_blocks.insert(key, blocks);
            self.state.md_stats = stats;
        }

        if let Some((_root, files)) = self.file_index.try_recv() {
            self.state.indexed_files = files;
            self.state.file_index_loading = false;
        }

        let current_root = PathBuf::from(&self.state.cwd);
        if self.indexed_root.as_ref() != Some(&current_root) && current_root.is_dir() {
            self.indexed_root = Some(current_root.clone());
            self.state.file_index_loading = true;
            let cb = self.repaint_coalescer.as_ref().map(|rc| {
                let rc = Arc::clone(rc);
                Arc::new(move || rc.request()) as Arc<dyn Fn() + Send + Sync>
            });
            self.file_index.scan(current_root, cb);
        }
    }

    fn handle_shortcuts_and_drops(&mut self, ctx: &egui::Context) {
        let (esc, ctrl_n, ctrl_b, ctrl_l, dropped) = ctx.input(|i| {
            (
                i.key_pressed(Key::Escape),
                i.modifiers.ctrl && i.key_pressed(Key::N),
                i.modifiers.ctrl && i.key_pressed(Key::B),
                i.modifiers.ctrl && i.key_pressed(Key::L),
                i.raw.dropped_files.clone(),
            )
        });

        if esc {
            if self.state.stream_status != StreamStatus::Idle {
                self.send_cmd(ClientCommand::StopRun);
            } else if self.state.active_panel.is_some() {
                self.state.active_panel = None;
            } else if self.state.show_login_screen {
                self.state.show_login_screen = false;
                self.state.login_dismissed = true;
            }
        }
        if ctrl_n {
            self.dispatch_action(UiAction::NewChat, ctx);
        }
        if ctrl_b {
            self.state.sidebar_open = !self.state.sidebar_open;
        }
        if ctrl_l {
            self.state.theme_preset = self.state.theme_preset.toggled();
            self.theme_dirty = true;
        }

        for file in dropped {
            if let Some(path) = file.path {
                let filename = path
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| path.display().to_string());
                let is_dir = path.is_dir();
                let content = if !is_dir {
                    std::fs::read_to_string(&path).unwrap_or_default()
                } else {
                    String::new()
                };
                self.state.pending_attachments.push(PendingAttachment::File {
                    id: format!("drop-{}", self.state.pending_attachments.len() + 1),
                    path: path.display().to_string(),
                    filename,
                    is_directory: is_dir,
                    content,
                    note: None,
                });
            }
        }
    }

    fn send_cmd(&self, cmd: ClientCommand) {
        if let Some(runtime) = &self.runtime {
            runtime.send(cmd);
        }
    }

    fn dispatch_action(&mut self, action: UiAction, _ctx: &egui::Context) {
        match action {
            UiAction::SelectProject(path) => {
                self.state.show_project_picker = false;
                self.send_cmd(ClientCommand::SelectProject { path });
            }
            UiAction::StartLogin => self.send_cmd(ClientCommand::StartLogin),
            UiAction::CancelLogin => self.send_cmd(ClientCommand::CancelLogin),
            UiAction::Logout => self.send_cmd(ClientCommand::Logout),
            UiAction::OpenLoginScreen => self.state.show_login_screen = true,
            UiAction::CloseLoginScreen => {
                self.state.show_login_screen = false;
                self.state.login_dismissed = true;
            }
            UiAction::LoginWithToken(token) => {
                self.send_cmd(ClientCommand::LoginWithToken { token });
            }
            UiAction::OpenByokSetup => {
                self.state.show_login_screen = false;
                self.state.login_dismissed = true;
                self.state.active_panel = Some(UiPanel::Byok);
                self.send_cmd(ClientCommand::GetByokStatus);
            }
            UiAction::RefreshSession => self.send_cmd(ClientCommand::RefreshSession),
            UiAction::SelectModel(model) => self.send_cmd(ClientCommand::SelectModel { model }),
            UiAction::SetReasoningEffort { model, effort } => {
                self.send_cmd(ClientCommand::SetReasoningEffort { model, effort });
            }
            UiAction::ConfirmAdmission => self.send_cmd(ClientCommand::ConfirmAdmission),
            UiAction::EndSession => self.send_cmd(ClientCommand::EndSession),
            UiAction::SendMessage {
                content,
                attachments,
            } => {
                self.state.stick_to_bottom = true;
                self.send_cmd(ClientCommand::SendMessage {
                    content,
                    attachments,
                });
            }
            UiAction::RunSlashCommand(input) => {
                if input.trim() == "/theme:toggle" {
                    self.state.theme_preset = self.state.theme_preset.toggled();
                    self.theme_dirty = true;
                } else {
                    self.send_cmd(ClientCommand::RunSlashCommand { input });
                }
            }
            UiAction::RunBash(command) => self.send_cmd(ClientCommand::RunBash { command }),
            UiAction::StopRun => self.send_cmd(ClientCommand::StopRun),
            UiAction::RespondAskUser {
                tool_call_id,
                answers,
                skipped,
            } => {
                self.state.ask_user = None;
                self.send_cmd(ClientCommand::RespondAskUser {
                    tool_call_id,
                    answers,
                    skipped,
                });
            }
            UiAction::ListHistory => self.send_cmd(ClientCommand::ListHistory),
            UiAction::ResumeChat(chat_id) => {
                self.state.show_project_picker = false;
                self.send_cmd(ClientCommand::ResumeChat { chat_id });
            }
            UiAction::DeleteChat(chat_id) => self.send_cmd(ClientCommand::DeleteChat { chat_id }),
            UiAction::NewChat => self.send_cmd(ClientCommand::NewChat),
            UiAction::QueueAdd(content) => self.send_cmd(ClientCommand::QueueAdd { content }),
            UiAction::QueueEdit { id, content } => {
                self.send_cmd(ClientCommand::QueueEdit { id, content });
            }
            UiAction::QueueRemove(id) => self.send_cmd(ClientCommand::QueueRemove { id }),
            UiAction::QueueMove { id, to_index } => {
                self.send_cmd(ClientCommand::QueueMove { id, to_index });
            }
            UiAction::QueueTogglePause => self.send_cmd(ClientCommand::QueueTogglePause),
            UiAction::QueueClear => self.send_cmd(ClientCommand::QueueClear),
            UiAction::GetByokStatus => self.send_cmd(ClientCommand::GetByokStatus),
            UiAction::RunByokCommand(args) => self.send_cmd(ClientCommand::RunByokCommand { args }),
            UiAction::GetReviewDiff => self.send_cmd(ClientCommand::GetReviewDiff),
            UiAction::GetDiagnostics => self.send_cmd(ClientCommand::GetDiagnostics),
            UiAction::AdAction { action, target } => {
                self.send_cmd(ClientCommand::AdAction { action, target });
            }
            UiAction::ExportConversation { format } => {
                self.send_cmd(ClientCommand::ExportConversation { format, path: None });
            }
            UiAction::OpenPanel(panel) => self.state.active_panel = panel,
            UiAction::ToggleSidebar => self.state.sidebar_open = !self.state.sidebar_open,
            UiAction::SetThemePreset(preset) => {
                self.state.theme_preset = preset;
                self.theme_dirty = true;
            }
            UiAction::ToggleLowCpu => {
                if let Some(rc) = &self.repaint_coalescer {
                    rc.set_min_interval(self.state.low_cpu.repaint_interval());
                }
                self.state.show_toast(if self.state.low_cpu.enabled {
                    "Low-CPU Mode enabled (25 FPS cap)"
                } else {
                    "Low-CPU Mode disabled (60 FPS)"
                });
            }
            UiAction::CopyText(text) => {
                if let Ok(mut cb) = arboard::Clipboard::new() {
                    let _ = cb.set_text(text);
                }
                self.state.show_toast("Copied to clipboard");
            }
            UiAction::OpenUrl(url) => {
                let _ = open::that(&url);
            }
            UiAction::ToggleCollapse { key, default } => {
                self.state.toggle_collapsed(key, default);
            }
            UiAction::RemoveAttachment(idx) => {
                if idx < self.state.pending_attachments.len() {
                    self.state.pending_attachments.remove(idx);
                }
            }
            UiAction::ShowToast(msg) => self.state.show_toast(msg),
            UiAction::JumpToBottom => self.state.stick_to_bottom = true,
        }
    }
}

impl eframe::App for FreebuffApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.render_ui(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemePreset;
    use freebuff_protocol::{
        AskUserOption, AskUserQuestion, ChatMessage, ChatVariant, ContentBlock, DiffFile,
        ModelCatalogEntry, QueuedMessage, SlashCommandInfo, TodoItem,
    };
    use serde_json::json;

    fn run_frame(app: &mut FreebuffApp, ctx: &egui::Context) {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 800.0),
            )),
            ..Default::default()
        };
        let _ = ctx.run(raw, |ctx| {
            app.render_ui(ctx);
        });
    }

    #[test]
    fn headless_ui_renders_all_views_and_panels_in_dark_and_light() {
        let ctx = egui::Context::default();
        let mut app = FreebuffApp::new(None, None, true);

        // Project Picker view
        app.state.show_project_picker = true;
        run_frame(&mut app, &ctx);

        // Login view (all 3 segmented tabs + waiting URL card)
        app.state.show_project_picker = false;
        app.state.show_login_screen = true;
        app.state.login_tab = 0;
        app.state.login_url = None;
        run_frame(&mut app, &ctx);
        app.state.login_url = Some("https://freebuff.com/login?code=123".into());
        run_frame(&mut app, &ctx);
        app.state.login_tab = 1;
        run_frame(&mut app, &ctx);
        app.state.login_tab = 2;
        run_frame(&mut app, &ctx);
        app.dispatch_action(UiAction::CloseLoginScreen, &ctx);
        assert!(!app.state.show_login_screen);
        assert!(app.state.login_dismissed);

        // Collapsed sidebar rail (animated past threshold)
        app.state.sidebar_open = false;
        for _ in 0..8 {
            run_frame(&mut app, &ctx);
        }
        app.state.sidebar_open = true;
        run_frame(&mut app, &ctx);

        // Rich chat view with all block types
        app.state.show_login_screen = false;
        app.state.slash_commands = vec![SlashCommandInfo {
            id: "help".into(),
            label: "help".into(),
            description: "Display shortcuts".into(),
            aliases: vec![],
            is_skill: false,
        }];
        app.state.models = vec![ModelCatalogEntry {
            id: "deepseek-flash".into(),
            label: "DeepSeek Flash".into(),
            description: Some("Fast coding model".into()),
            reasoning_efforts: vec!["low".into(), "high".into()],
            default_reasoning_effort: Some("low".into()),
            free: true,
            available: true,
            price_label: None,
        }];
        app.state.selected_model = Some("deepseek-flash".into());
        app.state.queue_items = vec![QueuedMessage {
            id: "q1".into(),
            content: "Run tests next".into(),
            attachment_count: 0,
        }];
        app.state.todos = vec![TodoItem {
            task: "Build desktop UI".into(),
            completed: true,
        }];
        app.state.review_files = vec![DiffFile {
            path: "src/main.rs".into(),
            status: "M".into(),
            additions: 3,
            deletions: 1,
        }];
        app.state.review_raw_diff =
            "diff --git a/src/main.rs b/src/main.rs\n@@ -1 +1 @@\n-old\n+new\n".into();

        app.state.messages.push(ChatMessage {
            id: "u1".into(),
            variant: ChatVariant::User,
            content: "Build me a Rust app".into(),
            blocks: vec![],
            timestamp: String::new(),
            parent_id: None,
            agent: None,
            is_completion: false,
            is_complete: true,
            credits: None,
            user_error: None,
            attachments: vec![],
            followups: vec![],
        });
        app.state.messages.push(ChatMessage {
            id: "a1".into(),
            variant: ChatVariant::Ai,
            content: "# Plan\n\nUsing **egui** with `glow`.\n\n```rust\nfn main() {}\n```".into(),
            blocks: vec![
                ContentBlock::Text {
                    content: "Analyzing constraints...".into(),
                    text_type: Some("reasoning".into()),
                    status: Some("complete".into()),
                    is_collapsed: false,
                    thinking_id: None,
                },
                ContentBlock::Tool {
                    tool_call_id: "tc1".into(),
                    tool_name: "run_terminal_command".into(),
                    input: json!({"command": "cargo test"}),
                    output: Some("test result: ok".into()),
                    agent_id: None,
                    is_collapsed: false,
                },
                ContentBlock::Agent {
                    agent_id: "ag1".into(),
                    agent_name: "Reviewer".into(),
                    agent_type: "reviewer".into(),
                    content: "Checking layout".into(),
                    status: "complete".into(),
                    blocks: vec![],
                    initial_prompt: None,
                    is_collapsed: false,
                },
                ContentBlock::Plan {
                    content: "1. Protocol\n2. UI".into(),
                },
                ContentBlock::SponsoredProposal {
                    target: "acme/dev".into(),
                    title: Some("Sponsor".into()),
                    summary: Some("Fast builds".into()),
                    state: Some("offered".into()),
                    answered: false,
                    busy: false,
                },
            ],
            timestamp: String::new(),
            parent_id: None,
            agent: None,
            is_completion: true,
            is_complete: true,
            credits: Some(0.0),
            user_error: None,
            attachments: vec![],
            followups: vec![],
        });
        app.state.apply_event(ServerEvent::AskUserRequested {
            tool_call_id: "ask1".into(),
            questions: vec![AskUserQuestion {
                question: "Continue?".into(),
                header: None,
                options: vec![AskUserOption {
                    label: "Yes".into(),
                    description: None,
                }],
                multi_select: false,
            }],
        });

        for preset in [ThemePreset::Dark, ThemePreset::Light] {
            app.dispatch_action(UiAction::SetThemePreset(preset), &ctx);
            for panel in [
                None,
                Some(UiPanel::Models),
                Some(UiPanel::Queue),
                Some(UiPanel::Todo),
                Some(UiPanel::Review),
                Some(UiPanel::Byok),
                Some(UiPanel::History),
                Some(UiPanel::Diagnostics),
                Some(UiPanel::Feedback),
                Some(UiPanel::Help),
            ] {
                app.state.active_panel = panel;
                run_frame(&mut app, &ctx);
            }
        }
    }

    #[test]
    fn composer_enter_submits_without_newline_and_tab_completes_slash() {
        let ctx = egui::Context::default();
        let mut app = FreebuffApp::new(None, None, true);
        app.state.slash_commands = vec![SlashCommandInfo {
            id: "history".into(),
            label: "history".into(),
            description: "Browse chats".into(),
            aliases: vec![],
            is_skill: false,
        }];
        let edit_id = egui::Id::new("freebuff_composer_input");

        // Render once so the TextEdit widget is registered, then focus it.
        run_frame(&mut app, &ctx);
        ctx.memory_mut(|m| m.request_focus(edit_id));
        app.state.input_text = "/hi".into();

        let tab_raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 800.0),
            )),
            events: vec![egui::Event::Key {
                key: Key::Tab,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(tab_raw, |ctx| app.render_ui(ctx));
        assert_eq!(app.state.input_text, "/history ");

        // Plain Enter submits and clears input with no stray newline left behind.
        ctx.memory_mut(|m| m.request_focus(edit_id));
        app.state.input_text = "hello world".into();
        let enter_raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 800.0),
            )),
            events: vec![egui::Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(enter_raw, |ctx| app.render_ui(ctx));
        assert_eq!(app.state.input_text, "");
        assert_eq!(
            app.state.input_history.last().map(|s| s.as_str()),
            Some("hello world")
        );
    }
}
