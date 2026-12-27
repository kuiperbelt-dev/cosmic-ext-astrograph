//! Which place a picture goes to. The usual key goes to the usual place ("Save to"); the same key with Ctrl goes to
//! the other one ("With Ctrl").

use std::borrow::Cow;

use crate::settings::SaveTo;

/// What a command asked for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    #[default]
    Usual,
    /// `--other`: what "With Ctrl" says.
    Other,
    /// `--copy`: the clipboard alone.
    Copy,
    /// `--save`: a folder, even when the usual place is the clipboard.
    Save,
}

/// The flags of the capture commands.
const FLAGS: [(&str, Place); 3] = [
    ("--other", Place::Other),
    ("--copy", Place::Copy),
    ("--save", Place::Save),
];

impl Place {
    pub fn from_flag(flag: &str) -> Option<Place> {
        FLAGS.iter().find(|(f, _)| *f == flag).map(|(_, p)| *p)
    }

    /// The word in the protocol, `None` for the usual place.
    pub fn word(self) -> Option<&'static str> {
        FLAGS.iter().find(|(_, p)| *p == self).map(|(f, _)| &f[2..])
    }

    pub fn from_word(word: &str) -> Option<Place> {
        FLAGS.iter().find(|(f, _)| &f[2..] == word).map(|(_, p)| *p)
    }

    /// Where a picture goes. `ctrl` is whether Ctrl was held when it was taken in the selection: it gives the
    /// usual place for `--other`, and else whichever of the two places the command would not have used.
    pub fn target(self, save_to: &SaveTo, ctrl_to: Option<&SaveTo>, ctrl: bool) -> SaveTo {
        let other = other_place(save_to, ctrl_to);
        let base = match self {
            Place::Usual => save_to.clone(),
            Place::Other => other.clone(),
            Place::Copy => SaveTo::Clipboard,
            Place::Save => [save_to, &other]
                .into_iter()
                .find(|p| **p != SaveTo::Clipboard)
                .cloned()
                .unwrap_or_default(),
        };
        match ctrl {
            false => base,
            true if self != Place::Other && base == *save_to => other,
            true => save_to.clone(),
        }
    }
}

/// What Ctrl stands for: the choice under "With Ctrl". Never chosen, it is the clipboard, or the Screenshots folder
/// when the clipboard is already the usual place.
pub fn other_place(save_to: &SaveTo, ctrl_to: Option<&SaveTo>) -> SaveTo {
    match ctrl_to {
        Some(chosen) => chosen.clone(),
        None if *save_to == SaveTo::Clipboard => SaveTo::Screenshots,
        None => SaveTo::Clipboard,
    }
}

/// The longest folder name shown at the pointer, in characters.
pub const NAME_CHARS: usize = 24;

/// A place in a word or two, for the line at the pointer.
pub fn short_name(place: &SaveTo) -> Cow<'static, str> {
    match place {
        SaveTo::Screenshots => "Screenshots".into(),
        SaveTo::Desktop => "Desktop".into(),
        SaveTo::Clipboard => "Clipboard".into(),
        SaveTo::Folder(path) => {
            let name = path
                .file_name()
                .map_or_else(|| "Folder".into(), |n| n.to_string_lossy());
            if name.chars().count() > NAME_CHARS {
                let cut: String = name.chars().take(NAME_CHARS - 1).collect();
                format!("{cut}\u{2026}").into()
            } else {
                name.into_owned().into()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use SaveTo::{Clipboard, Desktop, Screenshots};

    fn folder() -> SaveTo {
        SaveTo::Folder("/srv/shots".into())
    }

    #[test]
    fn the_target_for_every_command_with_and_without_ctrl() {
        // (Save to, With Ctrl, command, without Ctrl, with Ctrl)
        let table = [
            (Screenshots, None, Place::Usual, Screenshots, Clipboard),
            (Screenshots, None, Place::Other, Clipboard, Screenshots),
            (Screenshots, None, Place::Copy, Clipboard, Screenshots),
            (Screenshots, None, Place::Save, Screenshots, Clipboard),
            (Clipboard, None, Place::Usual, Clipboard, Screenshots),
            (Clipboard, None, Place::Other, Screenshots, Clipboard),
            (Clipboard, None, Place::Copy, Clipboard, Screenshots),
            (Clipboard, None, Place::Save, Screenshots, Clipboard),
            (Desktop, Some(folder()), Place::Usual, Desktop, folder()),
            (Desktop, Some(folder()), Place::Other, folder(), Desktop),
            (Desktop, Some(folder()), Place::Copy, Clipboard, Desktop),
            (Desktop, Some(folder()), Place::Save, Desktop, folder()),
            (Clipboard, Some(Desktop), Place::Usual, Clipboard, Desktop),
            (Clipboard, Some(Desktop), Place::Save, Desktop, Clipboard),
            (
                Clipboard,
                Some(Clipboard),
                Place::Usual,
                Clipboard,
                Clipboard,
            ),
            (
                Clipboard,
                Some(Clipboard),
                Place::Save,
                Screenshots,
                Clipboard,
            ),
        ];
        for (save_to, ctrl_to, place, plain, ctrl) in table {
            let at = |held| place.target(&save_to, ctrl_to.as_ref(), held);
            assert_eq!(at(false), plain, "{save_to:?} {ctrl_to:?} {place:?}");
            assert_eq!(at(true), ctrl, "{save_to:?} {ctrl_to:?} {place:?} + Ctrl");
        }
    }

    #[test]
    fn the_short_name_of_a_long_folder_is_cut() {
        assert_eq!(short_name(&folder()), "shots");
        let long = SaveTo::Folder("/a/abcdefghijklmnopqrstuvwxyz".into());
        assert_eq!(short_name(&long), "abcdefghijklmnopqrstuvw\u{2026}");
    }
}
