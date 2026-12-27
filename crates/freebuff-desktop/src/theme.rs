/* Lucian UX/UI Prompt theme tokens · MIT License (c) 2026 Seokwoooo · https://lucianlabs.dev/uxui-prompt/
 * Adapted to egui Color32 tokens for Freebuff Desktop (Rust), paired with Freebuff appearance presets
 * from common/src/constants/freebuff-desktop-appearance.ts.
 */

use egui::{Color32, CornerRadius, Stroke, Visuals};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemePreset {
    Dark,
    Light,
    Kanagawa,
    Aurora,
    Midnight,
    Paper,
    Carbon,
    Ember,
    StreakFire,
}

impl ThemePreset {
    pub const ALL: &'static [ThemePreset] = &[
        ThemePreset::Dark,
        ThemePreset::Light,
        ThemePreset::Kanagawa,
        ThemePreset::Aurora,
        ThemePreset::Midnight,
        ThemePreset::Paper,
        ThemePreset::Carbon,
        ThemePreset::Ember,
        ThemePreset::StreakFire,
    ];

    pub fn id(self) -> &'static str {
        match self {
            ThemePreset::Dark => "dark",
            ThemePreset::Light => "light",
            ThemePreset::Kanagawa => "kanagawa",
            ThemePreset::Aurora => "aurora",
            ThemePreset::Midnight => "midnight",
            ThemePreset::Paper => "paper",
            ThemePreset::Carbon => "carbon",
            ThemePreset::Ember => "ember",
            ThemePreset::StreakFire => "streak-fire",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ThemePreset::Dark => "Dark (Lucian)",
            ThemePreset::Light => "Light (Lucian)",
            ThemePreset::Kanagawa => "Kanagawa",
            ThemePreset::Aurora => "Aurora",
            ThemePreset::Midnight => "Midnight",
            ThemePreset::Paper => "Paper",
            ThemePreset::Carbon => "Carbon",
            ThemePreset::Ember => "Ember",
            ThemePreset::StreakFire => "Streak Fire",
        }
    }

    pub fn from_id(id: &str) -> Self {
        match id.trim().to_ascii_lowercase().as_str() {
            "light" => ThemePreset::Light,
            "kanagawa" => ThemePreset::Kanagawa,
            "aurora" => ThemePreset::Aurora,
            "midnight" => ThemePreset::Midnight,
            "paper" => ThemePreset::Paper,
            "carbon" => ThemePreset::Carbon,
            "ember" => ThemePreset::Ember,
            "streak-fire" => ThemePreset::StreakFire,
            _ => ThemePreset::Dark,
        }
    }

    pub fn is_light(self) -> bool {
        matches!(self, ThemePreset::Light | ThemePreset::Paper)
    }

    pub fn toggled(self) -> Self {
        if self.is_light() {
            ThemePreset::Dark
        } else {
            ThemePreset::Light
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ThemeTokens {
    pub is_light: bool,
    pub page: Color32,
    pub surface: Color32,
    pub surface_2: Color32,
    pub surface_3: Color32,
    pub ink: Color32,
    pub ink_2: Color32,
    pub ink_3: Color32,
    pub line: Color32,
    pub line_2: Color32,
    pub accent: Color32,
    pub accent_2: Color32,
    pub accent_soft: Color32,
    pub accent_ink: Color32,
    pub mint: Color32,
    pub warn: Color32,
    pub danger: Color32,
    pub code_bg: Color32,
    pub diff_add_bg: Color32,
    pub diff_del_bg: Color32,
}

impl ThemeTokens {
    pub fn for_preset(preset: ThemePreset) -> Self {
        match preset {
            // Exact Lucian UX/UI Prompt light tokens (--ux-*)
            ThemePreset::Light => Self {
                is_light: true,
                page: Color32::from_rgb(0xF4, 0xF2, 0xEE),
                surface: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                surface_2: Color32::from_rgb(0xF5, 0xF3, 0xEF),
                surface_3: Color32::from_rgb(0xEA, 0xE7, 0xE1),
                ink: Color32::from_rgb(0x16, 0x15, 0x1B),
                ink_2: Color32::from_rgb(0x57, 0x53, 0x5F),
                ink_3: Color32::from_rgb(0x8E, 0x8A, 0x97),
                line: Color32::from_rgba_unmultiplied(22, 21, 27, 23),
                line_2: Color32::from_rgba_unmultiplied(22, 21, 27, 43),
                accent: Color32::from_rgb(0x6A, 0x57, 0xF2),
                accent_2: Color32::from_rgb(0x2F, 0x8F, 0xE0),
                accent_soft: Color32::from_rgba_unmultiplied(106, 87, 242, 31),
                accent_ink: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                mint: Color32::from_rgb(0x11, 0x9C, 0x72),
                warn: Color32::from_rgb(0xD6, 0x73, 0x1E),
                danger: Color32::from_rgb(0xD9, 0x3A, 0x55),
                code_bg: Color32::from_rgb(0xEF, 0xEC, 0xE6),
                diff_add_bg: Color32::from_rgba_unmultiplied(17, 156, 114, 30),
                diff_del_bg: Color32::from_rgba_unmultiplied(217, 58, 85, 28),
            },
            // Exact Lucian UX/UI Prompt dark tokens (--ux-*)
            ThemePreset::Dark => Self {
                is_light: false,
                page: Color32::from_rgb(0x07, 0x08, 0x0D),
                surface: Color32::from_rgb(0x13, 0x14, 0x1C),
                surface_2: Color32::from_rgb(0x1A, 0x1B, 0x25),
                surface_3: Color32::from_rgb(0x25, 0x26, 0x32),
                ink: Color32::from_rgb(0xF4, 0xF0, 0xE8),
                ink_2: Color32::from_rgba_unmultiplied(244, 240, 232, 173),
                ink_3: Color32::from_rgba_unmultiplied(244, 240, 232, 107),
                line: Color32::from_rgba_unmultiplied(255, 255, 255, 20),
                line_2: Color32::from_rgba_unmultiplied(255, 255, 255, 41),
                accent: Color32::from_rgb(0xB7, 0xA4, 0xFF),
                accent_2: Color32::from_rgb(0x7D, 0xB4, 0xFF),
                accent_soft: Color32::from_rgba_unmultiplied(183, 164, 255, 38),
                accent_ink: Color32::from_rgb(0x0B, 0x0C, 0x12),
                mint: Color32::from_rgb(0x7E, 0xE8, 0xC0),
                warn: Color32::from_rgb(0xFF, 0xB2, 0x6B),
                danger: Color32::from_rgb(0xFF, 0x7D, 0x8C),
                code_bg: Color32::from_rgb(0x0D, 0x0F, 0x17),
                diff_add_bg: Color32::from_rgba_unmultiplied(126, 232, 192, 28),
                diff_del_bg: Color32::from_rgba_unmultiplied(255, 125, 140, 28),
            },
            ThemePreset::Kanagawa => Self {
                page: Color32::from_rgb(0x16, 0x16, 0x1D),
                surface: Color32::from_rgb(0x1F, 0x1F, 0x28),
                surface_2: Color32::from_rgb(0x2A, 0x2A, 0x37),
                surface_3: Color32::from_rgb(0x36, 0x36, 0x46),
                ink: Color32::from_rgb(0xDC, 0xD7, 0xBA),
                accent: Color32::from_rgb(0x7E, 0x9C, 0xD8),
                accent_2: Color32::from_rgb(0x95, 0x7F, 0xB8),
                accent_soft: Color32::from_rgba_unmultiplied(126, 156, 216, 40),
                code_bg: Color32::from_rgb(0x14, 0x14, 0x1B),
                ..Self::for_preset(ThemePreset::Dark)
            },
            ThemePreset::Aurora => Self {
                page: Color32::from_rgb(0x06, 0x0B, 0x12),
                surface: Color32::from_rgb(0x0D, 0x16, 0x22),
                surface_2: Color32::from_rgb(0x13, 0x20, 0x30),
                surface_3: Color32::from_rgb(0x1B, 0x2C, 0x40),
                accent: Color32::from_rgb(0x5E, 0xEA, 0xD4),
                accent_2: Color32::from_rgb(0x60, 0xA5, 0xFA),
                accent_soft: Color32::from_rgba_unmultiplied(94, 234, 212, 36),
                code_bg: Color32::from_rgb(0x08, 0x10, 0x19),
                ..Self::for_preset(ThemePreset::Dark)
            },
            ThemePreset::Midnight => Self {
                page: Color32::from_rgb(0x03, 0x04, 0x0A),
                surface: Color32::from_rgb(0x0A, 0x0E, 0x1A),
                surface_2: Color32::from_rgb(0x11, 0x18, 0x2A),
                surface_3: Color32::from_rgb(0x1B, 0x25, 0x3D),
                accent: Color32::from_rgb(0x81, 0x8C, 0xF8),
                accent_2: Color32::from_rgb(0x38, 0xBD, 0xF8),
                accent_soft: Color32::from_rgba_unmultiplied(129, 140, 248, 38),
                code_bg: Color32::from_rgb(0x06, 0x09, 0x13),
                ..Self::for_preset(ThemePreset::Dark)
            },
            ThemePreset::Paper => Self {
                page: Color32::from_rgb(0xF8, 0xF4, 0xEC),
                surface: Color32::from_rgb(0xFF, 0xFC, 0xF6),
                surface_2: Color32::from_rgb(0xF1, 0xEA, 0xDD),
                surface_3: Color32::from_rgb(0xE6, 0xDC, 0xCC),
                ink: Color32::from_rgb(0x2B, 0x24, 0x1D),
                ink_2: Color32::from_rgb(0x63, 0x58, 0x4C),
                accent: Color32::from_rgb(0x9A, 0x5B, 0x25),
                accent_2: Color32::from_rgb(0x3B, 0x7A, 0x8C),
                accent_soft: Color32::from_rgba_unmultiplied(154, 91, 37, 28),
                code_bg: Color32::from_rgb(0xEC, 0xE5, 0xD8),
                ..Self::for_preset(ThemePreset::Light)
            },
            ThemePreset::Carbon => Self {
                page: Color32::from_rgb(0x0E, 0x0E, 0x0E),
                surface: Color32::from_rgb(0x16, 0x16, 0x16),
                surface_2: Color32::from_rgb(0x1F, 0x1F, 0x1F),
                surface_3: Color32::from_rgb(0x2B, 0x2B, 0x2B),
                accent: Color32::from_rgb(0xD4, 0xD4, 0xD8),
                accent_2: Color32::from_rgb(0xA1, 0xA1, 0xAA),
                accent_soft: Color32::from_rgba_unmultiplied(212, 212, 216, 30),
                code_bg: Color32::from_rgb(0x0B, 0x0B, 0x0B),
                ..Self::for_preset(ThemePreset::Dark)
            },
            ThemePreset::Ember => Self {
                page: Color32::from_rgb(0x0F, 0x08, 0x07),
                surface: Color32::from_rgb(0x1A, 0x10, 0x0E),
                surface_2: Color32::from_rgb(0x26, 0x16, 0x12),
                surface_3: Color32::from_rgb(0x35, 0x1F, 0x19),
                accent: Color32::from_rgb(0xFB, 0x92, 0x3C),
                accent_2: Color32::from_rgb(0xF8, 0x71, 0x71),
                accent_soft: Color32::from_rgba_unmultiplied(251, 146, 60, 36),
                code_bg: Color32::from_rgb(0x11, 0x0A, 0x09),
                ..Self::for_preset(ThemePreset::Dark)
            },
            ThemePreset::StreakFire => Self {
                page: Color32::from_rgb(0x0D, 0x07, 0x04),
                surface: Color32::from_rgb(0x19, 0x0E, 0x08),
                surface_2: Color32::from_rgb(0x26, 0x15, 0x0B),
                surface_3: Color32::from_rgb(0x38, 0x1F, 0x10),
                accent: Color32::from_rgb(0xFF, 0x8A, 0x2B),
                accent_2: Color32::from_rgb(0xFF, 0xD1, 0x66),
                accent_soft: Color32::from_rgba_unmultiplied(255, 138, 43, 42),
                code_bg: Color32::from_rgb(0x10, 0x09, 0x05),
                ..Self::for_preset(ThemePreset::Dark)
            },
        }
    }
}

/// Low-CPU settings tuned for older/weaker dual-core CPUs.
#[derive(Debug, Clone)]
pub struct LowCpuSettings {
    pub enabled: bool,
    pub max_stream_fps: u32,
    pub reduce_motion: bool,
    pub max_io_threads: usize,
}

impl Default for LowCpuSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            max_stream_fps: 25,
            reduce_motion: true,
            max_io_threads: 2,
        }
    }
}

impl LowCpuSettings {
    pub fn repaint_interval(&self) -> std::time::Duration {
        let fps = if self.enabled {
            self.max_stream_fps.clamp(10, 30)
        } else {
            60
        };
        std::time::Duration::from_millis((1000 / fps) as u64)
    }
}

/// Apply Lucian UX/UI spacing, radii (#451/#452), and colors to the egui context.
pub fn apply_theme(ctx: &egui::Context, preset: ThemePreset) -> ThemeTokens {
    let t = ThemeTokens::for_preset(preset);
    let mut visuals = if t.is_light {
        Visuals::light()
    } else {
        Visuals::dark()
    };

    visuals.panel_fill = t.page;
    visuals.window_fill = t.surface;
    visuals.faint_bg_color = t.surface_2;
    visuals.extreme_bg_color = t.code_bg;
    visuals.override_text_color = Some(t.ink);
    visuals.hyperlink_color = t.accent_2;
    visuals.warn_fg_color = t.warn;
    visuals.error_fg_color = t.danger;
    visuals.selection.bg_fill = t.accent_soft;
    visuals.selection.stroke = Stroke::new(1.5_f32, t.accent);
    visuals.window_stroke = Stroke::new(1.0_f32, t.line_2);
    visuals.window_corner_radius = CornerRadius::same(14);
    visuals.menu_corner_radius = CornerRadius::same(14);

    // Lucian #451/#452 rounded interactive buttons & inputs.
    visuals.widgets.noninteractive.bg_fill = t.surface;
    visuals.widgets.noninteractive.weak_bg_fill = t.surface;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, t.line);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, t.ink_2);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(10);

    visuals.widgets.inactive.bg_fill = t.surface_2;
    visuals.widgets.inactive.weak_bg_fill = t.surface_2;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, t.line);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, t.ink);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(10);

    visuals.widgets.hovered.bg_fill = t.surface_3;
    visuals.widgets.hovered.weak_bg_fill = t.surface_3;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, t.line_2);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, t.ink);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(10);

    visuals.widgets.active.bg_fill = t.accent_soft;
    visuals.widgets.active.weak_bg_fill = t.accent_soft;
    visuals.widgets.active.bg_stroke = Stroke::new(1.5_f32, t.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.5_f32, t.ink);
    visuals.widgets.active.corner_radius = CornerRadius::same(10);

    visuals.widgets.open.bg_fill = t.surface_3;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, t.accent);
    visuals.widgets.open.corner_radius = CornerRadius::same(10);

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 6.0);
    style.spacing.window_margin = egui::Margin::same(12);
    style.animation_time = 0.0; // Low-CPU crispness: zero unnecessary transition ticks.
    ctx.set_style(style);

    t
}
