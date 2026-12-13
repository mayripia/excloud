use eframe::egui::{self, RichText};

use crate::api::collection::CollectionSource;
use crate::api::models::{Playlist, TrackRef, User};
use crate::app::{App, JobMode, SearchTab};
use crate::i18n::t;
use crate::ui::theme;
use crate::ui::widgets::{self, PLAYLIST_ROW_HEIGHT, TRACK_ROW_HEIGHT, USER_ROW_HEIGHT};

impl App {
    pub(crate) fn view_search(&mut self, ui: &mut egui::Ui) {
        ui.heading(t("Search", "Поиск"));
        ui.add_space(6.0);

        let mut tab = self.search.tab;
        widgets::segmented(
            ui,
            &mut tab,
            &[
                (SearchTab::Tracks, t("Tracks", "Треки")),
                (SearchTab::Users, t("Artists", "Артисты")),
                (SearchTab::Playlists, t("Playlists", "Плейлисты")),
            ],
        );
        self.search.tab = tab;

        ui.add_space(6.0);
        if self.search.active_query.is_empty() {
            ui.label(
                RichText::new(t(
                    "Type a query in the search bar above — results will appear in a moment",
                    "Введите запрос в строке поиска сверху — результаты появятся через мгновение",
                ))
                .color(theme::muted()),
            );
            return;
        }
        ui.label(
            RichText::new(crate::trf!(
                "Results for “{}”",
                "Результаты по запросу «{}»",
                self.search.active_query
            ))
            .color(theme::muted())
            .small(),
        );
        if tab == SearchTab::Tracks {
            ui.horizontal(|ui| {
                if widgets::accent_button(ui, t("Shuffle results", "Перемешать результаты"))
                    .on_hover_text(t(
                        "Fetch every search result and shuffle the whole list",
                        "Полная выгрузка всех результатов поиска и перемешивание",
                    ))
                    .clicked()
                {
                    let query = self.search.active_query.clone();
                    self.start_job(
                        CollectionSource::SearchTracks(query.clone()),
                        crate::trf!(
                            "Collecting results for “{query}”…",
                            "Собираем результаты «{query}»…",
                            query = query
                        ),
                        JobMode::Shuffle,
                    );
                }
            });
        }
        ui.add_space(4.0);

        let started = match self.search.tab {
            SearchTab::Tracks => self.search.tracks.started,
            SearchTab::Users => self.search.users.started,
            SearchTab::Playlists => self.search.playlists.started,
        };
        if !started {
            self.load_search_more();
        }
        match self.search.tab {
            SearchTab::Tracks => self.draw_search_tracks(ui),
            SearchTab::Users => self.draw_search_users(ui),
            SearchTab::Playlists => self.draw_search_playlists(ui),
        }
    }

    fn draw_search_tracks(&mut self, ui: &mut egui::Ui) {
        let state = &self.search.tracks;
        if let Some(err) = &state.error {
            ui.colored_label(theme::error(), err);
        }
        if state.items.is_empty() {
            if state.loading {
                ui.spinner();
            } else if state.started && state.error.is_none() {
                ui.label(RichText::new(t("Nothing found", "Ничего не найдено")).color(theme::muted()));
            }
            return;
        }
        let len = state.items.len();
        let mut need_more = false;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, TRACK_ROW_HEIGHT, len, |ui, range| {
                let end = range.end.min(len);
                let snapshot: Vec<(usize, TrackRef)> = (range.start..end)
                    .map(|i| (i, self.search.tracks.items[i].clone()))
                    .collect();
                for (index, track) in snapshot {
                    widgets::track_row(self, ui, &track, index);
                }
                if end + 4 >= len && self.search.tracks.next.is_some() {
                    need_more = true;
                }
            });
        if need_more {
            self.load_search_more();
        }
        if self.search.tracks.loading {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(t("Loading…", "Загружаем…")).color(theme::muted()));
            });
        }
    }

    fn draw_search_users(&mut self, ui: &mut egui::Ui) {
        let state = &self.search.users;
        if let Some(err) = &state.error {
            ui.colored_label(theme::error(), err);
        }
        if state.items.is_empty() {
            if state.loading {
                ui.spinner();
            } else if state.started && state.error.is_none() {
                ui.label(RichText::new(t("No users found", "Пользователи не найдены")).color(theme::muted()));
            }
            return;
        }
        let len = state.items.len();
        let mut need_more = false;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, USER_ROW_HEIGHT, len, |ui, range| {
                let end = range.end.min(len);
                let snapshot: Vec<(usize, User)> = (range.start..end)
                    .map(|i| (i, self.search.users.items[i].clone()))
                    .collect();
                for (index, user) in snapshot {
                    widgets::user_row(self, ui, &user, index);
                }
                if end + 4 >= len && self.search.users.next.is_some() {
                    need_more = true;
                }
            });
        if need_more {
            self.load_search_more();
        }
        if self.search.users.loading {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(t("Loading…", "Загружаем…")).color(theme::muted()));
            });
        }
    }

    fn draw_search_playlists(&mut self, ui: &mut egui::Ui) {
        let state = &self.search.playlists;
        if let Some(err) = &state.error {
            ui.colored_label(theme::error(), err);
        }
        if state.items.is_empty() {
            if state.loading {
                ui.spinner();
            } else if state.started && state.error.is_none() {
                ui.label(RichText::new(t("No playlists found", "Плейлисты не найдены")).color(theme::muted()));
            }
            return;
        }
        let len = state.items.len();
        let mut need_more = false;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, PLAYLIST_ROW_HEIGHT, len, |ui, range| {
                let end = range.end.min(len);
                let snapshot: Vec<(usize, Playlist)> = (range.start..end)
                    .map(|i| (i, self.search.playlists.items[i].clone()))
                    .collect();
                for (index, playlist) in snapshot {
                    widgets::playlist_row(self, ui, &playlist, index);
                }
                if end + 4 >= len && self.search.playlists.next.is_some() {
                    need_more = true;
                }
            });
        if need_more {
            self.load_search_more();
        }
        if self.search.playlists.loading {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(t("Loading…", "Загружаем…")).color(theme::muted()));
            });
        }
    }
}
