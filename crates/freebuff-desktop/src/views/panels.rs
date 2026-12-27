use egui::{CornerRadius, Frame, Margin, RichText, Stroke, Ui};
use freebuff_protocol::UiPanel;

use crate::state::AppState;
use crate::theme::ThemeTokens;
use crate::views::UiAction;

pub fn render_inspector_panel(
    ui: &mut Ui,
    panel: UiPanel,
    state: &mut AppState,
    tokens: &ThemeTokens,
    actions: &mut Vec<UiAction>,
) {
    ui.add_space(6.0);
    let title = match panel {
        UiPanel::Models => "Models & Session",
        UiPanel::Queue => "Message Queue",
        UiPanel::Todo => "Todo Checklist",
        UiPanel::Review => "Review Diff",
        UiPanel::Byok => "BYOK Providers",
        UiPanel::History => "Chat History",
        UiPanel::Diagnostics => "Diagnostics",
        UiPanel::Feedback => "Feedback",
        UiPanel::Help => "Help & Shortcuts",
    };

    ui.horizontal(|ui| {
        ui.label(RichText::new(title).size(15.0).strong().color(tokens.ink));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("✕").on_hover_text("Close panel (Esc)").clicked() {
                actions.push(UiAction::OpenPanel(None));
            }
        });
    });
    ui.separator();

    egui::ScrollArea::vertical()
        .id_salt(("inspector_scroll", title))
        .auto_shrink([false, false])
        .show(ui, |ui| match panel {
            UiPanel::Models => render_models_panel(ui, state, tokens, actions),
            UiPanel::Queue => render_queue_panel(ui, state, tokens, actions),
            UiPanel::Todo => render_todo_panel(ui, state, tokens),
            UiPanel::Review => render_review_panel(ui, state, tokens, actions),
            UiPanel::Byok => render_byok_panel(ui, state, tokens, actions),
            UiPanel::History => render_history_panel(ui, state, tokens, actions),
            UiPanel::Diagnostics => render_diagnostics_panel(ui, state, tokens, actions),
            UiPanel::Feedback => render_feedback_panel(ui, state, tokens, actions),
            UiPanel::Help => render_help_panel(ui, state, tokens),
        });
}

fn render_models_panel(
    ui: &mut Ui,
    state: &AppState,
    tokens: &ThemeTokens,
    actions: &mut Vec<UiAction>,
) {
    // Cloud Account Card
    Frame::new()
        .fill(tokens.surface_2)
        .stroke(Stroke::new(1.0_f32, tokens.line_2))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if state.authenticated {
                let email = state
                    .user
                    .as_ref()
                    .map(|u| u.email.as_str())
                    .unwrap_or("Freebuff Cloud");
                ui.horizontal(|ui| {
                    let (ir, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                    crate::ui_kit::paint_icon(
                        ui.painter(),
                        ir,
                        crate::ui_kit::IconKind::User,
                        tokens.mint,
                        1.6,
                    );
                    ui.label(RichText::new(email).strong().size(12.5).color(tokens.ink));
                });
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!(
                        "Session: {}",
                        state.session_status.as_deref().unwrap_or("none")
                    ))
                    .size(12.0)
                    .color(if state.slot_active {
                        tokens.mint
                    } else {
                        tokens.ink_2
                    }),
                );
                if let Some(active) = &state.active_model {
                    ui.label(RichText::new(format!("Active: {active}")).size(11.5).color(tokens.ink_2));
                }
                if let Some(pos) = state.queue_position {
                    ui.label(RichText::new(format!("Queue position: #{pos}")).size(11.5).color(tokens.warn));
                }
                if let Some(exp) = &state.expires_at {
                    ui.label(RichText::new(format!("Expires: {exp}")).size(11.0).color(tokens.ink_3));
                }
                if let Some(msg) = &state.admission_message {
                    ui.label(RichText::new(msg).size(11.5).color(tokens.warn));
                }
                if let Some(err) = &state.session_failure {
                    ui.label(RichText::new(err).size(11.5).color(tokens.danger));
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if crate::ui_kit::secondary_pill_button(
                        ui,
                        "Refresh",
                        Some(crate::ui_kit::IconKind::Refresh),
                        tokens,
                        92.0,
                        30.0,
                    )
                    .clicked()
                    {
                        actions.push(UiAction::RefreshSession);
                    }
                    if state.slot_active {
                        if crate::ui_kit::secondary_pill_button(
                            ui,
                            "End Session",
                            Some(crate::ui_kit::IconKind::X),
                            tokens,
                            110.0,
                            30.0,
                        )
                        .clicked()
                        {
                            actions.push(UiAction::EndSession);
                        }
                    } else if crate::ui_kit::primary_pill_button(
                        ui,
                        "Start Session",
                        Some(crate::ui_kit::IconKind::Cloud),
                        tokens,
                        118.0,
                        30.0,
                    )
                    .clicked()
                    {
                        actions.push(UiAction::ConfirmAdmission);
                    }
                });
            } else {
                ui.horizontal(|ui| {
                    let (ir, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                    crate::ui_kit::paint_icon(
                        ui.painter(),
                        ir,
                        crate::ui_kit::IconKind::CloudOff,
                        tokens.warn,
                        1.6,
                    );
                    ui.label(
                        RichText::new("Not signed in to Freebuff Cloud")
                            .strong()
                            .size(12.5)
                            .color(tokens.ink),
                    );
                });
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Sign in to fetch the live model catalog and admit free cloud sessions.")
                        .size(11.5)
                        .color(tokens.ink_2),
                );
                ui.add_space(8.0);
                if crate::ui_kit::primary_pill_button(
                    ui,
                    "Sign in to Cloud",
                    Some(crate::ui_kit::IconKind::Cloud),
                    tokens,
                    ui.available_width(),
                    32.0,
                )
                .clicked()
                {
                    actions.push(UiAction::OpenLoginScreen);
                }
            }
        });

    ui.add_space(12.0);
    ui.label(
        RichText::new(if state.catalog_mode {
            "AVAILABLE MODELS (LIVE CATALOG)"
        } else {
            "AVAILABLE MODELS (FALLBACK)"
        })
        .size(10.5)
        .strong()
        .color(tokens.ink_3),
    );
    ui.add_space(4.0);
    if state.models.is_empty() {
        ui.label(
            RichText::new("No catalog rows loaded yet. Sign in or click Refresh.")
                .size(12.0)
                .color(tokens.ink_3),
        );
        return;
    }

    for model in &state.models {
        let selected = state.selected_model.as_deref() == Some(model.id.as_str());
        Frame::new()
            .fill(if selected {
                tokens.accent_soft
            } else {
                tokens.surface_2
            })
            .stroke(Stroke::new(
                1.0_f32,
                if selected { tokens.accent } else { tokens.line },
            ))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(&model.label)
                                    .strong()
                                    .size(13.0)
                                    .color(if selected { tokens.accent } else { tokens.ink }),
                            )
                            .frame(false),
                        )
                        .clicked()
                    {
                        actions.push(UiAction::SelectModel(model.id.clone()));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let badge_label = model.price_label.as_deref().unwrap_or(if model.free {
                            "FREE"
                        } else {
                            "PRO"
                        });
                        let badge_color = if model.free { tokens.mint } else { tokens.warn };
                        Frame::new()
                            .fill(egui::Color32::from_rgba_unmultiplied(
                                badge_color.r(),
                                badge_color.g(),
                                badge_color.b(),
                                28,
                            ))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::symmetric(6, 2))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(badge_label)
                                        .size(9.5)
                                        .strong()
                                        .color(badge_color),
                                );
                            });
                    });
                });
                if let Some(desc) = &model.description {
                    ui.label(RichText::new(desc).size(11.5).color(tokens.ink_2));
                }
                if selected && !model.reasoning_efforts.is_empty() {
                    ui.add_space(6.0);
                    ui.label(RichText::new("Reasoning Effort").size(10.5).color(tokens.ink_3));
                    ui.add_space(2.0);
                    let refs: Vec<&str> = model.reasoning_efforts.iter().map(|s| s.as_str()).collect();
                    let active_idx = state
                        .reasoning_effort
                        .as_deref()
                        .and_then(|cur| refs.iter().position(|e| *e == cur))
                        .unwrap_or(0);
                    if let Some(next_idx) = crate::ui_kit::segmented_control(
                        ui,
                        &format!("effort_{}", model.id),
                        &refs,
                        active_idx,
                        tokens,
                        state.low_cpu.enabled,
                    ) {
                        if let Some(chosen) = refs.get(next_idx) {
                            actions.push(UiAction::SetReasoningEffort {
                                model: model.id.clone(),
                                effort: Some((*chosen).to_string()),
                            });
                        }
                    }
                }
            });
        ui.add_space(6.0);
    }
}

fn render_queue_panel(
    ui: &mut Ui,
    state: &mut AppState,
    tokens: &ThemeTokens,
    actions: &mut Vec<UiAction>,
) {
    ui.horizontal(|ui| {
        let pause_label = if state.queue_paused {
            "▶ Resume Queue"
        } else {
            "⏸ Pause Queue"
        };
        if ui.small_button(pause_label).clicked() {
            actions.push(UiAction::QueueTogglePause);
        }
        if !state.queue_items.is_empty() && ui.small_button("Clear All").clicked() {
            actions.push(UiAction::QueueClear);
        }
    });
    ui.add_space(6.0);

    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut state.queue_new_input)
                .hint_text("Add queued prompt...")
                .desired_width((ui.available_width() - 60.0).max(80.0)),
        );
        if ui.small_button("Add").clicked() && !state.queue_new_input.trim().is_empty() {
            let text = std::mem::take(&mut state.queue_new_input);
            actions.push(UiAction::QueueAdd(text));
        }
    });
    ui.add_space(8.0);

    if state.queue_items.is_empty() {
        ui.label(RichText::new("Queue is empty.").size(12.0).color(tokens.ink_3));
        return;
    }

    let count = state.queue_items.len();
    let mut edit_request: Option<(String, String)> = None;
    for (idx, item) in state.queue_items.iter().enumerate() {
        Frame::new()
            .fill(tokens.surface_2)
            .stroke(Stroke::new(1.0_f32, tokens.line))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::same(8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if state.queue_edit_id.as_deref() == Some(&item.id) {
                    ui.add(
                        egui::TextEdit::multiline(&mut state.queue_edit_text)
                            .desired_rows(2)
                            .desired_width(ui.available_width()),
                    );
                    ui.horizontal(|ui| {
                        if ui.small_button("Save").clicked() {
                            actions.push(UiAction::QueueEdit {
                                id: item.id.clone(),
                                content: state.queue_edit_text.clone(),
                            });
                            state.queue_edit_id = None;
                        }
                        if ui.small_button("Cancel").clicked() {
                            state.queue_edit_id = None;
                        }
                    });
                } else {
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("{}. {}", idx + 1, item.content)).size(12.5),
                        )
                        .wrap(),
                    );
                    ui.horizontal(|ui| {
                        if idx > 0 && ui.small_button("↑").clicked() {
                            actions.push(UiAction::QueueMove {
                                id: item.id.clone(),
                                to_index: idx - 1,
                            });
                        }
                        if idx + 1 < count && ui.small_button("↓").clicked() {
                            actions.push(UiAction::QueueMove {
                                id: item.id.clone(),
                                to_index: idx + 1,
                            });
                        }
                        if ui.small_button("Edit").clicked() {
                            edit_request = Some((item.id.clone(), item.content.clone()));
                        }
                        if ui.small_button("Delete").clicked() {
                            actions.push(UiAction::QueueRemove(item.id.clone()));
                        }
                    });
                }
            });
        ui.add_space(4.0);
    }
    if let Some((id, content)) = edit_request {
        state.queue_edit_id = Some(id);
        state.queue_edit_text = content;
    }
}

fn render_todo_panel(ui: &mut Ui, state: &AppState, tokens: &ThemeTokens) {
    if state.todos.is_empty() {
        ui.label(
            RichText::new("No checklist items reported by the agent yet.")
                .size(12.0)
                .color(tokens.ink_3),
        );
        return;
    }
    let done = state.todos.iter().filter(|t| t.completed).count();
    let total = state.todos.len();
    ui.label(
        RichText::new(format!("Progress: {done}/{total}"))
            .strong()
            .color(tokens.mint),
    );
    ui.add_space(6.0);
    for todo in &state.todos {
        ui.horizontal_top(|ui| {
            ui.label(
                RichText::new(if todo.completed { "☑" } else { "☐" }).color(if todo.completed {
                    tokens.mint
                } else {
                    tokens.ink_3
                }),
            );
            let mut text = RichText::new(&todo.task).size(12.5);
            if todo.completed {
                text = text.strikethrough().color(tokens.ink_3);
            }
            ui.add(egui::Label::new(text).wrap());
        });
    }
}

fn render_review_panel(
    ui: &mut Ui,
    state: &mut AppState,
    tokens: &ThemeTokens,
    actions: &mut Vec<UiAction>,
) {
    ui.horizontal(|ui| {
        if ui.small_button("↻ Refresh Git Diff").clicked() {
            actions.push(UiAction::GetReviewDiff);
        }
        if !state.review_files.is_empty()
            && ui
                .selectable_label(state.review_selected_file.is_none(), "All files")
                .clicked()
        {
            state.review_selected_file = None;
        }
    });
    ui.add_space(6.0);

    if state.review_files.is_empty() && state.review_raw_diff.is_empty() {
        ui.label(
            RichText::new("Working tree is clean (no uncommitted diffs).")
                .size(12.0)
                .color(tokens.ink_3),
        );
        return;
    }

    for f in &state.review_files {
        let selected = state.review_selected_file.as_deref() == Some(f.path.as_str());
        ui.horizontal(|ui| {
            if ui
                .selectable_label(
                    selected,
                    RichText::new(format!("{} {}", f.status, f.path))
                        .monospace()
                        .size(11.5),
                )
                .clicked()
            {
                state.review_selected_file = if selected {
                    None
                } else {
                    Some(f.path.clone())
                };
            }
            ui.label(
                RichText::new(format!("+{}", f.additions))
                    .size(10.5)
                    .color(tokens.mint),
            );
            ui.label(
                RichText::new(format!("-{}", f.deletions))
                    .size(10.5)
                    .color(tokens.danger),
            );
        });
    }

    let selected_untracked = state
        .review_selected_file
        .as_deref()
        .and_then(|sel| state.review_files.iter().find(|f| f.path == sel))
        .is_some_and(|f| f.status == "??" || f.status == "?");

    ui.add_space(8.0);
    Frame::new()
        .fill(tokens.code_bg)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut show = state.review_selected_file.is_none();
            let mut shown_lines = 0usize;
            for line in state.review_raw_diff.lines().take(500) {
                if let Some(sel) = &state.review_selected_file {
                    if line.starts_with("diff --git ") {
                        show = line.ends_with(&format!(" b/{sel}"));
                    }
                }
                if !show {
                    continue;
                }
                shown_lines += 1;
                let color = if line.starts_with('+') && !line.starts_with("+++") {
                    tokens.mint
                } else if line.starts_with('-') && !line.starts_with("---") {
                    tokens.danger
                } else if line.starts_with("@@") || line.starts_with("diff --git ") {
                    tokens.accent_2
                } else {
                    tokens.ink_2
                };
                ui.add(
                    egui::Label::new(RichText::new(line).monospace().size(11.0).color(color))
                        .wrap(),
                );
            }
            if shown_lines == 0 {
                let notice = if selected_untracked {
                    "Untracked file (not in git diff yet)"
                } else {
                    "No diff hunks for selection."
                };
                ui.label(RichText::new(notice).size(11.5).color(tokens.ink_3));
            }
        });
}

fn render_byok_panel(
    ui: &mut Ui,
    state: &mut AppState,
    tokens: &ThemeTokens,
    actions: &mut Vec<UiAction>,
) {
    ui.add(
        egui::Label::new(RichText::new(&state.byok_summary).size(12.0).color(tokens.ink_2))
            .wrap()
            .selectable(true),
    );
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if ui.small_button("List").clicked() {
            actions.push(UiAction::RunByokCommand("list".to_string()));
        }
        if ui.small_button("Disable BYOK").clicked() {
            actions.push(UiAction::RunByokCommand("off".to_string()));
        }
        if ui.small_button("Refresh").clicked() {
            actions.push(UiAction::GetByokStatus);
        }
    });
    ui.add_space(8.0);
    ui.label(RichText::new("Run /byok command:").size(12.0).color(tokens.ink_2));
    ui.add(
        egui::TextEdit::singleline(&mut state.byok_cmd_input)
            .hint_text("e.g. add openrouter env:OPENROUTER_API_KEY")
            .desired_width(ui.available_width()),
    );
    if ui.small_button("Execute /byok").clicked() && !state.byok_cmd_input.trim().is_empty() {
        let args = std::mem::take(&mut state.byok_cmd_input);
        actions.push(UiAction::RunByokCommand(args));
    }
}

fn render_history_panel(
    ui: &mut Ui,
    state: &AppState,
    tokens: &ThemeTokens,
    actions: &mut Vec<UiAction>,
) {
    if ui.small_button("↻ Refresh").clicked() {
        actions.push(UiAction::ListHistory);
    }
    ui.add_space(6.0);
    for entry in &state.history {
        let title = entry
            .title
            .as_deref()
            .filter(|t| !t.is_empty())
            .unwrap_or(&entry.last_prompt);
        Frame::new()
            .fill(tokens.surface_2)
            .stroke(Stroke::new(1.0_f32, tokens.line))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::same(8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(title).strong().size(12.5).color(tokens.ink));
                ui.label(
                    RichText::new(format!("{} message(s)", entry.message_count))
                        .size(10.5)
                        .color(tokens.ink_3),
                );
                ui.horizontal(|ui| {
                    if !entry.unreadable && ui.small_button("Resume").clicked() {
                        actions.push(UiAction::ResumeChat(entry.chat_id.clone()));
                    }
                    if ui.small_button("Delete").clicked() {
                        actions.push(UiAction::DeleteChat(entry.chat_id.clone()));
                    }
                });
            });
        ui.add_space(4.0);
    }
}

fn render_diagnostics_panel(
    ui: &mut Ui,
    state: &AppState,
    tokens: &ThemeTokens,
    actions: &mut Vec<UiAction>,
) {
    ui.horizontal(|ui| {
        if ui.small_button("↻ Refresh").clicked() {
            actions.push(UiAction::GetDiagnostics);
        }
        if ui.small_button("Copy").clicked() {
            actions.push(UiAction::CopyText(state.diagnostics_text.clone()));
        }
    });
    ui.add_space(6.0);
    ui.label(
        RichText::new(format!(
            "Rust UI Stats:\n- Runtime Backend: {}\n- Low-CPU Mode: {}\n- Max Stream FPS: {}\n- Cached MD segments: {}\n- MD cache hits: {}\n- Tail parses: {}\n- Stream deltas received: {}\n- Indexed files: {}",
            state.backend_label,
            state.low_cpu.enabled,
            state.low_cpu.max_stream_fps,
            state.md_stats.cached_segments,
            state.md_stats.settled_hits,
            state.md_stats.tail_parses,
            state.total_deltas_received,
            state.indexed_files.len(),
        ))
        .monospace()
        .size(11.5)
        .color(tokens.mint),
    );
    ui.add_space(8.0);
    ui.add(
        egui::Label::new(
            RichText::new(&state.diagnostics_text)
                .monospace()
                .size(11.5)
                .color(tokens.ink_2),
        )
        .wrap()
        .selectable(true),
    );
}

fn render_feedback_panel(
    ui: &mut Ui,
    state: &mut AppState,
    tokens: &ThemeTokens,
    actions: &mut Vec<UiAction>,
) {
    ui.label(RichText::new("Share feedback about Freebuff:").size(12.5).color(tokens.ink_2));
    ui.add(
        egui::TextEdit::multiline(&mut state.feedback_text)
            .desired_rows(5)
            .desired_width(ui.available_width()),
    );
    if ui.button("Send /feedback").clicked() && !state.feedback_text.trim().is_empty() {
        let msg = std::mem::take(&mut state.feedback_text);
        actions.push(UiAction::RunSlashCommand(format!("/feedback {msg}")));
        actions.push(UiAction::ShowToast("Feedback submitted".to_string()));
    }
}

fn render_help_panel(ui: &mut Ui, state: &AppState, tokens: &ThemeTokens) {
    ui.label(RichText::new("Keyboard Shortcuts").strong().color(tokens.ink));
    for (k, d) in [
        ("Enter", "Send message (or run slash/bash)"),
        ("Shift+Enter", "Insert newline"),
        ("Tab / ↑ / ↓", "Navigate slash or @ mention popup"),
        ("Esc", "Stop active turn or close inspector"),
        ("Ctrl+N", "Start new chat"),
        ("Ctrl+B", "Toggle left sidebar"),
        ("Ctrl+L", "Toggle Dark / Light theme"),
    ] {
        ui.horizontal(|ui| {
            ui.label(RichText::new(k).monospace().strong().color(tokens.accent));
            ui.label(RichText::new(d).size(12.0).color(tokens.ink_2));
        });
    }
    ui.add_space(10.0);
    ui.label(
        RichText::new(format!("Slash Commands ({})", state.slash_commands.len()))
            .strong()
            .color(tokens.ink),
    );
    for cmd in &state.slash_commands {
        ui.horizontal_top(|ui| {
            ui.label(
                RichText::new(format!("/{}", cmd.id))
                    .monospace()
                    .size(11.5)
                    .color(tokens.mint),
            );
            ui.add(
                egui::Label::new(RichText::new(&cmd.description).size(11.5).color(tokens.ink_2))
                    .wrap(),
            );
        });
    }
}
