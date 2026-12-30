//! What there is to say after a save.

use super::session::SaveOutcome;

/// The first sentence of the notice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Main {
    Saved,
    /// The first save over an original.
    SavedOver,
    /// What was covered is gone for good.
    Final,
    /// Under a new name; `covered` when the original still shows what was covered.
    SavedAs {
        covered: bool,
    },
}

/// What the toast says after a save.
#[derive(Debug, PartialEq, Eq)]
pub struct SaveNote {
    pub main: Main,
    /// Another name for the file still has the old picture.
    pub other_names: bool,
    /// The clipboard history may still have the original.
    pub clipboard_history: bool,
    /// Holds something the user must be able to read, so the toast stays longer.
    pub important: bool,
}

/// The note for a save. `first_save` and `first_redaction` are true until the user has seen the note about their
/// first save and their first redaction.
pub fn save_note(
    outcome: SaveOutcome,
    redacted: bool,
    first_save: bool,
    first_redaction: bool,
) -> SaveNote {
    let main = if outcome.original_kept {
        Main::SavedAs { covered: redacted }
    } else if redacted {
        Main::Final
    } else if first_save {
        Main::SavedOver
    } else {
        Main::Saved
    };
    let plain = matches!(main, Main::Saved | Main::SavedAs { covered: false });
    let clipboard_history = redacted && first_redaction;
    SaveNote {
        main,
        other_names: outcome.other_names,
        clipboard_history,
        important: !plain || outcome.other_names || clipboard_history,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OVER: SaveOutcome = SaveOutcome {
        original_kept: false,
        other_names: false,
        replaced_original: true,
    };
    #[test]
    fn a_save_that_covered_something_says_it_is_final_every_time() {
        for first in [true, false] {
            let n = save_note(OVER, true, first, false);
            assert_eq!(n.main, Main::Final);
            assert!(n.important);
        }
    }
}
