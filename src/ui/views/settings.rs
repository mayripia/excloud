use eframe::egui::{self, RichText};

use crate::api::auth::SessionStatus;
use crate::app::{App, Screen};
use crate::config::{CacheRetention, DnsMode, RpcMode};
use crate::i18n::{self, Language, t};
use crate::ui::theme;
use crate::ui::widgets;

impl App {
    pub(crate) fn view_settings(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                ui.add_space(20.0);
                ui.vertical(|ui| {
                    ui.set_max_width(760.0);
                    ui.heading(t("Settings", "Настройки"));

                    self.settings_interface(ui);
                    self.settings_account(ui);
                    self.settings_playback(ui);
                    self.settings_discord(ui);
                    self.settings_system(ui);
                    self.settings_network(ui);
                    self.settings_hotkeys(ui);
                    self.settings_updates(ui);
                    self.settings_about(ui);
                    ui.add_space(24.0);
                });
            });
        });
    }

    fn settings_interface(&mut self, ui: &mut egui::Ui) {
        ui.add_space(12.0);
        ui.label(RichText::new(t("Interface", "Интерфейс")).strong());
        ui.add_space(4.0);
        let mut language = self.settings.ui.language;
        ui.horizontal(|ui| {
            ui.label(RichText::new(t("Language", "Язык")).color(theme::muted()));
            if crate::ui::widgets::segmented(
                ui,
                &mut language,
                &[
                    (Language::Auto, t("Auto", "Авто")),
                    (Language::Ru, "Русский"),
                    (Language::En, "English"),
                ],
            ) {
                self.settings.ui.language = language;
                i18n::set(i18n::resolve(language));
                self.save_settings();
            }
        });
        ui.label(
            RichText::new(t(
                "Auto follows the Windows interface language; non-Cyrillic locales get English.",
                "Авто следует языку Windows; для некириллических локалей включается английский.",
            ))
            .color(theme::muted())
            .small(),
        );
    }

    fn settings_account(&mut self, ui: &mut egui::Ui) {
        ui.add_space(12.0);
        ui.label(RichText::new(t("Account", "Аккаунт")).strong());
        ui.add_space(4.0);
        match &self.me {
            Some(user) => {
                ui.label(RichText::new(&user.username).size(18.0).strong());
                ui.label(
                    RichText::new(crate::trf!(
                        "@{} · {} followers · {} tracks",
                        "@{} · {} подписчиков · {} треков",
                        user.permalink,
                        user.followers_count,
                        user.track_count
                    ))
                    .color(theme::muted()),
                );
            }
            None => {
                ui.label(RichText::new(t("Not connected", "Не подключено")).color(theme::muted()));
            }
        }
        let status = match self.session.status() {
            SessionStatus::Anonymous => t("Session: guest", "Сессия: гость").to_string(),
            SessionStatus::Valid { expires_at } if expires_at <= crate::config::unix_now() => t(
                "Session: access token expired — refreshes automatically",
                "Сессия: токен истёк — обновится автоматически",
            )
            .to_string(),
            SessionStatus::Valid { expires_at } => crate::trf!(
                "Session: token refreshes {}",
                "Сессия: токен обновится {}",
                fmt_remaining(expires_at)
            ),
            SessionStatus::NeedsReauth => {
                t("Session: sign-in required", "Сессия: требуется повторный вход").to_string()
            }
        };
        ui.label(RichText::new(status).color(theme::muted()).small());

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if self.session.is_logged_in() {
                if ui.button(t("Refresh profile", "Обновить профиль")).clicked() {
                    self.spawn_fetch_me();
                }
                let sync = if self.sync_running {
                    t("Syncing…", "Синхронизируем…")
                } else {
                    t("Sync with the website", "Синхронизировать с сайтом")
                };
                if ui
                    .add_enabled(!self.sync_running, egui::Button::new(sync))
                    .on_hover_text(t(
                        "Pull in likes, followings and playlists made on soundcloud.com",
                        "Подтянуть лайки, подписки и плейлисты, сделанные на soundcloud.com",
                    ))
                    .clicked()
                {
                    self.start_site_sync(true);
                }
                if ui.button(t("Sign out", "Выйти")).clicked() {
                    self.sign_out_ask = Some(std::time::Instant::now());
                }
            } else if ui.button(t("Sign in", "Войти")).clicked() {
                self.go(Screen::Connect);
            }
        });
    }

    fn settings_playback(&mut self, ui: &mut egui::Ui) {
        ui.add_space(16.0);
        ui.separator();
        ui.add_space(10.0);
        ui.label(RichText::new(t("Playback", "Воспроизведение")).strong());
        ui.add_space(4.0);

        let mut volume = self.settings.playback.volume;
        let response = ui.add(
            egui::Slider::new(&mut volume, 0.0..=1.0)
                .custom_formatter(|value, _| format!("{}%", (value * 100.0).round() as i32))
                .text(t("Volume", "Громкость")),
        );
        if response.changed() {
            self.set_volume(volume);
        }
        if response.changed() && (response.drag_stopped() || !response.dragged()) {
            self.save_settings();
        }

        let mut cache_mb = self.settings.playback.cache_mb;
        let response = ui.add(
            egui::Slider::new(&mut cache_mb, 64..=4096)
                .suffix(t(" MB", " МБ"))
                .text(t("Track cache", "Кэш треков")),
        );
        if response.changed() {
            self.settings.playback.cache_mb = cache_mb;
        }
        if response.changed() && (response.drag_stopped() || !response.dragged()) {
            self.save_settings();
        }
        ui.label(
            RichText::new(t(
                "The cache size applies after restarting the app.",
                "Размер кэша применится после перезапуска приложения.",
            ))
            .color(theme::muted())
            .small(),
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.button(t("Clear track cache", "Очистить кэш треков")).clicked() {
                self.clear_cache();
            }
            ui.label(
                RichText::new(t(
                    "Deletes downloaded audio from the local cache",
                    "Удалит скачанные аудиофайлы из локального кэша",
                ))
                .color(theme::muted())
                .small(),
            );
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(t(
                    "Auto-delete cached audio older than:",
                    "Автоудаление кэша старше:",
                ))
                .color(theme::muted())
                .size(12.5),
            );
            let changed = widgets::segmented(
                ui,
                &mut self.settings.playback.cache_retention,
                &[
                    (CacheRetention::Never, t("never", "никогда")),
                    (CacheRetention::Daily, t("day", "день")),
                    (CacheRetention::Weekly, t("week", "неделю")),
                    (CacheRetention::Monthly, t("month", "месяц")),
                ],
            );
            if changed {
                self.save_settings();
                self.purge_old_cache();
            }
        });
        if widgets::checkbox(
            ui,
            &mut self.settings.playback.resume_enabled,
            t(
                "Resume from the last position on startup",
                "Продолжать с места остановки при запуске",
            ),
        )
        .changed()
        {
            if !self.settings.playback.resume_enabled {
                self.settings.playback.resume = None;
            }
            self.save_settings();
        }
    }

    fn settings_network(&mut self, ui: &mut egui::Ui) {
        ui.add_space(16.0);
        ui.separator();
        ui.add_space(10.0);
        ui.label(RichText::new(t("Network", "Сеть")).strong());
        ui.add_space(4.0);

        let mut changed = false;
        let mut dns = self.settings.network.dns_mode;
        ui.horizontal(|ui| {
            ui.label(RichText::new("DNS").color(theme::muted()));
            if crate::ui::widgets::segmented(
                ui,
                &mut dns,
                &[
                    (DnsMode::Doh, "DoH"),
                    (DnsMode::System, t("System", "Системный")),
                ],
            ) {
                self.settings.network.dns_mode = dns;
                changed = true;
            }
        });
        ui.add(
            egui::TextEdit::singleline(&mut self.settings.network.doh_url)
                .hint_text("https://1.1.1.1/dns-query")
                .desired_width(320.0),
        );
        if widgets::checkbox(
            ui,
            &mut self.settings.network.prefer_ipv4,
            t("Prefer IPv4", "Предпочитать IPv4"),
        )
        .changed()
        {
            changed = true;
        }
        if widgets::checkbox(
            ui,
            &mut self.settings.network.proxy_enabled,
            t("Use a proxy", "Использовать прокси"),
        )
        .changed()
        {
            changed = true;
        }
        ui.add(
            egui::TextEdit::singleline(&mut self.settings.network.proxy_url)
                .hint_text("socks5h://127.0.0.1:1080")
                .desired_width(320.0),
        );
        if changed {
            self.save_settings();
        }
        ui.label(
            RichText::new(t(
                "Network changes take effect after a restart.",
                "Изменения сети вступают в силу после перезапуска.",
            ))
            .color(theme::muted())
            .small(),
        );

        ui.add_space(6.0);
        let button = egui::Button::new(if self.diag_running {
            t("Checking…", "Проверяем…")
        } else {
            t("Check network", "Проверить сеть")
        });
        if ui.add_enabled(!self.diag_running, button).clicked() {
            self.start_diagnostics();
        }
        if let Some(reports) = &self.diag {
            ui.add_space(8.0);
            for report in reports {
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    let ok = report.status.is_some_and(|s| (200..400).contains(&s));
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&report.host).strong());
                        ui.label(
                            RichText::new(if ok {
                                "OK"
                            } else {
                                t("problem", "проблема")
                            })
                            .color(if ok { theme::select() } else { theme::error() }),
                        );
                        if let Some(status) = report.status {
                            ui.label(RichText::new(format!("HTTP {status}")).color(theme::muted()));
                        }
                        ui.label(
                            RichText::new(crate::trf!("{} ms", "{} мс", report.ms))
                                .color(theme::muted()),
                        );
                    });
                    if !report.doh_ips.is_empty() {
                        ui.label(
                            RichText::new(format!(
                                "DoH: {}",
                                report
                                    .doh_ips
                                    .iter()
                                    .map(|ip| ip.to_string())
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            ))
                            .color(theme::muted())
                            .small(),
                        );
                    }
                    if !report.system_ips.is_empty() && report.system_ips != report.doh_ips {
                        ui.label(
                            RichText::new(crate::trf!(
                                "system DNS: {}",
                                "системный DNS: {}",
                                report
                                    .system_ips
                                    .iter()
                                    .map(|ip| ip.to_string())
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            ))
                            .color(theme::error())
                            .small(),
                        );
                    }
                    if let Some(err) = &report.error {
                        ui.label(RichText::new(err).color(theme::error()).small());
                    }
                });
            }
        }
    }

    fn settings_discord(&mut self, ui: &mut egui::Ui) {
        ui.add_space(16.0);
        ui.separator();
        ui.add_space(10.0);
        ui.label(RichText::new("Discord Rich Presence").strong());
        ui.add_space(4.0);

        let changed = widgets::checkbox(
            ui,
            &mut self.settings.discord.enabled,
            t(
                "Show what I'm listening to (like Spotify)",
                "Показывать, что я слушаю (как в Spotify)",
            ),
        )
        .changed();
        if changed {
            self.save_settings();
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(t("Status line", "Строка статуса"))
                    .color(theme::muted())
                    .size(12.5),
            );
            let mut mode = self.settings.discord.mode;
            if widgets::segmented(
                ui,
                &mut mode,
                &[
                    (RpcMode::Artist, t("Artist", "Артист")),
                    (RpcMode::Track, t("Track", "Трек")),
                    (RpcMode::Both, t("Both", "Оба")),
                ],
            ) {
                self.settings.discord.mode = mode;
                self.discord_key = None;
                self.save_settings();
            }
            widgets::new_badge(ui);
        });
        if widgets::checkbox_new(
            ui,
            &mut self.settings.discord.website_button,
            t(
                "Show a “Website” button linking to the ex/cloud repository",
                "Показывать кнопку «Website» со ссылкой на репозиторий ex/cloud",
            ),
        )
        .changed()
        {
            self.discord_key = None;
            self.save_settings();
        }
        ui.label(
            RichText::new(t(
                "A shared Application ID is built in, so you don't need to register an app in \
                 Discord — just have the Discord client running on this PC. During playback the \
                 compact status shows the line chosen above, and the profile card shows the \
                 track, artist and progress. With the “Website” option on, a separate “Website” \
                 button appears under the listening lines and opens the ex/cloud repository. \
                 Discord shows custom activity buttons only to other users — your own profile \
                 never renders them. If activity sharing is disabled in Discord \
                 privacy settings, others won't see it — enable “Display current activity as a \
                 status message”. For a custom build, set EXCLOUD_DISCORD_CLIENT_ID at compile \
                 time.",
                "В сборку встроен общий Application ID, поэтому регистрировать приложение в \
                 Discord не нужно — достаточно запущенного клиента Discord на этом компьютере. \
                 Во время воспроизведения компактный статус показывает строку, выбранную выше, а \
                 карточка профиля — трек, артиста и прогресс. При включённой опции «Website» под \
                 строками прослушивания появляется отдельная кнопка «Website», которая открывает \
                 репозиторий ex/cloud. Discord показывает кнопки активности только другим \
                 пользователям — в своём профиле их не видно. Если в Discord в \
                 настройках конфиденциальности выключен показ игровой активности, статус не будет \
                 виден другим — включите «Отображать текущую игру как статус». Для собственной \
                 сборки ID задаётся переменной EXCLOUD_DISCORD_CLIENT_ID при компиляции.",
            ))
            .color(theme::muted())
            .small(),
        );
    }

    fn settings_hotkeys(&mut self, ui: &mut egui::Ui) {
        ui.add_space(16.0);
        ui.separator();
        ui.add_space(10.0);
        ui.label(RichText::new(t("Hotkeys", "Клавиши")).strong());
        if widgets::checkbox(
            ui,
            &mut self.settings.hotkeys.enabled,
            t("Global hotkeys", "Глобальные горячие клавиши"),
        )
        .changed()
        {
            self.save_settings();
        }
        ui.label(
            RichText::new(t(
                "Work globally, even when the window is minimized: Fn+D — stop, Fn+S — next \
                 track (if Fn emits a scan code). Reliable option: Ctrl+Alt+D and Ctrl+Alt+S. \
                 Switching applies after a restart.",
                "Работают глобально, даже когда окно свёрнуто: Fn+D — стоп, Fn+S — \
                 следующий трек (если Fn отдаёт скан-код). Надёжный вариант: \
                 Ctrl+Alt+D и Ctrl+Alt+S. Переключение применяется после перезапуска.",
            ))
            .color(theme::muted()),
        );
    }

    fn settings_system(&mut self, ui: &mut egui::Ui) {
        ui.add_space(16.0);
        ui.separator();
        ui.add_space(10.0);
        ui.label(RichText::new(t("System", "Система")).strong());
        ui.add_space(4.0);
        if widgets::checkbox_new(
            ui,
            &mut self.settings.ui.close_to_tray,
            t(
                "Closing the window keeps the app running in the tray",
                "Закрытие окна оставляет приложение работать в трее",
            ),
        )
        .on_hover_text(t(
            "Playback keeps going; the tray icon menu restores or quits the app",
            "Воспроизведение продолжается; меню иконки в трее вернёт или закроет приложение",
        ))
        .changed()
        {
            self.save_settings();
        }
        let enabled = self
            .autostart
            .unwrap_or_else(|| crate::win::native::autostart_enabled());
        let mut autostart = enabled;
        if widgets::checkbox(
            ui,
            &mut autostart,
            t("Launch at Windows sign-in", "Запускать при входе в Windows"),
        )
        .changed()
        {
            if crate::win::native::set_autostart(autostart) {
                self.autostart = Some(autostart);
            } else {
                self.toast(
                    t("Could not change autostart", "Не удалось изменить автозапуск"),
                    true,
                );
            }
        }
        ui.horizontal(|ui| {
            if ui.button(t("Open data folder", "Открыть папку данных")).clicked() {
                let _ = std::process::Command::new("explorer")
                    .arg(&self.paths.data_dir)
                    .spawn();
            }
            ui.label(
                RichText::new(self.paths.data_dir.display().to_string())
                    .color(theme::muted())
                    .small(),
            );
        });
    }

    fn settings_updates(&mut self, ui: &mut egui::Ui) {
        ui.add_space(16.0);
        ui.separator();
        ui.add_space(10.0);
        ui.label(RichText::new(t("Updates", "Обновления")).strong());
        ui.add_space(4.0);
        let current = env!("CARGO_PKG_VERSION");
        let latest = self.update.latest.clone();
        let newer = latest
            .as_deref()
            .is_some_and(|version| crate::app::version_tuple(version) > crate::app::version_tuple(current));
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(crate::trf!("Version {}", "Версия {}", current))
                    .color(theme::muted()),
            );
            if self.update.checking {
                ui.spinner();
                ui.label(RichText::new(t("Checking…", "Проверяем…")).color(theme::muted()));
            } else if let Some(version) = &latest {
                let text = if newer {
                    crate::trf!(
                        "version {} is available on GitHub",
                        "на GitHub доступна версия {}",
                        version
                    )
                } else {
                    t("you are up to date", "у вас последняя версия").to_string()
                };
                ui.label(RichText::new(text).color(theme::muted()));
            }
        });
        if let Some(err) = &self.update.error {
            ui.label(RichText::new(err.clone()).color(theme::error()).small());
        }
        if let Some(progress) = self.update.progress {
            ui.add_space(6.0);
            ui.add(
                egui::ProgressBar::new(progress)
                    .desired_width(320.0)
                    .animate(progress < 1.0),
            );
            ui.label(
                RichText::new(t(
                    "The update installs in place and the app restarts by itself; settings, cache and the session are kept.",
                    "Обновление установится на месте, приложение перезапустится само; настройки, кеш и сессия сохранятся.",
                ))
                .color(theme::muted())
                .small(),
            );
        } else {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let can_check = !self.update.checking;
                if ui
                    .add_enabled(
                        can_check,
                        egui::Button::new(t("Check for updates", "Проверить обновления")),
                    )
                    .clicked()
                {
                    self.check_updates();
                }
                if newer
                    && ui
                        .add(
                            egui::Button::new(
                                RichText::new(t("Download and update", "Скачать и обновить"))
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(theme::ACCENT),
                        )
                        .clicked()
                {
                    self.start_update_download();
                }
            });
        }
    }

    fn settings_about(&mut self, ui: &mut egui::Ui) {
        let about = ui
            .scope(|ui| {
                ui.add_space(18.0);
                ui.separator();
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    ui.label(RichText::new("ex").strong().size(22.0).color(theme::ACCENT));
                    ui.label(RichText::new("/cloud").strong().size(22.0).color(theme::text()));
                });
                ui.add_space(2.0);
                ui.label(
                    RichText::new(t(
                        "Unofficial SoundCloud client for Windows: feed, likes, playlists, \
                         search and a full HLS player.",
                        "Неофициальный клиент SoundCloud для Windows: лента, лайки, \
                         плейлисты, поиск и полноценный HLS-плеер.",
                    ))
                    .color(theme::muted()),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    for chip in [
                        "Rust",
                        "egui",
                        "HLS",
                        t("no Electron", "без Electron"),
                    ] {
                        egui::Frame::NONE
                            .fill(theme::panel())
                            .corner_radius(egui::CornerRadius::same(8))
                            .stroke(egui::Stroke::new(1.0, theme::border()))
                            .inner_margin(egui::Margin::symmetric(8, 3))
                            .show(ui, |ui| {
                                ui.label(RichText::new(chip).color(theme::muted()).size(11.0));
                            });
                    }
                });
                ui.add_space(8.0);
                ui.label(
                    RichText::new(crate::trf!(
                        "Version {}",
                        "Версия {}",
                        env!("CARGO_PKG_VERSION")
                    ))
                    .color(theme::muted())
                    .small(),
                );
                ui.add_space(10.0);
                let link = |ui: &mut egui::Ui, label: &str, url: &str| {
                    let response = ui.add(
                        egui::Label::new(RichText::new(label).size(12.5).color(theme::ACCENT))
                            .sense(egui::Sense::click()),
                    );
                    if response.clicked() {
                        crate::win::native::open_url(url);
                    }
                    response.on_hover_cursor(egui::CursorIcon::PointingHand);
                };
                ui.horizontal(|ui| {
                    link(ui, "Telegram", "https://t.me/exclou");
                    ui.label(RichText::new("·").color(theme::muted()).small());
                    link(ui, "GitHub", "https://github.com/mayripia/excloud");
                });
            })
            .response;
        if std::mem::take(&mut self.about_focus) {
            about.scroll_to_me(Some(egui::Align::Center));
        }
    }
}

fn fmt_remaining(expires_at: u64) -> String {
    let now = crate::config::unix_now();
    if expires_at <= now {
        return t("session expired", "сессия истекла").to_string();
    }
    let secs = expires_at - now;
    if secs >= 3600 {
        crate::trf!(
            "in {} h {} min",
            "через {} ч {} мин",
            secs / 3600,
            (secs % 3600) / 60
        )
    } else {
        crate::trf!(
            "in {} min",
            "через {} мин",
            (secs / 60).max(1)
        )
    }
}
