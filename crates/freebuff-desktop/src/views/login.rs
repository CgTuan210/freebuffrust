use egui::{CornerRadius, Frame, Margin, RichText, Stroke, Ui};

use crate::state::AppState;
use crate::theme::ThemeTokens;
use crate::views::UiAction;

pub fn render_login(
    ui: &mut Ui,
    state: &AppState,
    tokens: &ThemeTokens,
    actions: &mut Vec<UiAction>,
) {
    ui.vertical_centered(|ui| {
        ui.add_space(56.0);
        Frame::new()
            .fill(tokens.surface)
            .stroke(Stroke::new(1.0_f32, tokens.line_2))
            .corner_radius(CornerRadius::same(18))
            .inner_margin(Margin::same(28))
            .show(ui, |ui| {
                ui.set_max_width(440.0);
                ui.set_width(ui.available_width().min(440.0));

                ui.label(
                    RichText::new("Freebuff Desktop")
                        .size(22.0)
                        .strong()
                        .color(tokens.ink),
                );
                ui.label(
                    RichText::new("Sign in with your Freebuff account or connect your own API key (BYOK).")
                        .size(13.0)
                        .color(tokens.ink_2),
                );
                ui.add_space(18.0);

                let signing_in = state.login_url.is_some();
                if !signing_in {
                    if ui
                        .add_sized(
                            [ui.available_width(), 38.0],
                            egui::Button::new(
                                RichText::new("Sign in with Browser")
                                    .color(tokens.accent_ink)
                                    .strong()
                                    .size(14.0),
                            )
                            .fill(tokens.accent)
                            .corner_radius(CornerRadius::same(12)),
                        )
                        .clicked()
                    {
                        actions.push(UiAction::StartLogin);
                    }
                } else {
                    if let Some(url) = &state.login_url {
                        Frame::new()
                            .fill(tokens.surface_2)
                            .stroke(Stroke::new(1.0_f32, tokens.line))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::same(10))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new("Open this link if your browser didn't launch:")
                                        .size(12.0)
                                        .color(tokens.ink_2),
                                );
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(url)
                                            .monospace()
                                            .size(11.0)
                                            .color(tokens.accent_2),
                                    )
                                    .wrap()
                                    .selectable(true),
                                );
                                ui.horizontal(|ui| {
                                    if ui.small_button("Copy URL").clicked() {
                                        actions.push(UiAction::CopyText(url.clone()));
                                    }
                                    if ui.small_button("Open Browser").clicked() {
                                        actions.push(UiAction::OpenUrl(url.clone()));
                                    }
                                });
                            });
                        ui.add_space(10.0);
                    }
                    if ui
                        .add_sized(
                            [ui.available_width(), 34.0],
                            egui::Button::new("Cancel Sign-in"),
                        )
                        .clicked()
                    {
                        actions.push(UiAction::CancelLogin);
                    }
                }

                if let Some(status) = &state.login_status {
                    ui.add_space(8.0);
                    ui.label(RichText::new(status).size(12.5).color(tokens.mint));
                }
                if let Some(err) = &state.login_error {
                    ui.add_space(8.0);
                    ui.label(RichText::new(err).size(12.5).color(tokens.danger));
                }

                ui.add_space(14.0);
                ui.separator();
                ui.add_space(10.0);

                ui.horizontal(|ui| {
                    if ui.button("Use BYOK (API Key)").clicked() {
                        actions.push(UiAction::OpenByokSetup);
                    }
                    if ui.button("Back to Chat").clicked() {
                        actions.push(UiAction::OpenPanel(None));
                    }
                });
            });
    });
}
