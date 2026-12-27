/* Adapted from Lucian UX/UI Prompt #451 (Mention picker) & #452 (AI prompt box)
 * MIT License (c) 2026 Seokwoooo · https://lucianlabs.dev/uxui-prompt/#451
 */

use egui::{CornerRadius, Frame, Key, Margin, RichText, Stroke, Ui};
use freebuff_protocol::{PendingAttachment, StreamStatus, UiPanel};

use crate::state::AppState;
use crate::theme::ThemeTokens;
use crate::views::UiAction;

pub fn render_composer(
    ui: &mut Ui,
    state: &mut AppState,
    tokens: &ThemeTokens,
    actions: &mut Vec<UiAction>,
) {
    // Handle autocomplete keyboard navigation when a popup is active.
    let slash_matches: Vec<(String, String)> = state
        .filtered_slash_commands()
        .into_iter()
        .map(|c| (c.id.clone(), c.description.clone()))
        .collect();
    let mention_matches: Vec<String> = state
        .filtered_file_mentions()
        .into_iter()
        .map(|p| p.to_string())
        .collect();

    let popup_len = if !slash_matches.is_empty() {
        slash_matches.len()
    } else {
        mention_matches.len()
    };

    if popup_len > 0 {
        if state.autocomplete_index >= popup_len {
            state.autocomplete_index = 0;
        }
        if ui.input(|i| i.key_pressed(Key::ArrowDown)) {
            state.autocomplete_index = (state.autocomplete_index + 1) % popup_len;
        } else if ui.input(|i| i.key_pressed(Key::ArrowUp)) {
            state.autocomplete_index = (state.autocomplete_index + popup_len - 1) % popup_len;
        }

        // Lucian #451 rounded popover above the composer.
        Frame::new()
            .fill(tokens.surface_2)
            .stroke(Stroke::new(1.0_f32, tokens.line_2))
            .corner_radius(CornerRadius::same(14))
            .inner_margin(Margin::same(6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if !slash_matches.is_empty() {
                    for (idx, (id, desc)) in slash_matches.iter().enumerate() {
                        let selected = idx == state.autocomplete_index;
                        let bg = if selected {
                            tokens.accent_soft
                        } else {
                            egui::Color32::TRANSPARENT
                        };
                        Frame::new()
                            .fill(bg)
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(8, 4))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    if ui
                                        .selectable_label(
                                            selected,
                                            RichText::new(format!("/{id}"))
                                                .strong()
                                                .color(tokens.accent),
                                        )
                                        .clicked()
                                    {
                                        state.apply_slash_completion(id);
                                    }
                                    ui.label(RichText::new(desc).size(11.5).color(tokens.ink_2));
                                });
                            });
                    }
                } else {
                    for (idx, file_path) in mention_matches.iter().enumerate() {
                        let selected = idx == state.autocomplete_index;
                        if ui
                            .selectable_label(
                                selected,
                                RichText::new(format!("@ {file_path}"))
                                    .monospace()
                                    .size(12.0),
                            )
                            .clicked()
                        {
                            state.apply_file_mention(file_path);
                        }
                    }
                }
            });
        ui.add_space(6.0);
    }

    // Pending attachment pills (from drag-and-drop) — zero Vec clone per frame.
    if !state.pending_attachments.is_empty() {
        ui.horizontal_wrapped(|ui| {
            for (idx, att) in state.pending_attachments.iter().enumerate() {
                let label = match att {
                    PendingAttachment::Image { filename, .. } => format!("🖼 {filename}"),
                    PendingAttachment::File { filename, .. } => format!("📎 {filename}"),
                    PendingAttachment::Text { char_count, .. } => format!("📝 {char_count} chars"),
                };
                Frame::new()
                    .fill(tokens.accent_soft)
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(8, 3))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(label).size(11.5).color(tokens.accent));
                            if ui.small_button("×").clicked() {
                                actions.push(UiAction::RemoveAttachment(idx));
                            }
                        });
                    });
            }
        });
        ui.add_space(4.0);
    }

    // Lucian #452 rounded prompt box
    let is_busy = state.stream_status != StreamStatus::Idle;
    let border_color = if state.bash_mode {
        tokens.warn
    } else if !state.input_text.trim().is_empty() {
        tokens.accent
    } else {
        tokens.line_2
    };

    let edit_id = egui::Id::new("freebuff_composer_input");
    let was_focused = ui.ctx().memory(|m| m.has_focus(edit_id));
    let mut enter_send = false;
    if was_focused {
        if popup_len > 0 {
            let tab_accept = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Tab));
            let enter_accept = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
            if tab_accept || enter_accept {
                if !slash_matches.is_empty() {
                    let id = slash_matches[state.autocomplete_index].0.clone();
                    state.apply_slash_completion(&id);
                } else if !mention_matches.is_empty() {
                    let path = mention_matches[state.autocomplete_index].clone();
                    state.apply_file_mention(&path);
                }
            }
        } else {
            // Consume plain Enter before TextEdit so sending never inserts a stray newline.
            enter_send = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
        }
    }

    Frame::new()
        .fill(tokens.surface_2)
        .stroke(Stroke::new(1.5_f32, border_color))
        .corner_radius(CornerRadius::same(18))
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());

            let hint = if state.bash_mode {
                "Bash mode: enter shell command..."
            } else {
                "Message Freebuff... (/ commands, @ files, ! bash, Shift+Enter newline)"
            };
            let edit = egui::TextEdit::multiline(&mut state.input_text)
                .id(edit_id)
                .hint_text(hint)
                .desired_rows(2)
                .desired_width(ui.available_width())
                .frame(false)
                .lock_focus(true);
            let resp = ui.add(edit);

            // Up/Down navigates history when empty or already browsing.
            if resp.has_focus()
                && popup_len == 0
                && !state.input_text.contains('\n')
                && (state.input_text.is_empty() || state.history_cursor.is_some())
            {
                if ui.input(|i| i.key_pressed(Key::ArrowUp)) {
                    state.history_prev();
                } else if ui.input(|i| i.key_pressed(Key::ArrowDown)) {
                    state.history_next();
                }
            }

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                // Quick triggers
                if ui
                    .small_button(RichText::new("@").strong().color(tokens.ink_2))
                    .on_hover_text("Mention a file (native Rust index)")
                    .clicked()
                    && !state.input_text.ends_with('@')
                {
                    if !state.input_text.is_empty() && !state.input_text.ends_with(' ') {
                        state.input_text.push(' ');
                    }
                    state.input_text.push('@');
                }
                if ui
                    .small_button(RichText::new("/").strong().color(tokens.ink_2))
                    .on_hover_text("Slash commands & skills")
                    .clicked()
                    && !state.input_text.starts_with('/')
                {
                    state.input_text = format!("/{}", state.input_text);
                }
                let bash_text = if state.bash_mode {
                    RichText::new("! BASH").strong().color(tokens.accent_ink)
                } else {
                    RichText::new("!").strong().color(tokens.ink_2)
                };
                if ui
                    .add(egui::Button::new(bash_text).small().fill(if state.bash_mode {
                        tokens.warn
                    } else {
                        egui::Color32::TRANSPARENT
                    }))
                    .on_hover_text("Toggle bash command mode")
                    .clicked()
                {
                    state.bash_mode = !state.bash_mode;
                }

                let model_label = state
                    .active_model
                    .as_deref()
                    .or(state.selected_model.as_deref())
                    .unwrap_or("default model");
                if ui
                    .small_button(RichText::new(model_label).color(tokens.ink_2))
                    .on_hover_text("Open model & session selector")
                    .clicked()
                {
                    actions.push(UiAction::OpenPanel(Some(UiPanel::Models)));
                }

                if !state.queue_items.is_empty()
                    && ui
                        .small_button(
                            RichText::new(format!("Queue: {}", state.queue_items.len()))
                                .color(tokens.warn),
                        )
                        .clicked()
                {
                    actions.push(UiAction::OpenPanel(Some(UiPanel::Queue)));
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if is_busy
                        && ui
                            .add(
                                egui::Button::new(
                                    RichText::new("■ Stop").color(tokens.accent_ink).strong(),
                                )
                                .fill(tokens.danger)
                                .corner_radius(CornerRadius::same(12)),
                            )
                            .on_hover_text("Stop running turn (Esc)")
                            .clicked()
                    {
                        actions.push(UiAction::StopRun);
                    }

                    let can_send = !state.input_text.trim().is_empty()
                        || !state.pending_attachments.is_empty();
                    let send_clicked = ui
                        .add_enabled(
                            can_send,
                            egui::Button::new(
                                RichText::new(if state.bash_mode {
                                    "Run"
                                } else if is_busy {
                                    "Queue"
                                } else {
                                    "Send ↑"
                                })
                                .color(if can_send {
                                    tokens.accent_ink
                                } else {
                                    tokens.ink_3
                                })
                                .strong(),
                            )
                            .fill(if can_send {
                                if state.bash_mode {
                                    tokens.warn
                                } else {
                                    tokens.accent
                                }
                            } else {
                                tokens.surface_3
                            })
                            .corner_radius(CornerRadius::same(12)),
                        )
                        .clicked();

                    if (send_clicked || enter_send) && can_send {
                        let raw = std::mem::take(&mut state.input_text);
                        let attachments = std::mem::take(&mut state.pending_attachments);
                        state.push_input_history(&raw);
                        let trimmed = raw.trim().to_string();
                        if state.bash_mode {
                            state.bash_mode = false;
                            actions.push(UiAction::RunBash(trimmed));
                        } else if trimmed.starts_with('!') && trimmed.len() > 1 {
                            actions.push(UiAction::RunBash(trimmed[1..].to_string()));
                        } else if trimmed.starts_with('/') {
                            actions.push(UiAction::RunSlashCommand(trimmed));
                        } else {
                            actions.push(UiAction::SendMessage {
                                content: raw,
                                attachments,
                            });
                        }
                    }
                });
            });
        });
}
