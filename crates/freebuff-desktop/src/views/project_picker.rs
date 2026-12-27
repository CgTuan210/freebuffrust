use std::path::PathBuf;

use egui::{CornerRadius, Frame, Margin, RichText, Stroke, Ui};

use crate::state::AppState;
use crate::theme::ThemeTokens;
use crate::views::UiAction;

pub fn render_project_picker(
    ui: &mut Ui,
    state: &mut AppState,
    tokens: &ThemeTokens,
    actions: &mut Vec<UiAction>,
) {
    ui.vertical_centered(|ui| {
        ui.add_space(28.0);
        Frame::new()
            .fill(tokens.surface)
            .stroke(Stroke::new(1.0_f32, tokens.line_2))
            .corner_radius(CornerRadius::same(16))
            .inner_margin(Margin::same(24))
            .show(ui, |ui| {
                ui.set_max_width(680.0);
                ui.set_width(ui.available_width().min(680.0));

                ui.label(
                    RichText::new("Open a Project")
                        .size(22.0)
                        .strong()
                        .color(tokens.ink),
                );
                ui.label(
                    RichText::new(
                        "Pick a repository or folder to start Freebuff Desktop (Rust · Low-CPU Mode).",
                    )
                    .size(13.0)
                    .color(tokens.ink_2),
                );
                ui.add_space(14.0);

                // Manual path bar
                ui.horizontal(|ui| {
                    let edit = egui::TextEdit::singleline(&mut state.dir_browser_input)
                        .hint_text("/path/to/project")
                        .desired_width((ui.available_width() - 160.0).max(180.0));
                    let resp = ui.add(edit);
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        let p = PathBuf::from(state.dir_browser_input.trim());
                        if p.is_dir() {
                            state.refresh_dir_browser(&p);
                        }
                    }
                    if ui.button("Browse").clicked() {
                        let p = PathBuf::from(state.dir_browser_input.trim());
                        if p.is_dir() {
                            state.refresh_dir_browser(&p);
                        } else {
                            state.dir_browser_error = Some("Directory not found".to_string());
                        }
                    }
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Open Folder").color(tokens.accent_ink).strong(),
                            )
                            .fill(tokens.accent),
                        )
                        .clicked()
                    {
                        actions.push(UiAction::SelectProject(
                            state.dir_browser_input.trim().to_string(),
                        ));
                    }
                });

                if let Some(err) = &state.dir_browser_error {
                    ui.add_space(4.0);
                    ui.label(RichText::new(err).color(tokens.danger).size(12.0));
                }

                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Folders").strong().color(tokens.ink_2));
                    if let Some(parent) = state.dir_browser_path.parent().map(|p| p.to_path_buf()) {
                        if ui.small_button("↑ Up").clicked() {
                            state.refresh_dir_browser(&parent);
                        }
                    }
                });

                Frame::new()
                    .fill(tokens.surface_2)
                    .stroke(Stroke::new(1.0_f32, tokens.line))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("dir_browser_scroll")
                            .max_height(210.0)
                            .show(ui, |ui| {
                                let mut navigate_to: Option<PathBuf> = None;
                                if state.dir_browser_entries.is_empty() {
                                    ui.label(
                                        RichText::new("No subdirectories here.")
                                            .color(tokens.ink_3)
                                            .size(12.0),
                                    );
                                }
                                for entry in &state.dir_browser_entries {
                                    ui.horizontal(|ui| {
                                        if ui.selectable_label(false, format!("📁 {}", entry.name)).clicked() {
                                            navigate_to = Some(entry.path.clone());
                                        }
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui.small_button("Open").clicked() {
                                                    actions.push(UiAction::SelectProject(
                                                        entry.path.display().to_string(),
                                                    ));
                                                }
                                            },
                                        );
                                    });
                                }
                                if let Some(target) = navigate_to {
                                    state.refresh_dir_browser(&target);
                                }
                            });
                    });

                if !state.recent_projects.is_empty() {
                    ui.add_space(16.0);
                    ui.label(RichText::new("Recent Projects").strong().color(tokens.ink_2));
                    ui.add_space(4.0);
                    for recent in &state.recent_projects {
                        Frame::new()
                            .fill(tokens.surface_2)
                            .stroke(Stroke::new(1.0_f32, tokens.line))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(&recent.path)
                                            .monospace()
                                            .size(12.0)
                                            .color(tokens.ink),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui.small_button("Open").clicked() {
                                                actions.push(UiAction::SelectProject(
                                                    recent.path.clone(),
                                                ));
                                            }
                                        },
                                    );
                                });
                            });
                        ui.add_space(4.0);
                    }
                }
            });
    });
}
