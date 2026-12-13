use eframe::egui::{self, RichText};

use crate::api::cookies::{self, ImportedCookies};
use crate::app::App;
use crate::i18n::t;
use crate::ui::theme;

#[derive(Clone, Copy)]
enum TokenField {
    Access,
    Refresh,
}

impl App {
    pub(crate) fn view_connect(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.add_space(20.0);
            ui.horizontal(|ui| {
                ui.add_space(20.0);
                ui.vertical(|ui| {
                    ui.set_max_width(620.0);
                    ui.heading(t("Connect to SoundCloud", "Подключение к SoundCloud"));
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(t(
                            "Sign-in uses cookies from your browser — there is no built-in browser and no password.",
                            "Вход выполняется через cookies из браузера — встроенного браузера и пароля нет.",
                        ))
                        .color(theme::muted()),
                    );

                    ui.add_space(14.0);
                    ui.label(t(
                        "1. Open SoundCloud in your browser and sign in. A private window is best.",
                        "1. Откройте SoundCloud в браузере и войдите в аккаунт. Лучше в приватном окне.",
                    ));
                    if ui.button(t("Open SoundCloud", "Открыть SoundCloud")).clicked() {
                        open_browser("https://soundcloud.com/");
                    }

                    ui.add_space(10.0);
                    ui.label(t(
                        "2. F12 → Application tab → Cookies → https://soundcloud.com. \
                         Find oauth_token in the list — that is the value you need; \
                         oauth_refresh_token sits next to it when present.",
                        "2. F12 → вкладка Application (Хранилище) → Cookies → https://soundcloud.com. \
                         Найдите в списке oauth_token — это нужное значение; \
                         рядом, если есть, лежит oauth_refresh_token.",
                    ));

                    ui.add_space(10.0);
                    ui.label(t(
                        "3. Paste it below — cookies, the DevTools JSON export or plain tokens. \
                         Both tokens are detected automatically, in any field.",
                        "3. Вставьте ниже — cookies, JSON-экспорт из DevTools или просто токены. \
                         Оба токена определятся автоматически в любом поле.",
                    ));
                    let paste = ui.add(
                        egui::TextEdit::multiline(&mut self.login.paste)
                            .desired_rows(2)
                            .desired_width(f32::INFINITY)
                            .hint_text(t(
                                "{\"name\":\"oauth_token\",\"value\":\"2-...\"} or oauth_token=...; oauth_refresh_token=...",
                                "{\"name\":\"oauth_token\",\"value\":\"2-...\"} или oauth_token=...; oauth_refresh_token=...",
                            )),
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
                    token_row(
                        ui,
                        &mut self.login.access,
                        &mut self.login.refresh,
                        TokenField::Access,
                        "2-... / eyJ...",
                    );

                    ui.add_space(6.0);
                    ui.label(t("oauth_refresh_token", "oauth_refresh_token"));
                    token_row(
                        ui,
                        &mut self.login.refresh,
                        &mut self.login.access,
                        TokenField::Refresh,
                        "2-...",
                    );
                    ui.label(
                        RichText::new(t(
                            "Optional — if your browser has no refresh token, sign-in still works until oauth_token expires.",
                            "Необязательно — если refresh-токена в браузере нет, вход проработает до истечения oauth_token.",
                        ))
                        .color(theme::muted())
                        .small(),
                    );

                    if let Some(err) = &self.login.error {
                        ui.add_space(6.0);
                        ui.colored_label(theme::error(), err);
                    }

                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        let access_ok = cookies::plausible(&self.login.access);
                        let refresh = self.login.refresh.trim();
                        let can_connect = !self.login.busy
                            && access_ok
                            && (refresh.is_empty() || cookies::plausible(refresh));
                        if ui
                            .add_enabled(can_connect, egui::Button::new(t("Connect", "Подключиться")))
                            .clicked()
                        {
                            self.start_login();
                        }
                        if self.login.busy {
                            ui.spinner();
                            ui.label(RichText::new(t("Checking the token…", "Проверяем токен…")).color(theme::muted()));
                        }
                    });

                    ui.add_space(14.0);
                    ui.label(
                        RichText::new(t(
                            "Important: oauth_refresh_token is single-use and rotates on every session refresh. \
                             Sign in from a private window — otherwise your regular browser session may be signed out.",
                            "Важно: oauth_refresh_token одноразовый и ротируется при каждом обновлении сессии. \
                             Поэтому входите в приватном окне — иначе обычная сессия браузера может разлогиниться.",
                        ))
                        .color(theme::muted())
                        .small(),
                    );
                });
            });
        });
    }
}

fn token_row(
    ui: &mut egui::Ui,
    value: &mut String,
    other: &mut String,
    field: TokenField,
    hint: &str,
) {
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 26.0).max(120.0);
        let resp = ui.add(
            egui::TextEdit::singleline(value)
                .desired_width(width)
                .hint_text(hint),
        );
        if resp.changed() {
            absorb_tokens(value, other, field);
        }
        valid_mark(ui, cookies::plausible(value));
    });
}

/// A pasted JSON blob, cookie string or dump carries the key names. Then the
/// edited field is replaced by its clean value and the other field is filled.
fn absorb_tokens(value: &mut String, other: &mut String, field: TokenField) {
    let text = value.clone();
    let structured = text.contains("oauth_token")
        || text.contains("oauth_refresh_token")
        || text.contains(';')
        || text.contains('{')
        || text.contains('[');
    if !structured {
        return;
    }
    let parsed = ImportedCookies::parse(&text);
    match field {
        TokenField::Access => {
            *value = parsed.access_token.unwrap_or_default();
            if let Some(token) = parsed.refresh_token {
                *other = token;
            }
        }
        TokenField::Refresh => {
            *value = parsed.refresh_token.unwrap_or_default();
            if let Some(token) = parsed.access_token {
                *other = token;
            }
        }
    }
}

fn valid_mark(ui: &mut egui::Ui, ok: bool) {
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(16.0), egui::Sense::hover());
    if !ok {
        return;
    }
    let center = rect.center();
    ui.painter().add(egui::Shape::line(
        vec![
            center + egui::vec2(-4.0, 0.3),
            center + egui::vec2(-1.2, 3.2),
            center + egui::vec2(4.2, -3.4),
        ],
        egui::Stroke::new(2.0, theme::success()),
    ));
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
