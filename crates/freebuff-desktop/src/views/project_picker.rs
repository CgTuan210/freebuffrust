use std::path::PathBuf;

use egui::{vec2, CornerRadius, Frame, Margin, RichText, Sense, Stroke, Ui};

use crate::state::AppState;
use crate::theme::ThemeTokens;
use crate::ui_kit::{elevated_card, paint_icon, primary_pill_button, secondary_pill_button, IconKind};
use crate::views::UiAction;

pub fn render_project_picker(
    ui: &mut Ui,
    state: &mut AppState,
    tokens: &ThemeTokens,
    actions: &mut Vec<UiAction>,
) {
    ui.vertical_centered(|ui| {
        ui.add_space(32.0);
        elevated_card(tokens, 20, Margin::same(26)).show(ui, |ui| {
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
                    "Pick a repository or folder to start Freebuff Desktop (Pure Rust).",
                )
                .size(13.0)
                .color(tokens.ink_2),
            );
            ui.add_space(16.0);

            // Manual path bar
            ui.horizontal(|ui| {
                Frame::new()
                    .fill(tokens.surface_2)
                    .stroke(Stroke::new(1.0_f32, tokens.line_2))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        let edit = egui::TextEdit::singleline(&mut state.dir_browser_input)
                            .frame(false)
                            .hint_text("/path/to/project")
                            .desired_width((ui.available_width() - 210.0).max(180.0));
                        let resp = ui.add(edit);
                        if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            let p = PathBuf::from(state.dir_browser_input.trim());
                            if p.is_dir() {
                                state.refresh_dir_browser(&p);
                            }
                        }
                    });
                if secondary_pill_button(ui, "Browse", Some(IconKind::Search), tokens, 88.0, 32.0)
                    .clicked()
                {
                    let p = PathBuf::from(state.dir_browser_input.trim());
                    if p.is_dir() {
                        state.refresh_dir_browser(&p);
                    } else {
                        state.dir_browser_error = Some("Directory not found".to_string());
                    }
                }
                if primary_pill_button(
                    ui,
                    "Open Folder",
                    Some(IconKind::Folder),
                    tokens,
                    118.0,
                    32.0,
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
                ui.label(RichText::new("FOLDERS").size(10.5).strong().color(tokens.ink_3));
                if let Some(parent) = state.dir_browser_path.parent().map(|p| p.to_path_buf()) {
                    if ui.small_button("↑ Up").clicked() {
                        state.refresh_dir_browser(&parent);
                    }
                }
            });
            ui.add_space(4.0);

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
                                    let (ir, _) =
                                        ui.allocate_exact_size(vec2(15.0, 15.0), Sense::hover());
                                    paint_icon(
                                        ui.painter(),
                                        ir,
                                        IconKind::Folder,
                                        tokens.accent_2,
                                        1.5,
                                    );
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(&entry.name)
                                                    .size(13.0)
                                                    .color(tokens.ink),
                                            )
                                            .frame(false),
                                        )
                                        .clicked()
                                    {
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
                ui.label(
                    RichText::new("RECENT PROJECTS")
                        .size(10.5)
                        .strong()
                        .color(tokens.ink_3),
                );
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
