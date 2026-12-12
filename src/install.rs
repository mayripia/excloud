use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, anyhow};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::WindowsAndMessaging::{
    MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MessageBoxW,
};
use windows::core::PCWSTR;

pub fn run() -> anyhow::Result<PathBuf> {
    let exe = std::env::current_exe().context("current exe")?;
    let local = unsafe { GetLocalTime() };
    let date = format!("{:04}-{:02}-{:02}", local.wYear, local.wMonth, local.wDay);
    let local_app_data =
        std::env::var_os("LOCALAPPDATA").ok_or_else(|| anyhow!("LOCALAPPDATA is not set"))?;
    let dir = PathBuf::from(local_app_data).join("excloud").join(&date);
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
    let shortcut = desktop.join("excloud — SoundCloud player.lnk");
    create_shortcut(&shortcut, &target, &dir)?;
    Ok(dir)
}

fn create_shortcut(shortcut: &Path, target: &Path, workdir: &Path) -> anyhow::Result<()> {
    let script = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.WorkingDirectory='{}';$s.IconLocation='{},0';$s.Save()",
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
        "ex/cloud установлен в папку:\n{}\n\nНа рабочем столе создан ярлык «excloud — SoundCloud player».",
        dir.display()
    );
    message_box(&message, MB_ICONINFORMATION);
}

pub fn report_error(err: &anyhow::Error) {
    let message = format!("Не удалось установить ex/cloud:\n{err:#}");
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
