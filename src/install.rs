use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver};

use anyhow::{Context, anyhow};
use eframe::egui::{self, RichText};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
    IPersistFile,
};
use windows::Win32::System::Threading::{
    INFINITE, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
};
use windows::Win32::UI::Shell::{
    IShellLinkW, SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify, ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::{
    MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MessageBoxW,
};
use windows::core::{HSTRING, IUnknown, Interface, PCWSTR};

const UNINSTALL_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\excloud";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

use crate::i18n::t;
use crate::ui::theme;

fn install_dir() -> anyhow::Result<PathBuf> {
    // Upgrading must keep the folder that already holds config, cache and the
    // resume state; the registry records it from the first install.
    if let Some(dir) = registered_install_dir() {
        return Ok(dir);
    }
    let local_app_data =
        std::env::var_os("LOCALAPPDATA").ok_or_else(|| anyhow!("LOCALAPPDATA is not set"))?;
    Ok(PathBuf::from(local_app_data).join("excloud"))
}

fn registry_value(name: &str) -> Option<String> {
    let output = hidden("reg")
        .args(["query", UNINSTALL_KEY, "/v", name])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let line = text.lines().find(|line| line.contains(name))?;
    let value = line.split("REG_SZ").nth(1)?.trim();
    (!value.is_empty()).then(|| value.to_string())
}

fn registered_install_dir() -> Option<PathBuf> {
    let dir = PathBuf::from(registry_value("InstallLocation")?);
    dir.is_dir().then_some(dir)
}

fn installed_version() -> Option<String> {
    registry_value("DisplayVersion")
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
    ensure_uninstaller(&dir, &target)?;
    register_uninstall(&dir, &target)?;
    let desktop = directories::UserDirs::new()
        .and_then(|dirs| dirs.desktop_dir().map(Path::to_path_buf))
        .ok_or_else(|| anyhow!("desktop directory not found"))?;
    create_shortcut(&desktop.join("excloud.lnk"), &target, &dir)?;
    refresh_shell_icons();
    let legacy = desktop.join("excloud — SoundCloud player.lnk");
    if legacy.exists() {
        let _ = fs::remove_file(legacy);
    }
    Ok(dir)
}

fn ensure_uninstaller(dir: &Path, target: &Path) -> anyhow::Result<()> {
    let link = dir.join("uninstall.exe");
    if link.exists() {
        fs::remove_file(&link).context("replace uninstaller")?;
    }
    // A hard link keeps the folder at one physical executable and picks up
    // future icon/version updates automatically; copy if the volume refuses.
    if fs::hard_link(target, &link).is_err() {
        fs::copy(target, &link).context("copy uninstaller")?;
    }
    Ok(())
}

/// Explorer caches shell icons per path and can keep showing the bitmap of a
/// previous build after the executable is replaced; nudge it to re-read both
/// the file and the shortcut.
fn refresh_shell_icons() {
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
    let _ = hidden("ie4uinit.exe").arg("-show").spawn().map(|mut c| c.wait());
}

fn hidden(program: &str) -> Command {
    let mut cmd = Command::new(program);
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

fn create_shortcut(shortcut: &Path, target: &Path, workdir: &Path) -> anyhow::Result<()> {
    unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let result = (|| -> windows::core::Result<()> {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None::<&IUnknown>, CLSCTX_ALL)?;
            let target_h = HSTRING::from(target.display().to_string());
            let workdir_h = HSTRING::from(workdir.display().to_string());
            link.SetPath(&target_h)?;
            link.SetWorkingDirectory(&workdir_h)?;
            link.SetIconLocation(&target_h, 0)?;
            link.SetDescription(&HSTRING::from("excloud — lightweight SoundCloud player"))?;
            let file: IPersistFile = link.cast()?;
            file.Save(&HSTRING::from(shortcut.display().to_string()), true)?;
            Ok(())
        })();
        if com {
            CoUninitialize();
        }
        result.context("create desktop shortcut")?;
    }
    Ok(())
}

fn register_uninstall(dir: &Path, target: &Path) -> anyhow::Result<()> {
    let uninstaller = dir.join("uninstall.exe");
    let icon = format!("{},0", target.display());
    let command = format!("\"{}\"", uninstaller.display());
    let quiet = format!("\"{}\" /yes", uninstaller.display());
    let size_kb = (fs::metadata(target).map(|meta| meta.len()).unwrap_or(0)
        + dir_size(&dir.join("cache")))
        / 1024;
    let values = [
        ("DisplayName", "ex/cloud".to_string()),
        ("DisplayVersion", env!("CARGO_PKG_VERSION").to_string()),
        ("Publisher", "mayripia".to_string()),
        ("URLInfoAbout", "https://github.com/mayripia/excloud".to_string()),
        ("DisplayIcon", icon),
        ("InstallLocation", dir.display().to_string()),
        ("UninstallString", command),
        ("QuietUninstallString", quiet),
    ];
    for (name, value) in values {
        let status = hidden("reg")
            .args(["add", UNINSTALL_KEY, "/v", name, "/t", "REG_SZ", "/d", &value, "/f"])
            .status()
            .with_context(|| format!("register uninstall value {name}"))?;
        if !status.success() {
            return Err(anyhow!("could not register uninstall value {name}"));
        }
    }
    let size = size_kb.to_string();
    for (name, value) in [("NoModify", "1"), ("NoRepair", "1"), ("EstimatedSize", &size)] {
        let status = hidden("reg")
            .args(["add", UNINSTALL_KEY, "/v", name, "/t", "REG_DWORD", "/d", value, "/f"])
            .status()
            .with_context(|| format!("register uninstall value {name}"))?;
        if !status.success() {
            return Err(anyhow!("could not register uninstall value {name}"));
        }
    }
    Ok(())
}

fn dir_size(path: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| match entry.file_type() {
            Ok(kind) if kind.is_dir() => dir_size(&entry.path()),
            Ok(kind) if kind.is_file() => entry.metadata().map(|meta| meta.len()).unwrap_or(0),
            _ => 0,
        })
        .sum()
}

fn remove_registry_key() {
    let _ = hidden("reg").args(["delete", UNINSTALL_KEY, "/f"]).status();
}

pub fn uninstall_mode() -> bool {
    if std::env::args().any(|arg| arg == "--uninstall") {
        return true;
    }
    if has_explicit_mode() {
        return false;
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.file_stem().map(|stem| stem.to_string_lossy().to_lowercase()))
        .is_some_and(|stem| stem.contains("uninstall"))
}

pub fn update_mode() -> bool {
    std::env::args().any(|arg| arg == "--update")
}

/// Flags always describe what to do; only a bare double-click falls back to
/// the setup/uninstall filename heuristics.
fn has_explicit_mode() -> bool {
    ["--install", "--update", "--setup", "--uninstall", "--yes", "--selftest"]
        .iter()
        .any(|flag| std::env::args().any(|arg| arg == *flag))
}

fn arg_value(flag: &str) -> Option<String> {
    let mut args = std::env::args();
    while let Some(arg) = args.next() {
        if arg == flag {
            return args.next();
        }
    }
    None
}

/// Silent in-place upgrade started by the app: wait for the old process to
/// release its image, install over the same folder and start the new build.
/// Config, cache and the saved session stay where they are.
pub fn run_update() -> eframe::Result<()> {
    if let Some(pid) = arg_value("--from-pid").and_then(|value| value.parse::<u32>().ok()) {
        wait_for_process(pid);
    }
    match run() {
        Ok(dir) => {
            let _ = Command::new(dir.join("excloud.exe")).spawn();
        }
        Err(err) => report_error(&err),
    }
    Ok(())
}

fn wait_for_process(pid: u32) {
    use windows::Win32::Foundation::CloseHandle;
    unsafe {
        if let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            let _ = WaitForSingleObject(handle, INFINITE);
            let _ = CloseHandle(handle);
        }
    }
}

pub fn run_uninstall() -> eframe::Result<()> {
    if std::env::args().any(|arg| arg == "--yes") {
        match uninstall_current() {
            Ok(dir) => schedule_self_delete(&pending_deletes(&dir)),
            Err(err) => {
                eprintln!("uninstall failed: {err:#}");
                std::process::exit(1);
            }
        }
        return Ok(());
    }
    run_uninstall_window()
}

fn uninstall_current() -> anyhow::Result<PathBuf> {
    let exe = std::env::current_exe().context("current exe")?;
    let dir = exe
        .parent()
        .ok_or_else(|| anyhow!("install folder not found"))?
        .to_path_buf();
    if let Some(desktop) =
        directories::UserDirs::new().and_then(|dirs| dirs.desktop_dir().map(Path::to_path_buf))
    {
        for name in ["excloud.lnk", "excloud — SoundCloud player.lnk"] {
            let shortcut = desktop.join(name);
            if shortcut.exists() {
                let _ = fs::remove_file(shortcut);
            }
        }
    }
    remove_registry_key();
    let _ = fs::remove_dir_all(dir.join("cache"));
    let _ = fs::remove_dir_all(dir.join("data").join("logs"));
    Ok(dir)
}

fn pending_deletes(dir: &Path) -> Vec<PathBuf> {
    ["excloud.exe", "uninstall.exe"]
        .into_iter()
        .map(|name| dir.join(name))
        .filter(|path| path.exists())
        .collect()
}

fn schedule_self_delete(paths: &[PathBuf]) {
    if paths.is_empty() {
        return;
    }
    // The image file cannot be removed while this process is alive, so a
    // detached hidden shell deletes the executables after a short pause.
    let mut script = String::from("ping -n 3 127.0.0.1 >nul");
    for _ in 0..3 {
        for path in paths {
            script.push_str(&format!(" & del /f /q \"{}\"", path.display()));
        }
        script.push_str(" & ping -n 2 127.0.0.1 >nul");
    }
    // raw_arg: the script carries its own quotes, which cmd would otherwise
    // receive backslash-escaped by the default Windows argument encoder.
    let _ = hidden("cmd").raw_arg(format!("/C {script}")).spawn();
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
    if has_explicit_mode() {
        return false;
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.file_stem().map(|stem| stem.to_string_lossy().to_lowercase()))
        .is_some_and(|stem| stem.contains("setup"))
}

fn load_logo(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let image = image::load_from_memory(include_bytes!("../assets/icon-256.png"))
        .ok()?
        .to_rgba8();
    let pixels = image
        .pixels()
        .map(|p| egui::Color32::from_rgba_unmultiplied(p[0], p[1], p[2], p[3]))
        .collect();
    Some(ctx.load_texture(
        "setup-logo",
        egui::ColorImage::new(
            [image.width() as usize, image.height() as usize],
            pixels,
        ),
        egui::TextureOptions::LINEAR,
    ))
}

fn paint_shell(ui: &egui::Ui) {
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

fn shell_header(ui: &mut egui::Ui, logo: &Option<egui::TextureHandle>, subtitle: &str) -> bool {
    let mut close = false;
    ui.horizontal(|ui| {
        if let Some(logo) = logo {
            // The plate artwork already carries its rounded corners and
            // transparency; an extra radius here clipped them into fringes.
            ui.add(
                egui::Image::new(egui::load::SizedTexture::new(logo.id(), egui::vec2(52.0, 52.0)))
                    .fit_to_exact_size(egui::vec2(52.0, 52.0)),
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
            ui.label(RichText::new(subtitle).color(theme::MUTED).size(12.5));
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
                close = true;
            }
        });
    });
    close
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
    upgrading: bool,
    styled: bool,
    region_for: Option<egui::Vec2>,
}

impl SetupApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::apply(&cc.egui_ctx);
        crate::i18n::set(crate::i18n::resolve(crate::i18n::Language::Auto));
        let logo = load_logo(&cc.egui_ctx);
        let upgrading = installed_version().is_some_and(|v| v != env!("CARGO_PKG_VERSION"));
        Self {
            phase: Phase::Ready,
            rx: None,
            target: install_dir().map_err(|err| format!("{err:#}")),
            logo,
            upgrading,
            styled: false,
            region_for: None,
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
        let (heading, blurb, action) = if self.upgrading {
            (
                t("Update ex/cloud", "Обновление ex/cloud"),
                t(
                    "The new build replaces the app in place; settings, cache and the saved session stay as they are.",
                    "Новая версия заменит приложение на месте; настройки, кеш и сессия сохранятся.",
                ),
                t("Update", "Обновить"),
            )
        } else {
            (
                t("Install ex/cloud", "Установка ex/cloud"),
                t(
                    "Everything stays in a single folder: the app, its config, cache and data.",
                    "Всё хранится в одной папке: приложение, конфиг, кеш и данные.",
                ),
                t("Install", "Установить"),
            )
        };
        ui.label(RichText::new(heading).strong().size(23.0));
        ui.add_space(3.0);
        ui.label(RichText::new(blurb).color(theme::MUTED).size(13.0));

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
            t(
                "· uninstall.exe here and an entry in Windows Installed apps",
                "· uninstall.exe в папке и запись в «Установленных приложениях» Windows",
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
                        RichText::new(action)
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
        let label = if self.upgrading {
            t("Updating…", "Обновление…")
        } else {
            t("Installing…", "Установка…")
        };
        ui.label(RichText::new(label).strong().size(21.0));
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
        let blurb = if self.upgrading {
            t(
                "ex/cloud has been updated in place. Settings, cache and the session are untouched.",
                "ex/cloud обновлён на месте. Настройки, кеш и сессия не затронуты.",
            )
        } else {
            t(
                "ex/cloud is installed. A shortcut “excloud” is on your desktop.",
                "ex/cloud установлен. Ярлык «excloud» уже на рабочем столе.",
            )
        };
        ui.label(RichText::new(blurb).color(theme::MUTED).size(13.0));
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
        if !self.styled {
            self.styled = true;
            style_shell_window("ex/cloud setup");
        }
        self.poll();
        paint_shell(ui);

        let drag = ui.interact(
            egui::Rect::from_min_size(ui.ctx().content_rect().min, egui::vec2(ui.ctx().content_rect().width(), 96.0)),
            egui::Id::new("setup-drag"),
            egui::Sense::click_and_drag(),
        );
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }

        let subtitle = t("Lightweight SoundCloud player", "Лёгкий плеер SoundCloud");
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(26, 22)))
            .show(ui, |ui| {
                if shell_header(ui, &self.logo, &subtitle) {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
                self.body(ui);
            });

        if matches!(self.phase, Phase::Working) {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
        }
        let size = ui.ctx().content_rect().size();
        if self.region_for != Some(size) {
            clip_shell_border("ex/cloud setup");
            self.region_for = Some(size);
        }
    }
}

enum UninstallPhase {
    Ready,
    Working,
    Done,
    Failed(String),
}

struct UninstallApp {
    phase: UninstallPhase,
    rx: Option<Receiver<Result<PathBuf, String>>>,
    dir: PathBuf,
    logo: Option<egui::TextureHandle>,
    armed: bool,
    pending: Vec<PathBuf>,
    styled: bool,
    region_for: Option<egui::Vec2>,
}

impl UninstallApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::apply(&cc.egui_ctx);
        crate::i18n::set(crate::i18n::resolve(crate::i18n::Language::Auto));
        let dir = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(Path::to_path_buf))
            .unwrap_or_default();
        Self {
            phase: UninstallPhase::Ready,
            rx: None,
            dir,
            logo: load_logo(&cc.egui_ctx),
            armed: false,
            pending: Vec::new(),
            styled: false,
            region_for: None,
        }
    }

    fn start_uninstall(&mut self, ctx: &egui::Context) {
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.phase = UninstallPhase::Working;
        self.armed = true;
        self.pending = pending_deletes(&self.dir);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = uninstall_current().map_err(|err| format!("{err:#}"));
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }

    fn poll(&mut self) {
        let Some(rx) = &self.rx else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok(_)) => {
                self.phase = UninstallPhase::Done;
                self.rx = None;
            }
            Ok(Err(err)) => {
                self.phase = UninstallPhase::Failed(err);
                self.rx = None;
                self.armed = false;
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => {
                self.phase = UninstallPhase::Failed("uninstaller thread stopped".into());
                self.rx = None;
                self.armed = false;
            }
        }
    }

    fn finish(&mut self) {
        if self.armed && !self.pending.is_empty() {
            schedule_self_delete(&self.pending);
            self.pending.clear();
        }
    }

    fn request_close(&mut self, ctx: &egui::Context) {
        self.finish();
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn body(&mut self, ui: &mut egui::Ui) {
        ui.add_space(18.0);
        match &self.phase {
            UninstallPhase::Ready => self.body_ready(ui),
            UninstallPhase::Working => self.body_working(ui),
            UninstallPhase::Done => self.body_done(ui),
            UninstallPhase::Failed(err) => self.body_failed(ui, err.clone()),
        }
    }

    fn path_box(ui: &mut egui::Ui, path: &Path) {
        egui::Frame::NONE
            .fill(theme::PANEL)
            .corner_radius(egui::CornerRadius::same(10))
            .stroke(egui::Stroke::new(1.0, theme::BORDER))
            .inner_margin(egui::Margin::symmetric(12, 9))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(path.display().to_string()).size(12.0).color(theme::TEXT));
            });
    }

    fn body_ready(&mut self, ui: &mut egui::Ui) {
        ui.label(
            RichText::new(t("Uninstall ex/cloud?", "Удалить ex/cloud?"))
                .strong()
                .size(23.0),
        );
        ui.add_space(3.0);
        ui.label(
            RichText::new(t(
                "The app, its cache and shortcuts will be removed from this PC. Settings stay in the config folder.",
                "Приложение, кеш и ярлыки будут удалены с этого компьютера. Настройки останутся в папке config.",
            ))
            .color(theme::MUTED)
            .size(13.0),
        );

        ui.add_space(16.0);
        ui.label(RichText::new(t("Install folder", "Папка установки")).color(theme::MUTED).size(12.0));
        ui.add_space(4.0);
        Self::path_box(ui, &self.dir);

        ui.add_space(12.0);
        for line in [
            t(
                "· Removed: executable, cache, logs, desktop shortcut",
                "· Удаляются: exe, кеш, логи, ярлык на рабочем столе",
            ),
            t(
                "· Removed: entry in Windows Installed apps",
                "· Удаляется: запись в «Установленных приложениях» Windows",
            ),
            t(
                "· Kept: config with settings and the account session",
                "· Сохраняются: конфиг с настройками и сессией аккаунта",
            ),
        ] {
            ui.label(RichText::new(line).color(theme::MUTED).size(12.5));
        }

        ui.add_space(18.0);
        ui.horizontal(|ui| {
            if ui
                .add(
                    egui::Button::new(
                        RichText::new(t("Uninstall", "Удалить"))
                            .color(egui::Color32::WHITE)
                            .strong()
                            .size(13.5),
                    )
                    .fill(theme::ERROR)
                    .stroke(egui::Stroke::NONE)
                    .corner_radius(egui::CornerRadius::same(10))
                    .min_size(egui::vec2(132.0, 34.0)),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                self.start_uninstall(ui.ctx());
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
        ui.label(RichText::new(t("Removing…", "Удаление…")).strong().size(21.0));
        ui.add_space(4.0);
        ui.label(
            RichText::new(t(
                "Deleting the executable, cache and shortcuts.",
                "Удаляем приложение, кеш и ярлыки.",
            ))
            .color(theme::MUTED)
            .size(13.0),
        );
        ui.add_space(18.0);
        ui.spinner();
    }

    fn body_done(&mut self, ui: &mut egui::Ui) {
        ui.label(
            RichText::new(t("ex/cloud has been removed", "ex/cloud удалён"))
                .strong()
                .size(23.0),
        );
        ui.add_space(3.0);
        ui.label(
            RichText::new(t(
                "Settings and the account session were kept. Delete the folder by hand if you want them gone too.",
                "Настройки и сессия аккаунта сохранены. Удалите папку вручную, если они вам больше не нужны.",
            ))
            .color(theme::MUTED)
            .size(13.0),
        );
        ui.add_space(16.0);
        Self::path_box(ui, &self.dir);

        ui.add_space(18.0);
        if ui
            .add(
                egui::Button::new(
                    RichText::new(t("Close", "Закрыть"))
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
            self.request_close(ui.ctx());
        }
    }

    fn body_failed(&mut self, ui: &mut egui::Ui, err: String) {
        ui.label(
            RichText::new(t("Could not uninstall", "Не удалось удалить"))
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
                self.start_uninstall(ui.ctx());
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
                self.request_close(ui.ctx());
            }
        });
    }
}

impl eframe::App for UninstallApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if !self.styled {
            self.styled = true;
            style_shell_window("ex/cloud uninstaller");
        }
        self.poll();
        paint_shell(ui);

        let drag = ui.interact(
            egui::Rect::from_min_size(
                ui.ctx().content_rect().min,
                egui::vec2(ui.ctx().content_rect().width(), 96.0),
            ),
            egui::Id::new("uninstall-drag"),
            egui::Sense::click_and_drag(),
        );
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }

        let subtitle = t("Uninstall ex/cloud", "Удаление ex/cloud");
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(26, 22)))
            .show(ui, |ui| {
                if shell_header(ui, &self.logo, &subtitle) {
                    self.request_close(ui.ctx());
                }
                self.body(ui);
            });

        if matches!(self.phase, UninstallPhase::Working) {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
        }
        let size = ui.ctx().content_rect().size();
        if self.region_for != Some(size) {
            clip_shell_border("ex/cloud uninstaller");
            self.region_for = Some(size);
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.finish();
    }
}

/// Setup and uninstall windows get the player's frame treatment: DWM hairline
/// recoloured to the panel tone, square DWM corners dropped and the outer
/// pixel clipped away so only the egui shell's rounded corners remain.
fn style_shell_window(title: &str) {
    let title = wide(title);
    let title = PCWSTR(title.as_ptr());
    crate::win::native::apply_window_style_for(title);
    crate::win::native::set_window_icons_for(title);
}

fn clip_shell_border(title: &str) {
    let title = wide(title);
    crate::win::native::clip_window_border_for(PCWSTR(title.as_ptr()), 1, false);
}

fn window_icon() -> Option<egui::IconData> {
    let image = image::load_from_memory(include_bytes!("../assets/icon-taskbar.png"))
        .ok()?
        .to_rgba8();
    Some(egui::IconData {
        rgba: image.as_raw().clone(),
        width: image.width(),
        height: image.height(),
    })
}

pub fn run_setup() -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([560.0, 432.0])
        .with_resizable(false)
        .with_decorations(false)
        .with_transparent(true);
    if let Some(icon) = window_icon() {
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

fn run_uninstall_window() -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([560.0, 432.0])
        .with_resizable(false)
        .with_decorations(false)
        .with_transparent(true);
    if let Some(icon) = window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "ex/cloud uninstaller",
        options,
        Box::new(|cc| Ok(Box::new(UninstallApp::new(cc)))),
    )
}
