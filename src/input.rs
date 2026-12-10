//! Key polling with GetAsyncKeyState. Polling does not consume input,
//! so the game still sees every key, and it works for mouse buttons.

use crate::config::{Hotkey, MAX_VK};
use crate::i18n::t;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyNameTextW, MAPVK_VK_TO_VSC, MapVirtualKeyW,
};

const CTRL: u32 = 0x11;
const SHIFT: u32 = 0x10;
const ALT: u32 = 0x12;
const ESCAPE: u32 = 0x1B;
const MOUSE_LEFT: u32 = 0x01;
/// Left and right Shift, Ctrl and Alt (VK_LSHIFT..VK_RMENU).
const SIDED_MODIFIERS: std::ops::RangeInclusive<u32> = 0xA0..=0xA5;
const TAB: u32 = 0x09;

fn down(vk: u32) -> bool {
    vk != 0 && unsafe { GetAsyncKeyState(vk as i32) } as u16 & 0x8000 != 0
}


fn is_modifier(vk: u32) -> bool {
    SIDED_MODIFIERS.contains(&vk) || matches!(vk, 0x10..=0x12 | 0x5B | 0x5C)
}

/// Modifier state, sampled once per tick.
#[derive(Clone, Copy, Default)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl Mods {
    pub fn now() -> Self {
        Self { ctrl: down(CTRL), shift: down(SHIFT), alt: down(ALT) }
    }
}

fn mods_held(h: &Hotkey, m: Mods) -> bool {
    (!h.ctrl || m.ctrl) && (!h.shift || m.shift) && (!h.alt || m.alt)
}

fn mod_count(h: &Hotkey) -> u8 {
    h.ctrl as u8 + h.shift as u8 + h.alt as u8
}

/// Whether `h` is the binding meant by its key with modifiers `m`.
/// A combo without modifiers ignores modifier state, so a plain zoom key still
/// works while sprinting with Shift. When several bindings share a key, the most
/// specific one held wins: with F8 and Ctrl+F8 bound, Ctrl+F8 fires only the latter.
pub fn matches(h: &Hotkey, all: &[Hotkey], m: Mods) -> bool {
    h.key != 0
        && mods_held(h, m)
        && !all.iter().any(|o| o.key == h.key && mod_count(o) > mod_count(h) && mods_held(o, m))
}

/// Key states of this tick and the last, for press edges.
pub struct Keys {
    prev: [bool; 256],
    now: [bool; 256],
    /// Keys sampled last tick; only these have a meaningful `prev`.
    sampled: [bool; 256],
}

impl Keys {
    pub fn new() -> Self {
        Self { prev: [false; 256], now: [false; 256], sampled: [false; 256] }
    }

    /// Samples every bound key once, so bindings sharing a key see the same edge.
    pub fn sample(&mut self, bound: &[Hotkey]) {
        self.sample_with(bound, down);
    }

    fn sample_with(&mut self, bound: &[Hotkey], is_down: impl Fn(u32) -> bool) {
        let mut sampled = [false; 256];
        for h in bound {
            let k = (h.key & 0xFF) as usize;
            if sampled[k] {
                continue; // a second binding on the same key shares this sample
            }
            let d = is_down(h.key);
            // A key not watched last tick (just bound) starts without an edge, or a
            // key still held from the binding itself would fire at once.
            self.prev[k] = if self.sampled[k] { self.now[k] } else { d };
            self.now[k] = d;
            sampled[k] = true;
        }
        self.sampled = sampled;
    }

    pub fn is_down(&self, vk: u32) -> bool {
        vk != 0 && self.now[(vk & 0xFF) as usize]
    }

    pub fn went_down(&self, vk: u32) -> bool {
        self.is_down(vk) && !self.prev[(vk & 0xFF) as usize]
    }
}

fn any_down() -> bool {
    (1..=MAX_VK).any(down)
}

pub enum Captured {
    Pending,
    Cancelled,
    Done(Hotkey),
}

/// Records the next key combo. A modifier pressed and released alone binds itself.
pub struct Capture {
    wait_release: bool,
    lone_modifier: Option<u32>,
}

impl Capture {
    pub fn new() -> Self {
        // The click that started capturing is still held: wait for it to go.
        Self { wait_release: true, lone_modifier: None }
    }

    pub fn poll(&mut self) -> Captured {
        if self.wait_release {
            self.wait_release = any_down();
            return Captured::Pending;
        }
        if let Some(key) = (1..=MAX_VK).find(|&vk| !is_modifier(vk) && down(vk)) {
            // A click elsewhere (another tab, another button) cancels instead of binding Mouse Left.
            // Alt+Tab switches windows and can arrive before the focus loss does.
            if key == ESCAPE || key == MOUSE_LEFT || (key == TAB && down(ALT)) {
                return Captured::Cancelled;
            }
            let m = Mods::now();
            return Captured::Done(Hotkey { key, ctrl: m.ctrl, shift: m.shift, alt: m.alt });
        }
        // Left/right specific codes, so "Left Shift" can be bound on its own.
        match SIDED_MODIFIERS.clone().find(|&vk| down(vk)) {
            Some(m) => self.lone_modifier = Some(m),
            None => {
                if let Some(m) = self.lone_modifier.take() {
                    return Captured::Done(Hotkey::new(m));
                }
            }
        }
        Captured::Pending
    }
}

/// The names of the bound keys among `keys`, such as "W, A, S, D".
pub fn hotkey_names(keys: &[Hotkey]) -> String {
    keys.iter().filter(|h| h.key != 0).map(hotkey_name).collect::<Vec<_>>().join(", ")
}

pub fn hotkey_name(h: &Hotkey) -> String {
    if h.key == 0 {
        return t("None", "Keine").into();
    }
    let mut s = String::new();
    for (on, name) in [(h.ctrl, t("Ctrl", "Strg")), (h.shift, "Shift"), (h.alt, "Alt")] {
        if on {
            s.push_str(name);
            s.push('+');
        }
    }
    s + &key_name(h.key)
}

fn key_name(vk: u32) -> String {
    let mouse = match vk {
        0x01 => t("Mouse Left", "Maus links"),
        0x02 => t("Mouse Right", "Maus rechts"),
        0x04 => t("Mouse Middle", "Maus Mitte"),
        0x05 => t("Mouse 4", "Maus 4"),
        0x06 => t("Mouse 5", "Maus 5"),
        _ => return keyboard_key_name(vk),
    };
    mouse.into()
}

/// Windows' own (localized) name for a keyboard key.
fn keyboard_key_name(vk: u32) -> String {
    // Keys that share a scan code with the numpad need the extended bit.
    let extended = matches!(vk, 0x21..=0x28 | 0x2D | 0x2E | 0x5B | 0x5C | 0x6F | 0x90 | 0xA3 | 0xA5);
    let mut buf = [0u16; 64];
    let len = unsafe {
        let sc = MapVirtualKeyW(vk, MAPVK_VK_TO_VSC) as i32;
        GetKeyNameTextW((sc << 16) | ((extended as i32) << 24), buf.as_mut_ptr(), buf.len() as i32)
    };
    if len > 0 {
        String::from_utf16_lossy(&buf[..len as usize])
    } else {
        format!("Key 0x{vk:02X}")
    }
}

/// Mouse wheel steps while the zoom lens is on, and mouse movement for the motion lens.
/// Polling cannot see the wheel, and games with raw input keep the cursor still, so a
/// low-level mouse hook catches both, on a thread of its own: Windows waits for that
/// hook on every mouse event, and the overlay loop may be busy for a few ms. It goes in
/// on the first use and stays until the program ends.
/// While wheel zoom is on (and its hold key, if bound, is held), the wheel zooms and the
/// program in front does not see it.
pub mod mouse {
    use crate::config::Hotkey;
    use std::sync::Once;
    use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
    use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{CallNextHookEx, GetMessageW, MSG, MSLLHOOKSTRUCT, SetWindowsHookExW, WH_MOUSE_LL, WM_MOUSEMOVE, WM_MOUSEWHEEL};

    static ACTIVE: AtomicBool = AtomicBool::new(false);
    /// Raw wheel delta, 120 per notch; high-resolution wheels send less.
    static DELTA: AtomicI32 = AtomicI32::new(0);
    /// The wheel's hold key packed by [`pack`]; 0 = none.
    static HOLD: AtomicU32 = AtomicU32::new(0);
    static WATCH_MOVES: AtomicBool = AtomicBool::new(false);
    static MOVED: AtomicBool = AtomicBool::new(false);
    static REFUSED: AtomicBool = AtomicBool::new(false);
    static START: Once = Once::new();

    fn pack(h: Hotkey) -> u32 {
        h.key | (h.ctrl as u32) << 8 | (h.shift as u32) << 9 | (h.alt as u32) << 10
    }

    fn unpack(v: u32) -> Hotkey {
        Hotkey { key: v & 0xFF, ctrl: v & 1 << 8 != 0, shift: v & 1 << 9 != 0, alt: v & 1 << 10 != 0 }
    }

    /// Whether a wheel turn zooms, and so is kept from the program in front: wheel zoom is
    /// on and its hold key, if one is bound, is held.
    fn wheel_zooms(active: bool, hold: Hotkey, held: impl Fn(&Hotkey) -> bool) -> bool {
        active && (hold.key == 0 || held(&hold))
    }

    unsafe extern "system" fn hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe {
            if code >= 0 && w == WM_MOUSEMOVE as WPARAM && WATCH_MOVES.load(Ordering::Relaxed) {
                MOVED.store(true, Ordering::Relaxed);
            }
            let held = |h: &Hotkey| super::down(h.key) && super::mods_held(h, super::Mods::now());
            if code >= 0 && w == WM_MOUSEWHEEL as WPARAM && wheel_zooms(ACTIVE.load(Ordering::Relaxed), unpack(HOLD.load(Ordering::Relaxed)), held) {
                let delta = ((*(l as *const MSLLHOOKSTRUCT)).mouseData >> 16) as i16;
                DELTA.fetch_add(delta as i32, Ordering::Relaxed);
                return 1; // swallowed: no weapon switch while zooming
            }
            CallNextHookEx(std::ptr::null_mut(), code, w, l)
        }
    }

    fn install() {
        START.call_once(|| {
            std::thread::spawn(|| unsafe {
                if SetWindowsHookExW(WH_MOUSE_LL, Some(hook), GetModuleHandleW(std::ptr::null()), 0).is_null() {
                    eprintln!("mouse hook refused; the wheel will not zoom and mouse moves go unseen");
                    REFUSED.store(true, Ordering::Relaxed);
                    return;
                }
                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {}
            });
        });
    }

    /// Whether Windows refused the hook: the wheel does not zoom and mouse moves go unseen
    /// until the program restarts.
    pub fn refused() -> bool {
        REFUSED.load(Ordering::Relaxed)
    }

    /// Turns wheel zooming on or off.
    pub fn set_wheel_zoom(on: bool) {
        if on {
            install();
        }
        if !ACTIVE.swap(on, Ordering::Relaxed) {
            DELTA.store(0, Ordering::Relaxed);
        }
    }

    /// The key the wheel zooms only while held; unbound zooms always.
    pub fn set_wheel_hold(h: Hotkey) {
        HOLD.store(pack(h), Ordering::Relaxed);
    }

    /// Turns noting mouse movement (see [`moved`]) on or off.
    pub fn watch_moves(on: bool) {
        if on {
            install();
        }
        WATCH_MOVES.store(on, Ordering::Relaxed);
    }

    /// Whether the mouse moved since the last call while watched.
    pub fn moved() -> bool {
        MOVED.swap(false, Ordering::Relaxed)
    }

    /// Whole notches turned since the last call, up positive; the rest carries over.
    pub fn take_notches() -> i32 {
        let notches = DELTA.load(Ordering::Relaxed) / 120;
        DELTA.fetch_sub(notches * 120, Ordering::Relaxed);
        notches
    }
    /// Sends a real wheel notch through Windows; the program in front never sees it.
    #[test]
    #[ignore = "injects mouse input"]
    fn the_hook_catches_a_wheel_notch() {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_WHEEL, MOUSEINPUT, SendInput};
        set_wheel_zoom(true);
        std::thread::sleep(std::time::Duration::from_millis(200)); // hook thread starts
        DELTA.store(0, Ordering::Relaxed);
        let input = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { mouseData: 120, dwFlags: MOUSEEVENTF_WHEEL, ..unsafe { std::mem::zeroed() } } } };
        unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) };
        std::thread::sleep(std::time::Duration::from_millis(200));
        set_wheel_zoom(false);
        assert_eq!(take_notches(), 1);
    }

    #[test]
    fn the_wheel_zooms_only_while_its_hold_key_is_held() {
        let none = Hotkey::default();
        let ctrl = Hotkey::new(0xA2);
        let alt_m4 = Hotkey { alt: true, ..Hotkey::new(0x05) };
        let (held, free) = (|_: &Hotkey| true, |_: &Hotkey| false);
        assert!(wheel_zooms(true, none, free), "no hold key: the wheel zooms and is swallowed");
        assert!(!wheel_zooms(false, none, held), "lens off: the wheel passes through");
        assert!(wheel_zooms(true, ctrl, held), "hold key held: zooms");
        assert!(!wheel_zooms(true, ctrl, free), "hold key not held: the game gets the wheel");
        assert!(!wheel_zooms(false, ctrl, held), "lens off: passes through even while held");
        assert_eq!(unpack(pack(alt_m4)), alt_m4);
        assert_eq!(unpack(pack(none)), none);
    }

    #[test]
    fn partial_notches_carry_over() {
        DELTA.store(250, Ordering::Relaxed);
        assert_eq!(take_notches(), 2);
        assert_eq!(DELTA.load(Ordering::Relaxed), 10);
        DELTA.store(-130, Ordering::Relaxed);
        assert_eq!(take_notches(), -1);
        assert_eq!(DELTA.load(Ordering::Relaxed), -10);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_bound_while_held_does_not_fire() {
        let f10 = Hotkey::new(0x79);
        let mut keys = Keys::new();
        keys.sample_with(&[], |_| true); // nothing bound yet, F10 is held
        keys.sample_with(&[f10], |_| true); // F10 just got bound, still held
        assert!(!keys.went_down(f10.key), "binding is not a press");
        keys.sample_with(&[f10], |_| false);
        keys.sample_with(&[f10], |_| true);
        assert!(keys.went_down(f10.key), "the next real press fires");
    }

    #[test]
    fn bindings_sharing_a_key_see_the_same_edge() {
        let ctrl_f7 = Hotkey { ctrl: true, ..Hotkey::new(0x76) };
        let shift_f7 = Hotkey { shift: true, ..Hotkey::new(0x76) };
        let mut keys = Keys::new();
        keys.sample_with(&[ctrl_f7, shift_f7], |_| false);
        keys.sample_with(&[ctrl_f7, shift_f7], |_| true);
        assert!(keys.went_down(0x76));
    }

    #[test]
    fn most_specific_binding_wins() {
        let ctrl_f7 = Hotkey { ctrl: true, ..Hotkey::new(0x76) };
        let shift_f7 = Hotkey { shift: true, ..Hotkey::new(0x76) };
        let f8 = Hotkey::new(0x77);
        let ctrl_f8 = Hotkey { ctrl: true, ..Hotkey::new(0x77) };
        let all = [ctrl_f7, shift_f7, f8, ctrl_f8];
        let ctrl = Mods { ctrl: true, ..Mods::default() };
        let shift = Mods { shift: true, ..Mods::default() };
        assert!(matches(&ctrl_f7, &all, ctrl) && !matches(&shift_f7, &all, ctrl));
        assert!(matches(&shift_f7, &all, shift) && !matches(&ctrl_f7, &all, shift));
        assert!(matches(&ctrl_f8, &all, ctrl) && !matches(&f8, &all, ctrl), "Ctrl+F8 beats F8");
        assert!(matches(&f8, &all, Mods::default()) && matches(&f8, &all, shift), "plain key ignores unrelated modifiers");
        assert!(!matches(&Hotkey::default(), &all, Mods::default()), "unbound never fires");
    }
}
