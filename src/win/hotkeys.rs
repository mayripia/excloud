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
    scan: u32,
    ctrl: bool,
    alt: bool,
    shift: bool,
    enabled: bool,
}

impl From<&HotkeyBinding> for Binding {
    fn from(binding: &HotkeyBinding) -> Self {
        Self {
            vk: binding.vk,
            scan: binding.scan,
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
    stop_scan: u32,
    next_scan: u32,
    fn_down: bool,
    held: [bool; 256],
    last_fire: [Option<std::time::Instant>; 256],
    media_held: [bool; 4],
    media_last: [Option<std::time::Instant>; 4],
    last_emit: Option<(Action, std::time::Instant)>,
    master: bool,
}

/// Keyboards report Fn combos in two different ways: as a pseudo-key (0xFF)
/// followed by the real letter, or as one 0xFF event carrying the letter's
/// scan code. Both need support. A time-based re-trigger keeps a lost key-up
/// from latching a key forever — which looked like hotkeys dying until the
/// window was refocused.
const RETRIGGER: std::time::Duration = std::time::Duration::from_millis(400);

fn retrigger_ready(last: Option<std::time::Instant>) -> bool {
    last.is_none_or(|at| at.elapsed() >= RETRIGGER)
}

impl FnState {
    fn emit(&mut self, action: Action) {
        // One physical press can reach both the Fn scan path and the media-key
        // path, which used to skip two tracks at once; collapse it.
        const DUP_WINDOW: std::time::Duration = std::time::Duration::from_millis(90);
        if let Some((last, at)) = self.last_emit
            && last == action
            && at.elapsed() < DUP_WINDOW
        {
            return;
        }
        self.last_emit = Some((action, std::time::Instant::now()));
        let _ = self.tx.send(action);
        self.ctx.request_repaint();
        crate::win::native::wake_window();
    }

    fn feed(&mut self, vk: u32, scan: u32, down: bool) {
        if vk == 0xFF || scan == 0x63 || scan == 0x64 {
            self.fn_down = down;
            if down && vk == 0xFF {
                self.fire_scan(scan);
            }
            return;
        }
        if vk >= 256 {
            return;
        }
        let slot = vk as usize;
        if !down {
            self.held[slot] = false;
            return;
        }
        if !self.fn_down {
            return;
        }
        if self.held[slot] && !retrigger_ready(self.last_fire[slot]) {
            return;
        }
        self.held[slot] = true;
        self.last_fire[slot] = Some(std::time::Instant::now());
        let action = if vk == self.stop_vk {
            Some(Action::Stop)
        } else if vk == self.next_vk {
            Some(Action::Next)
        } else {
            None
        };
        if let Some(action) = action {
            tracing::debug!("fn hotkey {action:?}");
            self.emit(action);
        }
    }

    /// Handles a combined 0xFF event that already carries the letter scan.
    fn fire_scan(&mut self, scan: u32) {
        let (vk, action) = if scan != 0 && scan == self.stop_scan {
            (self.stop_vk, Some(Action::Stop))
        } else if scan != 0 && scan == self.next_scan {
            (self.next_vk, Some(Action::Next))
        } else {
            (0, None)
        };
        let (Some(action), true) = (action, vk != 0 && vk < 256) else {
            return;
        };
        let slot = vk as usize;
        if self.held[slot] && !retrigger_ready(self.last_fire[slot]) {
            return;
        }
        // Marking the letter as held swallows the duplicate plain key-down
        // some firmwares send right after the combined event.
        self.held[slot] = true;
        self.last_fire[slot] = Some(std::time::Instant::now());
        tracing::debug!("fn scan hotkey {action:?}");
        self.emit(action);
    }

    /// Returns an action on the first key-down of a media key; repeats while
    /// holding the key are swallowed without re-triggering playback.
    fn feed_media(&mut self, slot: usize, down: bool) -> Option<Action> {
        if !down {
            self.media_held[slot] = false;
            return None;
        }
        if self.media_held[slot] && !retrigger_ready(self.media_last[slot]) {
            return None;
        }
        self.media_held[slot] = true;
        self.media_last[slot] = Some(std::time::Instant::now());
        let action = match slot {
            0 => Action::Next,
            1 => Action::Prev,
            2 => Action::Stop,
            _ => Action::Toggle,
        };
        tracing::debug!("media key {action:?}");
        self.emit(action);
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
            stop_scan: stop.scan,
            next_scan: next.scan,
            fn_down: false,
            held: [false; 256],
            last_fire: [None; 256],
            media_held: [false; 4],
            media_last: [None; 4],
            last_emit: None,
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

#[cfg(test)]
mod tests {
    use super::*;

    struct Harness {
        state: FnState,
        rx: Receiver<Action>,
    }

    fn harness() -> Harness {
        let (tx, rx) = mpsc::channel();
        Harness {
            state: FnState {
                tx,
                ctx: eframe::egui::Context::default(),
                stop_vk: 0x44,
                next_vk: 0x53,
                stop_scan: 0x20,
                next_scan: 0x1F,
                fn_down: false,
                held: [false; 256],
                last_fire: [None; 256],
                media_held: [false; 4],
                media_last: [None; 4],
                last_emit: None,
                master: true,
            },
            rx,
        }
    }

    fn actions(rx: &Receiver<Action>) -> Vec<Action> {
        rx.try_iter().collect()
    }

    #[test]
    fn combined_scan_event_fires_once_per_press() {
        let mut h = harness();
        h.state.feed(0xFF, 0x20, true);
        assert_eq!(actions(&h.rx), vec![Action::Stop]);
        // Repeated down without an up stays inside the cooldown.
        h.state.feed(0xFF, 0x20, true);
        assert!(actions(&h.rx).is_empty());
        h.state.feed(0xFF, 0x20, false);
        // Firmware follows the combined event with a plain letter down/up.
        h.state.feed(0x44, 0x20, true);
        h.state.feed(0x44, 0x20, false);
        std::thread::sleep(std::time::Duration::from_millis(100));
        h.state.feed(0xFF, 0x20, true);
        assert_eq!(actions(&h.rx), vec![Action::Stop]);
        h.state.feed(0xFF, 0x1F, true);
        assert_eq!(actions(&h.rx), vec![Action::Next]);
    }

    #[test]
    fn one_press_on_two_paths_fires_once() {
        let mut h = harness();
        h.state.feed(0xFF, 0x1F, true);
        assert_eq!(actions(&h.rx), vec![Action::Next]);
        // The same physical press also arrives as a media key.
        h.state.feed_media(0, true);
        assert!(actions(&h.rx).is_empty());
    }

    #[test]
    fn pseudo_fn_then_letter_fires_every_press() {
        let mut h = harness();
        h.state.feed(0xFF, 0x63, true);
        for _ in 0..3 {
            h.state.feed(0x44, 0x20, true);
            h.state.feed(0x44, 0x20, false);
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        assert_eq!(
            actions(&h.rx),
            vec![Action::Stop, Action::Stop, Action::Stop]
        );
        h.state.feed(0x53, 0x1F, true);
        h.state.feed(0x53, 0x1F, false);
        assert_eq!(actions(&h.rx), vec![Action::Next]);
    }

    #[test]
    fn lost_key_up_retriggers_after_cooldown() {
        let mut h = harness();
        h.state.feed(0xFF, 0x63, true);
        h.state.feed(0x44, 0x20, true);
        assert_eq!(actions(&h.rx), vec![Action::Stop]);
        // The letter-up never arrived; a fast re-press is swallowed...
        h.state.feed(0x44, 0x20, true);
        assert!(actions(&h.rx).is_empty());
        // ...but that latch must expire instead of killing the hotkey.
        std::thread::sleep(RETRIGGER + std::time::Duration::from_millis(60));
        h.state.feed(0x44, 0x20, true);
        assert_eq!(actions(&h.rx), vec![Action::Stop]);
    }

    #[test]
    fn letter_without_fn_does_nothing() {
        let mut h = harness();
        h.state.feed(0x44, 0x20, true);
        h.state.feed(0x44, 0x20, false);
        assert!(actions(&h.rx).is_empty());
    }

    #[test]
    fn duplicate_letter_down_after_combined_event_is_swallowed() {
        let mut h = harness();
        h.state.feed(0xFF, 0x20, true);
        assert_eq!(actions(&h.rx), vec![Action::Stop]);
        h.state.feed(0x44, 0x20, true);
        assert!(actions(&h.rx).is_empty());
    }

    #[test]
    fn media_key_fires_on_first_down_only() {
        let mut h = harness();
        assert_eq!(h.state.feed_media(0, true), Some(Action::Next));
        assert_eq!(h.state.feed_media(0, true), None);
        h.state.feed_media(0, false);
        std::thread::sleep(RETRIGGER + std::time::Duration::from_millis(60));
        assert_eq!(h.state.feed_media(0, true), Some(Action::Next));
        assert_eq!(h.state.feed_media(1, true), Some(Action::Prev));
        assert_eq!(h.state.feed_media(2, true), Some(Action::Stop));
        assert_eq!(h.state.feed_media(3, true), Some(Action::Toggle));
    }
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
