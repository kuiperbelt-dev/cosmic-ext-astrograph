//! The words shown after a save.

use std::path::Path;

use super::session::SaveOutcome;

const FIRST_SAVE: &str = "Saved over the original";
const FINAL: &str = "Saved. What you covered is final";
const CLIPBOARD_HISTORY: &str = ". Clipboard history may still have the original";
const OTHER_NAMES: &str = ". Another name for this file still has the old picture";

/// What the toast says after a save.
#[derive(Debug, PartialEq, Eq)]
pub struct SaveNote {
    pub text: String,
    /// Holds something the user must be able to read, so the toast stays longer.
    pub important: bool,
}

/// The note for a save. `name` is the file written. `first_save` and `first_redaction` are true until the user
/// has seen the note about their first save and their first redaction.
pub fn save_note(
    outcome: SaveOutcome,
    name: &str,
    redacted: bool,
    first_save: bool,
    first_redaction: bool,
) -> SaveNote {
    let mut text = if outcome.original_kept {
        let mut t = format!("Saved as {name}");
        if redacted {
            t.push_str(". The original still shows what you covered");
        }
        t
    } else if redacted {
        FINAL.to_string()
    } else if first_save {
        FIRST_SAVE.to_string()
    } else {
        "Saved".to_string()
    };
    let plain = text == "Saved" || (outcome.original_kept && !redacted);
    let mut important = !plain;
    if outcome.other_names {
        text.push_str(OTHER_NAMES);
        important = true;
    }
    if redacted && first_redaction {
        text.push_str(CLIPBOARD_HISTORY);
        important = true;
    }
    SaveNote { text, important }
}

/// What the question before closing says Save will do: the file `original` that was opened, the file `target`
/// that Save writes, and whether that is a new file beside it.
pub fn close_body(original: &Path, target: &Path, new_file: bool) -> String {
    let name = |p: &Path| {
        p.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let folder = target
        .parent()
        .map(name)
        .filter(|f| !f.is_empty())
        .map(|f| format!(" in {f}"))
        .unwrap_or_default();
    if new_file {
        format!(
            "Save makes {}{folder}. {} stays as it is.",
            name(target),
            name(original)
        )
    } else {
        format!("Save replaces {}{folder}.", name(target))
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
            let n = save_note(OVER, "a.png", true, first, false);
            assert_eq!(n.text, "Saved. What you covered is final");
            assert!(n.important);
        }
    }
}
