//! System-wide shortcuts, delivered while any app is active. Carbon hot keys need no permission,
//! unlike key monitors.

use std::cell::Cell;
use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use eframe::egui::{self, Key};

use crate::keys::{Action, Binding, Keymap};

#[repr(C)]
struct EventTypeSpec {
    class: u32,
    kind: u32,
}

#[repr(C)]
struct EventHotKeyId {
    signature: u32,
    id: u32,
}

type Ref = *mut c_void;
type Handler = extern "C" fn(Ref, Ref, *mut c_void) -> i32;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> Ref;
    fn InstallEventHandler(target: Ref, handler: Handler, count: usize, types: *const EventTypeSpec, data: *mut c_void, out: *mut Ref) -> i32;
    fn RegisterEventHotKey(code: u32, modifiers: u32, id: EventHotKeyId, target: Ref, options: u32, out: *mut Ref) -> i32;
    fn UnregisterEventHotKey(hot_key: Ref) -> i32;
    fn GetEventParameter(event: Ref, name: u32, kind: u32, actual_kind: *mut u32, size: usize, actual_size: *mut usize, out: *mut c_void) -> i32;
}

const KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
const HOT_KEY_PRESSED: u32 = 5;

const DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");
const HOT_KEY_ID: u32 = u32::from_be_bytes(*b"hkid");

/// The actions that work from any app. A hot key's id is its place here.
pub const ACTIONS: [Action; 2] = [Action::AgentsAnywhere, Action::RunCommand];

static PRESSES: [AtomicU64; ACTIONS.len()] = [const { AtomicU64::new(0) }; ACTIONS.len()];
static CTX: OnceLock<egui::Context> = OnceLock::new();

// Carbon registration is main-thread only.
thread_local! {
    static REGISTERED: Cell<[Option<(Binding, Ref)>; ACTIONS.len()]> = const { Cell::new([None; ACTIONS.len()]) };
}

extern "C" fn pressed(_: Ref, event: Ref, _: *mut c_void) -> i32 {
    let mut id = EventHotKeyId { signature: 0, id: u32::MAX };
    let size = std::mem::size_of::<EventHotKeyId>();
    unsafe { GetEventParameter(event, DIRECT_OBJECT, HOT_KEY_ID, std::ptr::null_mut(), size, std::ptr::null_mut(), (&raw mut id).cast()) };
    if let Some(presses) = PRESSES.get(id.id as usize) {
        presses.fetch_add(1, Ordering::Relaxed);
    }
    if let Some(ctx) = CTX.get() {
        ctx.request_repaint();
    }
    0
}

pub fn install(ctx: &egui::Context) {
    if CTX.set(ctx.clone()).is_err() {
        return;
    }
    let kind = EventTypeSpec { class: KEYBOARD, kind: HOT_KEY_PRESSED };
    let status = unsafe {
        InstallEventHandler(GetApplicationEventTarget(), pressed, 1, &kind, std::ptr::null_mut(), std::ptr::null_mut())
    };
    if status != 0 {
        eprintln!("termi: system-wide shortcut unavailable ({status})");
    }
}

/// Follows rebinding. A refused combination is reported once, then left alone.
pub fn sync(keys: &Keymap) {
    if CTX.get().is_none() {
        return;
    }
    let before = REGISTERED.get();
    let wanted = ACTIONS.map(|action| keys.primary(action));
    let changed = |i: usize| before[i].is_none_or(|(current, _)| current != wanted[i]);
    // All old ones go first, so two actions can trade combinations.
    for (_, hot_key) in (0..ACTIONS.len()).filter(|&i| changed(i)).filter_map(|i| before[i]) {
        if !hot_key.is_null() {
            unsafe { UnregisterEventHotKey(hot_key) };
        }
    }
    REGISTERED.set(std::array::from_fn(|i| if changed(i) { Some((wanted[i], register(i, wanted[i]))) } else { before[i] }));
}

fn register(index: usize, binding: Binding) -> Ref {
    let mut hot_key = std::ptr::null_mut();
    if let Some((code, modifiers)) = carbon(&binding) {
        let id = EventHotKeyId { signature: u32::from_be_bytes(*b"Trmi"), id: index as u32 };
        let status = unsafe { RegisterEventHotKey(code, modifiers, id, GetApplicationEventTarget(), 0, &mut hot_key) };
        if status != 0 {
            eprintln!("termi: {} is not available system-wide ({status})", binding.symbols());
        }
    }
    hot_key
}

/// Presses since the last call, one entry each.
pub fn take() -> Vec<Action> {
    let presses = |(action, count): (Action, &AtomicU64)| std::iter::repeat_n(action, count.swap(0, Ordering::Relaxed) as usize);
    ACTIONS.into_iter().zip(&PRESSES).flat_map(presses).collect()
}

/// Virtual key code and Carbon modifiers. Codes name positions on a US keyboard, so letters
/// follow the position and not the character on other layouts.
fn carbon(binding: &Binding) -> Option<(u32, u32)> {
    let code = match binding.key {
        Key::A => 0x00, Key::B => 0x0B, Key::C => 0x08, Key::D => 0x02, Key::E => 0x0E, Key::F => 0x03,
        Key::G => 0x05, Key::H => 0x04, Key::I => 0x22, Key::J => 0x26, Key::K => 0x28, Key::L => 0x25,
        Key::M => 0x2E, Key::N => 0x2D, Key::O => 0x1F, Key::P => 0x23, Key::Q => 0x0C, Key::R => 0x0F,
        Key::S => 0x01, Key::T => 0x11, Key::U => 0x20, Key::V => 0x09, Key::W => 0x0D, Key::X => 0x07,
        Key::Y => 0x10, Key::Z => 0x06, Key::Num0 => 0x1D,
        Key::Backslash => 0x2A, Key::Comma => 0x2B, Key::Period => 0x2F, Key::Slash => 0x2C,
        Key::Semicolon => 0x29, Key::Quote => 0x27, Key::Minus => 0x1B, Key::Equals => 0x18,
        Key::OpenBracket => 0x21, Key::CloseBracket => 0x1E, Key::Backtick => 0x32,
        Key::Enter => 0x24, Key::Tab => 0x30, Key::Space => 0x31, Key::Backspace => 0x33, Key::Delete => 0x75,
        Key::ArrowUp => 0x7E, Key::ArrowDown => 0x7D, Key::ArrowLeft => 0x7B, Key::ArrowRight => 0x7C,
        _ => return None,
    };
    let bit = |on: bool, bit: u32| if on { bit } else { 0 };
    let mods = binding.mods;
    Some((code, bit(mods.command, 1 << 8) | bit(mods.shift, 1 << 9) | bit(mods.alt, 1 << 11) | bit(mods.ctrl, 1 << 12)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carbon_codes_and_modifiers() {
        let default = Keymap::default().primary(Action::AgentsAnywhere);
        assert_eq!(carbon(&default), Some((0x26, 0x1900)), "⌃⌥⌘J");
        assert_eq!(carbon(&Keymap::default().primary(Action::RunCommand)), Some((0x31, 0x1900)), "⌃⌥⌘Space");
        assert_eq!(carbon(&Binding::parse("cmd+shift+space").unwrap()), Some((0x31, 0x300)));
    }

    #[test]
    fn every_recordable_key_has_a_code() {
        for key in Key::ALL {
            let binding = Binding::from_event(*key, egui::Modifiers::COMMAND | egui::Modifiers::ALT);
            assert!(binding.check().is_err() || carbon(&binding).is_some(), "{key:?}");
        }
    }
}
