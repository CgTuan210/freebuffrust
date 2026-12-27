use egui::{CornerRadius, Frame, Margin, RichText, Stroke, Ui};
use freebuff_protocol::UiPanel;

use crate::state::AppState;
use crate::theme::{ThemePreset, ThemeTokens};
use crate::views::UiAction;

pub fn render_sidebar(
    ui: &mut Ui,
    state: &mut AppState,
    tokens: &ThemeTokens,
    actions: &mut Vec<UiAction>,
) {
    ui.add_space(6.0);
    // Header brand + project info
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Freebuff")
                .size(16.0)
                .strong()
                .color(tokens.ink),
        );
        ui.label(
            RichText::new(&state.backend_label)
                .size(9.5)
                .strong()
                .color(tokens.accent_ink)
                .background_color(tokens.accent),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("«").on_hover_text("Collapse sidebar (Ctrl+B)").clicked() {
                actions.push(UiAction::ToggleSidebar);
            }
        });
    });

    ui.add_space(4.0);
    let project_name = std::path::Path::new(&state.cwd)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| state.cwd.clone());

    Frame::new()
        .fill(tokens.surface_2)
        .stroke(Stroke::new(1.0_f32, tokens.line))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(project_name).strong().size(12.5).color(tokens.ink));
            ui.label(
                RichText::new(&state.cwd)
                    .size(10.5)
                    .color(tokens.ink_3),
            );
            if let Some(git_root) = &state.git_root {
                if git_root != &state.cwd
                    && ui
                        .small_button(RichText::new("Switch to Git Root").color(tokens.warn))
                        .clicked()
                {
                    actions.push(UiAction::SelectProject(git_root.clone()));
                }
            }
        });

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if ui
            .add(
                egui::Button::new(RichText::new("+ New Chat").color(tokens.accent_ink).strong())
                    .fill(tokens.accent)
                    .min_size(egui::vec2(105.0, 28.0)),
            )
            .clicked()
        {
            actions.push(UiAction::NewChat);
        }
        if ui.button("Projects").clicked() {
            state.show_project_picker = true;
        }
    });

    ui.add_space(8.0);
    ui.separator();
    ui.label(RichText::new("Panels").size(11.0).color(tokens.ink_3));

    let todo_done = state.todos.iter().filter(|t| t.completed).count();
    let todo_total = state.todos.len();
    let panel_buttons: &[(UiPanel, String)] = &[
        (UiPanel::Models, "Models & Session".to_string()),
        (
            UiPanel::Queue,
            if state.queue_items.is_empty() {
                "Queue".to_string()
            } else {
                format!("Queue ({})", state.queue_items.len())
            },
        ),
        (
            UiPanel::Todo,
            if todo_total == 0 {
                "Todo".to_string()
            } else {
                format!("Todo ({todo_done}/{todo_total})")
            },
        ),
        (
            UiPanel::Review,
            if state.review_files.is_empty() {
                "Review Diff".to_string()
            } else {
                format!("Review Diff ({})", state.review_files.len())
            },
        ),
        (UiPanel::Byok, "BYOK Keys".to_string()),
        (UiPanel::Diagnostics, "Diagnostics".to_string()),
        (UiPanel::Help, "Help & Shortcuts".to_string()),
    ];

    for (panel, label) in panel_buttons {
        let selected = state.active_panel == Some(*panel);
        if ui.selectable_label(selected, label).clicked() {
            if selected {
                actions.push(UiAction::OpenPanel(None));
            } else {
                if *panel == UiPanel::Review {
                    actions.push(UiAction::GetReviewDiff);
                } else if *panel == UiPanel::Diagnostics {
                    actions.push(UiAction::GetDiagnostics);
                } else if *panel == UiPanel::Byok {
                    actions.push(UiAction::GetByokStatus);
                } else if *panel == UiPanel::Models {
                    actions.push(UiAction::RefreshSession);
                }
                actions.push(UiAction::OpenPanel(Some(*panel)));
            }
        }
    }

    ui.add_space(6.0);
    ui.separator();
    ui.horizontal(|ui| {
        ui.label(RichText::new("History").size(11.0).color(tokens.ink_3));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("↻").on_hover_text("Refresh history").clicked() {
                actions.push(UiAction::ListHistory);
            }
        });
    });

    ui.add(
        egui::TextEdit::singleline(&mut state.history_filter)
            .hint_text("Filter chats...")
            .desired_width(ui.available_width()),
    );

    let filter = state.history_filter.trim().to_ascii_lowercase();
    let max_history_height = (ui.available_height() - 185.0).max(80.0);
    egui::ScrollArea::vertical()
        .id_salt("sidebar_history_scroll")
        .max_height(max_history_height)
        .show(ui, |ui| {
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
                let short: String = label.chars().take(28).collect();
                let is_active = entry.chat_id == state.chat_id;
                ui.horizontal(|ui| {
                    if ui
                        .selectable_label(is_active, short)
                        .on_hover_text(format!("{} ({} msgs)", label, entry.message_count))
                        .clicked()
                        && !entry.unreadable
                    {
                        actions.push(UiAction::ResumeChat(entry.chat_id.clone()));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button("×")
                            .on_hover_text("Delete chat")
                            .clicked()
                        {
                            actions.push(UiAction::DeleteChat(entry.chat_id.clone()));
                        }
                    });
                });
            }
        });

    ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
        ui.add_space(4.0);
        // Account bar
        ui.horizontal(|ui| {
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
                ui.label(RichText::new(name).size(11.5).color(tokens.mint));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Logout").clicked() {
                        actions.push(UiAction::Logout);
                    }
                });
            } else if let Some(byok) = &state.byok_selected {
                ui.label(
                    RichText::new(format!(
                        "BYOK: {}",
                        byok.model.as_deref().unwrap_or(&byok.id)
                    ))
                    .size(11.5)
                    .color(tokens.accent_2),
                );
            } else if ui.small_button("Sign in").clicked() {
                actions.push(UiAction::OpenLoginScreen);
            }
        });

        ui.separator();
        // Low-CPU & live metrics strip
        ui.label(
            RichText::new(format!(
                "MD cache: {} hits · {} segs · Δ{}",
                state.md_stats.settled_hits,
                state.md_stats.cached_segments,
                state.total_deltas_received
            ))
            .size(10.0)
            .color(tokens.ink_3),
        );
        let low_cpu_label = if state.low_cpu.enabled {
            "Low-CPU Mode: ON (25 FPS cap)"
        } else {
            "Low-CPU Mode: OFF (60 FPS)"
        };
        if ui
            .checkbox(&mut state.low_cpu.enabled, RichText::new(low_cpu_label).size(11.0))
            .changed()
        {
            actions.push(UiAction::ToggleLowCpu);
        }

        // Theme preset dropdown
        egui::ComboBox::from_id_salt("theme_preset_combo")
            .width(ui.available_width())
            .selected_text(state.theme_preset.label())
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
}
