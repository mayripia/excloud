use eframe::egui::{self, RichText};

use crate::api::auth::SessionStatus;
use crate::app::{App, Screen};
use crate::config::DnsMode;
use crate::ui::theme;

impl App {
    pub(crate) fn view_settings(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                ui.add_space(20.0);
                ui.vertical(|ui| {
                    ui.set_max_width(760.0);
                    ui.heading("Настройки");

                    self.settings_account(ui);
                    self.settings_playback(ui);
                    self.settings_network(ui);
                    self.settings_discord(ui);
                    self.settings_hotkeys(ui);
                    self.settings_system(ui);
                    self.settings_about(ui);
                    ui.add_space(24.0);
                });
            });
        });
    }

    fn settings_account(&mut self, ui: &mut egui::Ui) {
        ui.add_space(12.0);
        ui.label(RichText::new("Аккаунт").strong());
        ui.add_space(4.0);
        match &self.me {
            Some(user) => {
                ui.label(RichText::new(&user.username).size(18.0).strong());
                ui.label(
                    RichText::new(format!(
                        "@{} · {} подписчиков · {} треков",
                        user.permalink, user.followers_count, user.track_count
                    ))
                    .color(theme::MUTED),
                );
            }
            None => {
                ui.label(RichText::new("Не подключено").color(theme::MUTED));
            }
        }
        let status = match self.session.status() {
            SessionStatus::Anonymous => "Сессия: гость".to_string(),
            SessionStatus::Valid { expires_at } => {
                format!("Сессия: токен обновится {}", fmt_remaining(expires_at))
            }
            SessionStatus::NeedsReauth => "Сессия: требуется повторный вход".to_string(),
        };
        ui.label(RichText::new(status).color(theme::MUTED).small());

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if self.session.is_logged_in() {
                if ui.button("Обновить профиль").clicked() {
                    self.spawn_fetch_me();
                }
                if ui.button("Выйти").clicked() {
                    self.logout();
                }
            } else if ui.button("Войти").clicked() {
                self.go(Screen::Connect);
            }
        });
    }

    fn settings_playback(&mut self, ui: &mut egui::Ui) {
        ui.add_space(16.0);
        ui.separator();
        ui.add_space(10.0);
        ui.label(RichText::new("Воспроизведение").strong());
        ui.add_space(4.0);

        let mut volume = self.settings.playback.volume;
        let response = ui.add(
            egui::Slider::new(&mut volume, 0.0..=1.0)
                .custom_formatter(|value, _| format!("{}%", (value * 100.0).round() as i32))
                .text("Громкость"),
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
                .suffix(" МБ")
                .text("Кэш треков"),
        );
        if response.changed() {
            self.settings.playback.cache_mb = cache_mb;
        }
        if response.changed() && (response.drag_stopped() || !response.dragged()) {
            self.save_settings();
        }
        ui.label(
            RichText::new("Размер кэша применится после перезапуска приложения.")
                .color(theme::MUTED)
                .small(),
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.button("Очистить кэш треков").clicked() {
                self.clear_cache();
            }
            ui.label(
                RichText::new("Удалит скачанные аудиофайлы из локального кэша")
                    .color(theme::MUTED)
                    .small(),
            );
        });
        if ui
            .checkbox(
                &mut self.settings.playback.resume_enabled,
                "Продолжать с места остановки при запуске",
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
        ui.label(RichText::new("Сеть").strong());
        ui.add_space(4.0);

        let mut changed = false;
        let mut dns = self.settings.network.dns_mode;
        ui.horizontal(|ui| {
            ui.label(RichText::new("DNS").color(theme::MUTED));
            if crate::ui::widgets::segmented(
                ui,
                &mut dns,
                &[(DnsMode::Doh, "DoH"), (DnsMode::System, "Системный")],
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
        if ui
            .checkbox(
                &mut self.settings.network.prefer_ipv4,
                "Предпочитать IPv4",
            )
            .changed()
        {
            changed = true;
        }
        if ui
            .checkbox(&mut self.settings.network.proxy_enabled, "Использовать прокси")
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
            RichText::new("Изменения сети вступают в силу после перезапуска.")
                .color(theme::MUTED)
                .small(),
        );

        ui.add_space(6.0);
        let button = egui::Button::new(if self.diag_running {
            "Проверяем…"
        } else {
            "Проверить сеть"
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
                            RichText::new(if ok { "OK" } else { "проблема" })
                                .color(if ok { theme::SELECT } else { theme::ERROR }),
                        );
                        if let Some(status) = report.status {
                            ui.label(RichText::new(format!("HTTP {status}")).color(theme::MUTED));
                        }
                        ui.label(RichText::new(format!("{} мс", report.ms)).color(theme::MUTED));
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
                            .color(theme::MUTED)
                            .small(),
                        );
                    }
                    if !report.system_ips.is_empty() && report.system_ips != report.doh_ips {
                        ui.label(
                            RichText::new(format!(
                                "системный DNS: {}",
                                report
                                    .system_ips
                                    .iter()
                                    .map(|ip| ip.to_string())
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            ))
                            .color(theme::ERROR)
                            .small(),
                        );
                    }
                    if let Some(err) = &report.error {
                        ui.label(RichText::new(err).color(theme::ERROR).small());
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

        let changed = ui
            .checkbox(
                &mut self.settings.discord.enabled,
                "Показывать, что я слушаю (как в Spotify)",
            )
            .changed();
        if changed {
            self.save_settings();
        }
        ui.label(
            RichText::new(
                "В сборку встроен общий Application ID, поэтому регистрировать приложение в \
                 Discord не нужно — достаточно запущенного клиента Discord на этом компьютере. \
                 Статус «Слушает ex/cloud» появляется во время воспроизведения и показывает \
                 трек, артиста и прогресс, а на паузе убирается. Если в Discord в настройках \
                 конфиденциальности выключен показ игровой активности, статус не будет виден \
                 другим — включите «Отображать текущую игру как статус». Для собственной сборки \
                 ID задаётся переменной EXCLOUD_DISCORD_CLIENT_ID при компиляции.",
            )
            .color(theme::MUTED)
            .small(),
        );
    }

    fn settings_hotkeys(&mut self, ui: &mut egui::Ui) {
        ui.add_space(16.0);
        ui.separator();
        ui.add_space(10.0);
        ui.label(RichText::new("Клавиши").strong());
        if ui
            .checkbox(
                &mut self.settings.hotkeys.enabled,
                "Глобальные горячие клавиши",
            )
            .changed()
        {
            self.save_settings();
        }
        ui.label(
            RichText::new(
                "Работают глобально, даже когда окно свёрнуто: Fn+D — стоп, Fn+S — \
                 следующий трек (если Fn отдаёт скан-код). Надёжный вариант: \
                 Ctrl+Alt+D и Ctrl+Alt+S. Переключение применяется после перезапуска.",
            )
            .color(theme::MUTED),
        );
    }

    fn settings_system(&mut self, ui: &mut egui::Ui) {
        ui.add_space(16.0);
        ui.separator();
        ui.add_space(10.0);
        ui.label(RichText::new("Система").strong());
        ui.add_space(4.0);
        let enabled = self
            .autostart
            .unwrap_or_else(|| crate::win::native::autostart_enabled());
        let mut autostart = enabled;
        if ui
            .checkbox(&mut autostart, "Запускать при входе в Windows")
            .changed()
        {
            if crate::win::native::set_autostart(autostart) {
                self.autostart = Some(autostart);
            } else {
                self.toast("Не удалось изменить автозапуск", true);
            }
        }
        ui.horizontal(|ui| {
            if ui.button("Открыть папку данных").clicked() {
                let _ = std::process::Command::new("explorer")
                    .arg(&self.paths.data_dir)
                    .spawn();
            }
            ui.label(
                RichText::new(self.paths.data_dir.display().to_string())
                    .color(theme::MUTED)
                    .small(),
            );
        });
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
                    ui.label(RichText::new("/cloud").strong().size(22.0).color(theme::TEXT));
                });
                ui.add_space(2.0);
                ui.label(
                    RichText::new(
                        "Неофициальный клиент SoundCloud для Windows: лента, лайки, \
                         плейлисты, поиск и полноценный HLS-плеер.",
                    )
                    .color(theme::MUTED),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    for chip in ["Rust", "egui", "HLS", "без Electron"] {
                        egui::Frame::NONE
                            .fill(theme::PANEL)
                            .corner_radius(egui::CornerRadius::same(8))
                            .stroke(egui::Stroke::new(1.0, theme::BORDER))
                            .inner_margin(egui::Margin::symmetric(8, 3))
                            .show(ui, |ui| {
                                ui.label(RichText::new(chip).color(theme::MUTED).size(11.0));
                            });
                    }
                });
                ui.add_space(8.0);
                ui.label(
                    RichText::new(format!("Версия {}", env!("CARGO_PKG_VERSION")))
                        .color(theme::MUTED)
                        .small(),
                );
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
        return "сессия истекла".to_string();
    }
    let secs = expires_at - now;
    if secs >= 3600 {
        format!("через {} ч {} мин", secs / 3600, (secs % 3600) / 60)
    } else {
        format!("через {} мин", (secs / 60).max(1))
    }
}
