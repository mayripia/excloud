use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{LazyLock, Mutex};

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, KBDLLHOOKSTRUCT, MSG, SetTimer, SetWindowsHookExW,
    UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_HOTKEY, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN,
    WM_SYSKEYUP, WM_TIMER,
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Scan,
    Letter,
    Media,
}

struct FnState {
    tx: Sender<Action>,
    /// Wakes the UI from a normal thread. Everything that can block —
    /// `request_repaint` takes egui's context lock — must stay out of the
    /// hook callback: a slow callback exceeds the low-level hook timeout and
    /// Windows silently uninstalls the hook, killing Fn keys until restart.
    wake: Sender<()>,
    stop_vk: u32,
    next_vk: u32,
    stop_scan: u32,
    next_scan: u32,
    fn_down: bool,
    held: [bool; 256],
    last_fire: [Option<std::time::Instant>; 256],
    /// Time of the combined 0xFF event per letter; the plain letter down some
    /// firmwares send right after it is the twin of that press, not a new one.
    last_scan_fire: [Option<std::time::Instant>; 256],
    media_held: [bool; 4],
    media_last: [Option<std::time::Instant>; 4],
    last_action: Option<(Action, Source, std::time::Instant)>,
    master: bool,
}

/// Keyboards report Fn combos in two different ways: as a pseudo-key (0xFF)
/// followed by the real letter, or as one 0xFF event carrying the letter's
/// scan code. Both need support. A time-based re-trigger keeps a lost key-up
/// from latching a key forever — which looked like hotkeys dying until the
/// window was refocused.
const RETRIGGER: std::time::Duration = std::time::Duration::from_millis(400);
/// A plain letter arriving right after its combined 0xFF event is the same
/// physical press; this must be short so real fast re-presses still work.
const SCAN_TWIN: std::time::Duration = std::time::Duration::from_millis(150);
/// One physical press can surface as both an Fn scan event and a media key
/// (firmware translates it twice). The twin may lag the original by a while.
const PATH_TWIN: std::time::Duration = std::time::Duration::from_millis(600);
/// Same-path flicker (duplicate events with no twin explanation).
const DUP_WINDOW: std::time::Duration = std::time::Duration::from_millis(90);

fn retrigger_ready(last: Option<std::time::Instant>) -> bool {
    last.is_none_or(|at| at.elapsed() >= RETRIGGER)
}

impl FnState {
    fn media_slot(&self, action: Action) -> Option<usize> {
        match action {
            Action::Next => Some(0),
            Action::Prev => Some(1),
            Action::Stop => Some(2),
            Action::Toggle => Some(3),
        }
    }

    fn emit(&mut self, action: Action, source: Source) {
        let now = std::time::Instant::now();
        if let Some((last, last_source, at)) = self.last_action
            && last == action
        {
            let twin = match (source, last_source) {
                // A media key right after the Fn scan of the same press.
                (Source::Media, Source::Scan | Source::Letter) => at.elapsed() < PATH_TWIN,
                // The Fn scan of a press whose media event fired first and
                // whose media key is still held down.
                (Source::Scan | Source::Letter, Source::Media) => {
                    at.elapsed() < PATH_TWIN
                        && self.media_slot(action).is_some_and(|slot| self.media_held[slot])
                }
                _ => at.elapsed() < DUP_WINDOW,
            };
            if twin {
                return;
            }
        }
        self.last_action = Some((action, source, now));
        let _ = self.tx.send(action);
        let _ = self.wake.send(());
    }

    fn feed(&mut self, vk: u32, scan: u32, down: bool) {
        if vk == 0xFF || scan == 0x63 || scan == 0x64 {
            if down {
                self.fn_down = true;
                if vk == 0xFF {
                    self.fire_scan(scan);
                }
            } else {
                self.fn_down = false;
                // The key-up of the combined event releases the letter it
                // pressed; without this the next press inside RETRIGGER was
                // swallowed, which is what made Fn+S "barely work".
                if vk == 0xFF
                    && let Some(letter) = self.letter_for_scan(scan)
                {
                    self.held[letter as usize] = false;
                }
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
        if self
            .last_scan_fire[slot]
            .is_some_and(|at| at.elapsed() < SCAN_TWIN)
        {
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
            self.emit(action, Source::Letter);
        }
    }

    fn letter_for_scan(&self, scan: u32) -> Option<u32> {
        if scan != 0 && scan == self.stop_scan {
            Some(self.stop_vk)
        } else if scan != 0 && scan == self.next_scan {
            Some(self.next_vk)
        } else {
            None
        }
    }

    /// Handles a combined 0xFF event that already carries the letter scan.
    fn fire_scan(&mut self, scan: u32) {
        let Some(action) = self.letter_for_scan(scan).map(|vk| {
            if vk == self.stop_vk {
                Action::Stop
            } else {
                Action::Next
            }
        }) else {
            return;
        };
        let slot = match action {
            Action::Stop => self.stop_vk,
            _ => self.next_vk,
        } as usize;
        if slot >= 256 {
            return;
        }
        if self.held[slot] && !retrigger_ready(self.last_fire[slot]) {
            return;
        }
        // Marking the letter as held only blocks the firmware's duplicate
        // plain key-down and auto-repeat; the 0xFF key-up releases it.
        self.held[slot] = true;
        self.last_fire[slot] = Some(std::time::Instant::now());
        self.last_scan_fire[slot] = Some(std::time::Instant::now());
        self.emit(action, Source::Scan);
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
        self.emit(action, Source::Media);
        Some(action)
    }
}

static FN: LazyLock<Mutex<Option<FnState>>> = LazyLock::new(|| Mutex::new(None));

/// Callback deliveries seen by the keyboard hook, for diagnostics.
static HOOK_HITS: AtomicU64 = AtomicU64::new(0);

/// Low-level hooks run newest-first. Another app (overlay, hotkey daemon) whose
/// hook thread stops pumping blocks the whole chain behind it for
/// `LowLevelHooksTimeout` per key — that is the "Fn+S works once, then dies
/// under fullscreen games" failure. Reinstalling our hook periodically keeps it
/// at the front of the chain, so presses reach us before any stalled neighbour.
/// Windows also silently drops a timing-out hook of our own; the same reinstall
/// cures that too.
const HEAL_INTERVAL_MS: u32 = 750;

pub fn start(
    stop: &HotkeyBinding,
    next: &HotkeyBinding,
    ctx: eframe::egui::Context,
    master: bool,
) -> Receiver<Action> {
    let (tx, rx) = mpsc::channel();
    let (wake_tx, wake_rx) = mpsc::channel::<()>();
    let wake = wake_tx.clone();
    let stop = Binding::from(stop);
    let next = Binding::from(next);
    if let Ok(mut slot) = FN.lock() {
        *slot = Some(FnState {
            tx: tx.clone(),
            wake: wake_tx,
            stop_vk: stop.vk,
            next_vk: next.vk,
            stop_scan: stop.scan,
            next_scan: next.scan,
            fn_down: false,
            held: [false; 256],
            last_fire: [None; 256],
            last_scan_fire: [None; 256],
            media_held: [false; 4],
            media_last: [None; 4],
            last_action: None,
            master,
        });
    }
    {
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("hotkey-wake".into())
            .spawn(move || {
                while wake_rx.recv().is_ok() {
                    ctx.request_repaint();
                    crate::win::native::wake_window();
                }
            })
            .ok();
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
            let mut hook = match SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), None, 0) {
                Ok(hook) => Some(hook),
                Err(err) => {
                    tracing::warn!("fn hotkey hook unavailable: {err}");
                    None
                }
            };
            // A NULL-window timer ignores the requested id and returns a fresh
            // one, so WM_TIMER must be matched against the returned value.
            let heal_timer = SetTimer(None, 0, HEAL_INTERVAL_MS, None);
            if heal_timer == 0 {
                tracing::warn!("hook watchdog timer unavailable");
            }
            let mut refreshes = 0u32;
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).as_bool() {
                if message.message == WM_TIMER && message.wParam.0 == heal_timer {
                    if let Some(old) = hook.take() {
                        let _ = UnhookWindowsHookEx(old);
                    }
                    hook = match SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), None, 0) {
                        Ok(hook) => Some(hook),
                        Err(err) => {
                            tracing::warn!("fn hotkey hook unavailable: {err}");
                            None
                        }
                    };
                    // Log sparsely: the refresh runs every 750 ms.
                    refreshes = refreshes.wrapping_add(1);
                    if refreshes % 40 == 0 {
                        tracing::debug!(
                            "keyboard hook refreshed {refreshes} times (hits {})",
                            HOOK_HITS.load(Ordering::Relaxed)
                        );
                    }
                } else if message.message == WM_HOTKEY {
                    let action = match message.wParam.0 as i32 {
                        1 => Some(Action::Stop),
                        2 => Some(Action::Next),
                        _ => None,
                    };
                    if let Some(action) = action {
                        tracing::debug!("global hotkey {action:?}");
                        let _ = tx.send(action);
                        let _ = wake.send(());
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
        let (wake, _wake_rx) = mpsc::channel();
        Harness {
            state: FnState {
                tx,
                wake,
                stop_vk: 0x44,
                next_vk: 0x53,
                stop_scan: 0x20,
                next_scan: 0x1F,
                fn_down: false,
                held: [false; 256],
                last_fire: [None; 256],
                last_scan_fire: [None; 256],
                media_held: [false; 4],
                media_last: [None; 4],
                last_action: None,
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
    fn combined_scan_key_up_releases_the_letter() {
        // Firmware sends only the combined event (no plain letter). Fast
        // presses must all fire instead of being swallowed by the latch.
        let mut h = harness();
        for _ in 0..5 {
            h.state.feed(0xFF, 0x1F, true);
            h.state.feed(0xFF, 0x1F, false);
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        assert_eq!(actions(&h.rx), vec![Action::Next; 5]);
    }

    #[test]
    fn combined_scan_twin_letter_still_fires_once() {
        // Combined event, then the firmware repeats the plain letter down/up.
        let mut h = harness();
        h.state.feed(0xFF, 0x20, true);
        h.state.feed(0x44, 0x20, true);
        h.state.feed(0x44, 0x20, false);
        h.state.feed(0xFF, 0x20, false);
        std::thread::sleep(std::time::Duration::from_millis(100));
        h.state.feed(0xFF, 0x20, true);
        h.state.feed(0xFF, 0x20, false);
        assert_eq!(actions(&h.rx), vec![Action::Stop, Action::Stop]);
    }

    #[test]
    fn dual_path_late_media_twin_is_collapsed() {
        // Firmware translates Fn+S twice: the scan event first, then a media
        // key a few hundred milliseconds later.
        let mut h = harness();
        h.state.feed(0xFF, 0x1F, true);
        h.state.feed(0xFF, 0x1F, false);
        std::thread::sleep(std::time::Duration::from_millis(250));
        h.state.feed_media(0, true);
        h.state.feed_media(0, false);
        assert_eq!(actions(&h.rx), vec![Action::Next]);
        // The next real press still works.
        std::thread::sleep(std::time::Duration::from_millis(150));
        h.state.feed(0xFF, 0x1F, true);
        h.state.feed(0xFF, 0x1F, false);
        assert_eq!(actions(&h.rx), vec![Action::Next]);
    }

    #[test]
    fn media_first_then_scan_twin_is_collapsed() {
        let mut h = harness();
        h.state.feed_media(0, true);
        assert_eq!(actions(&h.rx), vec![Action::Next]);
        // The scan event of the same press lands while the media key is held.
        h.state.feed(0xFF, 0x1F, true);
        assert!(actions(&h.rx).is_empty());
        h.state.feed(0xFF, 0x1F, false);
        h.state.feed_media(0, false);
        // A new press is not blocked by the twin window.
        std::thread::sleep(std::time::Duration::from_millis(150));
        h.state.feed(0xFF, 0x1F, true);
        h.state.feed(0xFF, 0x1F, false);
        assert_eq!(actions(&h.rx), vec![Action::Next]);
    }

    #[test]
    fn fast_media_presses_fire_each_time() {
        let mut h = harness();
        for _ in 0..4 {
            h.state.feed_media(0, true);
            h.state.feed_media(0, false);
            std::thread::sleep(std::time::Duration::from_millis(110));
        }
        assert_eq!(actions(&h.rx), vec![Action::Next; 4]);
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
    // Nothing below may block: a slow callback is what gets low-level hooks
    // silently dropped.
    HOOK_HITS.fetch_add(1, Ordering::Relaxed);
    if code >= 0 && lparam.0 != 0 {
        let message = wparam.0 as u32;
        let down = message == WM_KEYDOWN || message == WM_SYSKEYDOWN;
        let up = message == WM_KEYUP || message == WM_SYSKEYUP;
        if down || up {
            let keyboard = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
            let Ok(mut slot_guard) = FN.try_lock() else {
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
