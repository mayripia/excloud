use eframe::egui::{
    self, Color32, CornerRadius, FontId, Stroke, TextStyle, Visuals, epaint::Shadow,
};
use eframe::egui::style::ScrollStyle;

pub const BG: Color32 = Color32::from_rgb(241, 242, 246);
pub const SIDEBAR: Color32 = Color32::from_rgb(247, 248, 251);
pub const SURFACE: Color32 = Color32::from_rgb(249, 250, 252);
pub const PANEL: Color32 = Color32::from_rgb(255, 255, 255);
pub const HOVER: Color32 = Color32::from_rgba_premultiplied(3, 3, 3, 22);
pub const BORDER: Color32 = Color32::from_rgb(222, 224, 229);
pub const TEXT: Color32 = Color32::from_rgb(30, 31, 36);
pub const MUTED: Color32 = Color32::from_rgb(120, 124, 133);
pub const ACCENT: Color32 = Color32::from_rgb(10, 132, 255);
pub const SELECT: Color32 = Color32::from_rgb(60, 60, 67);
pub const ERROR: Color32 = Color32::from_rgb(199, 64, 64);
pub const SUCCESS: Color32 = Color32::from_rgb(36, 138, 61);

pub const RADIUS_CARD: u8 = 14;
pub const RADIUS_CONTROL: u8 = 10;
pub const RADIUS_SHELL: u8 = 26;

pub const GRAD_TOP: Color32 = Color32::from_rgb(246, 247, 251);
pub const GRAD_TOP_RIGHT: Color32 = Color32::from_rgb(244, 245, 249);
pub const GRAD_BOTTOM: Color32 = Color32::from_rgb(237, 239, 244);
pub const GRAD_BOTTOM_LEFT: Color32 = Color32::from_rgb(241, 243, 247);

pub fn glass(alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(255, 255, 255, alpha)
}

pub fn glass_border() -> Color32 {
    Color32::from_rgba_unmultiplied(255, 255, 255, 235)
}

pub fn soft_shadow(blur: u8) -> Shadow {
    Shadow {
        offset: [0, 6],
        blur,
        spread: 0,
        color: Color32::from_black_alpha(24),
    }
}

/// Tight low shadow for the transport card: a blurred shadow near the window
/// bottom tints the shell's rounded corners and makes them look ragged.
pub fn soft_shadow_flat(blur: u8) -> Shadow {
    Shadow {
        offset: [0, 2],
        blur,
        spread: 0,
        color: Color32::from_black_alpha(16),
    }
}

pub fn apply(ctx: &egui::Context) {
    let mut visuals = Visuals::light();
    visuals.panel_fill = BG;
    visuals.window_fill = PANEL;
    visuals.extreme_bg_color = SURFACE;
    visuals.faint_bg_color = HOVER;
    visuals.override_text_color = Some(TEXT);
    visuals.window_corner_radius = CornerRadius::same(12);
    visuals.menu_corner_radius = CornerRadius::same(10);
    visuals.window_shadow = Shadow {
        offset: [0, 10],
        blur: 28,
        spread: 0,
        color: Color32::from_black_alpha(30),
    };
    visuals.popup_shadow = Shadow {
        offset: [0, 4],
        blur: 16,
        spread: 0,
        color: Color32::from_black_alpha(24),
    };

    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, MUTED);

    visuals.widgets.inactive.bg_fill = HOVER;
    visuals.widgets.inactive.weak_bg_fill = HOVER;
    visuals.widgets.inactive.bg_stroke = Stroke::NONE;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    visuals.widgets.hovered.bg_fill = Color32::from_rgb(236, 237, 240);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(236, 237, 240);
    visuals.widgets.hovered.bg_stroke = Stroke::NONE;
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    visuals.widgets.active.bg_fill = Color32::from_rgb(228, 229, 233);
    visuals.widgets.active.weak_bg_fill = Color32::from_rgb(228, 229, 233);
    visuals.widgets.active.bg_stroke = Stroke::NONE;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.active.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    visuals.selection.bg_fill = ACCENT.gamma_multiply(0.22);
    visuals.selection.stroke = Stroke::new(1.0, ACCENT);
    visuals.hyperlink_color = SELECT;
    ctx.set_visuals(visuals);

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
