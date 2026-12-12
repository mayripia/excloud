use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{LazyLock, Mutex};

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, KBDLLHOOKSTRUCT, MSG, SetWindowsHookExW, WH_KEYBOARD_LL,
    WM_HOTKEY, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

use crate::config::HotkeyBinding;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Stop,
    Next,
    Prev,
    Toggle,
}

#[derive(Clone, Copy)]
struct Binding {
    vk: u32,
    ctrl: bool,
    alt: bool,
    shift: bool,
    enabled: bool,
}

impl From<&HotkeyBinding> for Binding {
    fn from(binding: &HotkeyBinding) -> Self {
        Self {
            vk: binding.vk,
            ctrl: binding.ctrl,
            alt: binding.alt,
            shift: binding.shift,
            enabled: binding.enabled,
        }
    }
}

impl Binding {
    fn usable(&self) -> bool {
        self.enabled && self.vk != 0
    }

    fn modifiers(&self) -> HOT_KEY_MODIFIERS {
        let mut flags = MOD_NOREPEAT.0;
        if self.ctrl {
            flags |= MOD_CONTROL.0;
        }
        if self.alt {
            flags |= MOD_ALT.0;
        }
        if self.shift {
            flags |= MOD_SHIFT.0;
        }
        HOT_KEY_MODIFIERS(flags)
    }
}

// Fn combos cannot be registered via RegisterHotKey, so they are picked up by a
// low-level keyboard hook when the firmware exposes Fn at all. The same hook
// swallows global media keys so they control this player instead of whatever
// other app (browser, Spotify) owns them.
struct FnState {
    tx: Sender<Action>,
    ctx: eframe::egui::Context,
    stop_vk: u32,
    next_vk: u32,
    fn_down: bool,
    held: [bool; 256],
    media_held: [bool; 4],
    master: bool,
}

impl FnState {
    fn feed(&mut self, vk: u32, scan: u32, down: bool) {
        if vk == 0xFF {
            self.fn_down = down;
        }
        if scan == 0x63 || scan == 0x64 {
            self.fn_down = down;
            return;
        }
        if vk >= 256 {
            return;
        }
        if !down {
            self.held[vk as usize] = false;
            return;
        }
        if self.held[vk as usize] || !self.fn_down {
            return;
        }
        self.held[vk as usize] = true;
        let action = if vk == self.stop_vk {
            Some(Action::Stop)
        } else if vk == self.next_vk {
            Some(Action::Next)
        } else {
            None
        };
        if let Some(action) = action {
            tracing::debug!("fn hotkey {action:?}");
            let _ = self.tx.send(action);
            self.ctx.request_repaint();
            crate::win::native::wake_window();
        }
    }

    /// Returns an action on the first key-down of a media key; repeats while
    /// holding the key are swallowed without re-triggering playback.
    fn feed_media(&mut self, slot: usize, down: bool) -> Option<Action> {
        if !down {
            self.media_held[slot] = false;
            return None;
        }
        if self.media_held[slot] {
            return None;
        }
        self.media_held[slot] = true;
        let action = match slot {
            0 => Action::Next,
            1 => Action::Prev,
            2 => Action::Stop,
            _ => Action::Toggle,
        };
        tracing::debug!("media key {action:?}");
        let _ = self.tx.send(action);
        self.ctx.request_repaint();
        crate::win::native::wake_window();
        Some(action)
    }
}

static FN: LazyLock<Mutex<Option<FnState>>> = LazyLock::new(|| Mutex::new(None));

pub fn start(
    stop: &HotkeyBinding,
    next: &HotkeyBinding,
    ctx: eframe::egui::Context,
    master: bool,
) -> Receiver<Action> {
    let (tx, rx) = mpsc::channel();
    let stop = Binding::from(stop);
    let next = Binding::from(next);
    if let Ok(mut slot) = FN.lock() {
        *slot = Some(FnState {
            tx: tx.clone(),
            ctx: ctx.clone(),
            stop_vk: stop.vk,
            next_vk: next.vk,
            fn_down: false,
            held: [false; 256],
            media_held: [false; 4],
            master,
        });
    }
    std::thread::Builder::new()
        .name("global-hotkeys".into())
        .spawn(move || unsafe {
            let combos = [(1, stop, Action::Stop), (2, next, Action::Next)];
            let mut registered = 0;
            for (id, binding, _) in combos {
                if !master || !binding.usable() {
                    continue;
                }
                match RegisterHotKey(None, id, binding.modifiers(), binding.vk) {
                    Ok(()) => registered += 1,
                    Err(err) => tracing::warn!("hotkey vk {:#04X} unavailable: {err}", binding.vk),
                }
            }
            let tid = windows::Win32::System::Threading::GetCurrentThreadId();
            tracing::info!("global hotkeys registered {registered}/2 (thread {tid})");
            let _hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), None, 0);
            if _hook.is_err() {
                tracing::warn!("fn hotkey hook unavailable");
            }
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).as_bool() {
                if message.message == WM_HOTKEY {
                    let action = match message.wParam.0 as i32 {
                        1 => Some(Action::Stop),
                        2 => Some(Action::Next),
                        _ => None,
                    };
                    if let Some(action) = action {
                        tracing::debug!("global hotkey {action:?}");
                        let _ = tx.send(action);
                        ctx.request_repaint();
                        crate::win::native::wake_window();
                    }
                }
            }
        })
        .ok();
    rx
}

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && lparam.0 != 0 {
        let message = wparam.0 as u32;
        let down = message == WM_KEYDOWN || message == WM_SYSKEYDOWN;
        let up = message == WM_KEYUP || message == WM_SYSKEYUP;
        if down || up {
            let keyboard = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
            let Ok(mut slot_guard) = FN.lock() else {
                return unsafe { CallNextHookEx(None, code, wparam, lparam) };
            };
            let Some(state) = slot_guard.as_mut() else {
                return unsafe { CallNextHookEx(None, code, wparam, lparam) };
            };
            if !state.master {
                return unsafe { CallNextHookEx(None, code, wparam, lparam) };
            }
            let media_slot = match keyboard.vkCode {
                0xB0 => Some(0), // VK_MEDIA_NEXT_TRACK
                0xB1 => Some(1), // VK_MEDIA_PREV_TRACK
                0xB2 => Some(2), // VK_MEDIA_STOP
                0xB3 => Some(3), // VK_MEDIA_PLAY_PAUSE
                _ => None,
            };
            if let Some(slot) = media_slot {
                let _ = state.feed_media(slot, down);
                // Swallow both edges so the key never reaches the focused app.
                return LRESULT(1);
            }
            state.feed(keyboard.vkCode, keyboard.scanCode, down);
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}
