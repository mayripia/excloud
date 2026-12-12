use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver};

use anyhow::{Context, anyhow};
use eframe::egui::{self, RichText};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::WindowsAndMessaging::{
    MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MessageBoxW,
};
use windows::core::PCWSTR;

use crate::i18n::t;
use crate::ui::theme;

fn install_dir() -> anyhow::Result<PathBuf> {
    let local = unsafe { GetLocalTime() };
    let date = format!("{:04}-{:02}-{:02}", local.wYear, local.wMonth, local.wDay);
    let local_app_data =
        std::env::var_os("LOCALAPPDATA").ok_or_else(|| anyhow!("LOCALAPPDATA is not set"))?;
    Ok(PathBuf::from(local_app_data).join("excloud").join(date))
}

pub fn run() -> anyhow::Result<PathBuf> {
    let exe = std::env::current_exe().context("current exe")?;
    let dir = install_dir()?;
    for sub in ["data/logs", "config", "cache"] {
        fs::create_dir_all(dir.join(sub)).with_context(|| format!("create {sub}"))?;
    }
    let target = dir.join("excloud.exe");
    if exe != target {
        fs::copy(&exe, &target).context("copy exe")?;
    }
    fs::write(dir.join("portable.flag"), b"portable\r\n").context("write portable marker")?;
    let desktop = directories::UserDirs::new()
        .and_then(|dirs| dirs.desktop_dir().map(Path::to_path_buf))
        .ok_or_else(|| anyhow!("desktop directory not found"))?;
    let shortcut = desktop.join("excloud.lnk");
    create_shortcut(&shortcut, &target, &dir)?;
    let legacy = desktop.join("excloud — SoundCloud player.lnk");
    if legacy.exists() {
        let _ = fs::remove_file(legacy);
    }
    Ok(dir)
}

fn create_shortcut(shortcut: &Path, target: &Path, workdir: &Path) -> anyhow::Result<()> {
    let script = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.WorkingDirectory='{}';$s.IconLocation='{},0';$s.Description='excloud — lightweight SoundCloud player';$s.Save()",
        quote(shortcut),
        quote(target),
        quote(workdir),
        quote(target),
    );
    let status = Command::new("powershell")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &script])
        .status()
        .context("run powershell")?;
    if !status.success() {
        return Err(anyhow!("shortcut creation failed: {status}"));
    }
    Ok(())
}

fn quote(path: &Path) -> String {
    path.display().to_string().replace('\'', "''")
}

pub fn report(dir: &Path) {
    let message = format!(
        "{}:\n{}\n\n{}",
        t(
            "ex/cloud has been installed to",
            "ex/cloud установлен в папку"
        ),
        dir.display(),
        t(
            "A shortcut “excloud” has been created on your desktop.",
            "На рабочем столе создан ярлык «excloud».",
        ),
    );
    message_box(&message, MB_ICONINFORMATION);
}

pub fn report_error(err: &anyhow::Error) {
    let message = format!(
        "{}:\n{err:#}",
        t("Could not install ex/cloud", "Не удалось установить ex/cloud")
    );
    message_box(&message, MB_ICONERROR);
}

fn message_box(text: &str, icon: windows::Win32::UI::WindowsAndMessaging::MESSAGEBOX_STYLE) {
    let text = wide(text);
    let title = wide("ex/cloud");
    unsafe {
        MessageBoxW(None, PCWSTR(text.as_ptr()), PCWSTR(title.as_ptr()), MB_OK | icon);
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// The installer is the same binary; it shows its own window when the file is
/// named like `excloud-setup.exe` or started with `--setup`.
pub fn setup_mode() -> bool {
    if std::env::args().any(|arg| arg == "--setup") {
        return true;
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.file_stem().map(|stem| stem.to_string_lossy().to_lowercase()))
        .is_some_and(|stem| stem.contains("setup"))
}

enum Phase {
    Ready,
    Working,
    Done(PathBuf),
    Failed(String),
}

struct SetupApp {
    phase: Phase,
    rx: Option<Receiver<Result<PathBuf, String>>>,
    target: Result<PathBuf, String>,
    logo: Option<egui::TextureHandle>,
}

impl SetupApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::apply(&cc.egui_ctx);
        crate::i18n::set(crate::i18n::resolve(crate::i18n::Language::Auto));
        let logo = image::load_from_memory(include_bytes!("../assets/icon-256.png"))
            .ok()
            .map(|image| {
                let image = image.to_rgba8();
                let pixels = image
                    .pixels()
                    .map(|p| egui::Color32::from_rgba_unmultiplied(p[0], p[1], p[2], p[3]))
                    .collect();
                cc.egui_ctx.load_texture(
                    "setup-logo",
                    egui::ColorImage::new(
                        [image.width() as usize, image.height() as usize],
                        pixels,
                    ),
                    egui::TextureOptions::LINEAR,
                )
            });
        Self {
            phase: Phase::Ready,
            rx: None,
            target: install_dir().map_err(|err| format!("{err:#}")),
            logo,
        }
    }

    fn start_install(&mut self, ctx: &egui::Context) {
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.phase = Phase::Working;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = run().map_err(|err| format!("{err:#}"));
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }

    fn poll(&mut self) {
        let Some(rx) = &self.rx else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok(dir)) => {
                self.phase = Phase::Done(dir);
                self.rx = None;
            }
            Ok(Err(err)) => {
                self.phase = Phase::Failed(err);
                self.rx = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => {
                self.phase = Phase::Failed("installer thread stopped".into());
                self.rx = None;
            }
        }
    }

    fn paint_shell(&self, ui: &egui::Ui) {
        let rect = ui.ctx().content_rect();
        let painter = ui.ctx().layer_painter(egui::LayerId::background());
        painter.rect(
            rect.shrink(0.5),
            egui::CornerRadius::same(22),
            theme::SIDEBAR,
            egui::Stroke::new(1.0, theme::BORDER),
            egui::StrokeKind::Inside,
        );
        let grad = egui::Rect::from_min_max(
            rect.min + egui::vec2(0.5, 0.5),
            egui::pos2(rect.right() - 0.5, rect.top() + 118.0),
        );
        painter.rect_filled(
            grad,
            egui::CornerRadius {
                nw: 22,
                ne: 22,
                sw: 0,
                se: 0,
            },
            theme::SURFACE,
        );
        painter.hline(
            grad.x_range().shrink(22.0),
            grad.bottom(),
            egui::Stroke::new(1.0, theme::BORDER),
        );
    }

    fn header(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if let Some(logo) = &self.logo {
                ui.add(
                    egui::Image::new(egui::load::SizedTexture::new(logo.id(), egui::vec2(46.0, 46.0)))
                        .fit_to_exact_size(egui::vec2(46.0, 46.0))
                        .corner_radius(egui::CornerRadius::same(11)),
                );
            }
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.add_space(1.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    ui.label(RichText::new("ex").color(theme::ACCENT).strong().size(20.0));
                    ui.label(RichText::new("/cloud").color(theme::TEXT).strong().size(20.0));
                });
                ui.label(
                    RichText::new(t(
                        "Lightweight SoundCloud player",
                        "Лёгкий плеер SoundCloud",
                    ))
                    .color(theme::MUTED)
                    .size(12.5),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                if ui
                    .add(
                        egui::Button::new(RichText::new("✕").size(15.0).color(theme::MUTED))
                            .fill(egui::Color32::TRANSPARENT)
                            .stroke(egui::Stroke::NONE)
                            .corner_radius(egui::CornerRadius::same(9))
                            .min_size(egui::vec2(28.0, 28.0)),
                    )
                    .on_hover_text(t("Close", "Закрыть"))
                    .clicked()
                {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
        });
    }

    fn body(&mut self, ui: &mut egui::Ui) {
        ui.add_space(18.0);
        match &self.phase {
            Phase::Ready => self.body_ready(ui),
            Phase::Working => self.body_working(ui),
            Phase::Done(dir) => self.body_done(ui, dir.clone()),
            Phase::Failed(err) => self.body_failed(ui, err.clone()),
        }
    }

    fn body_ready(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new(t("Install ex/cloud", "Установка ex/cloud")).strong().size(23.0));
        ui.add_space(3.0);
        ui.label(
            RichText::new(t(
                "Everything stays in a single folder: the app, its config, cache and data.",
                "Всё хранится в одной папке: приложение, конфиг, кеш и данные.",
            ))
            .color(theme::MUTED)
            .size(13.0),
        );

        ui.add_space(16.0);
        ui.label(RichText::new(t("Install location", "Папка установки")).color(theme::MUTED).size(12.0));
        ui.add_space(4.0);
        egui::Frame::NONE
            .fill(theme::PANEL)
            .corner_radius(egui::CornerRadius::same(10))
            .stroke(egui::Stroke::new(1.0, theme::BORDER))
            .inner_margin(egui::Margin::symmetric(12, 9))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let text = match &self.target {
                    Ok(dir) => dir.display().to_string(),
                    Err(err) => err.clone(),
                };
                ui.label(RichText::new(text).size(12.0).color(theme::TEXT));
            });

        ui.add_space(12.0);
        for line in [
            t(
                "· Portable: config, cache and logs live next to the executable",
                "· Портативно: конфиг, кеш и логи лежат рядом с exe",
            ),
            t(
                "· Desktop shortcut “excloud” with the app icon",
                "· Ярлык «excloud» на рабочем столе с иконкой приложения",
            ),
        ] {
            ui.label(RichText::new(line).color(theme::MUTED).size(12.5));
        }

        ui.add_space(18.0);
        ui.horizontal(|ui| {
            let can_install = self.target.is_ok();
            if ui
                .add_enabled(
                    can_install,
                    egui::Button::new(
                        RichText::new(t("Install", "Установить"))
                            .color(egui::Color32::WHITE)
                            .strong()
                            .size(13.5),
                    )
                    .fill(theme::ACCENT)
                    .stroke(egui::Stroke::NONE)
                    .corner_radius(egui::CornerRadius::same(10))
                    .min_size(egui::vec2(132.0, 34.0)),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                self.start_install(ui.ctx());
            }
            ui.add_space(4.0);
            if ui
                .add(
                    egui::Button::new(RichText::new(t("Cancel", "Отмена")).size(13.0).color(theme::TEXT))
                        .fill(theme::PANEL)
                        .stroke(egui::Stroke::new(1.0, theme::BORDER))
                        .corner_radius(egui::CornerRadius::same(10))
                        .min_size(egui::vec2(96.0, 34.0)),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        });
    }

    fn body_working(&self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.label(RichText::new(t("Installing…", "Установка…")).strong().size(21.0));
        ui.add_space(4.0);
        ui.label(
            RichText::new(t(
                "Copying the app and preparing the portable folder.",
                "Копируем приложение и готовим портативную папку.",
            ))
            .color(theme::MUTED)
            .size(13.0),
        );
        ui.add_space(18.0);
        ui.spinner();
    }

    fn body_done(&mut self, ui: &mut egui::Ui, dir: PathBuf) {
        ui.label(RichText::new(t("Ready!", "Готово!")).strong().size(23.0));
        ui.add_space(3.0);
        ui.label(
            RichText::new(t(
                "ex/cloud is installed. A shortcut “excloud” is on your desktop.",
                "ex/cloud установлен. Ярлык «excloud» уже на рабочем столе.",
            ))
            .color(theme::MUTED)
            .size(13.0),
        );
        ui.add_space(12.0);
        egui::Frame::NONE
            .fill(theme::PANEL)
            .corner_radius(egui::CornerRadius::same(10))
            .stroke(egui::Stroke::new(1.0, theme::BORDER))
            .inner_margin(egui::Margin::symmetric(12, 9))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(dir.display().to_string()).size(12.0).color(theme::TEXT));
            });

        ui.add_space(18.0);
        ui.horizontal(|ui| {
            if ui
                .add(
                    egui::Button::new(
                        RichText::new(t("Open excloud", "Открыть excloud"))
                            .color(egui::Color32::WHITE)
                            .strong()
                            .size(13.5),
                    )
                    .fill(theme::ACCENT)
                    .stroke(egui::Stroke::NONE)
                    .corner_radius(egui::CornerRadius::same(10))
                    .min_size(egui::vec2(132.0, 34.0)),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                let _ = Command::new(dir.join("excloud.exe")).current_dir(&dir).spawn();
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ui.add_space(4.0);
            if ui
                .add(
                    egui::Button::new(RichText::new(t("Close", "Закрыть")).size(13.0).color(theme::TEXT))
                        .fill(theme::PANEL)
                        .stroke(egui::Stroke::new(1.0, theme::BORDER))
                        .corner_radius(egui::CornerRadius::same(10))
                        .min_size(egui::vec2(96.0, 34.0)),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        });
    }

    fn body_failed(&mut self, ui: &mut egui::Ui, err: String) {
        ui.label(
            RichText::new(t("Installation failed", "Не удалось установить"))
                .strong()
                .size(21.0)
                .color(theme::ERROR),
        );
        ui.add_space(6.0);
        ui.label(RichText::new(err).color(theme::MUTED).size(12.5));
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            if ui
                .add(
                    egui::Button::new(
                        RichText::new(t("Retry", "Повторить"))
                            .color(egui::Color32::WHITE)
                            .strong()
                            .size(13.5),
                    )
                    .fill(theme::ACCENT)
                    .stroke(egui::Stroke::NONE)
                    .corner_radius(egui::CornerRadius::same(10))
                    .min_size(egui::vec2(132.0, 34.0)),
                )
                .clicked()
            {
                self.start_install(ui.ctx());
            }
            ui.add_space(4.0);
            if ui
                .add(
                    egui::Button::new(RichText::new(t("Close", "Закрыть")).size(13.0).color(theme::TEXT))
                        .fill(theme::PANEL)
                        .stroke(egui::Stroke::new(1.0, theme::BORDER))
                        .corner_radius(egui::CornerRadius::same(10))
                        .min_size(egui::vec2(96.0, 34.0)),
                )
                .clicked()
            {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        });
    }
}

impl eframe::App for SetupApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll();
        self.paint_shell(ui);

        let drag = ui.interact(
            egui::Rect::from_min_size(ui.ctx().content_rect().min, egui::vec2(ui.ctx().content_rect().width(), 96.0)),
            egui::Id::new("setup-drag"),
            egui::Sense::click_and_drag(),
        );
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(26, 22)))
            .show(ui, |ui| {
                self.header(ui);
                self.body(ui);
            });

        if matches!(self.phase, Phase::Working) {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
        }
    }
}

pub fn run_setup() -> eframe::Result<()> {
    let icon = image::load_from_memory(include_bytes!("../assets/icon-256.png"))
        .ok()
        .map(|image| {
            let image = image.to_rgba8();
            egui::IconData {
                rgba: image.as_raw().clone(),
                width: image.width(),
                height: image.height(),
            }
        });
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([560.0, 432.0])
        .with_resizable(false)
        .with_decorations(false)
        .with_transparent(true);
    if let Some(icon) = icon {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "ex/cloud setup",
        options,
        Box::new(|cc| Ok(Box::new(SetupApp::new(cc)))),
    )
}
