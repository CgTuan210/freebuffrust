/* Adapted from Lucian UX/UI Prompt #066 (Social sign-in buttons) & #416 (Tabs)
 * MIT License (c) 2026 Seokwoooo · https://lucianlabs.dev/uxui-prompt/#066
 * Redesigned with Apple Design optical hierarchy, calm depth, and instant feedback.
 */

use std::time::Duration;

use egui::{
    pos2, vec2, Align, Color32, CornerRadius, Frame, Layout, Margin, Rect, RichText, Sense, Stroke,
    Ui,
};

use crate::state::AppState;
use crate::theme::ThemeTokens;
use crate::ui_kit::{
    brand_mark, elevated_card, paint_icon, paint_spinner, primary_pill_button,
    secondary_pill_button, segmented_control, IconKind,
};
use crate::views::UiAction;

pub fn render_login(
    ui: &mut Ui,
    state: &mut AppState,
    tokens: &ThemeTokens,
    actions: &mut Vec<UiAction>,
) {
    // Subtle ambient accent halo behind the card (calm spatial depth).
    let avail = ui.available_rect_before_wrap();
    let halo_center = pos2(avail.center().x, avail.min.y + 150.0);
    let halo_color = Color32::from_rgba_unmultiplied(
        tokens.accent.r(),
        tokens.accent.g(),
        tokens.accent.b(),
        if tokens.is_light { 16 } else { 22 },
    );
    ui.painter().circle_filled(halo_center, 220.0, halo_color);

    let top_pad = ((avail.height() - 520.0) * 0.35).clamp(20.0, 90.0);
    ui.add_space(top_pad);

    ui.vertical_centered(|ui| {
        let card_w = ui.available_width().min(460.0);
        elevated_card(tokens, 20, Margin::same(0)).show(ui, |ui| {
            ui.set_width(card_w);

            // Top accent hairline bar
            let (bar_rect, _) = ui.allocate_exact_size(vec2(card_w, 4.0), Sense::hover());
            let steps = 16;
            let seg_w = bar_rect.width() / steps as f32;
            for i in 0..steps {
                let t = i as f32 / (steps - 1) as f32;
                let col = lerp_color(tokens.accent, tokens.accent_2, t);
                let r = Rect::from_min_size(
                    pos2(bar_rect.min.x + i as f32 * seg_w, bar_rect.min.y),
                    vec2(seg_w + 0.5, bar_rect.height()),
                );
                let rounding = if i == 0 {
                    CornerRadius { nw: 20, ne: 0, sw: 0, se: 0 }
                } else if i == steps - 1 {
                    CornerRadius { nw: 0, ne: 20, sw: 0, se: 0 }
                } else {
                    CornerRadius::ZERO
                };
                ui.painter().rect_filled(r, rounding, col);
            }

            Frame::new()
                .inner_margin(Margin::symmetric(28, 24))
                .show(ui, |ui| {
                    ui.set_width(card_w - 56.0);

                    // Brand header
                    ui.horizontal(|ui| {
                        let (mark_rect, _) =
                            ui.allocate_exact_size(vec2(42.0, 42.0), Sense::hover());
                        brand_mark(ui.painter(), mark_rect, tokens);
                        ui.add_space(4.0);
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new("Freebuff Desktop")
                                    .size(21.0)
                                    .strong()
                                    .color(tokens.ink),
                            );
                            ui.label(
                                RichText::new("Connect to Freebuff Cloud or use your own API key")
                                    .size(12.5)
                                    .color(tokens.ink_2),
                            );
                        });
                    });

                    ui.add_space(18.0);

                    // Lucian #416 segmented tabs
                    if let Some(next_tab) = segmented_control(
                        ui,
                        "login_mode_tabs",
                        &["Freebuff Cloud", "API Token", "BYOK"],
                        state.login_tab.min(2),
                        tokens,
                        state.low_cpu.enabled,
                    ) {
                        state.login_tab = next_tab;
                    }

                    ui.add_space(18.0);

                    match state.login_tab {
                        0 => render_cloud_tab(ui, state, tokens, actions),
                        1 => render_token_tab(ui, state, tokens, actions),
                        _ => render_byok_tab(ui, state, tokens, actions),
                    }

                    if let Some(status) = &state.login_status {
                        let redundant = matches!(
                            status.as_str(),
                            "waiting" | "Requesting sign-in URL..." | "signed_out"
                        );
                        if !redundant {
                            ui.add_space(10.0);
                            status_banner(ui, status, tokens.mint, tokens.surface_2, tokens);
                        }
                    }
                    if let Some(err) = &state.login_error {
                        ui.add_space(10.0);
                        status_banner(ui, err, tokens.danger, tokens.diff_del_bg, tokens);
                    }

                    ui.add_space(18.0);
                    ui.painter().hline(
                        ui.available_rect_before_wrap().x_range(),
                        ui.cursor().top(),
                        Stroke::new(1.0_f32, tokens.line),
                    );
                    ui.add_space(12.0);

                    ui.horizontal(|ui| {
                        let skip_resp = ui.add(
                            egui::Button::new(
                                RichText::new("Continue offline")
                                    .size(12.5)
                                    .color(tokens.ink_2),
                            )
                            .frame(false),
                        );
                        if skip_resp.clicked() {
                            actions.push(UiAction::CloseLoginScreen);
                        }

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let (ext_rect, ext_resp) =
                                ui.allocate_exact_size(vec2(14.0, 14.0), Sense::click());
                            paint_icon(ui.painter(), ext_rect, IconKind::ExternalLink, tokens.accent_2, 1.5);
                            let dash_resp = ui.add(
                                egui::Button::new(
                                    RichText::new("Dashboard")
                                        .size(12.5)
                                        .color(tokens.accent_2),
                                )
                                .frame(false),
                            );
                            if dash_resp.clicked() || ext_resp.clicked() {
                                actions.push(UiAction::OpenUrl(
                                    "https://freebuff.com/dashboard".to_string(),
                                ));
                            }
                        });
                    });
                });
        });
    });
}

fn render_cloud_tab(
    ui: &mut Ui,
    state: &AppState,
    tokens: &ThemeTokens,
    actions: &mut Vec<UiAction>,
) {
    let w = ui.available_width();
    let requesting = state.login_url.is_none()
        && state.login_status.as_deref() == Some("Requesting sign-in URL...");

    if requesting {
        Frame::new()
            .fill(tokens.surface_2)
            .stroke(Stroke::new(1.0_f32, tokens.line_2))
            .corner_radius(CornerRadius::same(14))
            .inner_margin(Margin::same(16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (sr, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                    paint_spinner(ui.painter(), sr, tokens.accent, ui.input(|i| i.time), 2.0);
                    let delay = if state.low_cpu.enabled { 120 } else { 60 };
                    ui.ctx().request_repaint_after(Duration::from_millis(delay));
                    ui.label(
                        RichText::new("Requesting sign-in link from Freebuff Cloud…")
                            .size(13.0)
                            .color(tokens.ink),
                    );
                });
            });
        ui.add_space(12.0);
        if secondary_pill_button(ui, "Cancel", Some(IconKind::X), tokens, w, 36.0).clicked() {
            actions.push(UiAction::CancelLogin);
        }
    } else if let Some(url) = &state.login_url {
        Frame::new()
            .fill(tokens.surface_2)
            .stroke(Stroke::new(1.0_f32, tokens.accent))
            .corner_radius(CornerRadius::same(14))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (sr, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                    paint_spinner(ui.painter(), sr, tokens.mint, ui.input(|i| i.time), 1.8);
                    let delay = if state.low_cpu.enabled { 120 } else { 60 };
                    ui.ctx().request_repaint_after(Duration::from_millis(delay));
                    ui.label(
                        RichText::new("Waiting for browser sign-in…")
                            .strong()
                            .size(13.0)
                            .color(tokens.ink),
                    );
                });
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Approve access in your browser. If it did not open, copy or launch the link below:")
                        .size(11.5)
                        .color(tokens.ink_2),
                );
                ui.add_space(8.0);
                Frame::new()
                    .fill(tokens.code_bg)
                    .stroke(Stroke::new(1.0_f32, tokens.line))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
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
                    });
                ui.add_space(10.0);
                let half_w = (ui.available_width() - 8.0) * 0.5;
                ui.horizontal(|ui| {
                    if secondary_pill_button(ui, "Copy Link", Some(IconKind::Copy), tokens, half_w, 34.0)
                        .clicked()
                    {
                        actions.push(UiAction::CopyText(url.clone()));
                    }
                    if primary_pill_button(ui, "Open Browser", Some(IconKind::ExternalLink), tokens, half_w, 34.0)
                        .clicked()
                    {
                        actions.push(UiAction::OpenUrl(url.clone()));
                    }
                });
            });
        ui.add_space(10.0);
        if secondary_pill_button(ui, "Cancel Sign-in", Some(IconKind::X), tokens, w, 34.0).clicked() {
            actions.push(UiAction::CancelLogin);
        }
    } else {
        // Lucian #066 primary social/browser sign-in button
        if primary_pill_button(ui, "Continue with Browser", Some(IconKind::Cloud), tokens, w, 42.0)
            .clicked()
        {
            actions.push(UiAction::StartLogin);
        }
        ui.add_space(10.0);
        ui.label(
            RichText::new("Opens www.codebuff.com in your default browser and pairs this device automatically using an Ed25519 key.")
                .size(12.0)
                .color(tokens.ink_2),
        );
        ui.add_space(14.0);
        ui.horizontal_wrapped(|ui| {
            feature_chip(ui, IconKind::Shield, "Ed25519 Signed", tokens);
            feature_chip(ui, IconKind::Sparkle, "Free Cloud Models", tokens);
            feature_chip(ui, IconKind::Cpu, "Pure Rust", tokens);
        });
    }
}

fn render_token_tab(
    ui: &mut Ui,
    state: &mut AppState,
    tokens: &ThemeTokens,
    actions: &mut Vec<UiAction>,
) {
    let w = ui.available_width();
    ui.label(
        RichText::new("Paste your Freebuff / Codebuff API token from your dashboard (or set CODEBUFF_API_KEY).")
            .size(12.5)
            .color(tokens.ink_2),
    );
    ui.add_space(10.0);
    Frame::new()
        .fill(tokens.surface_2)
        .stroke(Stroke::new(1.0_f32, tokens.line_2))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(
                egui::TextEdit::singleline(&mut state.login_token_input)
                    .password(true)
                    .frame(false)
                    .desired_width(ui.available_width())
                    .hint_text("cb_live_…"),
            );
        });
    ui.add_space(12.0);
    let has_token = !state.login_token_input.trim().is_empty();
    ui.add_enabled_ui(has_token, |ui| {
        if primary_pill_button(ui, "Sign in with Token", Some(IconKind::Key), tokens, w, 40.0)
            .clicked()
        {
            let token = state.login_token_input.trim().to_string();
            actions.push(UiAction::LoginWithToken(token));
        }
    });
    ui.add_space(8.0);
    ui.label(
        RichText::new("Token is verified via GET /api/v1/me and stored locally with restricted file permissions.")
            .size(11.0)
            .color(tokens.ink_3),
    );
}

fn render_byok_tab(
    ui: &mut Ui,
    state: &mut AppState,
    tokens: &ThemeTokens,
    actions: &mut Vec<UiAction>,
) {
    let w = ui.available_width();
    let active_idx = if state.byok_quick_provider == "openai-compatible" {
        1
    } else {
        0
    };
    if let Some(idx) = segmented_control(
        ui,
        "byok_quick_provider",
        &["OpenRouter", "OpenAI-Compatible"],
        active_idx,
        tokens,
        state.low_cpu.enabled,
    ) {
        state.byok_quick_provider = if idx == 1 {
            "openai-compatible".to_string()
        } else {
            "openrouter".to_string()
        };
    }

    ui.add_space(10.0);
    field_row(ui, "Model ID", &mut state.byok_quick_model, "deepseek/deepseek-chat", tokens);
    ui.add_space(6.0);
    field_row(ui, "API Key Env Var", &mut state.byok_quick_env_var, "OPENROUTER_API_KEY", tokens);
    if state.byok_quick_provider == "openai-compatible" {
        ui.add_space(6.0);
        field_row(
            ui,
            "Base URL",
            &mut state.byok_quick_base_url,
            "https://api.openai.com/v1",
            tokens,
        );
    }

    ui.add_space(8.0);
    ui.label(
        RichText::new("Uses env:VAR_NAME — your raw API key is never written to disk.")
            .size(11.0)
            .color(tokens.ink_3),
    );
    ui.add_space(10.0);

    let can_save = !state.byok_quick_model.trim().is_empty()
        && !state.byok_quick_env_var.trim().is_empty();
    ui.add_enabled_ui(can_save, |ui| {
        if primary_pill_button(ui, "Save & Use BYOK", Some(IconKind::Check), tokens, w, 40.0)
            .clicked()
        {
            let provider = state.byok_quick_provider.trim();
            let model = state.byok_quick_model.trim();
            let env_var = state.byok_quick_env_var.trim();
            let base = state.byok_quick_base_url.trim();
            let cmd = if provider == "openai-compatible" && !base.is_empty() {
                format!("add {provider} {model} env:{env_var} {base}")
            } else {
                format!("add {provider} {model} env:{env_var}")
            };
            actions.push(UiAction::RunByokCommand(cmd));
            actions.push(UiAction::CloseLoginScreen);
        }
    });
}

fn field_row(ui: &mut Ui, label: &str, value: &mut String, hint: &str, tokens: &ThemeTokens) {
    ui.label(RichText::new(label).size(11.5).color(tokens.ink_2));
    Frame::new()
        .fill(tokens.surface_2)
        .stroke(Stroke::new(1.0_f32, tokens.line_2))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(
                egui::TextEdit::singleline(value)
                    .frame(false)
                    .desired_width(ui.available_width())
                    .hint_text(hint),
            );
        });
}

fn feature_chip(ui: &mut Ui, icon: IconKind, label: &str, tokens: &ThemeTokens) {
    Frame::new()
        .fill(tokens.surface_2)
        .stroke(Stroke::new(1.0_f32, tokens.line))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                paint_icon(ui.painter(), r, icon, tokens.mint, 1.5);
                ui.label(RichText::new(label).size(11.0).color(tokens.ink_2));
            });
        });
}

fn status_banner(ui: &mut Ui, text: &str, color: Color32, fill: Color32, _tokens: &ThemeTokens) {
    Frame::new()
        .fill(fill)
        .stroke(Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 95),
        ))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(RichText::new(text).size(12.0).color(color)).wrap());
        });
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgb(
        (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t) as u8,
        (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t) as u8,
        (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t) as u8,
    )
}
