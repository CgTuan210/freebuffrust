/* Adapted from Lucian UX/UI Prompt #355 (Cloud status), #454 (Agent task steps), & #455 (Tool call approval)
 * MIT License (c) 2026 Seokwoooo · https://lucianlabs.dev/uxui-prompt/#454
 * Redesigned with Apple Design optical reading measure (800px), calm depth, and vector icons.
 */

use std::time::Duration;

use egui::{
    pos2, vec2, Align, Color32, CornerRadius, Frame, Layout, Margin, Rect, RichText, Sense, Stroke,
    Ui,
};
use freebuff_protocol::{ChatMessage, ChatVariant, ContentBlock, StreamStatus, UiPanel};

use crate::markdown_worker::MarkdownWorker;
use crate::state::AppState;
use crate::theme::ThemeTokens;
use crate::ui_kit::{
    brand_mark, cloud_status_pill, elevated_card, icon_button, paint_icon, paint_spinner,
    primary_pill_button, secondary_pill_button, IconKind,
};
use crate::views::markdown_view::render_markdown;
use crate::views::UiAction;

const COLUMN_MAX_W: f32 = 800.0;

pub fn render_chat_header(
    ui: &mut Ui,
    state: &AppState,
    tokens: &ThemeTokens,
    actions: &mut Vec<UiAction>,
) {
    ui.set_min_height(30.0);
    ui.horizontal(|ui| {
        let title = state
            .chat_title
            .as_deref()
            .filter(|t| !t.is_empty())
            .unwrap_or("New Chat");
        ui.label(RichText::new(title).strong().size(14.5).color(tokens.ink));

        // Live stream status chip (only repaints when actively spinning)
        match state.stream_status {
            StreamStatus::Idle => {}
            StreamStatus::Waiting => {
                let (label, color) = if state.is_capacity_wait {
                    ("High demand", tokens.warn)
                } else if state.is_retrying {
                    ("Retrying…", tokens.warn)
                } else {
                    ("Thinking…", tokens.accent_2)
                };
                stream_chip(ui, label, color, state.low_cpu.enabled, tokens);
            }
            StreamStatus::Streaming => {
                stream_chip(ui, "Streaming", tokens.accent, state.low_cpu.enabled, tokens);
            }
        }

        if !state.active_subagents.is_empty() {
            Frame::new()
                .fill(tokens.accent_soft)
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(8, 2))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(format!("{} subagent(s)", state.active_subagents.len()))
                            .size(11.0)
                            .color(tokens.accent_2),
                    );
                });
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // Export & Review vector icon buttons
            if icon_button(
                ui,
                IconKind::Copy,
                28.0,
                tokens.ink_2,
                tokens.surface_2,
                "Export conversation (Markdown)",
            )
            .clicked()
            {
                actions.push(UiAction::ExportConversation {
                    format: "md".to_string(),
                });
            }
            if icon_button(
                ui,
                IconKind::GitDiff,
                28.0,
                tokens.ink_2,
                tokens.surface_2,
                "Review Git Diff",
            )
            .clicked()
            {
                actions.push(UiAction::GetReviewDiff);
                actions.push(UiAction::OpenPanel(Some(UiPanel::Review)));
            }

            // Lucian #355 clickable cloud status pill
            let cloud_resp = cloud_status_pill(ui, state, tokens);
            if cloud_resp
                .on_hover_text(if !state.authenticated && state.byok_selected.is_none() {
                    "Click to sign in to Freebuff Cloud or configure BYOK"
                } else {
                    "Open Models & Cloud Session"
                })
                .clicked()
            {
                if !state.authenticated && state.byok_selected.is_none() {
                    actions.push(UiAction::OpenLoginScreen);
                } else {
                    actions.push(UiAction::RefreshSession);
                    actions.push(UiAction::OpenPanel(Some(UiPanel::Models)));
                }
            }

            if let Some(phase) = &state.admission_phase {
                if (phase == "confirm" || phase == "requested")
                    && primary_pill_button(ui, "Start Session", Some(IconKind::Cloud), tokens, 118.0, 26.0)
                        .clicked()
                {
                    actions.push(UiAction::ConfirmAdmission);
                }
            }
        });
    });

    // Optional compact Ad / Deals bar
    if let Some(banner) = &state.ad_banner {
        ui.add_space(6.0);
        Frame::new()
            .fill(tokens.surface_2)
            .stroke(Stroke::new(1.0_f32, tokens.line))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(10, 5))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Sponsored").size(10.0).color(tokens.ink_3));
                    ui.label(RichText::new(&banner.title).strong().size(11.5).color(tokens.ink));
                    if let Some(body) = &banner.body {
                        ui.label(RichText::new(body).size(11.0).color(tokens.ink_2));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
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

fn stream_chip(ui: &mut Ui, label: &str, color: Color32, low_cpu: bool, tokens: &ThemeTokens) {
    Frame::new()
        .fill(tokens.surface_2)
        .stroke(Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 80),
        ))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (sr, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                paint_spinner(ui.painter(), sr, color, ui.input(|i| i.time), 1.5);
                ui.ctx().request_repaint_after(Duration::from_millis(if low_cpu {
                    120
                } else {
                    60
                }));
                ui.label(RichText::new(label).size(11.0).color(color));
            });
        });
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
            let total_w = ui.available_width();
            let col_w = total_w.min(COLUMN_MAX_W);
            let side_pad = ((total_w - col_w) * 0.5).max(0.0);

            ui.horizontal(|ui| {
                if side_pad > 0.0 {
                    ui.add_space(side_pad);
                }
                ui.allocate_ui(vec2(col_w, 0.0), |ui| {
                    ui.set_width(col_w);
                    ui.add_space(8.0);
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
                            state.low_cpu.enabled,
                            tokens,
                            actions,
                        );
                        ui.add_space(16.0);
                    }

                    // Lucian #455 AskUser approval card pinned below latest message
                    if state.ask_user.is_some() {
                        render_active_ask_user(ui, state, tokens, actions);
                        ui.add_space(14.0);
                    }
                    ui.add_space(12.0);
                });
            });
        });

    let max_offset = (scroll_out.content_size.y - scroll_out.inner_rect.height()).max(0.0);
    if max_offset > 40.0 && scroll_out.state.offset.y < max_offset - 60.0 {
        state.stick_to_bottom = false;
        let btn_pos = pos2(scroll_out.inner_rect.center().x, scroll_out.inner_rect.max.y - 24.0);
        egui::Area::new(egui::Id::new("freebuff_jump_bottom"))
            .fixed_pos(pos2(btn_pos.x - 68.0, btn_pos.y - 16.0))
            .show(ui.ctx(), |ui| {
                if secondary_pill_button(
                    ui,
                    "Jump to latest",
                    Some(IconKind::ArrowDown),
                    tokens,
                    136.0,
                    30.0,
                )
                .clicked()
                {
                    actions.push(UiAction::JumpToBottom);
                }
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
    ui.add_space(34.0);
    ui.vertical_centered(|ui| {
        let (mark_rect, _) = ui.allocate_exact_size(vec2(52.0, 52.0), Sense::hover());
        brand_mark(ui.painter(), mark_rect, tokens);
        ui.add_space(12.0);
        ui.label(
            RichText::new("What should we build today?")
                .size(24.0)
                .strong()
                .color(tokens.ink),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new("Pure Rust Freebuff Desktop · Low-CPU incremental rendering · Cloud & BYOK ready")
                .size(13.0)
                .color(tokens.ink_2),
        );
    });

    ui.add_space(24.0);

    // 2×2 starter cards
    let starters: &[(IconKind, &str, &str, &str)] = &[
        (
            IconKind::Layers,
            "Explain architecture",
            "Map modules, entrypoints, and data flow",
            "Explain the architecture of this repository",
        ),
        (
            IconKind::Search,
            "Find bugs & bottlenecks",
            "Audit hot paths, panics, and edge cases",
            "Find bugs or performance issues in the main module",
        ),
        (
            IconKind::GitDiff,
            "Review changes",
            "Inspect git status and uncommitted diff",
            "/review",
        ),
        (
            IconKind::Help,
            "Shortcuts & commands",
            "Explore slash commands, @ mentions, and keys",
            "/help",
        ),
    ];

    let card_gap = 12.0;
    let card_w = ((ui.available_width() - card_gap) * 0.5).max(180.0);

    for pair in starters.chunks(2) {
        ui.horizontal(|ui| {
            for (idx, (icon, title, subtitle, prompt)) in pair.iter().enumerate() {
                if idx > 0 {
                    ui.add_space(card_gap);
                }
                let (rect, resp) = ui.allocate_exact_size(vec2(card_w, 72.0), Sense::click());
                let fill = if resp.hovered() {
                    tokens.surface_3
                } else {
                    tokens.surface
                };
                let stroke = Stroke::new(
                    1.0_f32,
                    if resp.hovered() {
                        tokens.accent
                    } else {
                        tokens.line_2
                    },
                );
                ui.painter()
                    .rect(rect, CornerRadius::same(14), fill, stroke, egui::StrokeKind::Inside);
                let icon_box = Rect::from_min_size(pos2(rect.min.x + 14.0, rect.min.y + 14.0), vec2(28.0, 28.0));
                ui.painter()
                    .rect_filled(icon_box, CornerRadius::same(8), tokens.accent_soft);
                paint_icon(ui.painter(), icon_box.shrink(6.0), *icon, tokens.accent, 1.6);

                ui.painter().text(
                    pos2(rect.min.x + 52.0, rect.min.y + 22.0),
                    egui::Align2::LEFT_CENTER,
                    *title,
                    egui::FontId::proportional(13.5),
                    tokens.ink,
                );
                ui.painter().text(
                    pos2(rect.min.x + 52.0, rect.min.y + 44.0),
                    egui::Align2::LEFT_CENTER,
                    *subtitle,
                    egui::FontId::proportional(11.5),
                    tokens.ink_2,
                );

                if resp.clicked() {
                    if prompt.starts_with('/') {
                        actions.push(UiAction::RunSlashCommand((*prompt).to_string()));
                    } else {
                        actions.push(UiAction::SendMessage {
                            content: (*prompt).to_string(),
                            attachments: Vec::new(),
                        });
                    }
                }
            }
        });
        ui.add_space(card_gap);
    }

    if !state.authenticated && state.byok_selected.is_none() {
        ui.add_space(8.0);
        Frame::new()
            .fill(tokens.surface_2)
            .stroke(Stroke::new(
                1.0_f32,
                Color32::from_rgba_unmultiplied(tokens.warn.r(), tokens.warn.g(), tokens.warn.b(), 80),
            ))
            .corner_radius(CornerRadius::same(14))
            .inner_margin(Margin::symmetric(16, 12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (ir, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                    paint_icon(ui.painter(), ir, IconKind::CloudOff, tokens.warn, 1.6);
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("Connect a model to start chatting")
                                .strong()
                                .size(13.0)
                                .color(tokens.ink),
                        );
                        ui.label(
                            RichText::new("Sign in with Freebuff Cloud or add a BYOK API key.")
                                .size(11.5)
                                .color(tokens.ink_2),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if secondary_pill_button(ui, "BYOK", Some(IconKind::Key), tokens, 86.0, 32.0)
                            .clicked()
                        {
                            actions.push(UiAction::OpenByokSetup);
                        }
                        if primary_pill_button(
                            ui,
                            "Sign in",
                            Some(IconKind::Cloud),
                            tokens,
                            96.0,
                            32.0,
                        )
                        .clicked()
                        {
                            actions.push(UiAction::OpenLoginScreen);
                        }
                    });
                });
            });
    }
}

fn is_collapsed_key(
    overrides: &std::collections::HashMap<String, bool>,
    key: &str,
    default: bool,
) -> bool {
    overrides.get(key).copied().unwrap_or(default)
}

#[allow(clippy::too_many_arguments)]
fn render_message(
    ui: &mut Ui,
    msg: &ChatMessage,
    md_blocks: &std::collections::HashMap<String, std::sync::Arc<Vec<freebuff_markdown::MdBlock>>>,
    collapsed_overrides: &std::collections::HashMap<String, bool>,
    md_worker: &MarkdownWorker,
    low_cpu: bool,
    tokens: &ThemeTokens,
    actions: &mut Vec<UiAction>,
) {
    match msg.variant {
        ChatVariant::User => {
            // Right-aligned soft user bubble
            let max_bubble = (ui.available_width() * 0.82).max(220.0);
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    Frame::new()
                        .fill(tokens.accent_soft)
                        .stroke(Stroke::new(
                            1.0_f32,
                            Color32::from_rgba_unmultiplied(
                                tokens.accent.r(),
                                tokens.accent.g(),
                                tokens.accent.b(),
                                80,
                            ),
                        ))
                        .corner_radius(CornerRadius::same(16))
                        .inner_margin(Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.set_max_width(max_bubble);
                            let key = format!("msg:{}", msg.id);
                            render_markdown_cached(
                                ui,
                                &key,
                                &msg.content,
                                md_blocks,
                                md_worker,
                                tokens,
                                actions,
                            );
                        });
                });
            });
        }
        ChatVariant::Error => {
            Frame::new()
                .fill(tokens.diff_del_bg)
                .stroke(Stroke::new(1.0_f32, tokens.danger))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (ir, _) = ui.allocate_exact_size(vec2(15.0, 15.0), Sense::hover());
                        paint_icon(ui.painter(), ir, IconKind::CloudOff, tokens.danger, 1.6);
                        ui.label(RichText::new("Error").strong().size(12.5).color(tokens.danger));
                    });
                    ui.add_space(4.0);
                    let err_text = msg.user_error.as_deref().unwrap_or(&msg.content);
                    ui.add(
                        egui::Label::new(RichText::new(err_text).size(13.0).color(tokens.danger))
                            .wrap()
                            .selectable(true),
                    );
                });
        }
        ChatVariant::Ai | ChatVariant::Agent => {
            let is_agent = msg.variant == ChatVariant::Agent;
            let role_label = if is_agent {
                msg.agent
                    .as_ref()
                    .map(|a| a.agent_name.as_str())
                    .unwrap_or("Agent")
            } else {
                "Freebuff"
            };
            let role_color = if is_agent {
                tokens.accent_2
            } else {
                tokens.ink
            };

            let mut render_body = |ui: &mut Ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (mr, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                    if is_agent {
                        paint_icon(ui.painter(), mr, IconKind::Sparkle, tokens.accent_2, 1.6);
                    } else {
                        brand_mark(ui.painter(), mr, tokens);
                    }
                    ui.label(RichText::new(role_label).strong().size(12.5).color(role_color));
                    if let Some(credits) = msg.credits {
                        if credits > 0.0 {
                            ui.label(
                                RichText::new(format!("{credits:.2} cr"))
                                    .size(10.5)
                                    .color(tokens.ink_3),
                            );
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if !msg.content.is_empty()
                            && icon_button(
                                ui,
                                IconKind::Copy,
                                22.0,
                                tokens.ink_3,
                                tokens.surface_2,
                                "Copy message",
                            )
                            .clicked()
                        {
                            actions.push(UiAction::CopyText(msg.content.clone()));
                        }
                    });
                });
                ui.add_space(6.0);

                if !msg.content.is_empty() {
                    let key = format!("msg:{}", msg.id);
                    render_markdown_cached(
                        ui,
                        &key,
                        &msg.content,
                        md_blocks,
                        md_worker,
                        tokens,
                        actions,
                    );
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
                        low_cpu,
                        tokens,
                        actions,
                    );
                }

                if let Some(err) = &msg.user_error {
                    ui.add_space(4.0);
                    Frame::new()
                        .fill(tokens.diff_del_bg)
                        .stroke(Stroke::new(1.0_f32, tokens.danger))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.label(RichText::new(err).color(tokens.danger).size(12.5));
                        });
                }

                if !msg.followups.is_empty() {
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        for f in &msg.followups {
                            let label = f.label.as_deref().unwrap_or(&f.prompt);
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(label).size(11.5).color(tokens.accent),
                                    )
                                    .fill(tokens.accent_soft)
                                    .corner_radius(CornerRadius::same(10)),
                                )
                                .clicked()
                            {
                                actions.push(UiAction::SendMessage {
                                    content: f.prompt.clone(),
                                    attachments: Vec::new(),
                                });
                            }
                        }
                    });
                }
            };

            if is_agent {
                Frame::new()
                    .fill(tokens.surface_2)
                    .stroke(Stroke::new(1.0_f32, tokens.line_2))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(Margin::symmetric(14, 10))
                    .show(ui, render_body);
            } else {
                render_body(ui);
            }
        }
    }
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
        ui.add(egui::Label::new(RichText::new(text).size(14.0).color(tokens.ink)).wrap());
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
    low_cpu: bool,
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
                    .inner_margin(Margin::symmetric(12, 7))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let (cr, cresp) =
                                ui.allocate_exact_size(vec2(14.0, 14.0), Sense::click());
                            paint_icon(
                                ui.painter(),
                                cr,
                                if collapsed {
                                    IconKind::ChevronRight
                                } else {
                                    IconKind::ChevronDown
                                },
                                tokens.ink_3,
                                1.5,
                            );
                            let label_resp = ui.add(
                                egui::Button::new(
                                    RichText::new(if collapsed {
                                        "Thinking (click to expand)"
                                    } else {
                                        "Thinking"
                                    })
                                    .size(12.0)
                                    .color(tokens.ink_3),
                                )
                                .frame(false),
                            );
                            if cresp.clicked() || label_resp.clicked() {
                                actions.push(UiAction::ToggleCollapse {
                                    key: key.to_string(),
                                    default: *is_collapsed,
                                });
                            }
                        });
                        if !collapsed {
                            ui.add_space(4.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(content)
                                        .size(12.5)
                                        .italics()
                                        .color(tokens.ink_2),
                                )
                                .wrap()
                                .selectable(true),
                            );
                        }
                    });
                ui.add_space(6.0);
            } else {
                render_markdown_cached(ui, key, content, md_blocks, md_worker, tokens, actions);
            }
        }
        // Lucian #454 vertical timeline tool step card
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
            let stripe_color = if done { tokens.mint } else { tokens.warn };

            let resp = Frame::new()
                .fill(tokens.surface_2)
                .stroke(Stroke::new(1.0_f32, tokens.line_2))
                .corner_radius(CornerRadius::same(11))
                .inner_margin(Margin::symmetric(14, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (ir, _) = ui.allocate_exact_size(vec2(15.0, 15.0), Sense::hover());
                        if done {
                            paint_icon(ui.painter(), ir, IconKind::Check, tokens.mint, 1.8);
                        } else {
                            paint_spinner(ui.painter(), ir, tokens.warn, ui.input(|i| i.time), 1.6);
                            ui.ctx()
                                .request_repaint_after(Duration::from_millis(if low_cpu {
                                    120
                                } else {
                                    60
                                }));
                        }
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(tool_name)
                                        .monospace()
                                        .strong()
                                        .size(12.0)
                                        .color(tokens.ink),
                                )
                                .frame(false),
                            )
                            .clicked()
                        {
                            actions.push(UiAction::ToggleCollapse {
                                key: collapse_key.clone(),
                                default: *is_collapsed,
                            });
                        }
                        if let Some(cmd) = input.get("command").and_then(|v| v.as_str()) {
                            ui.label(
                                RichText::new(preview_str(cmd, 64))
                                    .monospace()
                                    .size(11.5)
                                    .color(tokens.ink_2),
                            );
                        }
                    });
                    if !collapsed {
                        if let Some(out) = output {
                            ui.add_space(6.0);
                            render_tool_output(ui, out, tokens);
                        }
                    }
                });
            // Left vertical timeline rail
            let stripe = Rect::from_min_max(
                pos2(resp.response.rect.min.x + 2.0, resp.response.rect.min.y + 8.0),
                pos2(resp.response.rect.min.x + 4.5, resp.response.rect.max.y - 8.0),
            );
            ui.painter()
                .rect_filled(stripe, CornerRadius::same(2), stripe_color);
            ui.add_space(6.0);
        }
        ContentBlock::ToolInput {
            tool_name, text, ..
        } => {
            ui.horizontal(|ui| {
                let (sr, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                paint_spinner(ui.painter(), sr, tokens.ink_3, ui.input(|i| i.time), 1.4);
                ui.ctx()
                    .request_repaint_after(Duration::from_millis(if low_cpu { 120 } else { 60 }));
                ui.label(
                    RichText::new(format!("Preparing {tool_name}: {}", preview_str(text, 72)))
                        .monospace()
                        .size(11.5)
                        .color(tokens.ink_3),
                );
            });
        }
        // Lucian #454 vertical agent step card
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
            let resp = Frame::new()
                .fill(tokens.surface_2)
                .stroke(Stroke::new(
                    1.0_f32,
                    Color32::from_rgba_unmultiplied(
                        status_color.r(),
                        status_color.g(),
                        status_color.b(),
                        95,
                    ),
                ))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::symmetric(14, 9))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (cr, cresp) = ui.allocate_exact_size(vec2(13.0, 13.0), Sense::click());
                        paint_icon(
                            ui.painter(),
                            cr,
                            if collapsed {
                                IconKind::ChevronRight
                            } else {
                                IconKind::ChevronDown
                            },
                            tokens.ink_2,
                            1.5,
                        );
                        let label_resp = ui.add(
                            egui::Button::new(
                                RichText::new(format!("{agent_name} ({agent_type})"))
                                    .strong()
                                    .size(12.5)
                                    .color(tokens.ink),
                            )
                            .frame(false),
                        );
                        if cresp.clicked() || label_resp.clicked() {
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
                                low_cpu,
                                tokens,
                                actions,
                            );
                        }
                    }
                });
            let stripe = Rect::from_min_max(
                pos2(resp.response.rect.min.x + 2.0, resp.response.rect.min.y + 8.0),
                pos2(resp.response.rect.min.x + 4.5, resp.response.rect.max.y - 8.0),
            );
            ui.painter()
                .rect_filled(stripe, CornerRadius::same(2), status_color);
            ui.add_space(6.0);
        }
        ContentBlock::AgentList { agents, .. } => {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Agents:").size(11.5).color(tokens.ink_3));
                for a in agents {
                    Frame::new()
                        .fill(tokens.surface_2)
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(6, 2))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(&a.display_name)
                                    .size(11.0)
                                    .color(tokens.accent_2),
                            );
                        });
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
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (ir, _) = ui.allocate_exact_size(vec2(15.0, 15.0), Sense::hover());
                        paint_icon(ui.painter(), ir, IconKind::ListChecks, tokens.accent, 1.6);
                        ui.label(RichText::new("Plan").strong().color(tokens.accent));
                    });
                    ui.add_space(4.0);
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
            ui.add_space(6.0);
        }
        ContentBlock::AskUser {
            questions, skipped, ..
        } => {
            ui.label(
                RichText::new(if *skipped {
                    format!("Question ({}) — skipped", questions.len())
                } else {
                    format!("Question ({})", questions.len())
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
            ui.horizontal(|ui| {
                let (ir, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                paint_icon(ui.painter(), ir, IconKind::Paperclip, tokens.ink_2, 1.4);
                ui.label(RichText::new(format!("{label}{sz}")).size(12.0).color(tokens.ink_2));
            });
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
                .inner_margin(Margin::same(12))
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
                        ui.add_space(4.0);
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
            ui.add_space(6.0);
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
        .stroke(Stroke::new(1.0_f32, tokens.line))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(10))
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

// Lucian #455 Tool call / AskUser approval card
fn render_active_ask_user(
    ui: &mut Ui,
    state: &mut AppState,
    tokens: &ThemeTokens,
    actions: &mut Vec<UiAction>,
) {
    let Some(ask) = state.ask_user.as_mut() else {
        return;
    };
    elevated_card(tokens, 16, Margin::same(16)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let (ir, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
            paint_icon(ui.painter(), ir, IconKind::Shield, tokens.accent, 1.7);
            ui.label(
                RichText::new("Input Needed")
                    .strong()
                    .size(14.5)
                    .color(tokens.accent),
            );
        });
        ui.add_space(10.0);

        for (q_idx, q) in ask.questions.iter().enumerate() {
            ui.label(RichText::new(&q.question).strong().size(13.5).color(tokens.ink));
            ui.add_space(4.0);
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
            ui.add_space(4.0);
            Frame::new()
                .fill(tokens.surface_2)
                .stroke(Stroke::new(1.0_f32, tokens.line_2))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(
                        egui::TextEdit::singleline(&mut ask.other_text[q_idx])
                            .frame(false)
                            .hint_text("Other (optional)")
                            .desired_width(ui.available_width()),
                    );
                });
            ui.add_space(8.0);
        }

        ui.horizontal(|ui| {
            if primary_pill_button(ui, "Submit", Some(IconKind::Check), tokens, 110.0, 34.0)
                .clicked()
            {
                let answers = ask.build_answers();
                actions.push(UiAction::RespondAskUser {
                    tool_call_id: ask.tool_call_id.clone(),
                    answers,
                    skipped: false,
                });
            }
            if secondary_pill_button(ui, "Skip", Some(IconKind::X), tokens, 86.0, 34.0).clicked() {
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
