use eframe::egui::{self, RichText};

use crate::api::models::TrackRef;
use crate::app::App;
use crate::i18n::t;
use crate::ui::theme;
use crate::ui::widgets::{self, TRACK_ROW_HEIGHT};

impl App {
    pub(crate) fn view_feed(&mut self, ui: &mut egui::Ui) {
        if !self.session.is_logged_in() {
            self.view_connect(ui);
            return;
        }
        ui.heading(t("Feed", "Лента"));
        ui.label(
            RichText::new(t(
                "What's new from the artists you follow",
                "Что нового у тех, кого вы слушаете",
            ))
            .color(theme::muted())
            .small(),
        );
        ui.add_space(8.0);

        if !self.feed.tracks.started {
            self.load_feed_next();
        }
        if let Some(err) = &self.feed.tracks.error {
            ui.colored_label(theme::error(), err);
        }
        if self.feed.tracks.items.is_empty() {
            if self.feed.tracks.loading {
                ui.spinner();
            } else if self.feed.tracks.started && self.feed.tracks.error.is_none() {
                ui.label(RichText::new(t("The feed is empty", "Лента пуста")).color(theme::muted()));
            }
            return;
        }

        let len = self.feed.tracks.items.len();
        let mut need_more = false;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, TRACK_ROW_HEIGHT, len, |ui, range| {
                let end = range.end.min(len);
                let snapshot: Vec<(usize, TrackRef)> = (range.start..end)
                    .map(|i| (i, self.feed.tracks.items[i].clone()))
                    .collect();
                for (index, track) in snapshot {
                    widgets::track_row(self, ui, &track, index);
                }
                if end + 4 >= len && self.feed.tracks.next.is_some() {
                    need_more = true;
                }
            });
        if need_more {
            self.load_feed_next();
        }
        if self.feed.tracks.loading {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(t("Loading…", "Загружаем…")).color(theme::muted()));
            });
        }
    }
}
