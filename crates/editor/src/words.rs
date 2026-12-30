//! The editor's words for the kinds the library returns.

use std::path::Path;

use cosmic_ext_astrograph::editor::io::{OpenError, SaveError};
use cosmic_ext_astrograph::editor::keys::{Cmd, Group, Press, Shortcut, Tool};
use cosmic_ext_astrograph::editor::notes::{Main, SaveNote};

pub fn tool(t: Tool) -> String {
    match t {
        Tool::Select => fl!("tool-select"),
        Tool::Arrow => fl!("tool-arrow"),
        Tool::Line => fl!("tool-line"),
        Tool::Rect => fl!("tool-rectangle"),
        Tool::Ellipse => fl!("tool-ellipse"),
        Tool::Pen => fl!("tool-pen"),
        Tool::Highlighter => fl!("tool-highlighter"),
        Tool::Text => fl!("tool-text"),
        Tool::Step => fl!("tool-step"),
        Tool::Redact => fl!("tool-hide"),
        Tool::Crop => fl!("tool-crop"),
        Tool::Grab => fl!("tool-grab"),
    }
}

pub fn group(g: Group) -> String {
    match g {
        Group::File => fl!("group-file"),
        Group::Edit => fl!("group-edit"),
        Group::View => fl!("group-view"),
    }
}

/// What the list of keys calls a command of the table.
pub fn command(cmd: &Cmd) -> String {
    match cmd {
        Cmd::Open => fl!("key-open"),
        Cmd::Save => fl!("save"),
        Cmd::SaveAs => fl!("key-save-as"),
        Cmd::Close => fl!("quit"),
        Cmd::Undo => fl!("undo"),
        Cmd::Redo => fl!("redo"),
        Cmd::Copy => fl!("copy-picture"),
        Cmd::CopyText => fl!("copy-text"),
        Cmd::DeleteSelected => fl!("delete-mark"),
        Cmd::ApplyCrop => fl!("key-crop"),
        Cmd::Deselect => fl!("key-deselect"),
        Cmd::ZoomFit => fl!("fit-window"),
        Cmd::ZoomIn => fl!("zoom-in"),
        Cmd::ZoomOut => fl!("zoom-out"),
        Cmd::Shortcuts => fl!("keys-title"),
        // Not in the table of keys.
        Cmd::Tool(_)
        | Cmd::Type(_)
        | Cmd::Newline
        | Cmd::EraseChar
        | Cmd::DeleteChar
        | Cmd::Caret(..)
        | Cmd::SelectAll
        | Cmd::Paste
        | Cmd::FinishText
        | Cmd::CancelText => String::new(),
    }
}

/// How the key of a shortcut is written.
pub fn key(s: &Shortcut) -> String {
    match s.press {
        Press::Delete => fl!("key-delete"),
        Press::Escape => fl!("key-esc"),
        Press::Enter => fl!("key-enter"),
        Press::Letters(_) | Press::F1 => s.shown.to_owned(),
    }
}

/// Keys that are not commands of their own, while typing a text mark and between the controls: the group, what
/// the key does, and the key.
pub fn other_keys() -> [(String, String, String); 8] {
    let typing = || fl!("group-typing");
    let controls = || fl!("group-controls");
    let zoomed = || fl!("group-zoomed");
    [
        (typing(), fl!("typing-finish"), fl!("typing-finish-keys")),
        (typing(), fl!("typing-line"), fl!("key-enter")),
        (typing(), fl!("typing-undo"), fl!("typing-undo-keys")),
        (typing(), fl!("typing-select"), fl!("typing-select-keys")),
        (controls(), fl!("controls-move"), fl!("controls-move-keys")),
        (controls(), fl!("controls-press"), fl!("key-enter")),
        (zoomed(), fl!("zoomed-move"), fl!("zoomed-move-keys")),
        (zoomed(), fl!("zoomed-zoom"), fl!("zoomed-zoom-keys")),
    ]
}

/// The toast after a save of the file `name`.
pub fn save_note(note: &SaveNote, name: &str) -> String {
    let mut text = match note.main {
        Main::Saved => fl!("saved"),
        Main::SavedOver => fl!("saved-over"),
        Main::Final => fl!("saved-final"),
        Main::SavedAs { covered: false } => fl!("saved-as", name = name),
        Main::SavedAs { covered: true } => fl!("saved-as-covered", name = name),
    };
    let more = [
        note.other_names.then(|| fl!("note-other-names")),
        note.clipboard_history
            .then(|| fl!("note-clipboard-history")),
    ];
    for second in more.into_iter().flatten() {
        text = fl!("note-join", first = text, second = second);
    }
    text
}

/// What the question before closing says Save will do: the file `original` that was opened, the file `target`
/// that Save writes, and whether that is a new file beside it.
pub fn close_body(original: &Path, target: &Path, new_file: bool) -> String {
    let file_name = |p: &Path| {
        p.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let folder = target.parent().map(file_name).filter(|f| !f.is_empty());
    let name = file_name(target);
    match (new_file, folder) {
        (true, None) => fl!("close-new", name = name, original = file_name(original)),
        (true, Some(folder)) => fl!(
            "close-new-in",
            name = name,
            original = file_name(original),
            folder = folder
        ),
        (false, None) => fl!("close-replace", name = name),
        (false, Some(folder)) => fl!("close-replace-in", name = name, folder = folder),
    }
}

pub fn open_error(e: &OpenError) -> String {
    match e {
        OpenError::Missing => fl!("open-missing"),
        OpenError::NotAPicture => fl!("open-not-a-picture"),
        OpenError::Denied => fl!("open-denied"),
        OpenError::Unreadable(why) => fl!("open-unreadable", why = why.as_str()),
    }
}

pub fn save_error(e: &SaveError) -> String {
    match e {
        SaveError::Vanished => fl!("save-vanished"),
        SaveError::ReadOnly => fl!("save-read-only"),
        SaveError::Changed => fl!("save-changed"),
        SaveError::Exists => fl!("save-exists"),
        SaveError::BadName => fl!("save-bad-name"),
        SaveError::NoFolder => fl!("save-no-folder"),
        SaveError::Full => fl!("save-full"),
        SaveError::NoFreeName => fl!("save-no-free-name"),
        SaveError::Other(why) => fl!("save-other", why = why.as_str()),
    }
}
