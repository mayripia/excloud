use eframe::egui::{self, RichText};

use crate::api::collection::CollectionSource;
use crate::api::models::{Playlist, TrackRef};
use crate::app::{App, JobMode};
use crate::i18n::t;
use crate::ui::theme;
use crate::ui::widgets::{self, PLAYLIST_ROW_HEIGHT, TRACK_ROW_HEIGHT};

impl App {
    pub(crate) fn view_playlists(&mut self, ui: &mut egui::Ui) {
        if !self.session.is_logged_in() {
            self.view_connect(ui);
            return;
        }
        if self.playlists.detail.is_some() {
            self.view_playlist_detail(ui);
            return;
        }

        ui.horizontal(|ui| {
            ui.heading(t("Playlists", "Плейлисты"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::accent_button(ui, t("New playlist", "Новый плейлист")).clicked() {
                    self.playlist_form = Some(Default::default());
                }
            });
        });
        ui.add_space(6.0);
        if !self.playlists.all.started {
            self.load_playlists_next();
        }
        if let Some(err) = &self.playlists.all.error {
            ui.colored_label(theme::error(), err);
        }
        if self.playlists.all.items.is_empty() {
            if self.playlists.all.loading {
                ui.spinner();
            } else if self.playlists.all.started && self.playlists.all.error.is_none() {
                ui.label(
                    RichText::new(t("You have no playlists yet", "У вас пока нет плейлистов"))
                        .color(theme::muted()),
                );
                ui.label(
                    RichText::new(t(
                        "Create your first one with the “New playlist” button above",
                        "Создайте первый кнопкой «Новый плейлист» сверху",
                    ))
                    .color(theme::muted())
                    .small(),
                );
            }
            return;
        }
        let len = self.playlists.all.items.len();
        let mut need_more = false;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, PLAYLIST_ROW_HEIGHT, len, |ui, range| {
                let end = range.end.min(len);
                let snapshot: Vec<(usize, Playlist)> = (range.start..end)
                    .map(|i| (i, self.playlists.all.items[i].clone()))
                    .collect();
                for (index, playlist) in snapshot {
                    widgets::playlist_row(self, ui, &playlist, index);
                }
                if end + 4 >= len && self.playlists.all.next.is_some() {
                    need_more = true;
                }
            });
        if need_more {
            self.load_playlists_next();
        }
        if self.playlists.all.loading {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(t("Loading…", "Загружаем…")).color(theme::muted()));
            });
        }
    }

    fn view_playlist_detail(&mut self, ui: &mut egui::Ui) {
        let back_label = self
            .nav_back
            .last()
            .map(|loc| match loc.screen {
                crate::app::Screen::Likes => t("Likes", "Лайки"),
                crate::app::Screen::Profile => t("Profile", "Профиль"),
                crate::app::Screen::Search => t("Search", "Поиск"),
                crate::app::Screen::Feed => t("Feed", "Лента"),
                _ => t("All playlists", "Все плейлисты"),
            })
            .unwrap_or(t("All playlists", "Все плейлисты"));
        if widgets::back_link(ui, back_label).clicked() {
            self.go_back();
            return;
        }
        ui.add_space(6.0);

        let header = {
            let Some(detail) = self.playlists.detail.as_ref() else {
                return;
            };
            if detail.loading {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new(t("Loading playlist…", "Загружаем плейлист…"))
                            .color(theme::muted()),
                    );
                });
                return;
            }
            if let Some(err) = &detail.error {
                ui.colored_label(theme::error(), err);
                return;
            }
            detail.playlist.as_ref().map(|playlist| {
                let is_mine = self.is_playlist_owned(playlist);
                (
                    playlist.id,
                    playlist.title.clone(),
                    playlist
                        .user
                        .as_ref()
                        .map(|user| user.username.clone())
                        .unwrap_or_else(|| "SoundCloud".to_string()),
                    playlist.cover("t200x200"),
                    playlist.track_count,
                    playlist.tracks.len(),
                    is_mine,
                    is_mine.then(|| playlist.clone()),
                )
            })
        };
        let Some((
            playlist_id,
            title,
            author,
            artwork_url,
            track_count,
            tracks_len,
            is_mine,
            own_playlist,
        )) = header
        else {
            return;
        };

        let mut job: Option<JobMode> = None;
        let mut edit = false;
        let mut delete = false;
        ui.horizontal(|ui| {
            widgets::artwork(self, ui, artwork_url.as_deref(), 112.0, &title);
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.add_space(4.0);
                widgets::rich_text(ui, self, &title, 24.0, theme::text(), true, true);
                widgets::rich_text(ui, self, &author, 14.0, theme::muted(), false, true);
                ui.label(
                    RichText::new(crate::trf!(
                        "{} tracks",
                        "{} треков",
                        track_count
                    ))
                    .color(theme::muted())
                    .small(),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if widgets::accent_button(ui, t("Play all", "Играть всё")).clicked() {
                        job = Some(JobMode::PlayAll);
                    }
                    if widgets::tinted_button(ui, t("Shuffle", "Перемешать"), theme::ACCENT)
                        .on_hover_text(t(
                            "Shuffle the whole playlist, not just the visible rows",
                            "Перемешать весь плейлист целиком, а не только видимые строки",
                        ))
                        .clicked()
                    {
                        job = Some(JobMode::Shuffle);
                    }
                    if is_mine && widgets::ghost_button(ui, t("Edit", "Изменить")).clicked() {
                        edit = true;
                    }
                    if is_mine
                        && widgets::tinted_button(ui, t("Delete", "Удалить"), theme::error())
                            .on_hover_text(t("Delete playlist", "Удалить плейлист"))
                            .clicked()
                    {
                        delete = true;
                    }
                });
            });
        });
        if edit {
            self.open_playlist_edit();
        }
        if delete && let Some(playlist) = own_playlist {
            self.ask_delete_playlist(&playlist);
        }
        if let Some(mode) = job {
            self.start_job(
                CollectionSource::Playlist(playlist_id),
                crate::trf!(
                    "Collecting playlist “{title}”…",
                    "Собираем плейлист «{title}»…",
                    title = title
                ),
                mode,
            );
        }

        ui.add_space(10.0);
        if tracks_len == 0 {
            ui.label(
                RichText::new(t("This playlist has no tracks", "В плейлисте нет треков"))
                    .color(theme::muted()),
            );
            return;
        }
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, TRACK_ROW_HEIGHT, tracks_len, |ui, range| {
                let end = range.end.min(tracks_len);
                let snapshot: Vec<(usize, TrackRef)> = {
                    let Some(detail) = self.playlists.detail.as_ref() else {
                        return;
                    };
                    let Some(playlist) = detail.playlist.as_ref() else {
                        return;
                    };
                    (range.start..end)
                        .map(|i| (i, playlist.tracks[i].to_ref()))
                        .collect()
                };
                for (index, track) in snapshot {
                    if is_mine {
                        widgets::playlist_track_row(self, ui, &track, index, playlist_id);
                    } else {
                        widgets::track_row(self, ui, &track, index);
                    }
                }
            });
    }
}
