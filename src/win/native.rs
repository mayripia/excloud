use std::ffi::c_void;

use windows::core::{s, w, PCWSTR};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWINDOWATTRIBUTE, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{CreateRectRgn, SetWindowRgn};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetClientRect, IsZoomed, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, ShowWindow,
};

const DWMWA_BORDER_COLOR: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(34);
// This build ignores DWMWA_COLOR_NONE and always paints a 1px hairline around
// the window; SetWindowRgn is the only thing that clips it away.
const DWMWA_BORDER_LIGHT: u32 = 0x00FB_F7F6;

#[repr(C)]
struct Margins {
    left: i32,
    right: i32,
    top: i32,
    bottom: i32,
}

unsafe fn extend_frame(hwnd: HWND) -> bool {
    unsafe {
        let Ok(dwmapi) = LoadLibraryW(w!("dwmapi.dll")) else {
            return false;
        };
        let Some(proc) = GetProcAddress(dwmapi, s!("DwmExtendFrameIntoClientArea")) else {
            return false;
        };
        let extend: unsafe extern "system" fn(HWND, *const Margins) -> i32 =
            unsafe { std::mem::transmute(proc) };
        let margins = Margins {
            left: -1,
            right: -1,
            top: -1,
            bottom: -1,
        };
        unsafe { extend(hwnd, &margins) == 0 }
    }
}

pub fn apply_window_style() -> bool {
    apply_window_style_for(w!("ex/cloud"))
}

/// Same frame treatment as the main window, for the setup/uninstaller windows.
pub fn apply_window_style_for(title: PCWSTR) -> bool {
    unsafe {
        let Ok(hwnd) = FindWindowW(PCWSTR::null(), title) else {
            return false;
        };
        let round = DWMWCP_DONOTROUND;
        let rounded = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &round as *const _ as *const c_void,
            std::mem::size_of::<i32>() as u32,
        )
        .is_ok();
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &DWMWA_BORDER_LIGHT as *const _ as *const c_void,
            4,
        );
        let _ = extend_frame(hwnd);
        rounded
    }
}

fn app_window() -> Option<HWND> {
    unsafe { FindWindowW(PCWSTR::null(), w!("ex/cloud")).ok() }
}

/// The DWM paints a 1px hairline around every top-level window and this build
/// ignores DWMWA_COLOR_NONE, so a rectangular region inset by one pixel is the
/// only way to cut it off. The region stays rectangular on purpose: the rounded
/// corners come from the background texture's alpha, and a rounded region would
/// rasterize them into hard steps.
pub fn clip_window_border(inset: i32, maximized: bool) {
    clip_window_border_for(w!("ex/cloud"), inset, maximized);
}

/// Cuts the DWM hairline for any app window, not just the player.
pub fn clip_window_border_for(title: PCWSTR, inset: i32, maximized: bool) {
    let hwnd = unsafe { FindWindowW(PCWSTR::null(), title).ok() };
    let Some(hwnd) = hwnd else {
        return;
    };
    unsafe {
        if maximized {
            let _ = SetWindowRgn(hwnd, None, true);
            return;
        }
        let mut rect = RECT::default();
        if GetClientRect(hwnd, &mut rect).is_err() {
            return;
        }
        if rect.right <= inset * 2 || rect.bottom <= inset * 2 {
            return;
        }
        let rgn = CreateRectRgn(inset, inset, rect.right - inset, rect.bottom - inset);
        if !rgn.is_invalid() {
            let _ = SetWindowRgn(hwnd, Some(rgn), true);
        }
    }
}

pub fn is_maximized() -> bool {
    app_window().is_some_and(|hwnd| unsafe { IsZoomed(hwnd).as_bool() })
}

pub fn toggle_maximize() -> bool {
    let Some(hwnd) = app_window() else {
        return false;
    };
    unsafe {
        // A leftover inset region clips the window to its restored size while
        // the OS animates it to fullscreen, which looks like the app jumping
        // into a corner and lagging. Drop the region before the transition.
        let _ = SetWindowRgn(hwnd, None, true);
        if IsZoomed(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        } else {
            let _ = ShowWindow(hwnd, SW_MAXIMIZE);
        }
    }
    true
}

pub fn minimize() -> bool {
    let Some(hwnd) = app_window() else {
        return false;
    };
    unsafe {
        let _ = ShowWindow(hwnd, SW_MINIMIZE);
    }
    true
}

/// Ends the process without running CRT/loader teardown. Closing via the
/// window button used to block inside ExitProcess while the audio/GL threads
/// were still unwinding; the caller saves configuration beforehand.
pub fn terminate_now() -> bool {
    use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
    unsafe { TerminateProcess(GetCurrentProcess(), 0).is_ok() }
}

/// winit hands the window one bitmap for both the big and small icon and lets
/// Windows scale it down, which left the taskbar icon soft and smaller-looking
/// than its neighbours. Loading the matching sizes straight from the embedded
/// ICO keeps the 16/24/32 px renditions crisp.
pub fn set_window_icons() {
    set_window_icons_for(w!("ex/cloud"));
}

/// Loads the ICO-sized renditions for a window title; also used by the
/// setup/uninstaller windows so their taskbar button is not downscaled.
pub fn set_window_icons_for(title: PCWSTR) {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_LOADFROMFILE, LoadImageW,
        SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON, SendMessageW, WM_SETICON,
    };
    let hwnd = unsafe { FindWindowW(PCWSTR::null(), title).ok() };
    let Some(hwnd) = hwnd else {
        return;
    };
    let file = std::env::temp_dir().join(format!("excloud-icon-{}.ico", std::process::id()));
    if std::fs::write(&file, include_bytes!("../../assets/icon.ico")).is_err() {
        return;
    }
    let wide: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
    unsafe {
        let small_w = GetSystemMetrics(SM_CXSMICON);
        let small_h = GetSystemMetrics(SM_CYSMICON);
        let big_w = GetSystemMetrics(SM_CXICON);
        let big_h = GetSystemMetrics(SM_CYICON);
        if let Ok(icon) = LoadImageW(
            None,
            PCWSTR(wide.as_ptr()),
            IMAGE_ICON,
            small_w,
            small_h,
            LR_LOADFROMFILE,
        ) {
            SendMessageW(
                hwnd,
                WM_SETICON,
                Some(WPARAM(ICON_SMALL as usize)),
                Some(LPARAM(icon.0 as isize)),
            );
        }
        if let Ok(icon) = LoadImageW(
            None,
            PCWSTR(wide.as_ptr()),
            IMAGE_ICON,
            big_w,
            big_h,
            LR_LOADFROMFILE,
        ) {
            SendMessageW(
                hwnd,
                WM_SETICON,
                Some(WPARAM(ICON_BIG as usize)),
                Some(LPARAM(icon.0 as isize)),
            );
        }
    }
    let _ = std::fs::remove_file(&file);
}

/// Wakes the winit event loop from another thread. Posting WM_PAINT makes
/// winit emit a RedrawRequested event, so the app processes queued hotkey
/// actions even when the window sits in the background.
pub fn wake_window() {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_PAINT};
    unsafe {
        let Ok(hwnd) = FindWindowW(None, w!("ex/cloud")) else {
            return;
        };
        let _ = PostMessageW(Some(hwnd), WM_PAINT, WPARAM(0), LPARAM(0));
    }
}

fn ex_style(hwnd: HWND) -> isize {
    use windows::Win32::UI::WindowsAndMessaging::{GWL_EXSTYLE, GetWindowLongPtrW};
    unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) }
}

fn set_ex_style(hwnd: HWND, style: isize) {
    use windows::Win32::UI::WindowsAndMessaging::{GWL_EXSTYLE, SetWindowLongPtrW};
    unsafe {
        let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style);
    }
}

/// Constant-alpha fade for the whole window. The layered style is enabled on
/// first use; the swapchain keeps painting normally underneath.
pub fn set_window_alpha(alpha: u8) {
    use windows::Win32::UI::WindowsAndMessaging::{
        LWA_ALPHA, SetLayeredWindowAttributes, WS_EX_LAYERED,
    };
    let Some(hwnd) = app_window() else {
        return;
    };
    unsafe {
        let style = ex_style(hwnd);
        if style & WS_EX_LAYERED.0 as isize == 0 {
            set_ex_style(hwnd, style | WS_EX_LAYERED.0 as isize);
        }
        let _ = SetLayeredWindowAttributes(hwnd, windows::Win32::Foundation::COLORREF(0), alpha, LWA_ALPHA);
    }
}

/// Hides the window into the notification area without telling winit, so the
/// event loop keeps servicing repaints (audio, hotkeys and end-of-track keep
/// working). Drops it from the taskbar and Alt+Tab and makes it click-through.
pub fn enter_tray() {
    use windows::Win32::UI::WindowsAndMessaging::{
        SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
        SetLayeredWindowAttributes, SetWindowPos, WS_EX_APPWINDOW, WS_EX_LAYERED,
        WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    };
    let Some(hwnd) = app_window() else {
        return;
    };
    unsafe {
        let style = ex_style(hwnd);
        set_ex_style(
            hwnd,
            (style
                | WS_EX_LAYERED.0 as isize
                | WS_EX_TOOLWINDOW.0 as isize
                | WS_EX_TRANSPARENT.0 as isize)
                & !(WS_EX_APPWINDOW.0 as isize),
        );
        let _ = SetLayeredWindowAttributes(hwnd, windows::Win32::Foundation::COLORREF(0), 0, windows::Win32::UI::WindowsAndMessaging::LWA_ALPHA);
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED | SWP_NOACTIVATE,
        );
    }
}

/// Undoes `enter_tray` and brings the window back. The caller fades it in by
/// starting from alpha 0.
pub fn leave_tray() {
    use windows::Win32::UI::WindowsAndMessaging::{
        SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
        SetLayeredWindowAttributes, SetWindowPos, ShowWindow, WS_EX_APPWINDOW,
        WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, SW_SHOW,
    };
    let Some(hwnd) = app_window() else {
        return;
    };
    unsafe {
        let style = ex_style(hwnd);
        set_ex_style(
            hwnd,
            (style & !(WS_EX_TOOLWINDOW.0 as isize | WS_EX_TRANSPARENT.0 as isize))
                | WS_EX_APPWINDOW.0 as isize,
        );
        let _ = SetLayeredWindowAttributes(hwnd, windows::Win32::Foundation::COLORREF(0), 255, windows::Win32::UI::WindowsAndMessaging::LWA_ALPHA);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED | SWP_NOACTIVATE,
        );
        let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(hwnd);
    }
}

const AUTOSTART_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const AUTOSTART_VALUE: &str = "ex-cloud";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn autostart_enabled() -> bool {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("reg")
        .args(["query", AUTOSTART_KEY, "/v", AUTOSTART_VALUE])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|out| out.status.success())
        .unwrap_or(false)
}

pub fn set_autostart(enabled: bool) -> bool {
    use std::os::windows::process::CommandExt;
    let mut cmd = std::process::Command::new("reg");
    if enabled {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        cmd.args(["add", AUTOSTART_KEY, "/v", AUTOSTART_VALUE, "/t", "REG_SZ"])
            .arg("/d")
            .arg(format!("\"{}\"", exe.display()))
            .arg("/f");
    } else {
        cmd.args(["delete", AUTOSTART_KEY, "/v", AUTOSTART_VALUE, "/f"]);
    }
    cmd.creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|out| out.status.success())
        .unwrap_or(false)
}

/// Opens the URL with the user's default browser / registered handler.
pub fn open_url(url: &str) {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let op = windows::core::HSTRING::from("open");
    let file = windows::core::HSTRING::from(url);
    unsafe {
        ShellExecuteW(None, &op, &file, None, None, SW_SHOWNORMAL);
    }
}
