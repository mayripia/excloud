use std::time::Duration;

use eframe::egui::{self, RichText};

use crate::app::App;
use crate::audio::{PlayState, RepeatMode};
use crate::i18n::t;
use crate::ui::theme;
use crate::ui::widgets::{self, TRACK_ROW_HEIGHT};

const SPECTRUM_BANDS: usize = 72;

fn tracks_word(count: usize) -> String {
    if !crate::i18n::is_ru() {
        return if count == 1 { "track".to_string() } else { "tracks".to_string() };
    }
    let tail = count % 100;
    let digit = count % 10;
    if (11..=14).contains(&tail) {
        "треков".to_string()
    } else if digit == 1 {
        "трек".to_string()
    } else if (2..=4).contains(&digit) {
        "трека".to_string()
    } else {
        "треков".to_string()
    }
}

/// Largest font size (down to `min`) at which the title fits on one line.
fn fit_title_size(ui: &egui::Ui, text: &str, start: f32, min: f32, max_width: f32) -> f32 {
    let mut size = start;
    while size > min {
        let width = ui
            .painter()
            .layout_no_wrap(
                text.to_owned(),
                egui::FontId::proportional(size),
                egui::Color32::WHITE,
            )
            .size()
            .x;
        if width <= max_width {
            break;
        }
        size -= 0.5;
    }
    size
}

impl App {
    pub(crate) fn view_home(&mut self, ui: &mut egui::Ui) {
        ui.heading(t("Home", "Главная"));
        ui.label(
            RichText::new(t(
                "Playback queue and live audio spectrum",
                "Очередь воспроизведения и живой спектр звука",
            ))
            .color(theme::muted())
            .small(),
        );
        ui.add_space(10.0);

        self.draw_home_now_playing(ui);
        ui.add_space(12.0);
        self.draw_home_queue(ui);
    }

    fn draw_home_now_playing(&mut self, ui: &mut egui::Ui) {
        let snapshot = self.engine.as_ref().map(|engine| engine.snapshot());
        let state = snapshot
            .as_ref()
            .map(|snap| snap.state)
            .unwrap_or(PlayState::Idle);
        let current = self
            .playing
            .as_ref()
            .map(|np| np.track.clone())
            .or_else(|| self.queue.current().cloned());
        let duration = current.as_ref().map(|track| track.duration_ms).unwrap_or(0);
        let pending = self
            .playing
            .as_ref()
            .is_some_and(|np| np.url.is_empty());
        let position = if pending {
            self.resume_pos.min(duration)
        } else {
            snapshot
                .as_ref()
                .map(|snap| snap.position_ms)
                .unwrap_or(0)
                .min(duration)
        };
        let live = !pending && matches!(state, PlayState::Playing | PlayState::Buffering);

        egui::Frame::NONE
            .fill(theme::panel())
            .corner_radius(egui::CornerRadius::same(18))
            .stroke(egui::Stroke::new(1.0, theme::border()))
            .inner_margin(egui::Margin::symmetric(18, 16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let panel_width = ui.available_width();
                ui.horizontal(|ui| {
                    match &current {
                        Some(track) => {
                            widgets::artwork(
                                self,
                                ui,
                                track.artwork_url.as_deref(),
                                96.0,
                                &track.title,
                            );
                        }
                        None => {
                            let (rect, _) = ui.allocate_exact_size(
                                egui::vec2(96.0, 96.0),
                                egui::Sense::hover(),
                            );
                            ui.painter().rect_filled(
                                rect,
                                egui::CornerRadius::same(16),
                                theme::surface(),
                            );
                            let icon_rect =
                                egui::Rect::from_center_size(rect.center(), egui::vec2(32.0, 32.0));
                            crate::ui::icons::paint(
                                ui,
                                icon_rect,
                                crate::ui::icons::Icon::Waveform,
                                theme::muted(),
                            );
                        }
                    }
                    ui.add_space(16.0);
                    let col_width =
                        (panel_width * 0.46).clamp(170.0, (ui.available_width() - 140.0).max(170.0));
                    let title_size = match &current {
                        Some(track) => fit_title_size(ui, &track.title, 20.0, 13.0, col_width),
                        None => 20.0,
                    };
                    ui.allocate_ui_with_layout(
                        egui::vec2(col_width, 96.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| match &current {
                            Some(track) => {
                                ui.add_space(2.0);
                                widgets::rich_text(
                                    ui,
                                    self,
                                    &track.title,
                                    title_size,
                                    theme::text(),
                                    true,
                                    false,
                                );
                                widgets::rich_text(
                                    ui,
                                    self,
                                    &track.artist,
                                    13.5,
                                    theme::muted(),
                                    false,
                                    false,
                                );
                                ui.add_space(6.0);
                                let status = if pending {
                                    t("Paused", "Пауза")
                                } else {
                                    match state {
                                        PlayState::Playing => t("Playing", "Играет"),
                                        PlayState::Buffering => t("Buffering…", "Буферизация…"),
                                        PlayState::Paused => t("Paused", "Пауза"),
                                        PlayState::Ended => t("Finished", "Завершено"),
                                        PlayState::Error => t("Playback error", "Ошибка воспроизведения"),
                                        PlayState::Idle => t("Ready to start", "Готово к запуску"),
                                    }
                                };
                                let time = if duration > 0 {
                                    format!(
                                        "{} · {} / {}",
                                        status,
                                        widgets::fmt_duration(position),
                                        widgets::fmt_duration(duration)
                                    )
                                } else {
                                    status.to_string()
                                };
                                ui.label(RichText::new(time).color(theme::ACCENT).size(12.5));
                            }
                            None => {
                                ui.add_space(20.0);
                                ui.label(
                                    RichText::new(t("Nothing playing", "Ничего не играет"))
                                        .strong()
                                        .size(18.0)
                                        .color(theme::text()),
                                );
                                ui.label(
                                    RichText::new(t(
                                        "Start a track — the queue and spectrum will appear here",
                                        "Включите трек — здесь появится очередь и спектр",
                                    ))
                                    .color(theme::muted())
                                    .size(12.0),
                                );
                            }
                        },
                    );
                    ui.add_space(14.0);
                    let width = ui.available_width().max(100.0);
                    self.draw_spectrum(ui, width, 96.0, live);
                });
            });
    }

    fn draw_spectrum(&mut self, ui: &mut egui::Ui, width: f32, height: f32, live: bool) {
        // Pause/stop snapshots the current frame; it is painted grey in the
        // same frame and stays put instead of decaying into the idle pattern.
        let frozen = self.viz_freeze.clone();
        if frozen.is_none() {
            let samples = self
                .engine
                .as_ref()
                .map(|engine| engine.spectrum())
                .unwrap_or_default();
            self.update_bands(&samples, live);
        }

        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
        let painter = ui.painter();
        let bands = frozen.as_deref().unwrap_or(&self.home_viz);
        let decayed = bands.iter().any(|value| *value > 0.02);
        let gap = 2.0;
        let bar_width = ((rect.width() - gap * (bands.len().saturating_sub(1)) as f32)
            / bands.len().max(1) as f32)
            .max(1.5);
        for (index, value) in bands.iter().enumerate() {
            let (level, color) = if frozen.is_some() {
                let level = value.clamp(0.0, 1.0);
                (level, theme::muted().gamma_multiply(0.30 + 0.45 * level))
            } else if live || decayed {
                let level = value.clamp(0.0, 1.0).powf(0.75);
                (
                    level,
                    theme::ACCENT.gamma_multiply(if live { 0.22 } else { 0.12 } + 0.78 * level),
                )
            } else {
                let t = index as f32 / bands.len().max(1) as f32;
                let level = (0.10
                    + 0.16 * (t * 13.0).sin().abs()
                    + 0.08 * (t * 37.0 + 1.3).sin().abs())
                .clamp(0.0, 1.0);
                (level, theme::muted().gamma_multiply(0.16 + 0.14 * level))
            };
            let bar_height = 2.0 + level * (rect.height() - 4.0);
            let x = rect.left() + index as f32 * (bar_width + gap);
            let bar = egui::Rect::from_min_max(
                egui::pos2(x, rect.bottom() - bar_height),
                egui::pos2(x + bar_width, rect.bottom()),
            );
            painter.rect_filled(bar, egui::CornerRadius::same(2), color);
        }
        if live && frozen.is_none() {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }

    fn update_bands(&mut self, samples: &[f32], live: bool) {
        if self.home_viz.len() != SPECTRUM_BANDS {
            self.home_viz = vec![0.0; SPECTRUM_BANDS];
        }
        let active = live && samples.len() >= 512;
        let mut targets = vec![0.0f32; SPECTRUM_BANDS];
        if active {
            let sample_rate = self
                .engine
                .as_ref()
                .map(|engine| engine.sample_rate())
                .unwrap_or(44_100) as f32;
            let len = 1024.min(samples.len());
            let window = &samples[samples.len() - len..];
            for (index, target) in targets.iter_mut().enumerate() {
                let t = index as f32 / (SPECTRUM_BANDS - 1) as f32;
                let freq = 40.0 * (16_000.0f32 / 40.0).powf(t);
                let omega = std::f32::consts::TAU * freq / sample_rate;
                let coeff = 2.0 * omega.cos();
                let (mut s1, mut s2) = (0.0f32, 0.0f32);
                for (i, &sample) in window.iter().enumerate() {
                    let hann =
                        0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / len as f32).cos();
                    let s0 = sample * hann + coeff * s1 - s2;
                    s2 = s1;
                    s1 = s0;
                }
                let power = (s1 * s1 + s2 * s2 - coeff * s1 * s2).max(0.0);
                let magnitude = power.sqrt() / len as f32;
                let db = 20.0 * (magnitude + 1e-9).log10();
                *target = ((db + 64.0) / 54.0).clamp(0.0, 1.0);
            }
        }
        for (current, target) in self.home_viz.iter_mut().zip(targets) {
            let speed = if target > *current { 0.55 } else { 0.12 };
            *current += (target - *current) * speed;
        }
    }

    fn draw_home_queue(&mut self, ui: &mut egui::Ui) {
        let total = self.queue.len();
        let shuffle = self.queue.shuffle;
        let repeat = self.queue.repeat;
        ui.horizontal(|ui| {
            ui.label(RichText::new(t("Queue", "Очередь")).strong().size(16.0));
            ui.label(
                RichText::new(format!("{total} {}", tracks_word(total)))
                    .color(theme::muted())
                    .size(11.5),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let repeat_label = match repeat {
                    RepeatMode::Off => t("repeat off", "повтор выкл."),
                    RepeatMode::All => t("repeat all", "повтор всех"),
                    RepeatMode::One => t("repeat one", "повтор одного"),
                };
                if widgets::ghost_button(ui, repeat_label).clicked() {
                    self.cycle_repeat();
                }
                let shuffle_label = if shuffle {
                    t("shuffle on", "перемешивание вкл.")
                } else {
                    t("shuffle off", "перемешивание выкл.")
                };
                if widgets::ghost_button(ui, shuffle_label).clicked() && !self.queue.is_empty() {
                    self.toggle_shuffle();
                }
            });
        });
        ui.add_space(6.0);

        let items = self.queue.ordered_from_current(120);
        if items.is_empty() {
            egui::Frame::NONE
                .fill(theme::panel())
                .corner_radius(egui::CornerRadius::same(16))
                .stroke(egui::Stroke::new(1.0, theme::border()))
                .inner_margin(egui::Margin::symmetric(18, 16))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(t("The queue is empty", "Очередь пуста"))
                            .strong()
                            .size(14.0)
                            .color(theme::text()),
                    );
                    ui.label(
                        RichText::new(t(
                            "Start a track from the feed, search or a playlist — the queue will appear here.",
                            "Запустите трек из ленты, поиска или плейлиста — очередь появится здесь.",
                        ))
                        .color(theme::muted())
                        .size(11.5),
                    );
                });
            return;
        }

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, TRACK_ROW_HEIGHT, items.len(), |ui, range| {
                for index in range {
                    let (_, track) = &items[index];
                    widgets::track_row(self, ui, track, index);
                }
            });
    }
}
