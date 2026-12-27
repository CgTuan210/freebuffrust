/* Lucian UX/UI Prompt #066, #355, #416, #417, #451, #452, #454, #455
 * MIT License (c) 2026 Seokwoooo · https://lucianlabs.dev/uxui-prompt/#416
 * Adapted to native egui painter primitives & Apple Design motion/depth principles
 * for Freebuff Desktop (Rust). Zero emoji/tofu icons, zero idle CPU.
 */

use std::f32::consts::{PI, TAU};
use std::time::Duration;

use egui::epaint::PathShape;
use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Frame, Id, Margin, Painter, Pos2, Rect,
    Response, Sense, Shadow, Stroke, Ui,
};

use crate::state::AppState;
use crate::theme::ThemeTokens;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconKind {
    Cloud,
    CloudCheck,
    CloudOff,
    Sync,
    Plus,
    Folder,
    Message,
    Layers,
    Cpu,
    ListChecks,
    GitDiff,
    Key,
    Activity,
    Help,
    Send,
    Stop,
    Terminal,
    At,
    Slash,
    ChevronLeft,
    ChevronRight,
    ChevronDown,
    Sun,
    Moon,
    Refresh,
    Copy,
    ExternalLink,
    Check,
    X,
    Sparkle,
    Shield,
    User,
    LogOut,
    Trash,
    Search,
    ArrowDown,
    Paperclip,
}

pub fn animate_spring(ctx: &egui::Context, id: Id, target: f32, low_cpu: bool) -> f32 {
    let duration = if low_cpu { 0.06 } else { 0.22 };
    ctx.animate_value_with_time(id, target, duration)
}

pub fn elevated_card(tokens: &ThemeTokens, radius: u8, padding: Margin) -> Frame {
    let shadow_alpha = if tokens.is_light { 18 } else { 95 };
    Frame::new()
        .fill(tokens.surface)
        .stroke(Stroke::new(1.0_f32, tokens.line_2))
        .corner_radius(CornerRadius::same(radius))
        .inner_margin(padding)
        .shadow(Shadow {
            offset: [0, 8],
            blur: 24,
            spread: 0,
            color: Color32::from_black_alpha(shadow_alpha),
        })
}

pub fn brand_mark(painter: &Painter, rect: Rect, tokens: &ThemeTokens) {
    let bg = tokens.accent;
    let highlight = tokens.accent_2;
    painter.rect_filled(rect, CornerRadius::same((rect.width() * 0.26) as u8), bg);
    // Subtle top sheen matching Apple Design depth layering
    let sheen_rect = Rect::from_min_max(
        rect.min,
        pos2(rect.max.x, rect.min.y + rect.height() * 0.45),
    );
    painter.rect_filled(
        sheen_rect,
        CornerRadius {
            nw: (rect.width() * 0.26) as u8,
            ne: (rect.width() * 0.26) as u8,
            sw: 0,
            se: 0,
        },
        Color32::from_rgba_unmultiplied(highlight.r(), highlight.g(), highlight.b(), 65),
    );
    let c = rect.center();
    let s = rect.width() * 0.22;
    let stroke = Stroke::new((rect.width() * 0.09).max(1.8), tokens.accent_ink);
    // Stylized lightning-slash F mark
    painter.line_segment([pos2(c.x - s * 0.7, c.y + s), pos2(c.x + s * 0.05, c.y - s)], stroke);
    painter.line_segment([pos2(c.x - s * 0.05, c.y + s), pos2(c.x + s * 0.7, c.y - s)], stroke);
    let dot_r = (rect.width() * 0.08).max(1.6);
    painter.circle_filled(pos2(c.x + s * 0.85, c.y + s * 0.7), dot_r, tokens.mint);
}

pub fn paint_icon(painter: &Painter, rect: Rect, kind: IconKind, color: Color32, stroke_w: f32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.42;
    let st = Stroke::new(stroke_w, color);

    match kind {
        IconKind::Cloud | IconKind::CloudCheck | IconKind::CloudOff => {
            let pts = [
                pos2(c.x - r * 0.85, c.y + r * 0.45),
                pos2(c.x - r * 0.95, c.y + r * 0.05),
                pos2(c.x - r * 0.55, c.y - r * 0.25),
                pos2(c.x - r * 0.25, c.y - r * 0.58),
                pos2(c.x + r * 0.25, c.y - r * 0.52),
                pos2(c.x + r * 0.52, c.y - r * 0.15),
                pos2(c.x + r * 0.92, c.y + r * 0.08),
                pos2(c.x + r * 0.85, c.y + r * 0.45),
            ];
            painter.add(PathShape::closed_line(pts.to_vec(), st));
            if kind == IconKind::CloudCheck {
                painter.line_segment(
                    [pos2(c.x - r * 0.3, c.y + r * 0.05), pos2(c.x - r * 0.05, c.y + r * 0.3)],
                    st,
                );
                painter.line_segment(
                    [pos2(c.x - r * 0.05, c.y + r * 0.3), pos2(c.x + r * 0.35, c.y - r * 0.18)],
                    st,
                );
            } else if kind == IconKind::CloudOff {
                painter.line_segment(
                    [pos2(c.x - r * 0.8, c.y - r * 0.72), pos2(c.x + r * 0.8, c.y + r * 0.72)],
                    st,
                );
            }
        }
        IconKind::Sync => {
            paint_arc(painter, c, r * 0.8, 0.2, 1.55 * PI, st);
            let tip = pos2(c.x + (1.55 * PI).cos() * r * 0.8, c.y + (1.55 * PI).sin() * r * 0.8);
            painter.line_segment([tip, pos2(tip.x - r * 0.35, tip.y - r * 0.1)], st);
            painter.line_segment([tip, pos2(tip.x - r * 0.1, tip.y + r * 0.35)], st);
        }
        IconKind::Plus => {
            painter.line_segment([pos2(c.x - r * 0.75, c.y), pos2(c.x + r * 0.75, c.y)], st);
            painter.line_segment([pos2(c.x, c.y - r * 0.75), pos2(c.x, c.y + r * 0.75)], st);
        }
        IconKind::Folder => {
            let pts = [
                pos2(c.x - r * 0.88, c.y - r * 0.55),
                pos2(c.x - r * 0.2, c.y - r * 0.55),
                pos2(c.x + r * 0.05, c.y - r * 0.28),
                pos2(c.x + r * 0.88, c.y - r * 0.28),
                pos2(c.x + r * 0.88, c.y + r * 0.62),
                pos2(c.x - r * 0.88, c.y + r * 0.62),
            ];
            painter.add(PathShape::closed_line(pts.to_vec(), st));
        }
        IconKind::Message => {
            let body = Rect::from_center_size(pos2(c.x, c.y - r * 0.1), vec2(r * 1.75, r * 1.25));
            painter.rect_stroke(body, CornerRadius::same(3), st, egui::StrokeKind::Inside);
            painter.line_segment(
                [pos2(c.x - r * 0.35, c.y + r * 0.5), pos2(c.x - r * 0.55, c.y + r * 0.82)],
                st,
            );
        }
        IconKind::Layers => {
            for dy in [-r * 0.45, 0.0, r * 0.45] {
                let pts = [
                    pos2(c.x, c.y + dy - r * 0.28),
                    pos2(c.x + r * 0.82, c.y + dy),
                    pos2(c.x, c.y + dy + r * 0.28),
                    pos2(c.x - r * 0.82, c.y + dy),
                ];
                painter.add(PathShape::closed_line(pts.to_vec(), st));
            }
        }
        IconKind::Cpu => {
            let core = Rect::from_center_size(c, vec2(r * 1.15, r * 1.15));
            painter.rect_stroke(core, CornerRadius::same(2), st, egui::StrokeKind::Inside);
            for off in [-r * 0.32, r * 0.32] {
                painter.line_segment([pos2(c.x + off, c.y - r * 0.58), pos2(c.x + off, c.y - r * 0.9)], st);
                painter.line_segment([pos2(c.x + off, c.y + r * 0.58), pos2(c.x + off, c.y + r * 0.9)], st);
                painter.line_segment([pos2(c.x - r * 0.58, c.y + off), pos2(c.x - r * 0.9, c.y + off)], st);
                painter.line_segment([pos2(c.x + r * 0.58, c.y + off), pos2(c.x + r * 0.9, c.y + off)], st);
            }
        }
        IconKind::ListChecks => {
            for (idx, dy) in [-r * 0.5, 0.0, r * 0.5].iter().enumerate() {
                painter.line_segment([pos2(c.x - r * 0.15, c.y + dy), pos2(c.x + r * 0.85, c.y + dy)], st);
                if idx == 0 {
                    painter.line_segment([pos2(c.x - r * 0.85, c.y + dy), pos2(c.x - r * 0.65, c.y + dy + r * 0.18)], st);
                    painter.line_segment([pos2(c.x - r * 0.65, c.y + dy + r * 0.18), pos2(c.x - r * 0.4, c.y + dy - r * 0.18)], st);
                } else {
                    painter.circle_stroke(pos2(c.x - r * 0.62, c.y + dy), r * 0.14, st);
                }
            }
        }
        IconKind::GitDiff => {
            painter.circle_stroke(pos2(c.x - r * 0.45, c.y - r * 0.45), r * 0.22, st);
            painter.circle_stroke(pos2(c.x - r * 0.45, c.y + r * 0.45), r * 0.22, st);
            painter.circle_stroke(pos2(c.x + r * 0.5, c.y + r * 0.45), r * 0.22, st);
            painter.line_segment([pos2(c.x - r * 0.45, c.y - r * 0.22), pos2(c.x - r * 0.45, c.y + r * 0.22)], st);
            painter.line_segment([pos2(c.x - r * 0.22, c.y - r * 0.3), pos2(c.x + r * 0.5, c.y + r * 0.22)], st);
        }
        IconKind::Key => {
            painter.circle_stroke(pos2(c.x - r * 0.35, c.y), r * 0.36, st);
            painter.line_segment([pos2(c.x, c.y), pos2(c.x + r * 0.85, c.y)], st);
            painter.line_segment([pos2(c.x + r * 0.55, c.y), pos2(c.x + r * 0.55, c.y + r * 0.3)], st);
            painter.line_segment([pos2(c.x + r * 0.82, c.y), pos2(c.x + r * 0.82, c.y + r * 0.25)], st);
        }
        IconKind::Activity => {
            let pts = [
                pos2(c.x - r * 0.9, c.y),
                pos2(c.x - r * 0.45, c.y),
                pos2(c.x - r * 0.2, c.y - r * 0.65),
                pos2(c.x + r * 0.18, c.y + r * 0.65),
                pos2(c.x + r * 0.42, c.y),
                pos2(c.x + r * 0.9, c.y),
            ];
            painter.add(PathShape::line(pts.to_vec(), st));
        }
        IconKind::Help => {
            painter.circle_stroke(c, r * 0.85, st);
            painter.text(
                pos2(c.x, c.y + 0.5),
                Align2::CENTER_CENTER,
                "?",
                FontId::proportional(rect.height() * 0.65),
                color,
            );
        }
        IconKind::Send => {
            painter.line_segment([pos2(c.x, c.y + r * 0.65), pos2(c.x, c.y - r * 0.65)], st);
            painter.line_segment([pos2(c.x - r * 0.5, c.y - r * 0.15), pos2(c.x, c.y - r * 0.65)], st);
            painter.line_segment([pos2(c.x + r * 0.5, c.y - r * 0.15), pos2(c.x, c.y - r * 0.65)], st);
        }
        IconKind::Stop => {
            let sq = Rect::from_center_size(c, vec2(r * 1.15, r * 1.15));
            painter.rect_filled(sq, CornerRadius::same(2), color);
        }
        IconKind::Terminal => {
            let box_r = Rect::from_center_size(c, vec2(r * 1.8, r * 1.4));
            painter.rect_stroke(box_r, CornerRadius::same(2), st, egui::StrokeKind::Inside);
            painter.line_segment([pos2(c.x - r * 0.52, c.y - r * 0.28), pos2(c.x - r * 0.2, c.y)], st);
            painter.line_segment([pos2(c.x - r * 0.2, c.y), pos2(c.x - r * 0.52, c.y + r * 0.28)], st);
            painter.line_segment([pos2(c.x + r * 0.05, c.y + r * 0.28), pos2(c.x + r * 0.52, c.y + r * 0.28)], st);
        }
        IconKind::At => {
            painter.text(c, Align2::CENTER_CENTER, "@", FontId::proportional(rect.height() * 0.8), color);
        }
        IconKind::Slash => {
            painter.line_segment([pos2(c.x - r * 0.35, c.y + r * 0.7), pos2(c.x + r * 0.35, c.y - r * 0.7)], st);
        }
        IconKind::ChevronLeft => {
            painter.line_segment([pos2(c.x + r * 0.3, c.y - r * 0.55), pos2(c.x - r * 0.3, c.y)], st);
            painter.line_segment([pos2(c.x - r * 0.3, c.y), pos2(c.x + r * 0.3, c.y + r * 0.55)], st);
        }
        IconKind::ChevronRight => {
            painter.line_segment([pos2(c.x - r * 0.3, c.y - r * 0.55), pos2(c.x + r * 0.3, c.y)], st);
            painter.line_segment([pos2(c.x + r * 0.3, c.y), pos2(c.x - r * 0.3, c.y + r * 0.55)], st);
        }
        IconKind::ChevronDown => {
            painter.line_segment([pos2(c.x - r * 0.55, c.y - r * 0.25), pos2(c.x, c.y + r * 0.3)], st);
            painter.line_segment([pos2(c.x, c.y + r * 0.3), pos2(c.x + r * 0.55, c.y - r * 0.25)], st);
        }
        IconKind::Sun => {
            painter.circle_stroke(c, r * 0.42, st);
            for i in 0..8 {
                let a = (i as f32) * TAU / 8.0;
                painter.line_segment(
                    [
                        pos2(c.x + a.cos() * r * 0.65, c.y + a.sin() * r * 0.65),
                        pos2(c.x + a.cos() * r * 0.9, c.y + a.sin() * r * 0.9),
                    ],
                    st,
                );
            }
        }
        IconKind::Moon => {
            paint_arc(painter, c, r * 0.72, 0.35 * PI, 1.75 * PI, st);
            paint_arc(
                painter,
                pos2(c.x + r * 0.28, c.y - r * 0.22),
                r * 0.52,
                0.55 * PI,
                1.5 * PI,
                st,
            );
        }
        IconKind::Refresh => {
            paint_arc(painter, c, r * 0.72, -0.3, 1.45 * PI, st);
            let tip = pos2(c.x + (1.45 * PI).cos() * r * 0.72, c.y + (1.45 * PI).sin() * r * 0.72);
            painter.line_segment([tip, pos2(tip.x - r * 0.3, tip.y - r * 0.1)], st);
            painter.line_segment([tip, pos2(tip.x - r * 0.05, tip.y + r * 0.32)], st);
        }
        IconKind::Copy => {
            let back = Rect::from_center_size(pos2(c.x - r * 0.2, c.y - r * 0.2), vec2(r * 1.0, r * 1.1));
            let front = Rect::from_center_size(pos2(c.x + r * 0.2, c.y + r * 0.2), vec2(r * 1.0, r * 1.1));
            painter.rect_stroke(back, CornerRadius::same(2), st, egui::StrokeKind::Inside);
            painter.rect_stroke(front, CornerRadius::same(2), st, egui::StrokeKind::Inside);
        }
        IconKind::ExternalLink => {
            painter.line_segment([pos2(c.x - r * 0.15, c.y + r * 0.15), pos2(c.x + r * 0.7, c.y - r * 0.7)], st);
            painter.line_segment([pos2(c.x + r * 0.2, c.y - r * 0.7), pos2(c.x + r * 0.7, c.y - r * 0.7)], st);
            painter.line_segment([pos2(c.x + r * 0.7, c.y - r * 0.7), pos2(c.x + r * 0.7, c.y - r * 0.2)], st);
            let pts = [
                pos2(c.x - r * 0.05, c.y - r * 0.55),
                pos2(c.x - r * 0.7, c.y - r * 0.55),
                pos2(c.x - r * 0.7, c.y + r * 0.7),
                pos2(c.x + r * 0.55, c.y + r * 0.7),
                pos2(c.x + r * 0.55, c.y + r * 0.05),
            ];
            painter.add(PathShape::line(pts.to_vec(), st));
        }
        IconKind::Check => {
            painter.line_segment([pos2(c.x - r * 0.6, c.y + r * 0.05), pos2(c.x - r * 0.12, c.y + r * 0.5)], st);
            painter.line_segment([pos2(c.x - r * 0.12, c.y + r * 0.5), pos2(c.x + r * 0.68, c.y - r * 0.45)], st);
        }
        IconKind::X => {
            painter.line_segment([pos2(c.x - r * 0.55, c.y - r * 0.55), pos2(c.x + r * 0.55, c.y + r * 0.55)], st);
            painter.line_segment([pos2(c.x + r * 0.55, c.y - r * 0.55), pos2(c.x - r * 0.55, c.y + r * 0.55)], st);
        }
        IconKind::Sparkle => {
            let pts = [
                pos2(c.x, c.y - r * 0.85),
                pos2(c.x + r * 0.24, c.y - r * 0.24),
                pos2(c.x + r * 0.85, c.y),
                pos2(c.x + r * 0.24, c.y + r * 0.24),
                pos2(c.x, c.y + r * 0.85),
                pos2(c.x - r * 0.24, c.y + r * 0.24),
                pos2(c.x - r * 0.85, c.y),
                pos2(c.x - r * 0.24, c.y - r * 0.24),
            ];
            painter.add(PathShape::closed_line(pts.to_vec(), st));
        }
        IconKind::Shield => {
            let pts = [
                pos2(c.x, c.y - r * 0.82),
                pos2(c.x + r * 0.72, c.y - r * 0.48),
                pos2(c.x + r * 0.62, c.y + r * 0.22),
                pos2(c.x, c.y + r * 0.84),
                pos2(c.x - r * 0.62, c.y + r * 0.22),
                pos2(c.x - r * 0.72, c.y - r * 0.48),
            ];
            painter.add(PathShape::closed_line(pts.to_vec(), st));
        }
        IconKind::User => {
            painter.circle_stroke(pos2(c.x, c.y - r * 0.34), r * 0.32, st);
            paint_arc(painter, pos2(c.x, c.y + r * 0.78), r * 0.65, PI * 1.15, PI * 1.85, st);
        }
        IconKind::LogOut => {
            let pts = [
                pos2(c.x - r * 0.1, c.y - r * 0.72),
                pos2(c.x - r * 0.75, c.y - r * 0.72),
                pos2(c.x - r * 0.75, c.y + r * 0.72),
                pos2(c.x - r * 0.1, c.y + r * 0.72),
            ];
            painter.add(PathShape::line(pts.to_vec(), st));
            painter.line_segment([pos2(c.x - r * 0.25, c.y), pos2(c.x + r * 0.78, c.y)], st);
            painter.line_segment([pos2(c.x + r * 0.42, c.y - r * 0.35), pos2(c.x + r * 0.78, c.y)], st);
            painter.line_segment([pos2(c.x + r * 0.42, c.y + r * 0.35), pos2(c.x + r * 0.78, c.y)], st);
        }
        IconKind::Trash => {
            painter.line_segment([pos2(c.x - r * 0.72, c.y - r * 0.42), pos2(c.x + r * 0.72, c.y - r * 0.42)], st);
            let body = Rect::from_min_max(pos2(c.x - r * 0.52, c.y - r * 0.42), pos2(c.x + r * 0.52, c.y + r * 0.72));
            painter.rect_stroke(body, CornerRadius::same(2), st, egui::StrokeKind::Inside);
            painter.line_segment([pos2(c.x - r * 0.24, c.y - r * 0.42), pos2(c.x - r * 0.18, c.y - r * 0.7)], st);
            painter.line_segment([pos2(c.x - r * 0.18, c.y - r * 0.7), pos2(c.x + r * 0.18, c.y - r * 0.7)], st);
            painter.line_segment([pos2(c.x + r * 0.18, c.y - r * 0.7), pos2(c.x + r * 0.24, c.y - r * 0.42)], st);
        }
        IconKind::Search => {
            painter.circle_stroke(pos2(c.x - r * 0.16, c.y - r * 0.16), r * 0.52, st);
            painter.line_segment([pos2(c.x + r * 0.22, c.y + r * 0.22), pos2(c.x + r * 0.74, c.y + r * 0.74)], st);
        }
        IconKind::ArrowDown => {
            painter.line_segment([pos2(c.x, c.y - r * 0.65), pos2(c.x, c.y + r * 0.65)], st);
            painter.line_segment([pos2(c.x - r * 0.45, c.y + r * 0.2), pos2(c.x, c.y + r * 0.65)], st);
            painter.line_segment([pos2(c.x + r * 0.45, c.y + r * 0.2), pos2(c.x, c.y + r * 0.65)], st);
        }
        IconKind::Paperclip => {
            paint_arc(painter, pos2(c.x, c.y - r * 0.35), r * 0.35, PI, TAU, st);
            painter.line_segment([pos2(c.x - r * 0.35, c.y - r * 0.35), pos2(c.x - r * 0.35, c.y + r * 0.45)], st);
            painter.line_segment([pos2(c.x + r * 0.35, c.y - r * 0.35), pos2(c.x + r * 0.35, c.y + r * 0.55)], st);
            paint_arc(painter, pos2(c.x + r * 0.05, c.y + r * 0.45), r * 0.3, 0.0, PI, st);
        }
    }
}

pub fn paint_arc(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    start_rad: f32,
    end_rad: f32,
    stroke: Stroke,
) {
    let steps = 16usize;
    let pts: Vec<Pos2> = (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let a = start_rad + (end_rad - start_rad) * t;
            pos2(center.x + a.cos() * radius, center.y + a.sin() * radius)
        })
        .collect();
    painter.add(PathShape::line(pts, stroke));
}

pub fn paint_spinner(painter: &Painter, rect: Rect, color: Color32, time_secs: f64, stroke_w: f32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.38;
    let angle = (time_secs * 4.2) as f32 % TAU;
    painter.circle_stroke(
        c,
        r,
        Stroke::new(stroke_w, Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 45)),
    );
    paint_arc(painter, c, r, angle, angle + 1.3 * PI, Stroke::new(stroke_w, color));
}

pub fn icon_button(
    ui: &mut Ui,
    kind: IconKind,
    size: f32,
    color: Color32,
    hover_bg: Color32,
    tooltip: &str,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(8), hover_bg);
    }
    let icon_rect = rect.shrink(size * 0.24);
    let draw_color = if resp.is_pointer_button_down_on() {
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 180)
    } else {
        color
    };
    paint_icon(ui.painter(), icon_rect, kind, draw_color, 1.6);
    resp.on_hover_text(tooltip)
}

/// Lucian UX/UI Prompt #416 · MIT License (c) 2026 Seokwoooo · https://lucianlabs.dev/uxui-prompt/#416
/// Segmented control with animated sliding thumb pill.
pub fn segmented_control(
    ui: &mut Ui,
    id_salt: &str,
    options: &[&str],
    active_idx: usize,
    tokens: &ThemeTokens,
    low_cpu: bool,
) -> Option<usize> {
    if options.is_empty() {
        return None;
    }
    let total_w = ui.available_width();
    let height = 34.0;
    let pad = 3.0;
    let (track_rect, _) = ui.allocate_exact_size(vec2(total_w, height), Sense::hover());

    ui.painter().rect(
        track_rect,
        CornerRadius::same(10),
        tokens.surface_2,
        Stroke::new(1.0_f32, tokens.line),
        egui::StrokeKind::Inside,
    );

    let count = options.len() as f32;
    let seg_w = (track_rect.width() - pad * 2.0) / count;
    let anim_idx = animate_spring(
        ui.ctx(),
        Id::new(("lucian_seg", id_salt)),
        active_idx.min(options.len() - 1) as f32,
        low_cpu,
    );
    let thumb_rect = Rect::from_min_size(
        pos2(track_rect.min.x + pad + anim_idx * seg_w, track_rect.min.y + pad),
        vec2(seg_w, height - pad * 2.0),
    );
    let thumb_fill = if tokens.is_light {
        tokens.surface
    } else {
        tokens.surface_3
    };
    ui.painter().rect(
        thumb_rect,
        CornerRadius::same(8),
        thumb_fill,
        Stroke::new(1.0_f32, tokens.line_2),
        egui::StrokeKind::Inside,
    );

    let mut clicked = None;
    for (i, label) in options.iter().enumerate() {
        let seg_rect = Rect::from_min_size(
            pos2(track_rect.min.x + pad + (i as f32) * seg_w, track_rect.min.y + pad),
            vec2(seg_w, height - pad * 2.0),
        );
        let resp = ui.interact(seg_rect, Id::new(("lucian_seg_opt", id_salt, i)), Sense::click());
        let is_active = i == active_idx;
        let text_color = if is_active || resp.hovered() {
            tokens.ink
        } else {
            tokens.ink_2
        };
        ui.painter().text(
            seg_rect.center(),
            Align2::CENTER_CENTER,
            *label,
            FontId::proportional(12.5),
            text_color,
        );
        if resp.clicked() && !is_active {
            clicked = Some(i);
        }
    }
    clicked
}

pub fn primary_pill_button(
    ui: &mut Ui,
    label: &str,
    icon: Option<IconKind>,
    tokens: &ThemeTokens,
    width: f32,
    height: f32,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    // Apple Design §1: instant feedback on pointer-down (micro inset)
    let draw_rect = if resp.is_pointer_button_down_on() {
        rect.shrink(1.0)
    } else {
        rect
    };
    let fill = if resp.is_pointer_button_down_on() {
        darken(tokens.accent, 0.88)
    } else if resp.hovered() {
        lighten(tokens.accent, 1.07)
    } else {
        tokens.accent
    };
    ui.painter()
        .rect_filled(draw_rect, CornerRadius::same(12), fill);

    let center = draw_rect.center();
    let font = FontId::proportional(13.5);
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, tokens.accent_ink);
    let icon_w = if icon.is_some() { 20.0 } else { 0.0 };
    let total_w = icon_w + galley.size().x;
    let start_x = center.x - total_w * 0.5;
    if let Some(kind) = icon {
        let icon_rect = Rect::from_center_size(pos2(start_x + 7.5, center.y), vec2(15.0, 15.0));
        paint_icon(ui.painter(), icon_rect, kind, tokens.accent_ink, 1.8);
    }
    ui.painter().galley(
        pos2(start_x + icon_w, center.y - galley.size().y * 0.5),
        galley,
        tokens.accent_ink,
    );
    resp
}

pub fn secondary_pill_button(
    ui: &mut Ui,
    label: &str,
    icon: Option<IconKind>,
    tokens: &ThemeTokens,
    width: f32,
    height: f32,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let draw_rect = if resp.is_pointer_button_down_on() {
        rect.shrink(0.8)
    } else {
        rect
    };
    let fill = if resp.hovered() {
        tokens.surface_3
    } else {
        tokens.surface_2
    };
    ui.painter().rect(
        draw_rect,
        CornerRadius::same(12),
        fill,
        Stroke::new(1.0_f32, tokens.line_2),
        egui::StrokeKind::Inside,
    );
    let center = draw_rect.center();
    let font = FontId::proportional(13.0);
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, tokens.ink);
    let icon_w = if icon.is_some() { 20.0 } else { 0.0 };
    let total_w = icon_w + galley.size().x;
    let start_x = center.x - total_w * 0.5;
    if let Some(kind) = icon {
        let icon_rect = Rect::from_center_size(pos2(start_x + 7.5, center.y), vec2(15.0, 15.0));
        paint_icon(ui.painter(), icon_rect, kind, tokens.ink_2, 1.6);
    }
    ui.painter().galley(
        pos2(start_x + icon_w, center.y - galley.size().y * 0.5),
        galley,
        tokens.ink,
    );
    resp
}

/// Lucian UX/UI Prompt #355 · MIT License (c) 2026 Seokwoooo · https://lucianlabs.dev/uxui-prompt/#355
/// Cloud connection & session status pill (zero idle repaint when settled).
pub fn cloud_status_pill(ui: &mut Ui, state: &AppState, tokens: &ThemeTokens) -> Response {
    let (icon, label, color, spinning) = if state.slot_active {
        (IconKind::CloudCheck, "Cloud · Active".to_string(), tokens.mint, false)
    } else if state.session_status.as_deref() == Some("queued") {
        let pos = state
            .queue_position
            .map(|p| format!("Queue #{p}"))
            .unwrap_or_else(|| "Queued...".to_string());
        (IconKind::Sync, pos, tokens.warn, true)
    } else if state.authenticated {
        (IconKind::CloudCheck, "Cloud · Ready".to_string(), tokens.accent_2, false)
    } else if state.byok_selected.is_some() {
        (IconKind::Key, "BYOK".to_string(), tokens.accent_2, false)
    } else {
        (IconKind::CloudOff, "Offline · Sign in".to_string(), tokens.warn, false)
    };

    let font = FontId::proportional(11.5);
    let galley = ui.painter().layout_no_wrap(label, font, color);
    let desired = vec2(galley.size().x + 34.0, 24.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    let bg = if resp.hovered() {
        tokens.surface_3
    } else {
        tokens.surface_2
    };
    let border = Stroke::new(
        1.0_f32,
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 70),
    );
    ui.painter()
        .rect(rect, CornerRadius::same(12), bg, border, egui::StrokeKind::Inside);

    let icon_rect = Rect::from_center_size(pos2(rect.min.x + 14.0, rect.center().y), vec2(14.0, 14.0));
    if spinning {
        let t = ui.input(|i| i.time);
        paint_spinner(ui.painter(), icon_rect, color, t, 1.6);
        let delay = if state.low_cpu.enabled { 120 } else { 60 };
        ui.ctx().request_repaint_after(Duration::from_millis(delay));
    } else {
        paint_icon(ui.painter(), icon_rect, icon, color, 1.6);
    }

    ui.painter().galley(
        pos2(rect.min.x + 25.0, rect.center().y - galley.size().y * 0.5),
        galley,
        color,
    );
    resp
}

fn darken(c: Color32, factor: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        (c.r() as f32 * factor) as u8,
        (c.g() as f32 * factor) as u8,
        (c.b() as f32 * factor) as u8,
        c.a(),
    )
}

fn lighten(c: Color32, factor: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        ((c.r() as f32 * factor).min(255.0)) as u8,
        ((c.g() as f32 * factor).min(255.0)) as u8,
        ((c.b() as f32 * factor).min(255.0)) as u8,
        c.a(),
    )
}
