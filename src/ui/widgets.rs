use eframe::egui::{self, CornerRadius, RichText, Vec2};

use crate::api::models::{Playlist, TrackRef, User};
use crate::app::App;
use crate::audio::PlayState;
use crate::i18n::t;
use crate::ui::emoji;
use crate::ui::icons::{self, Icon};
use crate::ui::theme;

pub const TRACK_ROW_HEIGHT: f32 = 52.0;
pub const PLAYLIST_ROW_HEIGHT: f32 = 52.0;
pub const USER_ROW_HEIGHT: f32 = 52.0;

fn row_rect(ui: &egui::Ui, height: f32) -> egui::Rect {
    egui::Rect::from_min_size(
        ui.next_widget_position(),
        Vec2::new(ui.available_width(), height),
    )
}

fn paint_row(ui: &egui::Ui, rect: egui::Rect, id: egui::Id, hovered: bool) -> bool {
    let t = ui.ctx().animate_bool_with_time(id, hovered, 0.10);
    if t > 0.0 {
        ui.painter().rect_filled(
            rect.shrink2(egui::vec2(2.0, 2.0)),
            CornerRadius::same(theme::RADIUS_CONTROL),
            theme::hover_tint((24.0 * t).round() as u8),
        );
    }
    hovered
}

fn row_divider(ui: &egui::Ui, rect: egui::Rect) {
    // Centered in the gap between rows, so the hover highlight keeps equal
    // room to the divider above and below it.
    let gap = ui.spacing().item_spacing.y;
    ui.painter().hline(
        rect.x_range().shrink(12.0),
        rect.bottom() + gap * 0.5 - 0.5,
        egui::Stroke::new(1.0, theme::border()),
    );
}

pub fn artwork(app: &mut App, ui: &mut egui::Ui, url: Option<&str>, size: f32, fallback: &str) {
    let texture = url.and_then(|url| app.texture_for(url));
    match texture {
        Some(texture) => {
            ui.add(
                egui::Image::new(egui::load::SizedTexture::new(texture.id(), Vec2::splat(size)))
                    .fit_to_exact_size(Vec2::splat(size))
                    .corner_radius(CornerRadius::same(9)),
            );
        }
        None => {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
            ui.painter()
                .rect_filled(rect, CornerRadius::same(9), theme::hover());
            let letter = fallback
                .chars()
                .find(|c| !c.is_whitespace())
                .map(|c| c.to_uppercase().to_string());
            match letter {
                Some(letter) => {
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        letter,
                        egui::FontId::proportional(size * 0.4),
                        theme::muted(),
                    );
                }
                None => {
                    let icon_rect = egui::Rect::from_center_size(
                        rect.center(),
                        Vec2::splat(size * 0.45),
                    );
                    icons::paint(ui, icon_rect, Icon::Library, theme::muted());
                }
            }
        }
    }
}

/// Draws text where emoji are rendered as inline Apple-style images. Returns
/// the occupied rectangle so callers can attach their own click sense.
pub fn rich_text(
    ui: &mut egui::Ui,
    app: &mut App,
    text: &str,
    size: f32,
    color: egui::Color32,
    strong: bool,
    wrap: bool,
) -> egui::Rect {
    if !emoji::has_emoji(text) {
        let mut rich = RichText::new(text).size(size).color(color);
        if strong {
            rich = rich.strong();
        }
        let label = egui::Label::new(rich);
        let label = if wrap { label.wrap() } else { label.truncate() };
        return ui.add(label).rect;
    }
    let response = ui
        .horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(1.0, 1.0);
            for chunk in emoji::chunks(text) {
                match chunk.slug {
                    Some(slug) => {
                        let side = (size * 1.15).round().max(10.0);
                        match app.emoji_texture(&slug) {
                            Some(texture) => {
                                ui.add(
                                    egui::Image::new(egui::load::SizedTexture::new(
                                        texture.id(),
                                        Vec2::splat(side),
                                    ))
                                    .fit_to_exact_size(Vec2::splat(side)),
                                );
                            }
                            None => {
                                let (rect, _) = ui.allocate_exact_size(
                                    Vec2::splat(side),
                                    egui::Sense::hover(),
                                );
                                ui.painter().rect_filled(
                                    rect.shrink(1.0),
                                    CornerRadius::same(3),
                                    emoji::placeholder_color(&slug),
                                );
                            }
                        }
                    }
                    None => {
                        if chunk.text.is_empty() {
                            continue;
                        }
                        let mut rich = RichText::new(chunk.text).size(size).color(color);
                        if strong {
                            rich = rich.strong();
                        }
                        let label = egui::Label::new(rich);
                        ui.add(if wrap { label.wrap() } else { label.truncate() });
                    }
                }
            }
        })
        .response;
    response.rect
}

pub fn track_row(app: &mut App, ui: &mut egui::Ui, track: &TrackRef, index: usize) {
    track_row_inner(app, ui, track, index, None);
}

/// Row variant for a playlist the user owns: adds a trash action that
/// removes just this track from that playlist.
pub fn playlist_track_row(
    app: &mut App,
    ui: &mut egui::Ui,
    track: &TrackRef,
    index: usize,
    playlist_id: u64,
) {
    track_row_inner(app, ui, track, index, Some(playlist_id));
}

fn track_row_inner(
    app: &mut App,
    ui: &mut egui::Ui,
    track: &TrackRef,
    index: usize,
    playlist_id: Option<u64>,
) {
    let rect = row_rect(ui, TRACK_ROW_HEIGHT);
    let row_id = egui::Id::new(("track-row", index, track.id));
    let hovered = paint_row(ui, rect, row_id.with("hover"), ui.rect_contains_pointer(rect));
    let row = ui.interact(rect, row_id, egui::Sense::click());

    let liked = app.liked_ids.contains(&track.id);
    let current = app.playing.as_ref().and_then(|np| {
        (np.track.id == track.id).then(|| {
            app.engine
                .as_ref()
                .map(|engine| engine.snapshot().state)
                .unwrap_or(PlayState::Buffering)
        })
    });
    let frozen = app
        .eq_freeze
        .and_then(|(id, levels)| (id == track.id).then_some(levels));
    let mut artist_click = false;
    let mut like_click = false;
    let mut add_click = false;
    let mut remove_click = false;
    let mut anchor = rect.right_top();

    ui.horizontal(|ui| {
        ui.add_space(12.0);
        ui.set_height(TRACK_ROW_HEIGHT);
        artwork(app, ui, track.artwork_url.as_deref(), 40.0, &track.title);
        ui.add_space(8.0);
        ui.vertical(|ui| {
            ui.add_space(4.0);
            rich_text(
                ui,
                app,
                &track.title,
                14.5,
                if current.is_some() { theme::ACCENT } else { theme::text() },
                true,
                true,
            );
            let artist = if track.artist.is_empty() {
                t("unknown artist", "неизвестный артист").to_string()
            } else {
                track.artist.clone()
            };
            let artist_rect =
                rich_text(ui, app, &artist, 12.5, theme::muted(), false, true);
            let label = ui.interact(
                artist_rect,
                row_id.with("artist"),
                egui::Sense::click(),
            );
            if track.user_id != 0 && label.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                ui.painter().hline(
                    label.rect.x_range(),
                    label.rect.bottom() - 1.0,
                    egui::Stroke::new(1.0, theme::muted()),
                );
            }
            artist_click = track.user_id != 0 && label.clicked();
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.add_space(12.0);
            // Fixed-width duration column; with the reserved equalizer and
            // action slots below, the metadata column never moves between
            // rows — whether hovered, liked or playing.
            let (dur_rect, _) =
                ui.allocate_exact_size(egui::vec2(44.0, 26.0), egui::Sense::hover());
            ui.painter().text(
                dur_rect.right_center(),
                egui::Align2::RIGHT_CENTER,
                fmt_duration(track.duration_ms),
                egui::FontId::proportional(11.0),
                theme::muted(),
            );
            if !track.playable {
                ui.label(RichText::new(t("unavailable", "недоступен")).color(theme::error()).small());
            }
            let (eq_rect, _) =
                ui.allocate_exact_size(egui::vec2(17.0, 26.0), egui::Sense::hover());
            // A frozen frame wins over live playback: stopping or pausing grabs
            // the current frame and paints it grey in the same frame, so the
            // animation never keeps running through the audio fade.
            if let Some(levels) = frozen {
                paint_bars(ui, eq_rect, levels, theme::muted());
            } else if let Some(state) = current {
                let (levels, color) = if state == PlayState::Paused {
                    ([6.6, 8.2, 7.3], theme::muted())
                } else {
                    (eq_levels(ui.input(|input| input.time) as f32), theme::ACCENT)
                };
                paint_bars(ui, eq_rect, levels, color);
            }
            let heart = mini_slot(
                ui,
                (hovered || liked)
                    .then_some(if liked { Icon::HeartFilled } else { Icon::Heart }),
                if liked { theme::ACCENT } else { theme::muted() },
            );
            if hovered || liked {
                like_click = heart.clicked();
            }
            let plus = mini_slot(ui, hovered.then_some(Icon::Plus), theme::muted());
            if hovered {
                add_click = plus.clicked();
                anchor = plus.rect.left_bottom();
            }
            if playlist_id.is_some() {
                let trash = mini_slot(ui, hovered.then_some(Icon::Trash), theme::muted());
                if hovered {
                    remove_click = trash
                        .on_hover_text(t(
                            "Remove track from playlist",
                            "Убрать трек из плейлиста",
                        ))
                        .clicked();
                }
            }
            let meta = track_meta_items(track);
            if !meta.is_empty() {
                ui.add_space(4.0);
                for (i, (short, full)) in meta.iter().enumerate().rev() {
                    let response = ui.label(RichText::new(short).color(theme::muted()).size(11.5));
                    value_tooltip(&response, full.clone());
                    if i > 0 {
                        ui.label(RichText::new("•").color(theme::muted()).size(11.5));
                    }
                }
            }
        });
    });

    if artist_click {
        app.open_profile(track.user_id);
    } else if like_click {
        app.toggle_like(track);
    } else if remove_click {
        if let Some(playlist_id) = playlist_id {
            app.remove_from_playlist(playlist_id, track, index);
        }
    } else if add_click {
        app.open_playlist_picker(track, anchor);
    } else if row.clicked() {
        if current.is_some() {
            app.stop_playback();
        } else {
            app.play_track_now(track);
        }
    }
    row.on_hover_cursor(egui::CursorIcon::PointingHand);
    row_divider(ui, rect);
}

/// Bar heights of the equalizer at a given time; also stored when playback is
/// stopped so the indicator can stay frozen at that exact frame.
pub(crate) fn eq_levels(time: f32) -> [f32; 3] {
    let mut levels = [0.0; 3];
    for (i, level) in levels.iter_mut().enumerate() {
        let wave = 0.5 + 0.5 * (time * 2.8 + i as f32 * 1.9).sin();
        *level = 3.5 + 10.5 * wave * [0.65, 1.0, 0.8][i];
    }
    levels
}

fn paint_bars(ui: &egui::Ui, rect: egui::Rect, levels: [f32; 3], color: egui::Color32) {
    let painter = ui.painter();
    for (i, level) in levels.iter().enumerate() {
        let x = rect.left() + 1.0 + i as f32 * 5.0;
        painter.rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(x, rect.center().y - level / 2.0),
                egui::pos2(x + 3.0, rect.center().y + level / 2.0),
            ),
            CornerRadius::same(1),
            color,
        );
    }
}

/// Fixed-width slot for a row action; the slot is always reserved so other
/// columns never shift, and it is only painted and clickable when `icon` is set.
fn mini_slot(ui: &mut egui::Ui, icon: Option<Icon>, color: egui::Color32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(
        Vec2::splat(26.0),
        if icon.is_some() {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
    let Some(icon) = icon else {
        return response;
    };
    let t = ui
        .ctx()
        .animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.12);
    if t > 0.0 {
        ui.painter().circle_filled(
            rect.center(),
            13.0 * (0.75 + 0.25 * t),
            theme::ACCENT.gamma_multiply(0.12 * t),
        );
    }
    let icon_rect = egui::Rect::from_center_size(rect.center(), Vec2::splat(13.0));
    icons::paint(ui, icon_rect, icon, color);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Tooltip styled like the app's rounded buttons, anchored above the value so
/// it never covers the row beneath the pointer.
fn value_tooltip(response: &egui::Response, text: String) {
    let mut tooltip = egui::Tooltip::for_enabled(response);
    tooltip.popup = tooltip
        .popup
        .align(egui::RectAlign::TOP)
        .style(|style: &mut egui::Style| {
            style.visuals.window_fill = theme::panel();
            style.visuals.window_stroke = egui::Stroke::new(1.0, theme::border());
            style.visuals.menu_corner_radius = egui::CornerRadius::same(theme::RADIUS_CONTROL);
            style.visuals.popup_shadow = theme::soft_shadow(16);
            style.spacing.menu_margin = egui::Margin::symmetric(10, 6);
        });
    tooltip.gap(6.0).show(|ui| {
        ui.label(RichText::new(text).size(12.0).color(theme::text()));
    });
}

/// Plays, likes and release date as separate compact items; each gets its own
/// background-free tooltip spelling the value out.
fn track_meta_items(track: &TrackRef) -> Vec<(String, String)> {
    let date = track.released.as_deref().and_then(release_label);
    let mut items = Vec::new();
    if let Some(plays) = track.plays {
        items.push((
            compact_count(plays),
            crate::trf!("{} plays", "{} прослушиваний", plays),
        ));
    }
    if let Some(likes) = track.likes {
        items.push((
            compact_count(likes),
            crate::trf!("{} likes", "{} лайков", likes),
        ));
    }
    if let Some(date) = date {
        items.push((date.clone(), crate::trf!("released {}", "релиз {}", date)));
    }
    items
}

fn compact_count(n: u64) -> String {
    fn short(v: f64) -> String {
        let s = format!("{v:.1}");
        s.strip_suffix(".0").map(str::to_string).unwrap_or(s)
    }
    if n >= 1_000_000 {
        format!("{}M", short(n as f64 / 1_000_000.0))
    } else if n >= 1_000 {
        format!("{}K", short(n as f64 / 1_000.0))
    } else {
        n.to_string()
    }
}

fn release_label(raw: &str) -> Option<String> {
    let date = raw.get(..10)?;
    let mut parts = date.split('-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: usize = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    if !(1..=12).contains(&month) || day == 0 {
        return None;
    }
    const EN: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    const RU: [&str; 12] = [
        "янв", "фев", "мар", "апр", "мая", "июн", "июл", "авг", "сен", "окт", "ноя", "дек",
    ];
    Some(if crate::i18n::is_ru() {
        format!("{day} {} {year}", RU[month - 1])
    } else {
        format!("{} {day}, {year}", EN[month - 1])
    })
}

pub(crate) fn mini_action(ui: &mut egui::Ui, icon: Icon, color: egui::Color32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(26.0), egui::Sense::click());
    let t = ui
        .ctx()
        .animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.12);
    if t > 0.0 {
        ui.painter().circle_filled(
            rect.center(),
            13.0 * (0.75 + 0.25 * t),
            theme::ACCENT.gamma_multiply(0.12 * t),
        );
    }
    let icon_rect = egui::Rect::from_center_size(rect.center(), Vec2::splat(13.0));
    icons::paint(ui, icon_rect, icon, color);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn playlist_row(app: &mut App, ui: &mut egui::Ui, playlist: &Playlist, index: usize) {
    let rect = row_rect(ui, PLAYLIST_ROW_HEIGHT);
    let row_id = egui::Id::new(("playlist-row", index, playlist.id));
    let hovered = ui.rect_contains_pointer(rect);
    paint_row(ui, rect, row_id.with("hover"), hovered);
    let row = ui.interact(rect, row_id, egui::Sense::click());

    let mut edit_click = false;
    let mut delete_click = false;
    let owned = app.is_playlist_owned(playlist);

    ui.horizontal(|ui| {
        ui.add_space(12.0);
        ui.set_height(PLAYLIST_ROW_HEIGHT);
        let cover = playlist.cover("t200x200");
        artwork(app, ui, cover.as_deref(), 40.0, &playlist.title);
        ui.add_space(8.0);
        ui.vertical(|ui| {
            ui.add_space(4.0);
            rich_text(ui, app, &playlist.title, 14.5, theme::text(), true, true);
            let author = playlist
                .user
                .as_ref()
                .map(|user| user.username.clone())
                .unwrap_or_else(|| t("playlist", "плейлист").to_string());
            rich_text(ui, app, &author, 12.5, theme::muted(), false, true);
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(12.0);
            ui.label(
                RichText::new(crate::trf!("{} tracks", "{} треков", playlist.track_count))
                    .color(theme::muted())
                    .small(),
            );
            if hovered && owned {
                ui.add_space(2.0);
                delete_click = mini_action(ui, Icon::Trash, theme::muted())
                    .on_hover_text(t("Delete playlist", "Удалить плейлист"))
                    .clicked();
                edit_click = mini_action(ui, Icon::Pencil, theme::muted())
                    .on_hover_text(t("Edit playlist", "Изменить плейлист"))
                    .clicked();
            }
        });
    });

    if edit_click {
        app.open_playlist_edit_for(playlist);
    } else if delete_click {
        app.ask_delete_playlist(playlist);
    } else if row.clicked() {
        app.open_playlist(playlist.id);
    }
    row.on_hover_cursor(egui::CursorIcon::PointingHand);
    row_divider(ui, rect);
}

pub fn user_row(app: &mut App, ui: &mut egui::Ui, user: &User, index: usize) {
    let rect = row_rect(ui, USER_ROW_HEIGHT);
    let row_id = egui::Id::new(("user-row", index, user.id));
    paint_row(ui, rect, row_id.with("hover"), ui.rect_contains_pointer(rect));

    ui.horizontal(|ui| {
        ui.add_space(12.0);
        ui.set_height(USER_ROW_HEIGHT);
        artwork(app, ui, user.avatar_url.as_deref(), 40.0, &user.username);
        ui.add_space(8.0);
        ui.vertical(|ui| {
            ui.add_space(4.0);
            let name = if user.username.is_empty() {
                crate::trf!("user {}", "пользователь {}", user.id)
            } else {
                user.username.clone()
            };
            rich_text(ui, app, &name, 14.5, theme::text(), true, true);
            ui.label(
                RichText::new(crate::trf!(
                    "{} followers",
                    "{} подписчиков",
                    user.followers_count
                ))
                    .color(theme::muted())
                    .size(12.5),
            );
        });
    });

    let response = ui.interact(rect, row_id, egui::Sense::click());
    if response.clicked() {
        app.open_profile(user.id);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand);
    row_divider(ui, rect);
}

pub fn back_link(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(148.0, 28.0), egui::Sense::click());
    let t = ui
        .ctx()
        .animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.12);
    if t > 0.0 {
        ui.painter().rect_filled(
            rect.shrink2(egui::vec2(2.0, 1.0)),
            CornerRadius::same(9),
            theme::hover_tint((12.0 * t).round() as u8),
        );
    }
    let icon_rect =
        egui::Rect::from_center_size(egui::pos2(rect.left() + 12.0, rect.center().y), Vec2::splat(13.0));
    icons::paint(
        ui,
        icon_rect,
        Icon::ChevronLeft,
        if response.hovered() { theme::text() } else { theme::muted() },
    );
    ui.painter().text(
        egui::pos2(rect.left() + 24.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(13.0),
        theme::text(),
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn nav_item(ui: &mut egui::Ui, selected: bool, icon: Icon, label: &str) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), egui::Sense::click());
    // Keep the animation value pinned to 0 while selected, otherwise the
    // stored hover state decays visibly right after switching sections.
    let t = ui.ctx().animate_bool_with_time(
        response.id.with("hover"),
        !selected && response.hovered(),
        0.14,
    );
    if selected {
        ui.painter().rect_filled(rect, CornerRadius::same(10), theme::panel());
    } else if t > 0.0 {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(10),
            theme::hover_tint((30.0 * t).round() as u8),
        );
    }
    if selected {
        ui.painter().rect(
            rect,
            CornerRadius::same(10),
            egui::Color32::TRANSPARENT,
            egui::Stroke::new(1.0, theme::border()),
            egui::StrokeKind::Inside,
        );
    }
    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 19.0, rect.center().y),
        Vec2::splat(15.0),
    );
    icons::paint(
        ui,
        icon_rect,
        icon,
        if selected { theme::text() } else { theme::muted() },
    );
    ui.painter().text(
        egui::pos2(rect.left() + 34.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(13.5),
        theme::text(),
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn lerp_color(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let a = a.to_array();
    let b = b.to_array();
    let mix = |i: usize| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t) as u8;
    egui::Color32::from_rgba_premultiplied(mix(0), mix(1), mix(2), mix(3))
}

pub fn segmented<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    current: &mut T,
    options: &[(T, &str)],
) -> bool {
    let mut changed = false;
    egui::Frame::NONE
        .fill(theme::segmented_track())
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::same(2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (value, label) in options {
                    let selected = *current == *value;
                    let anim = ui.ctx().animate_bool_with_time(
                        ui.make_persistent_id(("segmented", *label)),
                        selected,
                        0.15,
                    );
                    let response = ui.add(
                        egui::Button::new(
                            RichText::new(*label)
                                .size(12.5)
                                .color(lerp_color(theme::muted(), theme::text(), anim)),
                        )
                        .fill(lerp_color(egui::Color32::TRANSPARENT, theme::segment_pill(), anim))
                        .stroke(egui::Stroke::NONE)
                        .corner_radius(CornerRadius::same(8))
                        .min_size(egui::vec2(0.0, 24.0)),
                    );
                    if response.clicked() && !selected {
                        *current = *value;
                        changed = true;
                    }
                }
            });
        });
    changed
}

/// Sidebar row that switches to the other theme. It names the theme it will
/// switch *to*: a sun with "Light theme" while dark, a moon with "Dark theme"
/// while light. Sized and padded exactly like `nav_item`.
pub fn theme_toggle(ui: &mut egui::Ui, dark: bool) -> Option<bool> {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), egui::Sense::click());
    let h = ui
        .ctx()
        .animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.14);
    if h > 0.0 {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(10),
            theme::hover_tint((30.0 * h).round() as u8),
        );
    }
    let (icon, label) = if dark {
        (Icon::Sun, t("Light theme", "Светлая тема"))
    } else {
        (Icon::Moon, t("Dark theme", "Тёмная тема"))
    };
    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 19.0, rect.center().y),
        Vec2::splat(15.0),
    );
    icons::paint(
        ui,
        icon_rect,
        icon,
        if response.hovered() {
            theme::text()
        } else {
            theme::muted()
        },
    );
    ui.painter().text(
        egui::pos2(rect.left() + 34.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(13.5),
        theme::text(),
    );
    let clicked = response.clicked();
    response.on_hover_cursor(egui::CursorIcon::PointingHand);
    clicked.then_some(!dark)
}

/// Checkbox with a clearly visible box: bordered square at rest, accent
/// fill with a white check when on. The whole label toggles it.
pub fn checkbox(ui: &mut egui::Ui, value: &mut bool, label: &str) -> egui::Response {
    checkbox_inner(ui, value, label, false)
}

/// Checkbox that also carries the «new» pill next to its label, for options
/// added after the previous public build.
pub fn checkbox_new(ui: &mut egui::Ui, value: &mut bool, label: &str) -> egui::Response {
    checkbox_inner(ui, value, label, true)
}

/// Small «new» pill that marks an option added after the previous public
/// build. Sits inline in a horizontal row.
pub fn new_badge(ui: &mut egui::Ui) {
    let galley = ui.painter().layout_no_wrap(
        t("NEW", "НОВОЕ").to_string(),
        egui::FontId::proportional(9.0),
        theme::ACCENT,
    );
    let pad = egui::vec2(5.0, 2.0);
    let (rect, _) = ui.allocate_exact_size(galley.size() + pad * 2.0, egui::Sense::hover());
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(4),
        theme::ACCENT.gamma_multiply(0.18),
    );
    ui.painter().galley(rect.min + pad, galley, theme::ACCENT);
}

fn checkbox_inner(
    ui: &mut egui::Ui,
    value: &mut bool,
    label: &str,
    badge: bool,
) -> egui::Response {
    let height = 24.0;
    let (rect, mut response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), height), egui::Sense::click());
    let on = ui
        .ctx()
        .animate_bool_with_time(response.id.with("on"), *value, 0.12);
    let t_hover = ui
        .ctx()
        .animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.12);
    if t_hover > 0.0 {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(8),
            theme::hover_tint((22.0 * t_hover).round() as u8),
        );
    }
    let box_rect = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 9.0, rect.center().y),
        Vec2::splat(16.0),
    );
    let painter = ui.painter();
    painter.rect(
        box_rect,
        CornerRadius::same(5),
        lerp_color(theme::control_fill(), theme::ACCENT, on),
        egui::Stroke::new(
            1.0,
            lerp_color(
                if response.hovered() {
                    theme::text()
                } else {
                    theme::muted()
                },
                theme::ACCENT,
                on,
            ),
        ),
        egui::StrokeKind::Inside,
    );
    if on > 0.0 {
        let c = box_rect.center();
        let s = box_rect.width();
        let stroke = egui::Stroke::new(
            1.8,
            egui::Color32::from_white_alpha((255.0 * on).round() as u8),
        );
        painter.line_segment(
            [
                egui::pos2(c.x - 0.26 * s, c.y + 0.02 * s),
                egui::pos2(c.x - 0.06 * s, c.y + 0.22 * s),
            ],
            stroke,
        );
        painter.line_segment(
            [
                egui::pos2(c.x - 0.06 * s, c.y + 0.22 * s),
                egui::pos2(c.x + 0.28 * s, c.y - 0.2 * s),
            ],
            stroke,
        );
    }
    let galley = painter.layout_no_wrap(
        label.to_string(),
        egui::FontId::proportional(13.0),
        theme::text(),
    );
    let text_pos = egui::pos2(
        rect.left() + 26.0,
        rect.center().y - galley.size().y * 0.5,
    );
    painter.galley(text_pos, galley.clone(), theme::text());
    if badge {
        let pill = painter.layout_no_wrap(
            t("NEW", "НОВОЕ").to_string(),
            egui::FontId::proportional(9.0),
            theme::ACCENT,
        );
        let pad = egui::vec2(5.0, 2.0);
        let pill_rect = egui::Rect::from_center_size(
            egui::pos2(
                text_pos.x + galley.size().x + 8.0 + (pill.size().x + pad.x * 2.0) * 0.5,
                rect.center().y,
            ),
            pill.size() + pad * 2.0,
        );
        painter.rect_filled(pill_rect, CornerRadius::same(4), theme::ACCENT.gamma_multiply(0.18));
        painter.galley(pill_rect.min + pad, pill, theme::ACCENT);
    }
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn accent_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).color(egui::Color32::WHITE).strong().size(13.0))
            .fill(theme::ACCENT)
            .stroke(egui::Stroke::NONE)
            .corner_radius(CornerRadius::same(10))
            .min_size(egui::vec2(0.0, 30.0)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn ghost_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).size(13.0).color(theme::text()))
            .fill(theme::panel())
            .stroke(egui::Stroke::new(1.0, theme::border()))
            .corner_radius(CornerRadius::same(10))
            .min_size(egui::vec2(0.0, 30.0)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn tinted_button(ui: &mut egui::Ui, label: &str, color: egui::Color32) -> egui::Response {
    let fill = egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 26);
    let stroke = egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 80);
    ui.add(
        egui::Button::new(RichText::new(label).size(13.0).color(color).strong())
            .fill(fill)
            .stroke(egui::Stroke::new(1.0, stroke))
            .corner_radius(CornerRadius::same(10))
            .min_size(egui::vec2(0.0, 30.0)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn control_toggle(
    ui: &mut egui::Ui,
    icon: Icon,
    active: bool,
    enabled: bool,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(
        Vec2::splat(30.0),
        if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
    let t = ui.ctx().animate_bool_with_time(
        response.id.with("hover"),
        enabled && response.hovered(),
        0.12,
    );
    if t > 0.0 {
        ui.painter().circle_filled(
            rect.center(),
            14.0 * (0.8 + 0.2 * t),
            theme::hover().gamma_multiply(t),
        );
    }
    let color = if !enabled {
        theme::muted().gamma_multiply(0.55)
    } else if active {
        theme::ACCENT
    } else {
        theme::muted()
    };
    let icon_rect = egui::Rect::from_center_size(rect.center(), Vec2::splat(15.0));
    icons::paint(ui, icon_rect, icon, color);
    if active {
        ui.painter().circle_filled(
            egui::pos2(rect.center().x, rect.bottom() - 3.5),
            1.7,
            theme::ACCENT,
        );
    }
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

pub fn transport(ui: &mut egui::Ui, icon: Icon, enabled: bool, primary: bool) -> egui::Response {
    let size = if primary { 40.0 } else { 38.0 };
    let (rect, response) = ui.allocate_exact_size(
        Vec2::splat(size),
        if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
    let painter = ui.painter();
    if primary {
        painter.circle_filled(
            rect.center(),
            size * 0.5,
            if enabled {
                theme::ACCENT
            } else {
                theme::ACCENT.gamma_multiply(0.32)
            },
        );
    } else {
        let t = ui.ctx().animate_bool_with_time(
            response.id.with("hover"),
            enabled && response.hovered(),
            0.12,
        );
        if t > 0.0 {
            painter.circle_filled(
                rect.center(),
                size * 0.5 * (0.8 + 0.2 * t),
                theme::hover().gamma_multiply(t),
            );
        }
    }
    let color = if primary {
        egui::Color32::WHITE
    } else if enabled {
        theme::text()
    } else {
        theme::muted()
    };
    let icon_rect =
        egui::Rect::from_center_size(rect.center(), Vec2::splat(if primary { 17.0 } else { 19.0 }));
    icons::paint(ui, icon_rect, icon, color);
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

pub fn fmt_duration(ms: u64) -> String {
    let total = ms / 1000;
    let (hours, minutes, seconds) = (total / 3600, (total % 3600) / 60, total % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_counts_keep_numbers_short() {
        assert_eq!(compact_count(999), "999");
        assert_eq!(compact_count(1500), "1.5K");
        assert_eq!(compact_count(24_000), "24K");
        assert_eq!(compact_count(2_000_000), "2M");
    }

    #[test]
    fn release_label_reads_iso_dates() {
        let label = release_label("2024-03-11T10:20:30Z").expect("parsed");
        assert!(label.contains("2024") && label.contains("11"), "{label}");
        assert!(release_label("not-a-date").is_none());
        assert!(release_label("2024-13-01T00:00:00Z").is_none());
    }

    #[test]
    fn track_meta_items_skip_missing_fields() {
        let track = TrackRef {
            plays: Some(1234),
            likes: None,
            released: None,
            ..Default::default()
        };
        let items = track_meta_items(&track);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].0, "1.2K");
        assert!(items[0].1.contains("1234"));
        assert!(track_meta_items(&TrackRef::default()).is_empty());
    }

    #[test]
    fn eq_levels_stay_inside_the_slot() {
        for step in 0..200 {
            let levels = eq_levels(step as f32 * 0.05);
            for level in levels {
                assert!((3.4..=14.0).contains(&level), "{level}");
            }
        }
    }
}
