//! Keyboard input through xkbcommon: the compositor's keymap turns key codes into keysyms, so every layout and
//! modifier state works, and the selection sees only the keys it knows.

use super::toolbar::Nav;
use crate::select::{Key, Modifiers};
use std::os::fd::OwnedFd;
use xkbcommon::xkb::{self, Keycode, Keysym, keysyms};

/// The selection's key for a keysym, or `None` for keys it ignores. The keypad's Enter and arrows count, and
/// Shift + Tab (a separate keysym) is Tab.
pub fn key_from_keysym(sym: Keysym) -> Option<Key> {
    Some(match sym.raw() {
        keysyms::KEY_space => Key::Space,
        keysyms::KEY_Return | keysyms::KEY_KP_Enter => Key::Enter,
        keysyms::KEY_Tab | keysyms::KEY_ISO_Left_Tab => Key::Tab,
        keysyms::KEY_Escape => Key::Escape,
        keysyms::KEY_Left | keysyms::KEY_KP_Left => Key::Left,
        keysyms::KEY_Right | keysyms::KEY_KP_Right => Key::Right,
        keysyms::KEY_Up | keysyms::KEY_KP_Up => Key::Up,
        keysyms::KEY_Down | keysyms::KEY_KP_Down => Key::Down,
        _ => return None,
    })
}

/// The toolbar's key for a keysym. Shift + Tab is its own keysym.
pub fn nav_from_keysym(sym: u32) -> Option<Nav> {
    Some(match sym {
        keysyms::KEY_Tab => Nav::Tab,
        keysyms::KEY_ISO_Left_Tab => Nav::BackTab,
        keysyms::KEY_Left | keysyms::KEY_KP_Left => Nav::Left,
        keysyms::KEY_Right | keysyms::KEY_KP_Right => Nav::Right,
        keysyms::KEY_Up | keysyms::KEY_KP_Up => Nav::Up,
        keysyms::KEY_Down | keysyms::KEY_KP_Down => Nav::Down,
        keysyms::KEY_Return | keysyms::KEY_KP_Enter => Nav::Enter,
        keysyms::KEY_space => Nav::Space,
        keysyms::KEY_Escape => Nav::Escape,
        keysyms::KEY_F6 => Nav::Focus,
        keysyms::KEY_o | keysyms::KEY_O => Nav::Options,
        keysyms::KEY_question | keysyms::KEY_F1 => Nav::Keys,
        _ => return None,
    })
}

/// The keys of the open selection, as the list on the overlay shows them.
pub fn help() -> Vec<(String, String)> {
    vec![
        (fl!("help-drag"), fl!("help-drag-does")),
        (fl!("help-space"), fl!("help-space-does")),
        (fl!("help-space-drag"), fl!("help-space-drag-does")),
        (fl!("help-shift-alt"), fl!("help-shift-alt-does")),
        (fl!("help-ctrl"), fl!("help-ctrl-does")),
        (fl!("help-arrows"), fl!("help-arrows-does")),
        (fl!("help-enter"), fl!("help-enter-does")),
        (fl!("help-tab"), fl!("help-tab-does")),
        (fl!("help-o"), fl!("help-o-does")),
        (fl!("help-f6"), fl!("help-f6-does")),
        (fl!("help-v"), fl!("help-v-does")),
        (fl!("help-z"), fl!("help-z-does")),
        (fl!("help-list"), fl!("help-list-does")),
        (fl!("help-esc"), fl!("help-esc-does")),
    ]
}

/// Whether the key is Z on its own (Shift allowed), which shows or hides the magnifier for the open selection.
/// Ctrl+Z and Alt+Z are not ours.
pub fn is_magnifier_key(sym: u32, held: Modifiers) -> bool {
    matches!(sym, keysyms::KEY_z | keysyms::KEY_Z) && !held.ctrl && !held.alt
}

/// Whether the key is V on its own (Shift allowed), which switches between photo and video.
pub fn is_video_key(sym: u32, held: Modifiers) -> bool {
    matches!(sym, keysyms::KEY_v | keysyms::KEY_V) && !held.ctrl && !held.alt
}

/// Whether holding the key repeats it. Only the arrows do; Space and the rest act once.
pub fn repeats(key: Key) -> bool {
    matches!(key, Key::Left | Key::Right | Key::Up | Key::Down)
}

pub struct Keyboard {
    context: xkb::Context,
    state: Option<xkb::State>,
}

// SAFETY: xkbcommon objects are not thread-safe to share but have no thread affinity: whoever owns the
// `Keyboard` is the only one to touch them, so it may move to another thread whole.
unsafe impl Send for Keyboard {}

impl Default for Keyboard {
    fn default() -> Self {
        Keyboard {
            context: xkb::Context::new(xkb::CONTEXT_NO_FLAGS),
            state: None,
        }
    }
}

impl Keyboard {
    /// Loads the keymap the compositor sent in memory `fd` of `size` bytes. A keymap that does not compile
    /// leaves no keymap, so keys are ignored rather than misread.
    pub fn set_keymap_fd(&mut self, fd: OwnedFd, size: usize) -> Result<(), String> {
        // SAFETY: the compositor sends a keymap file it does not change while we read it, and the call maps it
        // privately and read-only.
        let keymap = unsafe {
            xkb::Keymap::new_from_fd(
                &self.context,
                fd,
                size,
                xkb::KEYMAP_FORMAT_TEXT_V1,
                xkb::KEYMAP_COMPILE_NO_FLAGS,
            )
        };
        self.state = None;
        match keymap {
            Ok(Some(keymap)) => {
                self.state = Some(xkb::State::new(&keymap));
                Ok(())
            }
            Ok(None) => Err("the keymap did not compile".into()),
            Err(e) => Err(format!("the keymap could not be read: {e}")),
        }
    }

    /// Uses the keymap for a layout name such as "us", for tests.
    #[cfg(test)]
    pub fn set_layout(&mut self, layout: &str) -> bool {
        let keymap = xkb::Keymap::new_from_names(
            &self.context,
            "evdev",
            "pc105",
            layout,
            "",
            None,
            xkb::KEYMAP_COMPILE_NO_FLAGS,
        );
        self.state = keymap.map(|k| xkb::State::new(&k));
        self.state.is_some()
    }

    /// The selection's key for a Linux input code, as `wl_keyboard.key` reports it.
    pub fn key(&self, evdev_code: u32) -> Option<Key> {
        let state = self.state.as_ref()?;
        key_from_keysym(state.key_get_one_sym(Keycode::new(evdev_code + 8)))
    }

    /// The raw keysym for a Linux input code, 0 when there is no keymap.
    pub fn sym(&self, evdev_code: u32) -> u32 {
        self.state
            .as_ref()
            .map_or(0, |s| s.key_get_one_sym(Keycode::new(evdev_code + 8)).raw())
    }

    /// Applies the compositor's modifier state and returns the modifiers now held.
    pub fn update_mask(
        &mut self,
        depressed: u32,
        latched: u32,
        locked: u32,
        group: u32,
    ) -> Modifiers {
        if let Some(state) = &mut self.state {
            state.update_mask(depressed, latched, locked, 0, 0, group);
        }
        self.modifiers()
    }

    /// Presses or releases a key in the local state, for tests.
    #[cfg(test)]
    pub fn press(&mut self, evdev_code: u32, down: bool) {
        if let Some(state) = &mut self.state {
            let direction = if down {
                xkb::KeyDirection::Down
            } else {
                xkb::KeyDirection::Up
            };
            state.update_key(Keycode::new(evdev_code + 8), direction);
        }
    }

    pub fn modifiers(&self) -> Modifiers {
        let Some(state) = &self.state else {
            return Modifiers::default();
        };
        let active = |name| state.mod_name_is_active(name, xkb::STATE_MODS_EFFECTIVE);
        Modifiers {
            shift: active(xkb::MOD_NAME_SHIFT),
            alt: active(xkb::MOD_NAME_ALT),
            ctrl: active(xkb::MOD_NAME_CTRL),
        }
    }
}

/// Leaves out the Ctrl that is still down from the shortcut that opened the selection: Ctrl+Print is often held until
/// the drag is over. Ctrl counts once it has been up.
#[derive(Debug, Default)]
pub struct FreshCtrl {
    was_up: bool,
}

impl FreshCtrl {
    pub fn filter(&mut self, now: Modifiers) -> Modifiers {
        self.was_up |= !now.ctrl;
        Modifiers {
            ctrl: now.ctrl && self.was_up,
            ..now
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctrl_from_the_shortcut_counts_only_after_it_was_let_go() {
        let ctrl = |on, shift| Modifiers {
            ctrl: on,
            shift,
            ..Modifiers::default()
        };
        let seen = |events: &[(bool, bool)]| {
            let mut fresh = FreshCtrl::default();
            events
                .iter()
                .map(|&(c, s)| fresh.filter(ctrl(c, s)))
                .collect::<Vec<_>>()
        };
        // Held from the start, with Shift coming and going, then let go and pressed again.
        assert_eq!(
            seen(&[(true, true), (true, false), (false, false), (true, false)]),
            [
                ctrl(false, true),
                ctrl(false, false),
                ctrl(false, false),
                ctrl(true, false)
            ]
        );
        // Not held at the start.
        assert_eq!(
            seen(&[(false, false), (true, false)]),
            [ctrl(false, false), ctrl(true, false)]
        );
    }

    // Linux input codes
    const ESC: u32 = 1;
    const SPACE: u32 = 57;
    const LEFT: u32 = 105;
    const A: u32 = 30;

    fn keyboard(layout: &str) -> Keyboard {
        let mut k = Keyboard::default();
        assert!(k.set_layout(layout), "layout {layout}");
        k
    }

    #[test]
    fn the_same_physical_keys_work_in_a_cyrillic_layout() {
        let k = keyboard("ru");
        assert_eq!(k.key(SPACE), Some(Key::Space));
        assert_eq!(k.key(ESC), Some(Key::Escape));
        assert_eq!(k.key(LEFT), Some(Key::Left));
        assert_eq!(k.key(A), None);
    }
}
