use egui::text::LayoutJob;
use egui::{CornerRadius, FontFamily, FontId, Frame, Margin, RichText, Stroke, TextFormat, Ui};
use freebuff_markdown::{MdBlock, MdSpan};

use crate::theme::ThemeTokens;
use crate::views::UiAction;

pub fn render_markdown(
    ui: &mut Ui,
    blocks: &[MdBlock],
    tokens: &ThemeTokens,
    actions: &mut Vec<UiAction>,
) {
    for (idx, block) in blocks.iter().enumerate() {
        ui.push_id(idx, |ui| match block {
            MdBlock::Heading { level, spans } => {
                let size = match level {
                    1 => 20.0,
                    2 => 17.5,
                    3 => 15.5,
                    _ => 14.0,
                };
                render_spans(ui, spans, size, true, tokens, actions);
                ui.add_space(2.0);
            }
            MdBlock::Paragraph { spans } => {
                render_spans(ui, spans, 13.5, false, tokens, actions);
                ui.add_space(3.0);
            }
            MdBlock::CodeBlock { language, code } => {
                render_code_block(ui, language.as_deref(), code, tokens, actions);
                ui.add_space(4.0);
            }
            MdBlock::List { items } => {
                for item in items {
                    ui.horizontal_top(|ui| {
                        let indent = (item.depth as f32) * 16.0;
                        if indent > 0.0 {
                            ui.add_space(indent);
                        }
                        let marker = if let Some(checked) = item.checked {
                            if checked { "☑" } else { "☐" }.to_string()
                        } else if let Some(n) = item.ordered_index {
                            format!("{n}.")
                        } else {
                            "•".to_string()
                        };
                        ui.label(
                            RichText::new(marker)
                                .color(if item.checked == Some(true) {
                                    tokens.mint
                                } else {
                                    tokens.accent
                                })
                                .size(13.0),
                        );
                        ui.vertical(|ui| {
                            render_spans(ui, &item.spans, 13.5, false, tokens, actions);
                        });
                    });
                }
                ui.add_space(3.0);
            }
            MdBlock::Blockquote { blocks: inner } => {
                Frame::new()
                    .fill(tokens.surface_2)
                    .stroke(Stroke::new(1.0_f32, tokens.line_2))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        render_markdown(ui, inner, tokens, actions);
                    });
                ui.add_space(3.0);
            }
            MdBlock::Table(table) => {
                Frame::new()
                    .fill(tokens.surface_2)
                    .stroke(Stroke::new(1.0_f32, tokens.line))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        egui::Grid::new(("md_table", idx))
                            .striped(true)
                            .spacing([14.0, 6.0])
                            .show(ui, |ui| {
                                for cell in &table.headers {
                                    render_spans(ui, cell, 12.5, true, tokens, actions);
                                }
                                ui.end_row();
                                for row in &table.rows {
                                    for cell in row {
                                        render_spans(ui, cell, 12.5, false, tokens, actions);
                                    }
                                    ui.end_row();
                                }
                            });
                    });
                ui.add_space(3.0);
            }
            MdBlock::Rule => {
                ui.add_space(2.0);
                ui.separator();
                ui.add_space(2.0);
            }
        });
    }
}

fn render_spans(
    ui: &mut Ui,
    spans: &[MdSpan],
    base_size: f32,
    force_bold: bool,
    tokens: &ThemeTokens,
    actions: &mut Vec<UiAction>,
) {
    let has_links = spans.iter().any(|s| s.link.is_some());
    if !has_links {
        let mut job = LayoutJob::default();
        for span in spans {
            let mut fmt = TextFormat {
                font_id: if span.code {
                    FontId::new((base_size - 0.5).max(11.0), FontFamily::Monospace)
                } else {
                    FontId::new(base_size, FontFamily::Proportional)
                },
                color: if span.code {
                    tokens.mint
                } else {
                    tokens.ink
                },
                background: if span.code {
                    tokens.code_bg
                } else {
                    egui::Color32::TRANSPARENT
                },
                italics: span.italic,
                strikethrough: if span.strikethrough {
                    Stroke::new(1.0_f32, tokens.ink_2)
                } else {
                    Stroke::NONE
                },
                ..Default::default()
            };
            if span.bold || force_bold {
                fmt.font_id.size += 0.3;
                fmt.underline = Stroke::NONE;
            }
            job.append(&span.text, 0.0, fmt);
        }
        ui.add(egui::Label::new(job).wrap().selectable(true));
        return;
    }

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for span in spans {
            if let Some(ref url) = span.link {
                if ui
                    .link(
                        RichText::new(&span.text)
                            .size(base_size)
                            .color(tokens.accent_2),
                    )
                    .on_hover_text(url)
                    .clicked()
                {
                    actions.push(UiAction::OpenUrl(url.clone()));
                }
            } else {
                let mut rt = RichText::new(&span.text).size(base_size);
                if span.code {
                    rt = rt
                        .monospace()
                        .color(tokens.mint)
                        .background_color(tokens.code_bg);
                } else {
                    rt = rt.color(tokens.ink);
                }
                if span.bold || force_bold {
                    rt = rt.strong();
                }
                if span.italic {
                    rt = rt.italics();
                }
                if span.strikethrough {
                    rt = rt.strikethrough();
                }
                ui.label(rt);
            }
        }
    });
}

fn render_code_block(
    ui: &mut Ui,
    language: Option<&str>,
    code: &str,
    tokens: &ThemeTokens,
    actions: &mut Vec<UiAction>,
) {
    Frame::new()
        .fill(tokens.code_bg)
        .stroke(Stroke::new(1.0_f32, tokens.line_2))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(language.unwrap_or("code"))
                        .monospace()
                        .size(11.0)
                        .color(tokens.ink_3),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .small_button(RichText::new("Copy").size(11.0))
                        .clicked()
                    {
                        actions.push(UiAction::CopyText(code.to_string()));
                    }
                });
            });
            ui.separator();
            egui::ScrollArea::horizontal()
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(code)
                                .monospace()
                                .size(12.2)
                                .color(tokens.ink),
                        )
                        .selectable(true),
                    );
                });
        });
}
