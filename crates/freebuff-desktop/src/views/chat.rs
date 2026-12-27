/* Adapted from Lucian UX/UI Prompt #454 (Agent task steps) & #455 (Tool call approval)
 * MIT License (c) 2026 Seokwoooo · https://lucianlabs.dev/uxui-prompt/#454
 */

use egui::{CornerRadius, Frame, Margin, RichText, Stroke, Ui};
use freebuff_protocol::{ChatMessage, ChatVariant, ContentBlock, StreamStatus, UiPanel};

use crate::markdown_worker::MarkdownWorker;
use crate::state::AppState;
use crate::theme::ThemeTokens;
use crate::views::markdown_view::render_markdown;
use crate::views::UiAction;

pub fn render_chat_header(
    ui: &mut Ui,
    state: &AppState,
    tokens: &ThemeTokens,
    actions: &mut Vec<UiAction>,
) {
    ui.horizontal(|ui| {
        if !state.sidebar_open
            && ui
                .small_button("»")
                .on_hover_text("Expand sidebar (Ctrl+B)")
                .clicked()
        {
            actions.push(UiAction::ToggleSidebar);
        }

        let title = state
            .chat_title
            .as_deref()
            .filter(|t| !t.is_empty())
            .unwrap_or("New Chat");
        ui.label(RichText::new(title).strong().size(14.0).color(tokens.ink));

        // Status indicator pill
        let (status_label, status_color) = match state.stream_status {
            StreamStatus::Idle => {
                if state.bridge_connected {
                    ("Ready", tokens.mint)
                } else {
                    ("Connecting...", tokens.warn)
                }
            }
            StreamStatus::Waiting => {
                if state.is_capacity_wait {
                    ("High demand", tokens.warn)
                } else if state.is_retrying {
                    ("Retrying...", tokens.warn)
                } else {
                    ("Waiting...", tokens.accent_2)
                }
            }
            StreamStatus::Streaming => ("Streaming", tokens.accent),
        };
        Frame::new()
            .fill(tokens.surface_2)
            .stroke(Stroke::new(1.0_f32, tokens.line))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(8, 2))
            .show(ui, |ui| {
                ui.label(RichText::new(status_label).size(11.0).color(status_color));
            });

        if !state.active_subagents.is_empty() {
            ui.label(
                RichText::new(format!("{} subagent(s)", state.active_subagents.len()))
                    .size(11.0)
                    .color(tokens.accent_2),
            );
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("Export").clicked() {
                actions.push(UiAction::ExportConversation {
                    format: "md".to_string(),
                });
            }
            if ui.small_button("Review").clicked() {
                actions.push(UiAction::GetReviewDiff);
                actions.push(UiAction::OpenPanel(Some(UiPanel::Review)));
            }
            if let Some(phase) = &state.admission_phase {
                if (phase == "confirm" || phase == "requested")
                    && ui
                        .add(
                            egui::Button::new(
                                RichText::new("Start Session").color(tokens.accent_ink),
                            )
                            .small()
                            .fill(tokens.accent),
                        )
                        .clicked()
                {
                    actions.push(UiAction::ConfirmAdmission);
                }
            }
            let model_text = state
                .active_model
                .as_deref()
                .or(state.selected_model.as_deref())
                .unwrap_or("Models");
            if ui.small_button(model_text).clicked() {
                actions.push(UiAction::OpenPanel(Some(UiPanel::Models)));
            }
        });
    });

    // Optional compact Ad / Deals bar
    if let Some(banner) = &state.ad_banner {
        ui.add_space(4.0);
        Frame::new()
            .fill(tokens.surface_2)
            .stroke(Stroke::new(1.0_f32, tokens.line))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(10, 4))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Sponsored").size(10.0).color(tokens.ink_3));
                    ui.label(RichText::new(&banner.title).strong().size(11.5).color(tokens.ink));
                    if let Some(body) = &banner.body {
                        ui.label(RichText::new(body).size(11.0).color(tokens.ink_2));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Hide").clicked() {
                            actions.push(UiAction::AdAction {
                                action: "off".to_string(),
                                target: None,
                            });
                        }
                        if let (Some(cta), Some(url)) = (&banner.cta_label, &banner.url) {
                            if ui.small_button(cta).clicked() {
                                actions.push(UiAction::OpenUrl(url.clone()));
                            }
                        }
                    });
                });
            });
    }
}

pub fn render_chat_messages(
    ui: &mut Ui,
    state: &mut AppState,
    md_worker: &MarkdownWorker,
    tokens: &ThemeTokens,
    actions: &mut Vec<UiAction>,
) {
    let scroll_out = egui::ScrollArea::vertical()
        .id_salt("chat_transcript_scroll")
        .auto_shrink([false, false])
        .stick_to_bottom(state.stick_to_bottom)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if state.messages.is_empty() {
                render_empty_state(ui, state, tokens, actions);
                return;
            }

            for msg in &state.messages {
                render_message(
                    ui,
                    msg,
                    &state.md_blocks,
                    &state.collapsed_overrides,
                    md_worker,
                    tokens,
                    actions,
                );
                ui.add_space(10.0);
            }

            // Active AskUser interactive form pinned below latest message
            if state.ask_user.is_some() {
                render_active_ask_user(ui, state, tokens, actions);
                ui.add_space(10.0);
            }
        });

    let max_offset = (scroll_out.content_size.y - scroll_out.inner_rect.height()).max(0.0);
    if max_offset > 40.0 && scroll_out.state.offset.y < max_offset - 60.0 {
        state.stick_to_bottom = false;
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("↓ Jump to bottom").clicked() {
                    actions.push(UiAction::JumpToBottom);
                }
            });
        });
    } else if scroll_out.state.offset.y >= max_offset - 20.0 {
        state.stick_to_bottom = true;
    }
}

fn render_empty_state(
    ui: &mut Ui,
    state: &AppState,
    tokens: &ThemeTokens,
    actions: &mut Vec<UiAction>,
) {
    ui.add_space(36.0);
    ui.vertical_centered(|ui| {
        ui.label(
            RichText::new("Freebuff Desktop")
                .size(24.0)
                .strong()
                .color(tokens.ink),
        );
        ui.label(
            RichText::new("Pure Rust GUI · Reactive 0%-idle · Low-CPU incremental Markdown")
                .size(12.5)
                .color(tokens.ink_2),
        );
        ui.add_space(18.0);

        let suggestions = [
            "Explain the architecture of this repository",
            "Find bugs or performance issues in the main module",
            "/help",
            "/review",
        ];
        ui.horizontal_wrapped(|ui| {
            for prompt in suggestions {
                if ui
                    .add(
                        egui::Button::new(RichText::new(prompt).size(12.5).color(tokens.ink))
                            .fill(tokens.surface_2)
                            .stroke(Stroke::new(1.0_f32, tokens.line_2))
                            .corner_radius(CornerRadius::same(12)),
                    )
                    .clicked()
                {
                    if prompt.starts_with('/') {
                        actions.push(UiAction::RunSlashCommand(prompt.to_string()));
                    } else {
                        actions.push(UiAction::SendMessage {
                            content: prompt.to_string(),
                            attachments: Vec::new(),
                        });
                    }
                }
            }
        });

        if !state.authenticated && state.byok_selected.is_none() {
            ui.add_space(16.0);
            ui.label(
                RichText::new("Tip: Sign in or run /byok to connect a model before chatting.")
                    .size(12.0)
                    .color(tokens.warn),
            );
            ui.horizontal(|ui| {
                if ui.button("Sign in").clicked() {
                    actions.push(UiAction::OpenLoginScreen);
                }
                if ui.button("Configure BYOK").clicked() {
                    actions.push(UiAction::OpenByokSetup);
                }
            });
        }
    });
}

fn is_collapsed_key(
    overrides: &std::collections::HashMap<String, bool>,
    key: &str,
    default: bool,
) -> bool {
    overrides.get(key).copied().unwrap_or(default)
}

fn render_message(
    ui: &mut Ui,
    msg: &ChatMessage,
    md_blocks: &std::collections::HashMap<String, std::sync::Arc<Vec<freebuff_markdown::MdBlock>>>,
    collapsed_overrides: &std::collections::HashMap<String, bool>,
    md_worker: &MarkdownWorker,
    tokens: &ThemeTokens,
    actions: &mut Vec<UiAction>,
) {
    let (bg, border, role_label, role_color) = match msg.variant {
        ChatVariant::User => (tokens.accent_soft, tokens.accent, "You", tokens.accent),
        ChatVariant::Ai => (tokens.surface, tokens.line, "Freebuff", tokens.mint),
        ChatVariant::Agent => (
            tokens.surface_2,
            tokens.line_2,
            msg.agent
                .as_ref()
                .map(|a| a.agent_name.as_str())
                .unwrap_or("Agent"),
            tokens.accent_2,
        ),
        ChatVariant::Error => (tokens.diff_del_bg, tokens.danger, "Error", tokens.danger),
    };

    Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(role_label).strong().size(12.0).color(role_color));
                if let Some(credits) = msg.credits {
                    if credits > 0.0 {
                        ui.label(
                            RichText::new(format!("{credits:.2} cr"))
                                .size(10.5)
                                .color(tokens.ink_3),
                        );
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if !msg.content.is_empty() && ui.small_button("Copy").clicked() {
                        actions.push(UiAction::CopyText(msg.content.clone()));
                    }
                });
            });
            ui.add_space(4.0);

            if !msg.content.is_empty() {
                let key = format!("msg:{}", msg.id);
                render_markdown_cached(ui, &key, &msg.content, md_blocks, md_worker, tokens, actions);
            }

            for (idx, block) in msg.blocks.iter().enumerate() {
                let key = format!("blk:{}:{idx}", msg.id);
                render_content_block(
                    ui,
                    &key,
                    block,
                    md_blocks,
                    collapsed_overrides,
                    md_worker,
                    tokens,
                    actions,
                );
            }

            if let Some(err) = &msg.user_error {
                ui.add_space(4.0);
                Frame::new()
                    .fill(tokens.diff_del_bg)
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.label(RichText::new(err).color(tokens.danger).size(12.5));
                    });
            }

            if !msg.followups.is_empty() {
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    for f in &msg.followups {
                        let label = f.label.as_deref().unwrap_or(&f.prompt);
                        if ui.small_button(label).clicked() {
                            actions.push(UiAction::SendMessage {
                                content: f.prompt.clone(),
                                attachments: Vec::new(),
                            });
                        }
                    }
                });
            }
        });
}

fn render_markdown_cached(
    ui: &mut Ui,
    key: &str,
    text: &str,
    md_blocks: &std::collections::HashMap<String, std::sync::Arc<Vec<freebuff_markdown::MdBlock>>>,
    md_worker: &MarkdownWorker,
    tokens: &ThemeTokens,
    actions: &mut Vec<UiAction>,
) {
    // Always submit latest text; worker deduplicates unchanged hashes with zero allocation.
    md_worker.submit(key, text);
    if let Some(blocks) = md_blocks.get(key) {
        render_markdown(ui, blocks, tokens, actions);
    } else {
        // Immediate non-blocking raw fallback until the first background parse lands.
        ui.add(egui::Label::new(RichText::new(text).size(13.5).color(tokens.ink)).wrap());
    }
}

#[allow(clippy::too_many_arguments)]
fn render_content_block(
    ui: &mut Ui,
    key: &str,
    block: &ContentBlock,
    md_blocks: &std::collections::HashMap<String, std::sync::Arc<Vec<freebuff_markdown::MdBlock>>>,
    collapsed_overrides: &std::collections::HashMap<String, bool>,
    md_worker: &MarkdownWorker,
    tokens: &ThemeTokens,
    actions: &mut Vec<UiAction>,
) {
    match block {
        ContentBlock::Text {
            content,
            text_type,
            is_collapsed,
            ..
        } => {
            if content.is_empty() {
                return;
            }
            if text_type.as_deref() == Some("reasoning") {
                let collapsed = is_collapsed_key(collapsed_overrides, key, *is_collapsed);
                Frame::new()
                    .fill(tokens.surface_2)
                    .stroke(Stroke::new(1.0_f32, tokens.line))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let header = if collapsed {
                            "▸ Thinking (expand)"
                        } else {
                            "▾ Thinking"
                        };
                        if ui
                            .small_button(RichText::new(header).color(tokens.ink_3))
                            .clicked()
                        {
                            actions.push(UiAction::ToggleCollapse {
                                key: key.to_string(),
                                default: *is_collapsed,
                            });
                        }
                        if !collapsed {
                            ui.add_space(4.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(content)
                                        .size(12.0)
                                        .italics()
                                        .color(tokens.ink_2),
                                )
                                .wrap()
                                .selectable(true),
                            );
                        }
                    });
                ui.add_space(4.0);
            } else {
                render_markdown_cached(ui, key, content, md_blocks, md_worker, tokens, actions);
            }
        }
        // Lucian #455 style tool card
        ContentBlock::Tool {
            tool_call_id,
            tool_name,
            input,
            output,
            is_collapsed,
            ..
        } => {
            let collapse_key = format!("tool:{tool_call_id}");
            let collapsed = is_collapsed_key(collapsed_overrides, &collapse_key, *is_collapsed);
            let done = output.is_some();
            Frame::new()
                .fill(tokens.surface_2)
                .stroke(Stroke::new(1.0_f32, tokens.line_2))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let badge = if done { "✓" } else { "⋯" };
                        ui.label(
                            RichText::new(badge)
                                .strong()
                                .color(if done { tokens.mint } else { tokens.warn }),
                        );
                        if ui
                            .small_button(
                                RichText::new(tool_name)
                                    .monospace()
                                    .strong()
                                    .color(tokens.ink),
                            )
                            .clicked()
                        {
                            actions.push(UiAction::ToggleCollapse {
                                key: collapse_key.clone(),
                                default: *is_collapsed,
                            });
                        }
                        if let Some(cmd) = input.get("command").and_then(|v| v.as_str()) {
                            ui.label(RichText::new(cmd).monospace().size(11.5).color(tokens.ink_2));
                        }
                    });
                    if !collapsed {
                        if let Some(out) = output {
                            ui.add_space(4.0);
                            render_tool_output(ui, out, tokens);
                        }
                    }
                });
            ui.add_space(4.0);
        }
        ContentBlock::ToolInput {
            tool_name, text, ..
        } => {
            ui.label(
                RichText::new(format!("⋯ Preparing {tool_name}: {}", preview_str(text, 80)))
                    .monospace()
                    .size(11.5)
                    .color(tokens.ink_3),
            );
        }
        // Lucian #454 style vertical agent step card
        ContentBlock::Agent {
            agent_id,
            agent_name,
            agent_type,
            content,
            status,
            blocks,
            is_collapsed,
            ..
        } => {
            let collapse_key = format!("agent:{agent_id}");
            let collapsed = is_collapsed_key(collapsed_overrides, &collapse_key, *is_collapsed);
            let status_color = match status.as_str() {
                "complete" => tokens.mint,
                "failed" | "cancelled" => tokens.danger,
                _ => tokens.accent_2,
            };
            Frame::new()
                .fill(tokens.surface_2)
                .stroke(Stroke::new(1.0_f32, status_color))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let arrow = if collapsed { "▸" } else { "▾" };
                        if ui
                            .small_button(format!("{arrow} {agent_name} ({agent_type})"))
                            .clicked()
                        {
                            actions.push(UiAction::ToggleCollapse {
                                key: collapse_key.clone(),
                                default: *is_collapsed,
                            });
                        }
                        ui.label(RichText::new(status).size(11.0).color(status_color));
                    });
                    if !collapsed {
                        if !content.is_empty() {
                            let ckey = format!("{key}:content");
                            render_markdown_cached(
                                ui,
                                &ckey,
                                content,
                                md_blocks,
                                md_worker,
                                tokens,
                                actions,
                            );
                        }
                        for (idx, child) in blocks.iter().enumerate() {
                            let ckey = format!("{key}:child:{idx}");
                            render_content_block(
                                ui,
                                &ckey,
                                child,
                                md_blocks,
                                collapsed_overrides,
                                md_worker,
                                tokens,
                                actions,
                            );
                        }
                    }
                });
            ui.add_space(4.0);
        }
        ContentBlock::AgentList { agents, .. } => {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Agents:").size(11.5).color(tokens.ink_3));
                for a in agents {
                    ui.label(
                        RichText::new(&a.display_name)
                            .size(11.5)
                            .color(tokens.accent_2)
                            .background_color(tokens.surface_2),
                    );
                }
            });
        }
        ContentBlock::ModeDivider { mode } => {
            ui.horizontal(|ui| {
                ui.separator();
                ui.label(RichText::new(format!("Mode: {mode}")).size(11.0).color(tokens.ink_3));
                ui.separator();
            });
        }
        ContentBlock::Plan { content } => {
            Frame::new()
                .fill(tokens.accent_soft)
                .stroke(Stroke::new(1.0_f32, tokens.accent))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new("Plan").strong().color(tokens.accent));
                    let pkey = format!("{key}:plan");
                    render_markdown_cached(
                        ui,
                        &pkey,
                        content,
                        md_blocks,
                        md_worker,
                        tokens,
                        actions,
                    );
                });
            ui.add_space(4.0);
        }
        ContentBlock::AskUser {
            questions, skipped, ..
        } => {
            ui.label(
                RichText::new(if *skipped {
                    format!("AskUser ({} question(s)) — skipped", questions.len())
                } else {
                    format!("AskUser ({} question(s))", questions.len())
                })
                .size(11.5)
                .color(tokens.ink_3),
            );
        }
        ContentBlock::Image {
            filename,
            media_type,
            size,
            ..
        } => {
            let label = filename.as_deref().unwrap_or(media_type);
            let sz = size.map(|b| format!(" ({} KB)", b / 1024)).unwrap_or_default();
            ui.label(RichText::new(format!("🖼 {label}{sz}")).size(12.0).color(tokens.ink_2));
        }
        ContentBlock::SponsoredProposal {
            target,
            title,
            summary,
            answered,
            ..
        } => {
            Frame::new()
                .fill(tokens.surface_2)
                .stroke(Stroke::new(1.0_f32, tokens.warn))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(title.as_deref().unwrap_or(target))
                            .strong()
                            .color(tokens.warn),
                    );
                    if let Some(s) = summary {
                        ui.label(RichText::new(s).size(12.0).color(tokens.ink_2));
                    }
                    if !answered {
                        ui.horizontal(|ui| {
                            if ui.small_button("View Deal").clicked() {
                                actions.push(UiAction::AdAction {
                                    action: "deals".to_string(),
                                    target: Some(target.clone()),
                                });
                            }
                            if ui.small_button("Dismiss").clicked() {
                                actions.push(UiAction::AdAction {
                                    action: "off".to_string(),
                                    target: None,
                                });
                            }
                        });
                    }
                });
            ui.add_space(4.0);
        }
        ContentBlock::Unknown => {}
    }
}

pub fn truncate_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn render_tool_output(ui: &mut Ui, output: &str, tokens: &ThemeTokens) {
    let display = if output.len() > 4_000 {
        let head = truncate_utf8(output, 4_000);
        format!("{head}...\n[truncated {} bytes]", output.len() - head.len())
    } else {
        output.to_string()
    };
    Frame::new()
        .fill(tokens.code_bg)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            for line in display.lines().take(80) {
                let color = if line.starts_with('+') && !line.starts_with("+++") {
                    tokens.mint
                } else if line.starts_with('-') && !line.starts_with("---") {
                    tokens.danger
                } else if line.starts_with("@@") {
                    tokens.accent_2
                } else {
                    tokens.ink_2
                };
                ui.add(
                    egui::Label::new(RichText::new(line).monospace().size(11.5).color(color))
                        .wrap(),
                );
            }
        });
}

fn render_active_ask_user(
    ui: &mut Ui,
    state: &mut AppState,
    tokens: &ThemeTokens,
    actions: &mut Vec<UiAction>,
) {
    let Some(ask) = state.ask_user.as_mut() else {
        return;
    };
    Frame::new()
        .fill(tokens.surface)
        .stroke(Stroke::new(1.5_f32, tokens.accent))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new("Input Needed")
                    .strong()
                    .size(14.0)
                    .color(tokens.accent),
            );
            ui.add_space(6.0);

            for (q_idx, q) in ask.questions.iter().enumerate() {
                ui.label(RichText::new(&q.question).strong().color(tokens.ink));
                if q.multi_select {
                    for (opt_idx, opt) in q.options.iter().enumerate() {
                        let mut checked = ask.multi_selected[q_idx].contains(&opt_idx);
                        if ui.checkbox(&mut checked, &opt.label).changed() {
                            if checked {
                                ask.multi_selected[q_idx].insert(opt_idx);
                            } else {
                                ask.multi_selected[q_idx].remove(&opt_idx);
                            }
                        }
                    }
                } else {
                    let current = ask.single_selected[q_idx];
                    for (opt_idx, opt) in q.options.iter().enumerate() {
                        if ui.radio(current == Some(opt_idx), &opt.label).clicked() {
                            ask.single_selected[q_idx] = Some(opt_idx);
                        }
                    }
                }
                ui.add(
                    egui::TextEdit::singleline(&mut ask.other_text[q_idx])
                        .hint_text("Other (optional)")
                        .desired_width(ui.available_width()),
                );
                ui.add_space(6.0);
            }

            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new(RichText::new("Submit").color(tokens.accent_ink).strong())
                            .fill(tokens.accent),
                    )
                    .clicked()
                {
                    let answers = ask.build_answers();
                    actions.push(UiAction::RespondAskUser {
                        tool_call_id: ask.tool_call_id.clone(),
                        answers,
                        skipped: false,
                    });
                }
                if ui.button("Skip").clicked() {
                    actions.push(UiAction::RespondAskUser {
                        tool_call_id: ask.tool_call_id.clone(),
                        answers: Vec::new(),
                        skipped: true,
                    });
                }
            });
        });
}

fn preview_str(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let truncated: String = s.chars().take(max).collect();
        format!("{truncated}…")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_utf8_never_splits_multibyte_vietnamese() {
        let sample = "Xin chào tiếng Việt tối ưu cho CPU yếu — ".repeat(200);
        assert!(sample.len() > 4_000);
        for limit in [1, 2, 3, 5, 10, 3_999, 4_000, 4_001] {
            let sliced = truncate_utf8(&sample, limit);
            assert!(sliced.len() <= limit);
            assert!(sample.starts_with(sliced));
        }
    }
}
