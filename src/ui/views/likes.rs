use eframe::egui::{self, RichText};

use crate::api::collection::CollectionSource;
use crate::api::models::{Playlist, TrackRef};
use crate::app::{App, JobMode, LikesTab};
use crate::i18n::{choose, t};
use crate::ui::theme;
use crate::ui::widgets::{self, PLAYLIST_ROW_HEIGHT, TRACK_ROW_HEIGHT};

impl App {
    pub(crate) fn view_likes(&mut self, ui: &mut egui::Ui) {
        if !self.session.is_logged_in() {
            self.view_connect(ui);
            return;
        }
        ui.heading(t("Likes", "Лайки"));
        ui.add_space(6.0);

        let mut tab = self.likes.tab;
        widgets::segmented(
            ui,
            &mut tab,
            &[
                (LikesTab::Tracks, t("Tracks", "Треки")),
                (LikesTab::Playlists, t("Playlists", "Плейлисты")),
            ],
        );
        self.likes.tab = tab;

        let mut job: Option<JobMode> = None;
        ui.horizontal(|ui| {
            if widgets::accent_button(ui, t("Shuffle all", "Перемешать всё"))
                .on_hover_text(t(
                    "Fetch all likes, then shuffle the whole collection",
                    "Полная выгрузка всех лайков, затем перемешивание всей коллекции",
                ))
                .clicked()
            {
                job = Some(JobMode::Shuffle);
            }
            if !self.queue.is_empty() {
                ui.add_space(8.0);
                egui::Frame::NONE
                    .fill(theme::panel())
                    .corner_radius(egui::CornerRadius::same(10))
                    .stroke(egui::Stroke::new(1.0, theme::border()))
                    .inner_margin(egui::Margin::symmetric(10, 4))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(crate::trf!(
                                "Queue: {}{}",
                                "Очередь: {}{}",
                                self.queue.len(),
                                if self.queue.shuffle {
                                    t(" · shuffled", " · перемешано")
                                } else {
                                    ""
                                }
                            ))
                            .color(theme::muted())
                            .size(11.5),
                        );
                    });
            }
        });
        if let Some(mode) = job {
            self.start_job(
                CollectionSource::MyLikes,
                choose(
                    "Collecting all likes…".to_string(),
                    "Собираем все лайки…".to_string(),
                ),
                mode,
            );
        }

        ui.add_space(6.0);
        match self.likes.tab {
            LikesTab::Tracks => self.draw_likes_tracks(ui),
            LikesTab::Playlists => self.draw_likes_playlists(ui),
        }
    }

    fn draw_likes_tracks(&mut self, ui: &mut egui::Ui) {
        if !self.likes.tracks.started {
            self.load_likes_next();
        }
        if let Some(err) = &self.likes.tracks.error {
            ui.colored_label(theme::error(), err);
        }
        if self.likes.tracks.items.is_empty() {
            if self.likes.tracks.loading {
                ui.spinner();
            } else if self.likes.tracks.started && self.likes.tracks.error.is_none() {
                ui.label(
                    RichText::new(t("No likes yet", "Лайков пока нет")).color(theme::muted()),
                );
            }
            return;
        }
        let len = self.likes.tracks.items.len();
        let mut need_more = false;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, TRACK_ROW_HEIGHT, len, |ui, range| {
                let end = range.end.min(len);
                let snapshot: Vec<(usize, TrackRef)> = (range.start..end)
                    .map(|i| (i, self.likes.tracks.items[i].clone()))
                    .collect();
                for (index, track) in snapshot {
                    widgets::track_row(self, ui, &track, index);
                }
                if end + 4 >= len && self.likes.tracks.next.is_some() {
                    need_more = true;
                }
            });
        if need_more {
            self.load_likes_next();
        }
        if self.likes.tracks.loading {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(t("Loading…", "Загружаем…")).color(theme::muted()));
            });
        }
    }

    fn draw_likes_playlists(&mut self, ui: &mut egui::Ui) {
        if !self.likes.playlists.started {
            self.load_liked_playlists_next();
        }
        if let Some(err) = &self.likes.playlists.error {
            ui.colored_label(theme::error(), err);
        }
        if self.likes.playlists.items.is_empty() {
            if self.likes.playlists.loading {
                ui.spinner();
            } else if self.likes.playlists.started && self.likes.playlists.error.is_none() {
                ui.label(
                    RichText::new(t("No liked playlists", "Нет лайкнутых плейлистов"))
                        .color(theme::muted()),
                );
            }
            return;
        }
        let len = self.likes.playlists.items.len();
        let mut need_more = false;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, PLAYLIST_ROW_HEIGHT, len, |ui, range| {
                let end = range.end.min(len);
                let snapshot: Vec<(usize, Playlist)> = (range.start..end)
                    .map(|i| (i, self.likes.playlists.items[i].clone()))
                    .collect();
                for (index, playlist) in snapshot {
                    widgets::playlist_row(self, ui, &playlist, index);
                }
                if end + 4 >= len && self.likes.playlists.next.is_some() {
                    need_more = true;
                }
            });
        if need_more {
            self.load_liked_playlists_next();
        }
        if self.likes.playlists.loading {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(t("Loading…", "Загружаем…")).color(theme::muted()));
            });
        }
    }
}
