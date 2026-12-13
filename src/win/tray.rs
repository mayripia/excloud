use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{LazyLock, Mutex};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GetCursorPos, GetMessageW, GetWindowLongPtrW, LoadImageW,
    MF_SEPARATOR, MF_STRING, PostMessageW, PostQuitMessage, RegisterClassW, SetForegroundWindow,
    SetWindowLongPtrW, TrackPopupMenu, TranslateMessage, GWL_EXSTYLE, IMAGE_ICON,
    LR_DEFAULTSIZE, LR_LOADFROMFILE, MSG, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, WM_APP, WM_CONTEXTMENU, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NULL,
    WM_RBUTTONUP, WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};

pub const WM_TRAY: u32 = WM_APP + 17;
const MENU_OPEN: usize = 1;
const MENU_QUIT: usize = 2;
const TRAY_UID: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Open,
    Quit,
}

static SENDER: LazyLock<Mutex<Option<Sender<Command>>>> = LazyLock::new(|| Mutex::new(None));

/// Puts a notification-area icon into the taskbar. The icon lives on its own
/// thread with a hidden message window; left click asks the app to restore and
/// the right-click menu offers Open/Quit.
pub fn spawn() -> Receiver<Command> {
    let (tx, rx) = mpsc::channel();
    *SENDER.lock().unwrap() = Some(tx);
    std::thread::Builder::new()
        .name("tray".into())
        .spawn(run)
        .ok();
    rx
}

fn run() {
    unsafe {
        let Ok(instance) = GetModuleHandleW(None) else {
            return;
        };
        let class_name = w!("excloud-tray-window");
        let wnd_class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassW(&wnd_class);
        let Ok(hwnd) = CreateWindowExW(
            windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE(0),
            class_name,
            w!("ex/cloud tray"),
            windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        ) else {
            return;
        };

        // A layered window can never be shown from the tray, so strip the
        // click-through/alpha styles a previous hide left behind.
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let ex = ex & !(WS_EX_TOOLWINDOW.0 | WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex as isize);

        let mut data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_UID,
            uFlags: windows::Win32::UI::Shell::NOTIFY_ICON_DATA_FLAGS(
                NIF_MESSAGE.0 | NIF_ICON.0 | NIF_TIP.0,
            ),
            uCallbackMessage: WM_TRAY,
            ..Default::default()
        };
        if let Some(icon) = load_icon() {
            data.hIcon = icon;
        }
        set_tip(&mut data, crate::i18n::t("ex/cloud", "ex/cloud"));
        let _ = Shell_NotifyIconW(NIM_ADD, &data);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
            if msg.message == windows::Win32::UI::WindowsAndMessaging::WM_QUIT {
                break;
            }
        }

        let _ = Shell_NotifyIconW(NIM_DELETE, &data);
        let _ = DestroyWindow(hwnd);
    }
}

fn set_tip(data: &mut NOTIFYICONDATAW, text: &str) {
    let mut units: Vec<u16> = text.encode_utf16().take(127).collect();
    units.push(0);
    for (slot, unit) in data.szTip.iter_mut().zip(units) {
        *slot = unit;
    }
}

fn load_icon() -> Option<windows::Win32::UI::WindowsAndMessaging::HICON> {
    use std::os::windows::ffi::OsStrExt;
    let file = std::env::temp_dir().join(format!("excloud-tray-{}.ico", std::process::id()));
    std::fs::write(&file, include_bytes!("../../assets/icon.ico")).ok()?;
    let wide: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
    let icon = unsafe {
        LoadImageW(
            None,
            PCWSTR(wide.as_ptr()),
            IMAGE_ICON,
            32,
            32,
            LR_LOADFROMFILE | LR_DEFAULTSIZE,
        )
    }
    .ok()
    .map(|handle| windows::Win32::UI::WindowsAndMessaging::HICON(handle.0));
    let _ = std::fs::remove_file(&file);
    icon
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_TRAY => {
                let event = lparam.0 as u32;
                match event {
                    WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
                        send(Command::Open);
                        crate::win::native::wake_window();
                    }
                    WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd),
                    _ => {}
                }
                LRESULT(0)
            }
            windows::Win32::UI::WindowsAndMessaging::WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

unsafe fn show_menu(hwnd: HWND) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };
        let open = crate::i18n::t("Open ex/cloud", "Открыть ex/cloud");
        let quit = crate::i18n::t("Quit", "Выход");
        let open: Vec<u16> = open.encode_utf16().chain([0]).collect();
        let quit: Vec<u16> = quit.encode_utf16().chain([0]).collect();
        let _ = AppendMenuW(menu, MF_STRING, MENU_OPEN, PCWSTR(open.as_ptr()));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, MENU_QUIT, PCWSTR(quit.as_ptr()));
        let mut point = POINT::default();
        let _ = GetCursorPos(&mut point);
        // Without the foreground round-trip the menu stays on screen after a
        // click outside it, which is the classic NotifyIcon pitfall.
        let _ = SetForegroundWindow(hwnd);
        let chosen = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            point.x,
            point.y,
            Some(0),
            hwnd,
            None,
        );
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        match chosen.0 as usize {
            MENU_OPEN => {
                send(Command::Open);
                crate::win::native::wake_window();
            }
            MENU_QUIT => {
                send(Command::Quit);
                crate::win::native::wake_window();
            }
            _ => {}
        }
    }
}

fn send(command: Command) {
    if let Some(tx) = SENDER.lock().unwrap().as_ref() {
        let _ = tx.send(command);
    }
}
