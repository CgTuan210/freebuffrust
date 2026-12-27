/* Adapted from Lucian UX/UI Prompt #417 (Collapsible sidebar)
 * MIT License (c) 2026 Seokwoooo · https://lucianlabs.dev/uxui-prompt/#417
 * Expanded sidebar + collapsed icon-only rail with vector icons and account card.
 */

use egui::{
    pos2, vec2, Align, CornerRadius, FontId, Frame, Layout, Margin, Rect, RichText, Sense, Stroke,
    Ui,
};
use freebuff_protocol::UiPanel;

use crate::state::AppState;
use crate::theme::{ThemePreset, ThemeTokens};
use crate::ui_kit::{
    brand_mark, icon_button, paint_icon, primary_pill_button, secondary_pill_button, IconKind,
};
use crate::views::UiAction;

fn panel_icon(panel: UiPanel) -> IconKind {
    match panel {
        UiPanel::Models => IconKind::Layers,
        UiPanel::Queue => IconKind::Message,
        UiPanel::Todo => IconKind::ListChecks,
        UiPanel::Review => IconKind::GitDiff,
        UiPanel::Byok => IconKind::Key,
        UiPanel::Diagnostics => IconKind::Activity,
        UiPanel::Help => IconKind::Help,
        UiPanel::History => IconKind::Message,
        UiPanel::Feedback => IconKind::Sparkle,
    }
}

pub fn render_sidebar_rail(
    ui: &mut Ui,
    state: &mut AppState,
    tokens: &ThemeTokens,
    actions: &mut Vec<UiAction>,
) {
    ui.vertical_centered(|ui| {
        ui.add_space(8.0);
        let (mark_rect, mark_resp) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
        brand_mark(ui.painter(), mark_rect, tokens);
        if mark_resp.on_hover_text("Expand sidebar (Ctrl+B)").clicked() {
            actions.push(UiAction::ToggleSidebar);
        }

        ui.add_space(6.0);
        if icon_button(
            ui,
            IconKind::ChevronRight,
            30.0,
            tokens.ink_2,
            tokens.surface_2,
            "Expand sidebar (Ctrl+B)",
        )
        .clicked()
        {
            actions.push(UiAction::ToggleSidebar);
        }

        if icon_button(
            ui,
            IconKind::Plus,
            32.0,
            tokens.accent,
            tokens.accent_soft,
            "New chat (Ctrl+N)",
        )
        .clicked()
        {
            actions.push(UiAction::NewChat);
        }
        if icon_button(
            ui,
            IconKind::Folder,
            32.0,
            tokens.ink_2,
            tokens.surface_2,
            "Switch project",
        )
        .clicked()
        {
            state.show_project_picker = true;
        }

        ui.add_space(6.0);
        ui.painter().hline(
            ui.available_rect_before_wrap().x_range(),
            ui.cursor().top(),
            Stroke::new(1.0_f32, tokens.line),
        );
        ui.add_space(6.0);

        for (panel, tooltip) in [
            (UiPanel::Models, "Models & Session"),
            (UiPanel::Queue, "Queue"),
            (UiPanel::Todo, "Todo"),
            (UiPanel::Review, "Review Diff"),
            (UiPanel::Byok, "BYOK Keys"),
            (UiPanel::Diagnostics, "Diagnostics"),
            (UiPanel::Help, "Help & Shortcuts"),
        ] {
            let selected = state.active_panel == Some(panel);
            let fg = if selected { tokens.accent } else { tokens.ink_2 };
            let bg = if selected {
                tokens.accent_soft
            } else {
                tokens.surface_2
            };
            if icon_button(ui, panel_icon(panel), 32.0, fg, bg, tooltip).clicked() {
                open_panel_with_refresh(panel, selected, actions);
            }
        }
    });

    ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
        ui.add_space(8.0);
        let auth_icon = if state.authenticated {
            IconKind::CloudCheck
        } else if state.byok_selected.is_some() {
            IconKind::Key
        } else {
            IconKind::CloudOff
        };
        let auth_color = if state.authenticated {
            tokens.mint
        } else if state.byok_selected.is_some() {
            tokens.accent_2
        } else {
            tokens.warn
        };
        let tip = if state.authenticated {
            "Signed in to Freebuff Cloud"
        } else {
            "Sign in to Freebuff Cloud"
        };
        if icon_button(ui, auth_icon, 32.0, auth_color, tokens.surface_2, tip).clicked() {
            if state.authenticated {
                actions.push(UiAction::OpenPanel(Some(UiPanel::Models)));
            } else {
                actions.push(UiAction::OpenLoginScreen);
            }
        }

        let theme_icon = if state.theme_preset.is_light() {
            IconKind::Moon
        } else {
            IconKind::Sun
        };
        if icon_button(
            ui,
            theme_icon,
            30.0,
            tokens.ink_2,
            tokens.surface_2,
            "Toggle Dark / Light (Ctrl+L)",
        )
        .clicked()
        {
            actions.push(UiAction::SetThemePreset(state.theme_preset.toggled()));
        }
    });
}

fn open_panel_with_refresh(panel: UiPanel, already_selected: bool, actions: &mut Vec<UiAction>) {
    if already_selected {
        actions.push(UiAction::OpenPanel(None));
    } else {
        match panel {
            UiPanel::Review => actions.push(UiAction::GetReviewDiff),
            UiPanel::Diagnostics => actions.push(UiAction::GetDiagnostics),
            UiPanel::Byok => actions.push(UiAction::GetByokStatus),
            UiPanel::Models => actions.push(UiAction::RefreshSession),
            _ => {}
        }
        actions.push(UiAction::OpenPanel(Some(panel)));
    }
}

pub fn render_sidebar(
    ui: &mut Ui,
    state: &mut AppState,
    tokens: &ThemeTokens,
    actions: &mut Vec<UiAction>,
) {
    ui.add_space(6.0);
    // Brand header
    ui.horizontal(|ui| {
        let (mark_rect, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
        brand_mark(ui.painter(), mark_rect, tokens);
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Freebuff")
                        .size(15.0)
                        .strong()
                        .color(tokens.ink),
                );
                Frame::new()
                    .fill(tokens.accent_soft)
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(5, 1))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("RUST")
                                .size(9.0)
                                .strong()
                                .color(tokens.accent),
                        );
                    });
            });
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if icon_button(
                ui,
                IconKind::ChevronLeft,
                26.0,
                tokens.ink_2,
                tokens.surface_2,
                "Collapse sidebar (Ctrl+B)",
            )
            .clicked()
            {
                actions.push(UiAction::ToggleSidebar);
            }
        });
    });

    ui.add_space(8.0);
    let project_name = std::path::Path::new(&state.cwd)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| state.cwd.clone());

    Frame::new()
        .fill(tokens.surface_2)
        .stroke(Stroke::new(1.0_f32, tokens.line))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(15.0, 15.0), Sense::hover());
                paint_icon(ui.painter(), r, IconKind::Folder, tokens.accent_2, 1.5);
                ui.label(RichText::new(project_name).strong().size(12.5).color(tokens.ink));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Switch").size(10.5).color(tokens.accent_2),
                            )
                            .frame(false),
                        )
                        .clicked()
                    {
                        state.show_project_picker = true;
                    }
                });
            });
            let short_path = truncate_middle(&state.cwd, 34);
            ui.label(RichText::new(short_path).size(10.5).color(tokens.ink_3));
            if let Some(git_root) = &state.git_root {
                if git_root != &state.cwd
                    && ui
                        .add(
                            egui::Button::new(
                                RichText::new("Switch to Git root")
                                    .size(10.5)
                                    .color(tokens.warn),
                            )
                            .frame(false),
                        )
                        .clicked()
                {
                    actions.push(UiAction::SelectProject(git_root.clone()));
                }
            }
        });

    ui.add_space(8.0);
    if primary_pill_button(
        ui,
        "New Chat",
        Some(IconKind::Plus),
        tokens,
        ui.available_width(),
        34.0,
    )
    .clicked()
    {
        actions.push(UiAction::NewChat);
    }

    ui.add_space(10.0);
    ui.label(
        RichText::new("WORKSPACE")
            .size(10.0)
            .strong()
            .color(tokens.ink_3),
    );
    ui.add_space(2.0);

    let todo_done = state.todos.iter().filter(|t| t.completed).count();
    let todo_total = state.todos.len();
    let panel_items: &[(UiPanel, &str, Option<String>)] = &[
        (UiPanel::Models, "Models & Session", None),
        (
            UiPanel::Queue,
            "Queue",
            (!state.queue_items.is_empty()).then(|| state.queue_items.len().to_string()),
        ),
        (
            UiPanel::Todo,
            "Todo",
            (todo_total > 0).then(|| format!("{todo_done}/{todo_total}")),
        ),
        (
            UiPanel::Review,
            "Review Diff",
            (!state.review_files.is_empty()).then(|| state.review_files.len().to_string()),
        ),
        (UiPanel::Byok, "BYOK Keys", None),
        (UiPanel::Diagnostics, "Diagnostics", None),
        (UiPanel::Help, "Shortcuts", None),
    ];

    for (panel, label, badge) in panel_items {
        let selected = state.active_panel == Some(*panel);
        let row_h = 28.0;
        let (row_rect, resp) =
            ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
        let bg = if selected {
            tokens.accent_soft
        } else if resp.hovered() {
            tokens.surface_2
        } else {
            egui::Color32::TRANSPARENT
        };
        ui.painter()
            .rect_filled(row_rect, CornerRadius::same(8), bg);
        if selected {
            let pill = Rect::from_min_size(
                pos2(row_rect.min.x + 2.0, row_rect.min.y + 6.0),
                vec2(3.0, row_h - 12.0),
            );
            ui.painter()
                .rect_filled(pill, CornerRadius::same(2), tokens.accent);
        }
        let icon_rect =
            Rect::from_center_size(pos2(row_rect.min.x + 17.0, row_rect.center().y), vec2(15.0, 15.0));
        let fg = if selected {
            tokens.accent
        } else if resp.hovered() {
            tokens.ink
        } else {
            tokens.ink_2
        };
        paint_icon(ui.painter(), icon_rect, panel_icon(*panel), fg, 1.5);
        ui.painter().text(
            pos2(row_rect.min.x + 32.0, row_rect.center().y),
            egui::Align2::LEFT_CENTER,
            *label,
            FontId::proportional(12.5),
            if selected { tokens.ink } else { fg },
        );
        if let Some(b) = badge {
            ui.painter().text(
                pos2(row_rect.max.x - 10.0, row_rect.center().y),
                egui::Align2::RIGHT_CENTER,
                b,
                FontId::proportional(10.5),
                if selected { tokens.accent } else { tokens.ink_3 },
            );
        }
        if resp.clicked() {
            open_panel_with_refresh(*panel, selected, actions);
        }
    }

    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("HISTORY")
                .size(10.0)
                .strong()
                .color(tokens.ink_3),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if icon_button(
                ui,
                IconKind::Refresh,
                20.0,
                tokens.ink_3,
                tokens.surface_2,
                "Refresh history",
            )
            .clicked()
            {
                actions.push(UiAction::ListHistory);
            }
        });
    });

    Frame::new()
        .fill(tokens.surface_2)
        .stroke(Stroke::new(1.0_f32, tokens.line))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (sr, _) = ui.allocate_exact_size(vec2(13.0, 13.0), Sense::hover());
                paint_icon(ui.painter(), sr, IconKind::Search, tokens.ink_3, 1.4);
                ui.add(
                    egui::TextEdit::singleline(&mut state.history_filter)
                        .frame(false)
                        .hint_text("Search chats…")
                        .desired_width(ui.available_width()),
                );
            });
        });

    let filter = state.history_filter.trim().to_ascii_lowercase();
    let max_history_height = (ui.available_height() - 190.0).max(70.0);
    egui::ScrollArea::vertical()
        .id_salt("sidebar_history_scroll")
        .max_height(max_history_height)
        .show(ui, |ui| {
            ui.add_space(3.0);
            let items: Vec<_> = state
                .history
                .iter()
                .filter(|h| {
                    filter.is_empty()
                        || h.last_prompt.to_ascii_lowercase().contains(&filter)
                        || h.title
                            .as_deref()
                            .unwrap_or("")
                            .to_ascii_lowercase()
                            .contains(&filter)
                })
                .take(40)
                .cloned()
                .collect();

            if items.is_empty() {
                ui.label(
                    RichText::new("No saved chats yet.")
                        .size(11.5)
                        .color(tokens.ink_3),
                );
            }
            for entry in items {
                let label = entry
                    .title
                    .as_deref()
                    .filter(|t| !t.is_empty())
                    .unwrap_or(&entry.last_prompt);
                let short: String = label.chars().take(26).collect();
                let is_active = entry.chat_id == state.chat_id;
                let row_bg = if is_active {
                    tokens.surface_2
                } else {
                    egui::Color32::TRANSPARENT
                };
                Frame::new()
                    .fill(row_bg)
                    .corner_radius(CornerRadius::same(7))
                    .inner_margin(Margin::symmetric(6, 3))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(short).size(12.0).color(if is_active {
                                            tokens.ink
                                        } else {
                                            tokens.ink_2
                                        }),
                                    )
                                    .frame(false),
                                )
                                .on_hover_text(format!("{} ({} msgs)", label, entry.message_count))
                                .clicked()
                                && !entry.unreadable
                            {
                                actions.push(UiAction::ResumeChat(entry.chat_id.clone()));
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if icon_button(
                                    ui,
                                    IconKind::Trash,
                                    18.0,
                                    tokens.ink_3,
                                    tokens.diff_del_bg,
                                    "Delete chat",
                                )
                                .clicked()
                                {
                                    actions.push(UiAction::DeleteChat(entry.chat_id.clone()));
                                }
                            });
                        });
                    });
            }
        });

    // Bottom stack: Account card + appearance + low-CPU
    ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
        ui.add_space(4.0);

        // Account / Cloud card
        if state.authenticated {
            let name = state
                .user
                .as_ref()
                .map(|u| {
                    if u.name.is_empty() {
                        u.email.as_str()
                    } else {
                        u.name.as_str()
                    }
                })
                .unwrap_or("Signed in");
            let email = state
                .user
                .as_ref()
                .map(|u| u.email.as_str())
                .unwrap_or("Freebuff Cloud");
            let initial = name
                .chars()
                .next()
                .map(|c| c.to_ascii_uppercase().to_string())
                .unwrap_or_else(|| "U".to_string());

            Frame::new()
                .fill(tokens.surface_2)
                .stroke(Stroke::new(1.0_f32, tokens.line))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::symmetric(8, 7))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (av_rect, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
                        ui.painter()
                            .rect_filled(av_rect, CornerRadius::same(14), tokens.accent_soft);
                        ui.painter().text(
                            av_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            initial,
                            FontId::proportional(12.5),
                            tokens.accent,
                        );
                        ui.vertical(|ui| {
                            ui.label(RichText::new(name).strong().size(12.0).color(tokens.ink));
                            ui.label(
                                RichText::new(truncate_middle(email, 22))
                                    .size(10.0)
                                    .color(tokens.mint),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if icon_button(
                                ui,
                                IconKind::LogOut,
                                24.0,
                                tokens.ink_3,
                                tokens.diff_del_bg,
                                "Sign out",
                            )
                            .clicked()
                            {
                                actions.push(UiAction::Logout);
                            }
                        });
                    });
                });
        } else if let Some(byok) = &state.byok_selected {
            Frame::new()
                .fill(tokens.surface_2)
                .stroke(Stroke::new(1.0_f32, tokens.line))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::symmetric(8, 7))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(15.0, 15.0), Sense::hover());
                        paint_icon(ui.painter(), r, IconKind::Key, tokens.accent_2, 1.5);
                        ui.label(
                            RichText::new(byok.model.as_deref().unwrap_or(&byok.id))
                                .size(11.5)
                                .color(tokens.accent_2),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Cloud").size(10.5).color(tokens.accent),
                                    )
                                    .frame(false),
                                )
                                .clicked()
                            {
                                actions.push(UiAction::OpenLoginScreen);
                            }
                        });
                    });
                });
        } else if secondary_pill_button(
            ui,
            "Sign in to Cloud",
            Some(IconKind::Cloud),
            tokens,
            ui.available_width(),
            34.0,
        )
        .clicked()
        {
            actions.push(UiAction::OpenLoginScreen);
        }

        ui.add_space(6.0);
        // Appearance + Low-CPU row
        ui.horizontal(|ui| {
            let toggle_icon = if state.theme_preset.is_light() {
                IconKind::Moon
            } else {
                IconKind::Sun
            };
            if icon_button(
                ui,
                toggle_icon,
                26.0,
                tokens.ink_2,
                tokens.surface_2,
                "Toggle Dark / Light (Ctrl+L)",
            )
            .clicked()
            {
                actions.push(UiAction::SetThemePreset(state.theme_preset.toggled()));
            }
            egui::ComboBox::from_id_salt("theme_preset_combo")
                .width((ui.available_width() - 4.0).max(100.0))
                .selected_text(RichText::new(state.theme_preset.label()).size(11.5))
                .show_ui(ui, |ui| {
                    for preset in ThemePreset::ALL {
                        if ui
                            .selectable_label(state.theme_preset == *preset, preset.label())
                            .clicked()
                        {
                            actions.push(UiAction::SetThemePreset(*preset));
                        }
                    }
                });
        });

        ui.horizontal(|ui| {
            let cpu_text = if state.low_cpu.enabled {
                "Low-CPU · 25 FPS"
            } else {
                "Low-CPU · OFF"
            };
            if ui
                .checkbox(&mut state.low_cpu.enabled, RichText::new(cpu_text).size(11.0).color(tokens.ink_2))
                .changed()
            {
                actions.push(UiAction::ToggleLowCpu);
            }
        });

        ui.label(
            RichText::new(format!(
                "MD {} hits · {} segs · Δ{}",
                state.md_stats.settled_hits,
                state.md_stats.cached_segments,
                state.total_deltas_received
            ))
            .size(10.0)
            .color(tokens.ink_3),
        );
        ui.painter().hline(
            ui.available_rect_before_wrap().x_range(),
            ui.cursor().top(),
            Stroke::new(1.0_f32, tokens.line),
        );
    });
}

fn truncate_middle(s: &str, max_chars: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max_chars || max_chars < 6 {
        return s.to_string();
    }
    let keep = (max_chars - 1) / 2;
    let head: String = chars[..keep].iter().collect();
    let tail: String = chars[chars.len() - keep..].iter().collect();
    format!("{head}…{tail}")
}
