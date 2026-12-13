use eframe::egui::{self, RichText};

use crate::api::collection::CollectionSource;
use crate::api::models::{Playlist, TrackRef, User};
use crate::app::{App, JobMode, ProfileTab};
use crate::i18n::t;
use crate::ui::theme;
use crate::ui::widgets::{self, PLAYLIST_ROW_HEIGHT, TRACK_ROW_HEIGHT, USER_ROW_HEIGHT};

impl App {
    pub(crate) fn view_profile(&mut self, ui: &mut egui::Ui) {
        let Some(user_id) = self.profile.as_ref().map(|profile| profile.user_id) else {
            ui.label(RichText::new(t("No profile selected", "Профиль не выбран")).color(theme::muted()));
            return;
        };
        let (user, loading_user, error, follow_busy, following, tab) = {
            let Some(profile) = self.profile.as_ref() else {
                return;
            };
            (
                profile.user.clone(),
                profile.loading_user,
                profile.error.clone(),
                profile.follow_busy,
                profile.following,
                profile.tab,
            )
        };
        let is_me = self.me.as_ref().is_some_and(|me| me.id == user_id);

        ui.horizontal(|ui| {
            let avatar = user.as_ref().and_then(|user| user.avatar_url.clone());
            let fallback = user
                .as_ref()
                .map(|user| user.username.clone())
                .unwrap_or_default();
            widgets::artwork(self, ui, avatar.as_deref(), 80.0, &fallback);
            ui.add_space(12.0);
            ui.vertical(|ui| {
                ui.add_space(2.0);
                match &user {
                    Some(user) => {
                        widgets::rich_text(
                            ui,
                            self,
                            &user.username,
                            24.0,
                            theme::text(),
                            true,
                            true,
                        );
                        let handle = if user.permalink.is_empty() {
                            String::new()
                        } else {
                            format!("@{}", user.permalink)
                        };
                        ui.label(RichText::new(handle).color(theme::muted()).size(14.0));
                        ui.label(
                            RichText::new(crate::trf!(
                                "{} followers · {} followings · {} tracks · {} playlists",
                                "{} подписчиков · {} подписок · {} треков · {} плейлистов",
                                user.followers_count,
                                user.followings_count,
                                user.track_count,
                                user.playlist_count
                            ))
                            .color(theme::muted())
                            .small(),
                        );
                    }
                    None => {
                        let text = if loading_user {
                            t("Loading profile…", "Загружаем профиль…")
                        } else {
                            t("Profile", "Профиль")
                        };
                        ui.label(RichText::new(text).strong().size(24.0));
                    }
                }
                if let Some(err) = &error {
                    ui.colored_label(theme::error(), err);
                }
                if !is_me && self.session.is_logged_in() {
                    ui.add_space(4.0);
                    // The button stays disabled until the followings list
                    // arrives, so a stale "Follow" can't fire a duplicate.
                    let label = if follow_busy {
                        t("Working…", "Подождите…")
                    } else if following.unwrap_or(false) {
                        t("Unfollow", "Отписаться")
                    } else {
                        t("Follow", "Подписаться")
                    };
                    let enabled = !follow_busy && following.is_some();
                    if ui
                        .add_enabled(enabled, egui::Button::new(label))
                        .clicked()
                    {
                        self.toggle_follow();
                    }
                }
            });
        });

        ui.add_space(10.0);
        let mut new_tab = tab;
        widgets::segmented(
            ui,
            &mut new_tab,
            &[
                (ProfileTab::Tracks, t("Tracks", "Треки")),
                (ProfileTab::Playlists, t("Playlists", "Плейлисты")),
                (ProfileTab::Likes, t("Likes", "Лайки")),
                (ProfileTab::Reposts, t("Reposts", "Репосты")),
                (ProfileTab::Followings, t("Following", "Подписки")),
            ],
        );
        if new_tab != tab {
            self.set_profile_tab(new_tab);
        }
        ui.add_space(6.0);
        match new_tab {
            ProfileTab::Tracks | ProfileTab::Likes | ProfileTab::Reposts => {
                self.draw_profile_tracks(ui, new_tab)
            }
            ProfileTab::Playlists => self.draw_profile_playlists(ui),
            ProfileTab::Followings => self.draw_profile_followings(ui),
        }
    }

    fn draw_profile_tracks(&mut self, ui: &mut egui::Ui, tab: ProfileTab) {
        let Some(user_id) = self.profile.as_ref().map(|profile| profile.user_id) else {
            return;
        };
        let (started, len, has_next, loading, error) = {
            let Some(profile) = self.profile.as_ref() else {
                return;
            };
            let state = match tab {
                ProfileTab::Tracks => &profile.tracks,
                ProfileTab::Likes => &profile.likes,
                ProfileTab::Reposts => &profile.reposts,
                ProfileTab::Playlists | ProfileTab::Followings => return,
            };
            (
                state.started,
                state.items.len(),
                state.next.is_some(),
                state.loading,
                state.error.clone(),
            )
        };

        let mut mode: Option<JobMode> = None;
        ui.horizontal(|ui| {
            if ui
                .button(t("Play all", "Играть всё"))
                .on_hover_text(t(
                    "Collect the whole collection in its original order",
                    "Собрать всю коллекцию в исходном порядке",
                ))
                .clicked()
            {
                mode = Some(JobMode::PlayAll);
            }
            if ui
                .button(t("Shuffle all", "Перемешать всё"))
                .on_hover_text(t(
                    "Fetch every track in this tab and shuffle the whole list",
                    "Полная выгрузка всех треков вкладки и перемешивание целиком",
                ))
                .clicked()
            {
                mode = Some(JobMode::Shuffle);
            }
        });
        if let Some(mode) = mode {
            let (source, label) = match tab {
                ProfileTab::Tracks => (
                    CollectionSource::UserTracks(user_id),
                    t("Collecting profile tracks…", "Собираем треки профиля…"),
                ),
                ProfileTab::Likes => (
                    CollectionSource::UserLikes(user_id),
                    t("Collecting profile likes…", "Собираем лайки профиля…"),
                ),
                ProfileTab::Reposts => (
                    CollectionSource::UserReposts(user_id),
                    t("Collecting profile reposts…", "Собираем репосты профиля…"),
                ),
                ProfileTab::Playlists => unreachable!(),
                ProfileTab::Followings => unreachable!(),
            };
            self.start_job(source, label.to_string(), mode);
        }

        if let Some(err) = &error {
            ui.colored_label(theme::error(), err);
        }
        if !started {
            self.load_profile_tab_next(tab);
        }
        if len == 0 {
            if loading {
                ui.spinner();
            } else if started && error.is_none() {
                let message = match tab {
                    ProfileTab::Likes => {
                        t("This user has hidden their likes, or there are none", "Этот пользователь скрыл лайки или их пока нет")
                    }
                    ProfileTab::Reposts => t("No reposts yet", "Репостов пока нет"),
                    _ => t("No tracks yet", "Треков пока нет"),
                };
                ui.label(RichText::new(message).color(theme::muted()));
            }
            return;
        }

        let mut need_more = false;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, TRACK_ROW_HEIGHT, len, |ui, range| {
                let end = range.end.min(len);
                let snapshot: Vec<(usize, TrackRef)> = {
                    let Some(profile) = self.profile.as_ref() else {
                        return;
                    };
                    let items = match tab {
                        ProfileTab::Tracks => &profile.tracks.items,
                        ProfileTab::Likes => &profile.likes.items,
                        ProfileTab::Reposts => &profile.reposts.items,
                        ProfileTab::Playlists | ProfileTab::Followings => return,
                    };
                    (range.start..end)
                        .map(|i| (i, items[i].clone()))
                        .collect()
                };
                for (index, track) in snapshot {
                    widgets::track_row(self, ui, &track, index);
                }
                if end + 4 >= len && has_next {
                    need_more = true;
                }
            });
        if need_more {
            self.load_profile_tab_next(tab);
        }
        if loading {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(t("Loading…", "Загружаем…")).color(theme::muted()));
            });
        }
    }

    fn draw_profile_playlists(&mut self, ui: &mut egui::Ui) {
        let (started, len, has_next, loading, error) = {
            let Some(profile) = self.profile.as_ref() else {
                return;
            };
            (
                profile.playlists.started,
                profile.playlists.items.len(),
                profile.playlists.next.is_some(),
                profile.playlists.loading,
                profile.playlists.error.clone(),
            )
        };
        if let Some(err) = &error {
            ui.colored_label(theme::error(), err);
        }
        if !started {
            self.load_profile_tab_next(ProfileTab::Playlists);
        }
        if len == 0 {
            if loading {
                ui.spinner();
            } else if started && error.is_none() {
                ui.label(RichText::new(t("No playlists yet", "Плейлистов пока нет")).color(theme::muted()));
            }
            return;
        }
        let mut need_more = false;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, PLAYLIST_ROW_HEIGHT, len, |ui, range| {
                let end = range.end.min(len);
                let snapshot: Vec<(usize, Playlist)> = {
                    let Some(profile) = self.profile.as_ref() else {
                        return;
                    };
                    (range.start..end)
                        .map(|i| (i, profile.playlists.items[i].clone()))
                        .collect()
                };
                for (index, playlist) in snapshot {
                    widgets::playlist_row(self, ui, &playlist, index);
                }
                if end + 4 >= len && has_next {
                    need_more = true;
                }
            });
        if need_more {
            self.load_profile_tab_next(ProfileTab::Playlists);
        }
        if loading {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(t("Loading…", "Загружаем…")).color(theme::muted()));
            });
        }
    }

    fn draw_profile_followings(&mut self, ui: &mut egui::Ui) {
        let (started, len, has_next, loading, error) = {
            let Some(profile) = self.profile.as_ref() else {
                return;
            };
            (
                profile.followings.started,
                profile.followings.items.len(),
                profile.followings.next.is_some(),
                profile.followings.loading,
                profile.followings.error.clone(),
            )
        };
        if let Some(err) = &error {
            ui.colored_label(theme::error(), err);
        }
        if !started {
            self.load_profile_tab_next(ProfileTab::Followings);
        }
        if len == 0 {
            if loading {
                ui.spinner();
            } else if started && error.is_none() {
                ui.label(RichText::new(t("Not following anyone yet", "Подписок пока нет")).color(theme::muted()));
            }
            return;
        }
        let mut need_more = false;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, USER_ROW_HEIGHT, len, |ui, range| {
                let end = range.end.min(len);
                let snapshot: Vec<(usize, User)> = {
                    let Some(profile) = self.profile.as_ref() else {
                        return;
                    };
                    (range.start..end)
                        .map(|i| (i, profile.followings.items[i].clone()))
                        .collect()
                };
                for (index, user) in snapshot {
                    widgets::user_row(self, ui, &user, index);
                }
                if end + 4 >= len && has_next {
                    need_more = true;
                }
            });
        if need_more {
            self.load_profile_tab_next(ProfileTab::Followings);
        }
        if loading {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(t("Loading…", "Загружаем…")).color(theme::muted()));
            });
        }
    }
}
