use eframe::egui::{self, RichText};

use crate::api::cookies::ImportedCookies;
use crate::app::App;
use crate::ui::theme;

impl App {
    pub(crate) fn view_connect(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.add_space(20.0);
            ui.horizontal(|ui| {
                ui.add_space(20.0);
                ui.vertical(|ui| {
                    ui.set_max_width(620.0);
                    ui.heading("Подключение к SoundCloud");
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "Вход выполняется через cookies из браузера — встроенного браузера и пароля нет.",
                        )
                        .color(theme::MUTED),
                    );

                    ui.add_space(14.0);
                    ui.label("1. Откройте SoundCloud в браузере и войдите в аккаунт. Лучше в приватном окне.");
                    if ui.button("Открыть SoundCloud").clicked() {
                        open_browser("https://soundcloud.com/");
                    }

                    ui.add_space(10.0);
                    ui.label(
                        "2. F12 → вкладка Application (Хранилище) → Cookies → https://soundcloud.com. \
                         Скопируйте значения oauth_token и oauth_refresh_token.",
                    );

                    ui.add_space(10.0);
                    ui.label(
                        "3. Вставьте обе строки cookies в поле ниже — токены определятся автоматически.",
                    );
                    let paste = ui.add(
                        egui::TextEdit::multiline(&mut self.login.paste)
                            .desired_rows(2)
                            .desired_width(f32::INFINITY)
                            .hint_text("oauth_token=...; oauth_refresh_token=..."),
                    );
                    if paste.changed() {
                        let parsed = ImportedCookies::parse(&self.login.paste);
                        if let Some(token) = parsed.access_token {
                            self.login.access = token;
                        }
                        if let Some(token) = parsed.refresh_token {
                            self.login.refresh = token;
                        }
                    }

                    ui.add_space(8.0);
                    ui.label("oauth_token");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.login.access)
                            .desired_width(f32::INFINITY)
                            .hint_text("eyJ..."),
                    );
                    ui.add_space(4.0);
                    ui.label("oauth_refresh_token");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.login.refresh)
                            .desired_width(f32::INFINITY)
                            .hint_text("refresh token"),
                    );

                    if let Some(err) = &self.login.error {
                        ui.add_space(6.0);
                        ui.colored_label(theme::ERROR, err);
                    }

                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        let can_connect = !self.login.busy
                            && !self.login.access.trim().is_empty()
                            && !self.login.refresh.trim().is_empty();
                        if ui
                            .add_enabled(can_connect, egui::Button::new("Подключиться"))
                            .clicked()
                        {
                            self.start_login();
                        }
                        if self.login.busy {
                            ui.spinner();
                            ui.label(RichText::new("Проверяем токен…").color(theme::MUTED));
                        }
                    });

                    ui.add_space(14.0);
                    ui.label(
                        RichText::new(
                            "Важно: oauth_refresh_token одноразовый и ротируется при каждом обновлении сессии. \
                             Поэтому входите в приватном окне — иначе обычная сессия браузера может разлогиниться.",
                        )
                        .color(theme::MUTED)
                        .small(),
                    );
                });
            });
        });
    }
}

pub(crate) fn open_browser(url: &str) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = url;
    }
}
