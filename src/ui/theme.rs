use std::sync::atomic::{AtomicU32, Ordering};

use eframe::egui::style::ScrollStyle;
use eframe::egui::{
    self, Color32, CornerRadius, FontId, Stroke, TextStyle, Visuals, epaint::Shadow,
};

use crate::config::Theme;

pub const RADIUS_CARD: u8 = 14;
pub const RADIUS_CONTROL: u8 = 10;
pub const RADIUS_SHELL: u8 = 26;

/// The single accent color shared by both themes: the blue never changes.
pub const ACCENT: Color32 = Color32::from_rgb(10, 132, 255);

// ---- palettes ----

const LIGHT_BG: Color32 = Color32::from_rgb(241, 242, 246);
const LIGHT_SIDEBAR: Color32 = Color32::from_rgb(247, 248, 251);
const LIGHT_SURFACE: Color32 = Color32::from_rgb(249, 250, 252);
const LIGHT_PANEL: Color32 = Color32::from_rgb(255, 255, 255);
const LIGHT_BORDER: Color32 = Color32::from_rgb(222, 224, 229);
const LIGHT_TEXT: Color32 = Color32::from_rgb(30, 31, 36);
const LIGHT_MUTED: Color32 = Color32::from_rgb(120, 124, 133);
const LIGHT_SELECT: Color32 = Color32::from_rgb(60, 60, 67);
const LIGHT_ERROR: Color32 = Color32::from_rgb(199, 64, 64);
const LIGHT_SUCCESS: Color32 = Color32::from_rgb(36, 138, 61);
const LIGHT_GRAD_TOP: Color32 = Color32::from_rgb(246, 247, 251);
const LIGHT_GRAD_TOP_RIGHT: Color32 = Color32::from_rgb(244, 245, 249);
const LIGHT_GRAD_BOTTOM: Color32 = Color32::from_rgb(237, 239, 244);
const LIGHT_GRAD_BOTTOM_LEFT: Color32 = Color32::from_rgb(241, 243, 247);

const DARK_BG: Color32 = Color32::from_rgb(23, 23, 24);
const DARK_SIDEBAR: Color32 = Color32::from_rgb(30, 30, 31);
const DARK_SURFACE: Color32 = Color32::from_rgb(37, 37, 38);
const DARK_PANEL: Color32 = Color32::from_rgb(45, 45, 46);
const DARK_BORDER: Color32 = Color32::from_rgb(66, 66, 69);
const DARK_TEXT: Color32 = Color32::from_rgb(236, 236, 238);
const DARK_MUTED: Color32 = Color32::from_rgb(151, 151, 154);
const DARK_SELECT: Color32 = Color32::from_rgb(202, 202, 205);
const DARK_ERROR: Color32 = Color32::from_rgb(255, 105, 97);
const DARK_SUCCESS: Color32 = Color32::from_rgb(48, 209, 88);
const DARK_GRAD_TOP: Color32 = Color32::from_rgb(35, 35, 36);
const DARK_GRAD_TOP_RIGHT: Color32 = Color32::from_rgb(33, 33, 34);
const DARK_GRAD_BOTTOM: Color32 = Color32::from_rgb(24, 24, 25);
const DARK_GRAD_BOTTOM_LEFT: Color32 = Color32::from_rgb(28, 28, 29);

static BLEND_BITS: AtomicU32 = AtomicU32::new(0);

/// 0.0 = light, 1.0 = dark.
pub fn blend() -> f32 {
    f32::from_bits(BLEND_BITS.load(Ordering::Relaxed))
}

pub fn set_blend(value: f32) {
    BLEND_BITS.store(value.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
}

pub fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(light: Color32, dark: Color32, t: f32) -> Color32 {
    let a = light.to_array();
    let b = dark.to_array();
    let f = |i: usize| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t) as u8;
    Color32::from_rgb(f(0), f(1), f(2))
}

fn mix_alpha(light: Color32, dark: Color32, t: f32) -> Color32 {
    let a = light.to_array();
    let b = dark.to_array();
    let f = |i: usize| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t) as u8;
    Color32::from_rgba_unmultiplied(f(0), f(1), f(2), f(3))
}

pub fn bg() -> Color32 {
    mix(LIGHT_BG, DARK_BG, blend())
}

pub fn sidebar() -> Color32 {
    mix(LIGHT_SIDEBAR, DARK_SIDEBAR, blend())
}

pub fn surface() -> Color32 {
    mix(LIGHT_SURFACE, DARK_SURFACE, blend())
}

pub fn panel() -> Color32 {
    mix(LIGHT_PANEL, DARK_PANEL, blend())
}

pub fn border() -> Color32 {
    mix(LIGHT_BORDER, DARK_BORDER, blend())
}

pub fn text() -> Color32 {
    mix(LIGHT_TEXT, DARK_TEXT, blend())
}

pub fn muted() -> Color32 {
    mix(LIGHT_MUTED, DARK_MUTED, blend())
}

pub fn select() -> Color32 {
    mix(LIGHT_SELECT, DARK_SELECT, blend())
}

pub fn error() -> Color32 {
    mix(LIGHT_ERROR, DARK_ERROR, blend())
}

pub fn success() -> Color32 {
    mix(LIGHT_SUCCESS, DARK_SUCCESS, blend())
}

pub fn grad_top() -> Color32 {
    mix(LIGHT_GRAD_TOP, DARK_GRAD_TOP, blend())
}

pub fn grad_top_right() -> Color32 {
    mix(LIGHT_GRAD_TOP_RIGHT, DARK_GRAD_TOP_RIGHT, blend())
}

pub fn grad_bottom() -> Color32 {
    mix(LIGHT_GRAD_BOTTOM, DARK_GRAD_BOTTOM, blend())
}

pub fn grad_bottom_left() -> Color32 {
    mix(LIGHT_GRAD_BOTTOM_LEFT, DARK_GRAD_BOTTOM_LEFT, blend())
}

/// Light and dark endpoints of the shell gradient in `[top-left, top-right,
/// bottom-left, bottom-right]` order, for baking both palettes up front.
pub fn gradient_stops() -> ([Color32; 4], [Color32; 4]) {
    (
        [
            LIGHT_GRAD_TOP,
            LIGHT_GRAD_TOP_RIGHT,
            LIGHT_GRAD_BOTTOM_LEFT,
            LIGHT_GRAD_BOTTOM,
        ],
        [
            DARK_GRAD_TOP,
            DARK_GRAD_TOP_RIGHT,
            DARK_GRAD_BOTTOM_LEFT,
            DARK_GRAD_BOTTOM,
        ],
    )
}

pub fn hover() -> Color32 {
    mix_alpha(
        Color32::from_rgba_unmultiplied(0, 0, 0, 26),
        Color32::from_rgba_unmultiplied(255, 255, 255, 40),
        blend(),
    )
}

/// Fill of resting controls (slider rails, unchecked boxes, input frames):
/// darker than the surface in light, clearly lighter in dark so controls
/// never melt into the background.
pub fn control_fill() -> Color32 {
    mix_alpha(
        Color32::from_rgba_unmultiplied(0, 0, 0, 27),
        Color32::from_rgba_unmultiplied(255, 255, 255, 64),
        blend(),
    )
}

/// Fill of framed buttons ("Open SoundCloud", "Connect", …). Stronger than
/// `control_fill` so a button never melts into a dark surface or a disabled
/// control next to it.
pub fn button_fill() -> Color32 {
    mix_alpha(
        Color32::from_rgba_unmultiplied(0, 0, 0, 22),
        Color32::from_rgba_unmultiplied(255, 255, 255, 78),
        blend(),
    )
}

/// Disabled buttons still need an edge: they keep a dimmer version of the
/// regular fill instead of vanishing.
fn button_fill_disabled() -> Color32 {
    mix_alpha(
        Color32::from_rgba_unmultiplied(0, 0, 0, 12),
        Color32::from_rgba_unmultiplied(255, 255, 255, 44),
        blend(),
    )
}

/// Translucent black in the light theme, translucent white in the dark one.
/// `alpha` is the peak opacity of the hover overlay.
pub fn hover_tint(alpha: u8) -> Color32 {
    if blend() < 0.5 {
        Color32::from_rgba_unmultiplied(30, 31, 36, alpha)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, alpha)
    }
}

pub fn segmented_track() -> Color32 {
    mix_alpha(
        Color32::from_rgba_unmultiplied(118, 118, 128, 26),
        Color32::from_rgba_unmultiplied(255, 255, 255, 54),
        blend(),
    )
}

/// Selected segment pill; in dark it is lighter than the track so the
/// selection reads at a glance.
pub fn segment_pill() -> Color32 {
    mix(LIGHT_PANEL, Color32::from_rgb(86, 86, 90), blend())
}

pub fn backdrop() -> Color32 {
    Color32::from_black_alpha((36.0 + 114.0 * blend()) as u8)
}

pub fn glass(alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(255, 255, 255, alpha)
}

pub fn glass_border() -> Color32 {
    mix_alpha(
        Color32::from_rgba_unmultiplied(255, 255, 255, 235),
        Color32::from_rgba_unmultiplied(255, 255, 255, 36),
        blend(),
    )
}

fn shadow_alpha(light: u8, dark: u8) -> u8 {
    (light as f32 + (dark as f32 - light as f32) * blend()) as u8
}

pub fn soft_shadow(blur: u8) -> Shadow {
    Shadow {
        offset: [0, 6],
        blur,
        spread: 0,
        color: Color32::from_black_alpha(shadow_alpha(24, 70)),
    }
}

/// Tight low shadow for the transport card: a blurred shadow near the window
/// bottom tints the shell's rounded corners and makes them look ragged.
pub fn soft_shadow_flat(blur: u8) -> Shadow {
    Shadow {
        offset: [0, 2],
        blur,
        spread: 0,
        color: Color32::from_black_alpha(shadow_alpha(16, 50)),
    }
}

/// Applies the palette for the current `blend()` value. Cheap enough to call
/// every frame while the theme is animating; fonts and the global style are
/// installed once by `apply`.
pub fn apply_visuals(ctx: &egui::Context) {
    let mut visuals = Visuals::light();
    visuals.panel_fill = bg();
    visuals.window_fill = panel();
    visuals.extreme_bg_color = surface();
    visuals.faint_bg_color = hover();
    visuals.override_text_color = Some(text());
    visuals.window_corner_radius = CornerRadius::same(12);
    visuals.menu_corner_radius = CornerRadius::same(10);
    visuals.window_shadow = Shadow {
        offset: [0, 10],
        blur: 28,
        spread: 0,
        color: Color32::from_black_alpha(shadow_alpha(30, 90)),
    };
    visuals.popup_shadow = Shadow {
        offset: [0, 4],
        blur: 16,
        spread: 0,
        color: Color32::from_black_alpha(shadow_alpha(24, 70)),
    };

    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, border());
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, muted());
    visuals.widgets.noninteractive.weak_bg_fill = button_fill_disabled();
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    visuals.widgets.inactive.bg_fill = control_fill();
    visuals.widgets.inactive.weak_bg_fill = button_fill();
    // A visible edge is what makes unchecked checkboxes and text fields
    // recognisable in the dark theme.
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, mix_alpha(
        Color32::from_rgba_unmultiplied(0, 0, 0, 40),
        Color32::from_rgba_unmultiplied(255, 255, 255, 46),
        blend(),
    ));
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, text());
    visuals.widgets.inactive.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    let hovered = mix(
        Color32::from_rgb(236, 237, 240),
        Color32::from_rgb(116, 116, 120),
        blend(),
    );
    visuals.widgets.hovered.bg_fill = hovered;
    visuals.widgets.hovered.weak_bg_fill = hovered;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, mix_alpha(
        Color32::from_rgba_unmultiplied(0, 0, 0, 60),
        Color32::from_rgba_unmultiplied(255, 255, 255, 66),
        blend(),
    ));
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, text());
    visuals.widgets.hovered.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    let active = mix(
        Color32::from_rgb(228, 229, 233),
        Color32::from_rgb(100, 100, 104),
        blend(),
    );
    visuals.widgets.active.bg_fill = active;
    visuals.widgets.active.weak_bg_fill = active;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, mix_alpha(
        Color32::from_rgba_unmultiplied(0, 0, 0, 60),
        Color32::from_rgba_unmultiplied(255, 255, 255, 66),
        blend(),
    ));
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, text());
    visuals.widgets.active.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    visuals.selection.bg_fill = ACCENT.gamma_multiply(0.22);
    visuals.selection.stroke = Stroke::new(1.0, ACCENT);
    visuals.hyperlink_color = select();
    ctx.set_visuals(visuals);
}

pub fn apply(ctx: &egui::Context) {
    apply_visuals(ctx);

    // Onest (Google Fonts) is the UI typeface everywhere. This is the variable
    // file with Cyrillic coverage; its default wght instance is 400 (Regular).
    ctx.add_font(egui::FontInsert::new(
        "Onest",
        egui::FontData::from_static(include_bytes!("../../assets/fonts/Onest-Regular.ttf")),
        vec![
            egui::InsertFontFamily {
                family: egui::FontFamily::Proportional,
                priority: egui::FontPriority::Highest,
            },
            egui::InsertFontFamily {
                family: egui::FontFamily::Monospace,
                priority: egui::FontPriority::Highest,
            },
        ],
    ));

    // Fallback for Mathematical Alphanumeric Symbols used as stylised names
    // (e.g. 𝘯𝘦𝘷𝘦𝘳𝘴𝘢𝘺) and other glyphs the default fonts lack.
    ctx.add_font(egui::FontInsert::new(
        "Noto Sans Math",
        egui::FontData::from_static(include_bytes!(
            "../../assets/fonts/NotoSansMath-Regular.ttf"
        )),
        vec![
            egui::InsertFontFamily {
                family: egui::FontFamily::Proportional,
                priority: egui::FontPriority::Lowest,
            },
            egui::InsertFontFamily {
                family: egui::FontFamily::Monospace,
                priority: egui::FontPriority::Lowest,
            },
        ],
    ));

    // System fonts as glyph fallbacks for CJK, Hangul, arrows and symbol
    // characters that the bundled fonts do not cover.
    for (name, file, index) in [
        ("Segoe UI", "segoeui.ttf", 0),
        ("Segoe UI Symbol", "seguisym.ttf", 0),
        ("Microsoft YaHei", "msyh.ttc", 0),
        ("Yu Gothic", "YuGothR.ttc", 0),
        ("Malgun Gothic", "malgun.ttf", 0),
        ("Microsoft Himalaya", "himalaya.ttf", 0),
        ("Javanese Text", "javatext.ttf", 0),
        ("Nirmala UI", "Nirmala.ttc", 0),
        ("Myanmar Text", "mmrtext.ttf", 0),
        ("Ebrima", "ebrima.ttf", 0),
        ("Leelawadee UI", "LeelawUI.ttf", 0),
        ("Microsoft Yi Baiti", "msyi.ttf", 0),
        ("Microsoft PhagsPa", "phagspa.ttf", 0),
        ("Microsoft Tai Le", "taile.ttf", 0),
    ] {
        let Ok(bytes) = std::fs::read(format!("C:\\Windows\\Fonts\\{file}")) else {
            continue;
        };
        ctx.add_font(egui::FontInsert::new(
            name,
            egui::FontData::from_blob(std::sync::Arc::new(bytes), index),
            vec![
                egui::InsertFontFamily {
                    family: egui::FontFamily::Proportional,
                    priority: egui::FontPriority::Lowest,
                },
                egui::InsertFontFamily {
                    family: egui::FontFamily::Monospace,
                    priority: egui::FontPriority::Lowest,
                },
            ],
        ));
    }

    let mut style = (*ctx.global_style()).clone();
    // Text labels should not swallow clicks: row backgrounds need the full
    // row area to respond to selection.
    style.interaction.selectable_labels = false;
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.scroll = ScrollStyle {
        // Keep the handle slim and reserve a right inset so the bar never
        // sits on top of row text.
        content_margin: egui::Margin {
            right: 14,
            ..Default::default()
        },
        bar_width: 6.0,
        floating_width: 3.0,
        handle_min_length: 28.0,
        ..ScrollStyle::floating()
    };
    style.animation_time = 0.18;
    // Show hover descriptions sooner than the default half second.
    style.interaction.tooltip_delay = 0.25;
    style.text_styles = [
        (TextStyle::Heading, FontId::proportional(24.0)),
        (TextStyle::Body, FontId::proportional(14.0)),
        (TextStyle::Button, FontId::proportional(14.0)),
        (TextStyle::Small, FontId::proportional(12.0)),
        (TextStyle::Monospace, FontId::monospace(13.0)),
    ]
    .into();
    ctx.set_global_style(style);
}

pub fn initial_blend(theme: Theme) -> f32 {
    match theme {
        Theme::Light => 0.0,
        Theme::Dark => 1.0,
    }
}
