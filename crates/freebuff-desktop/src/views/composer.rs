/* Adapted from Lucian UX/UI Prompt #451 (Mention picker) & #452 (AI prompt box)
 * MIT License (c) 2026 Seokwoooo · https://lucianlabs.dev/uxui-prompt/#451
 * Floating centered prompt box with Apple Design depth, crisp vector icons, and
 * zero-lag pre-TextEdit key handling.
 */

use egui::{
    pos2, vec2, Align, Color32, CornerRadius, Frame, Layout, Margin, Rect, RichText, Sense,
    Shadow, Stroke, Ui,
};
use freebuff_protocol::{PendingAttachment, StreamStatus, UiPanel};

use crate::state::AppState;
use crate::theme::ThemeTokens;
use crate::ui_kit::{icon_button, paint_icon, IconKind};
use crate::views::UiAction;

const COLUMN_MAX_W: f32 = 800.0;

pub fn render_composer(
    ui: &mut Ui,
    state: &mut AppState,
    tokens: &ThemeTokens,
    actions: &mut Vec<UiAction>,
) {
    let total_w = ui.available_width();
    let col_w = total_w.min(COLUMN_MAX_W);
    let side_pad = ((total_w - col_w) * 0.5).max(0.0);

    ui.horizontal(|ui| {
        if side_pad > 0.0 {
            ui.add_space(side_pad);
        }
        ui.allocate_ui(vec2(col_w, 0.0), |ui| {
            ui.set_width(col_w);
            render_composer_inner(ui, state, tokens, actions);
        });
    });
}

fn render_composer_inner(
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
        if ui.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
            state.autocomplete_index = (state.autocomplete_index + 1) % popup_len;
        } else if ui.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
            state.autocomplete_index = (state.autocomplete_index + popup_len - 1) % popup_len;
        }

        // Lucian #451 rounded popover above the composer.
        Frame::new()
            .fill(tokens.surface)
            .stroke(Stroke::new(1.0_f32, tokens.line_2))
            .corner_radius(CornerRadius::same(14))
            .inner_margin(Margin::same(6))
            .shadow(Shadow {
                offset: [0, 4],
                blur: 16,
                spread: 0,
                color: Color32::from_black_alpha(if tokens.is_light { 16 } else { 80 }),
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if !slash_matches.is_empty() {
                    for (idx, (id, desc)) in slash_matches.iter().enumerate() {
                        let selected = idx == state.autocomplete_index;
                        let bg = if selected {
                            tokens.accent_soft
                        } else {
                            Color32::TRANSPARENT
                        };
                        Frame::new()
                            .fill(bg)
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(8, 4))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(format!("/{id}"))
                                                    .strong()
                                                    .size(12.5)
                                                    .color(if selected {
                                                        tokens.accent
                                                    } else {
                                                        tokens.ink
                                                    }),
                                            )
                                            .frame(false),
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
                        let bg = if selected {
                            tokens.accent_soft
                        } else {
                            Color32::TRANSPARENT
                        };
                        Frame::new()
                            .fill(bg)
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(8, 4))
                            .show(ui, |ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(format!("@ {file_path}"))
                                                .monospace()
                                                .size(12.0)
                                                .color(if selected {
                                                    tokens.accent
                                                } else {
                                                    tokens.ink
                                                }),
                                        )
                                        .frame(false),
                                    )
                                    .clicked()
                                {
                                    state.apply_file_mention(file_path);
                                }
                            });
                    }
                }
            });
        ui.add_space(6.0);
    }

    // Pending attachment pills (from drag-and-drop) — zero Vec clone per frame.
    if !state.pending_attachments.is_empty() {
        ui.horizontal_wrapped(|ui| {
            for (idx, att) in state.pending_attachments.iter().enumerate() {
                let (icon, label) = match att {
                    PendingAttachment::Image { filename, .. } => {
                        (IconKind::Paperclip, filename.clone())
                    }
                    PendingAttachment::File { filename, .. } => {
                        (IconKind::Paperclip, filename.clone())
                    }
                    PendingAttachment::Text { char_count, .. } => {
                        (IconKind::Message, format!("{char_count} chars"))
                    }
                };
                Frame::new()
                    .fill(tokens.accent_soft)
                    .stroke(Stroke::new(
                        1.0_f32,
                        Color32::from_rgba_unmultiplied(
                            tokens.accent.r(),
                            tokens.accent.g(),
                            tokens.accent.b(),
                            70,
                        ),
                    ))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(8, 3))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (ir, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                            paint_icon(ui.painter(), ir, icon, tokens.accent, 1.4);
                            ui.label(RichText::new(label).size(11.5).color(tokens.accent));
                            if icon_button(
                                ui,
                                IconKind::X,
                                16.0,
                                tokens.accent,
                                tokens.surface_3,
                                "Remove attachment",
                            )
                            .clicked()
                            {
                                actions.push(UiAction::RemoveAttachment(idx));
                            }
                        });
                    });
            }
        });
        ui.add_space(5.0);
    }

    let is_busy = state.stream_status != StreamStatus::Idle;
    let edit_id = egui::Id::new("freebuff_composer_input");
    let was_focused = ui.ctx().memory(|m| m.has_focus(edit_id));
    let mut enter_send = false;
    if was_focused {
        if popup_len > 0 {
            let tab_accept =
                ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab));
            let enter_accept =
                ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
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
            enter_send = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
        }
    }

    let border_color = if state.bash_mode {
        tokens.warn
    } else if was_focused || !state.input_text.trim().is_empty() {
        tokens.accent
    } else {
        tokens.line_2
    };

    // Lucian #452 elevated floating prompt box
    Frame::new()
        .fill(tokens.surface)
        .stroke(Stroke::new(1.5_f32, border_color))
        .corner_radius(CornerRadius::same(20))
        .inner_margin(Margin::symmetric(16, 11))
        .shadow(Shadow {
            offset: [0, 6],
            blur: 20,
            spread: 0,
            color: Color32::from_black_alpha(if tokens.is_light { 16 } else { 90 }),
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());

            let hint = if state.bash_mode {
                "Bash mode: enter a shell command (Enter to run)…"
            } else {
                "Ask Freebuff anything… (/ commands, @ files, ! bash, Shift+Enter newline)"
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
                if ui.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
                    state.history_prev();
                } else if ui.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                    state.history_next();
                }
            }

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if icon_button(
                    ui,
                    IconKind::At,
                    26.0,
                    tokens.ink_2,
                    tokens.surface_2,
                    "Mention a file (native Rust index)",
                )
                .clicked()
                    && !state.input_text.ends_with('@')
                {
                    if !state.input_text.is_empty() && !state.input_text.ends_with(' ') {
                        state.input_text.push(' ');
                    }
                    state.input_text.push('@');
                }
                if icon_button(
                    ui,
                    IconKind::Slash,
                    26.0,
                    tokens.ink_2,
                    tokens.surface_2,
                    "Slash commands & skills",
                )
                .clicked()
                    && !state.input_text.starts_with('/')
                {
                    state.input_text = format!("/{}", state.input_text);
                }

                // Bash mode pill
                let bash_fg = if state.bash_mode {
                    tokens.accent_ink
                } else {
                    tokens.ink_2
                };
                let bash_bg = if state.bash_mode {
                    tokens.warn
                } else {
                    tokens.surface_2
                };
                let bash_w = if state.bash_mode { 68.0 } else { 28.0 };
                let (br, bresp) = ui.allocate_exact_size(vec2(bash_w, 26.0), Sense::click());
                ui.painter().rect(
                    br,
                    CornerRadius::same(13),
                    bash_bg,
                    Stroke::new(1.0_f32, tokens.line),
                    egui::StrokeKind::Inside,
                );
                paint_icon(
                    ui.painter(),
                    Rect::from_center_size(pos2(br.min.x + 14.0, br.center().y), vec2(13.0, 13.0)),
                    IconKind::Terminal,
                    bash_fg,
                    1.5,
                );
                if state.bash_mode {
                    ui.painter().text(
                        pos2(br.min.x + 26.0, br.center().y),
                        egui::Align2::LEFT_CENTER,
                        "BASH",
                        egui::FontId::proportional(10.5),
                        bash_fg,
                    );
                }
                if bresp.on_hover_text("Toggle bash command mode").clicked() {
                    state.bash_mode = !state.bash_mode;
                }

                // Model selector pill
                let model_label = state
                    .active_model
                    .as_deref()
                    .or(state.selected_model.as_deref())
                    .unwrap_or("Select model");
                let model_short = if model_label.len() > 26 {
                    format!("{}…", &model_label[..25])
                } else {
                    model_label.to_string()
                };
                let font = egui::FontId::proportional(11.5);
                let galley = ui
                    .painter()
                    .layout_no_wrap(model_short, font, tokens.ink_2);
                let mw = galley.size().x + 32.0;
                let (mr, mresp) = ui.allocate_exact_size(vec2(mw, 26.0), Sense::click());
                ui.painter().rect(
                    mr,
                    CornerRadius::same(13),
                    if mresp.hovered() {
                        tokens.surface_3
                    } else {
                        tokens.surface_2
                    },
                    Stroke::new(1.0_f32, tokens.line),
                    egui::StrokeKind::Inside,
                );
                paint_icon(
                    ui.painter(),
                    Rect::from_center_size(pos2(mr.min.x + 13.0, mr.center().y), vec2(12.0, 12.0)),
                    IconKind::Layers,
                    tokens.ink_2,
                    1.4,
                );
                ui.painter().galley(
                    pos2(mr.min.x + 24.0, mr.center().y - galley.size().y * 0.5),
                    galley,
                    tokens.ink_2,
                );
                if mresp.on_hover_text("Open model & session selector").clicked() {
                    actions.push(UiAction::OpenPanel(Some(UiPanel::Models)));
                }

                if !state.queue_items.is_empty()
                    && ui
                        .add(
                            egui::Button::new(
                                RichText::new(format!("Queue: {}", state.queue_items.len()))
                                    .size(11.0)
                                    .color(tokens.warn),
                            )
                            .fill(tokens.surface_2)
                            .corner_radius(CornerRadius::same(12)),
                        )
                        .clicked()
                {
                    actions.push(UiAction::OpenPanel(Some(UiPanel::Queue)));
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let can_send = !state.input_text.trim().is_empty()
                        || !state.pending_attachments.is_empty();

                    // Circular Send button (or Stop button when busy and input empty)
                    let mut send_clicked = false;
                    if is_busy && !can_send {
                        let (sr, sresp) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
                        ui.painter()
                            .rect_filled(sr, CornerRadius::same(16), tokens.danger);
                        paint_icon(
                            ui.painter(),
                            sr.shrink(8.0),
                            IconKind::Stop,
                            tokens.accent_ink,
                            1.8,
                        );
                        if sresp.on_hover_text("Stop running turn (Esc)").clicked() {
                            actions.push(UiAction::StopRun);
                        }
                    } else {
                        let (sr, sresp) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
                        let draw_r = if can_send && sresp.is_pointer_button_down_on() {
                            sr.shrink(1.0)
                        } else {
                            sr
                        };
                        let bg = if can_send {
                            if state.bash_mode {
                                tokens.warn
                            } else {
                                tokens.accent
                            }
                        } else {
                            tokens.surface_3
                        };
                        let fg = if can_send {
                            tokens.accent_ink
                        } else {
                            tokens.ink_3
                        };
                        ui.painter().rect_filled(draw_r, CornerRadius::same(16), bg);
                        paint_icon(ui.painter(), draw_r.shrink(7.0), IconKind::Send, fg, 2.0);
                        let tip = if state.bash_mode {
                            "Run command (Enter)"
                        } else if is_busy {
                            "Queue message (Enter)"
                        } else {
                            "Send message (Enter)"
                        };
                        send_clicked = can_send && sresp.on_hover_text(tip).clicked();

                        if is_busy {
                            let (stop_r, stop_resp) =
                                ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
                            ui.painter()
                                .rect_filled(stop_r, CornerRadius::same(16), tokens.danger);
                            paint_icon(
                                ui.painter(),
                                stop_r.shrink(8.0),
                                IconKind::Stop,
                                tokens.accent_ink,
                                1.8,
                            );
                            if stop_resp.on_hover_text("Stop running turn (Esc)").clicked() {
                                actions.push(UiAction::StopRun);
                            }
                        }
                    }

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
