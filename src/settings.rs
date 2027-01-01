//! The user's saved choices.
//!
//! Stored as RON in `$XDG_CONFIG_HOME/cosmic-ext-astrograph/settings.ron`. Each field is read on its own, so one
//! bad or missing field costs only that field.

use std::collections::HashMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use serde::{Deserialize, Serialize};

use crate::geometry::Rect;

pub const APP_DIR: &str = "cosmic-ext-astrograph";
pub const FILE_NAME: &str = "settings.ron";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SaveTo {
    /// `Screenshots` inside the user's Pictures folder.
    #[default]
    Screenshots,
    Desktop,
    Clipboard,
    Folder(PathBuf),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Timer {
    #[default]
    None,
    Secs5,
    Secs10,
}

impl Timer {
    pub fn seconds(self) -> u32 {
        match self {
            Timer::None => 0,
            Timer::Secs5 => 5,
            Timer::Secs10 => 10,
        }
    }
}

/// What a finished recording is encoded to again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MakeSmaller {
    #[default]
    Off,
    /// Plays nearly everywhere.
    H265,
    /// Smaller still, for fewer players.
    Av1,
}

impl MakeSmaller {
    /// Whether a recording becomes AV1 when the user asks for it to be made smaller.
    pub fn av1(self) -> bool {
        self == MakeSmaller::Av1
    }
}

/// The last region taken, with the name of the screen it was on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RememberedRegion {
    pub screen: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// The screen's logical size when this was taken; a screen of another size no longer fits the rectangle.
    /// `(0, 0)` means unknown, which never matches.
    #[serde(default)]
    pub screen_size: (i32, i32),
}

impl RememberedRegion {
    pub fn new(screen: &str, rect: Rect) -> Self {
        Self {
            screen: screen.to_owned(),
            x: rect.x,
            y: rect.y,
            w: rect.w,
            h: rect.h,
            screen_size: (0, 0),
        }
    }

    /// The region with the logical size of the screen it was drawn on.
    pub fn on_screen_of_size(mut self, size: (i32, i32)) -> Self {
        self.screen_size = size;
        self
    }

    pub fn rect(&self) -> Rect {
        Rect::new(self.x, self.y, self.w, self.h)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub save_to: SaveTo,
    /// What "With Ctrl" says; `None` while never chosen (see [`crate::place::other_place`]).
    pub ctrl_to: Option<SaveTo>,
    pub timer: Timer,
    pub show_pointer: bool,
    /// The pointer in a recording.
    pub show_pointer_in_video: bool,
    /// A ring around the pointer in a recording that shows it.
    pub highlight_pointer: bool,
    /// H.265 instead of H.264: wide screens at full size, in a file that fewer programs open.
    pub record_h265: bool,
    /// Whether and how each finished recording is made smaller.
    pub make_smaller: MakeSmaller,
    /// What the computer plays, in a recording.
    pub record_system_sound: bool,
    /// The default microphone, in a recording.
    pub record_microphone: bool,
    pub remember_selection: bool,
    pub last_region: Option<RememberedRegion>,
    pub show_thumbnail: bool,
    pub copy_to_clipboard: bool,
    /// The first-run offer to set up the keys was answered (set up or declined).
    pub keys_offer_answered: bool,
    /// The magnifier beside the pointer during selection. Off by default; the Z key flips it for one selection.
    pub show_magnifier: bool,
    /// A shutter sound when a picture is taken.
    pub shutter_sound: bool,
    /// A picture has been taken: the selection no longer says how.
    pub picture_taken: bool,
    /// Whether the question about adding the Ctrl keys to keys set up before them was answered.
    pub ctrl_keys_offer_answered: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            save_to: SaveTo::default(),
            ctrl_to: None,
            timer: Timer::default(),
            show_pointer: false,
            show_pointer_in_video: true,
            highlight_pointer: false,
            record_h265: false,
            make_smaller: MakeSmaller::Off,
            record_system_sound: false,
            record_microphone: false,
            remember_selection: false,
            last_region: None,
            show_thumbnail: true,
            copy_to_clipboard: true,
            keys_offer_answered: false,
            show_magnifier: false,
            shutter_sound: true,
            picture_taken: false,
            ctrl_keys_offer_answered: false,
        }
    }
}

/// What loading found.
#[derive(Debug)]
pub struct Loaded {
    pub settings: Settings,
    /// Where an unreadable or partly broken file was moved to. The next [`Settings::save`] writes a fresh one.
    pub set_aside: Option<PathBuf>,
    /// Fields that were broken, or a note on why the whole file was.
    pub problems: Vec<String>,
    /// Why an existing file could not be read at all. The file is left as it is, so callers that write must
    /// not replace it.
    pub unreadable: Option<io::ErrorKind>,
}

pub fn settings_path(config_home: &Path) -> PathBuf {
    config_home.join(APP_DIR).join(FILE_NAME)
}

impl Settings {
    /// Reads `path`. A missing file gives the defaults. A file with broken fields gives the good fields, the
    /// defaults for the rest, and is moved to a `.broken` name beside it.
    pub fn load(path: &Path) -> Loaded {
        let bytes = match fs::read(path) {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Loaded {
                    settings: Settings::default(),
                    set_aside: None,
                    problems: vec![],
                    unreadable: None,
                };
            }
            Err(e) => {
                let problems = vec![format!("cannot read {}: {e}", path.display())];
                return Loaded {
                    settings: Settings::default(),
                    set_aside: None,
                    problems,
                    unreadable: Some(e.kind()),
                };
            }
        };
        let (settings, problems) = match String::from_utf8(bytes) {
            Ok(text) => Settings::parse(&text),
            Err(_) => (
                Settings::default(),
                vec!["the file is not UTF-8 text".to_owned()],
            ),
        };
        let set_aside = if problems.is_empty() {
            None
        } else {
            set_aside(path).ok()
        };
        Loaded {
            settings,
            set_aside,
            problems,
            unreadable: None,
        }
    }

    /// Parses RON text field by field. Returns the settings and what was wrong.
    pub fn parse(text: &str) -> (Settings, Vec<String>) {
        let mut problems = Vec::new();
        let mut s = Settings::default();
        let text = strip_comments(text);
        let Some((fields, closed)) = split_fields(&text) else {
            problems.push("not a RON struct".to_owned());
            return (s, problems);
        };
        if !closed {
            problems.push("file ends early".to_owned());
        }
        let get = |name: &str| fields.get(name).copied();
        macro_rules! read {
            ($field:ident) => {
                if let Some(v) = get(stringify!($field)) {
                    match ron::from_str(v) {
                        Ok(parsed) => s.$field = parsed,
                        Err(e) => problems.push(format!("{}: {e}", stringify!($field))),
                    }
                }
            };
        }
        read!(save_to);
        read!(ctrl_to);
        read!(timer);
        read!(show_pointer);
        read!(show_pointer_in_video);
        read!(highlight_pointer);
        read!(record_h265);
        read!(make_smaller);
        read!(record_system_sound);
        read!(record_microphone);
        read!(remember_selection);
        read!(last_region);
        read!(show_thumbnail);
        read!(copy_to_clipboard);
        read!(keys_offer_answered);
        read!(show_magnifier);
        read!(shutter_sound);
        read!(picture_taken);
        read!(ctrl_keys_offer_answered);
        (s, problems)
    }

    /// Writes the file atomically: a temp file in the same folder, then a rename over the old one.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let dir = path
            .parent()
            .ok_or_else(|| io::Error::other("settings path has no folder"))?;
        fs::create_dir_all(dir)?;
        let text = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())
            .map_err(io::Error::other)?;
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let tmp = dir.join(format!(
            ".{FILE_NAME}.{}-{}.tmp",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let result = (|| {
            let mut f = fs::File::create(&tmp)?;
            f.write_all(text.as_bytes())?;
            f.sync_all()?;
            fs::rename(&tmp, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        result
    }
}

/// Reads the settings, applies `change` and writes them back, so a change to one field never loses the others.
///
/// Writers in this process take turns, so two threads changing different fields never overwrite each other.
pub fn update(path: &Path, change: impl FnOnce(&mut Settings)) -> io::Result<()> {
    static WRITERS: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn = WRITERS.lock().unwrap_or_else(|e| e.into_inner());
    let loaded = Settings::load(path);
    if let Some(kind) = loaded.unreadable {
        return Err(io::Error::new(
            kind,
            "the settings file cannot be read and is left as it is",
        ));
    }
    let mut settings = loaded.settings;
    change(&mut settings);
    settings.save(path)
}

/// Moves `path` to `<path>.broken`, or `.broken-2` and so on, never replacing an earlier one.
fn set_aside(path: &Path) -> io::Result<PathBuf> {
    for n in 1..1000 {
        let mut name = path.as_os_str().to_owned();
        name.push(if n == 1 {
            ".broken".to_owned()
        } else {
            format!(".broken-{n}")
        });
        let aside = PathBuf::from(name);
        match fs::hard_link(path, &aside) {
            Ok(()) => {
                fs::remove_file(path)?;
                return Ok(aside);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::from(io::ErrorKind::AlreadyExists))
}

/// The text with `//` and `/* */` comments replaced by spaces; strings are left alone.
fn strip_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, chars.peek()) {
            ('"', _) => {
                out.push(c);
                while let Some(c) = chars.next() {
                    out.push(c);
                    if c == '\\' {
                        out.extend(chars.next());
                    } else if c == '"' {
                        break;
                    }
                }
            }
            ('/', Some('/')) => {
                while chars.next_if(|&c| c != '\n').is_some() {}
                out.push(' ');
            }
            ('/', Some('*')) => {
                chars.next();
                let mut prev = ' ';
                for c in chars.by_ref() {
                    if prev == '*' && c == '/' {
                        break;
                    }
                    prev = c;
                }
                out.push(' ');
            }
            _ => out.push(c),
        }
    }
    out
}

/// The top-level `name: value` pairs of a RON struct, as text, and whether the closing parenthesis was found.
/// `None` when the text is not a struct in parentheses. Strings, comments and nesting are skipped over; pairs
/// that cannot be read are left out, and so is the last pair of a file that ends early.
fn split_fields(text: &str) -> Option<(HashMap<&str, &str>, bool)> {
    let open = text.find('(')?;
    if !text[..open]
        .trim()
        .chars()
        .all(|c| c.is_alphanumeric() || c == '_')
    {
        return None;
    }
    let body = &text[open + 1..];
    let bytes = body.as_bytes();
    let mut entries: Vec<&str> = Vec::new();
    let (mut depth, mut start, mut i) = (0usize, 0usize, 0usize);
    let mut closed = false;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' {
                    i += if bytes[i] == b'\\' { 2 } else { 1 };
                }
            }
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                if depth == 0 {
                    entries.push(&body[start..i]);
                    closed = true;
                    break;
                }
                depth -= 1;
            }
            b',' if depth == 0 => {
                entries.push(&body[start..i]);
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    let mut fields = HashMap::new();
    for entry in entries {
        if let Some((name, value)) = entry.split_once(':') {
            let name = name.trim();
            if !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_') {
                fields.insert(name, value.trim());
            }
        }
    }
    Some((fields, closed))
}

/// The folder the key receipt lives in: `$XDG_STATE_HOME/cosmic-ext-astrograph`, else
/// `$HOME/.local/state/cosmic-ext-astrograph`.
pub fn state_dir() -> Option<PathBuf> {
    let var = |k: &str| {
        std::env::var_os(k)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let base = var("XDG_STATE_HOME").or_else(|| var("HOME").map(|h| h.join(".local/state")))?;
    Some(base.join(crate::settings::APP_DIR))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn custom() -> Settings {
        Settings {
            save_to: SaveTo::Folder(PathBuf::from("/data/shots \"x\"")),
            timer: Timer::Secs10,
            show_pointer: true,
            show_pointer_in_video: false,
            highlight_pointer: true,
            record_h265: true,
            make_smaller: MakeSmaller::Av1,
            record_system_sound: true,
            record_microphone: true,
            remember_selection: true,
            last_region: Some(
                RememberedRegion::new("DP-1", Rect::new(10.5, 20.0, 300.0, 200.25))
                    .on_screen_of_size((3440, 1440)),
            ),
            show_thumbnail: false,
            copy_to_clipboard: false,
            keys_offer_answered: true,
            picture_taken: true,
            ctrl_to: Some(SaveTo::Desktop),
            ctrl_keys_offer_answered: true,
            show_magnifier: true,
            shutter_sound: false,
        }
    }

    #[test]
    fn save_then_load_round_trips() {
        let tmp = tempfile::tempdir().unwrap();
        let path = settings_path(tmp.path());
        custom().save(&path).unwrap();
        let loaded = Settings::load(&path);
        assert_eq!(loaded.settings, custom());
        assert!(loaded.problems.is_empty());
        assert_eq!(loaded.set_aside, None);
    }

    #[test]
    fn a_failed_save_keeps_the_old_file() {
        let tmp = tempfile::tempdir().unwrap();
        let path = settings_path(tmp.path());
        custom().save(&path).unwrap();
        let before = fs::read(&path).unwrap();
        // A folder where the file should go makes the final rename fail.
        let blocked = tmp.path().join("blocked").join(FILE_NAME);
        fs::create_dir_all(&blocked).unwrap();
        assert!(Settings::default().save(&blocked).is_err());
        assert_eq!(fs::read_dir(blocked.parent().unwrap()).unwrap().count(), 1);
        assert_eq!(fs::read(&path).unwrap(), before);
    }

    #[test]
    fn one_broken_field_loses_only_itself() {
        let tmp = tempfile::tempdir().unwrap();
        let path = settings_path(tmp.path());
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let text = "(\n    save_to: Desktop,\n    timer: Banana,\n    show_pointer: true,\n    show_thumbnail: 7,\n    show_magnifier: true,\n)";
        fs::write(&path, text).unwrap();
        let loaded = Settings::load(&path);
        assert_eq!(
            loaded.settings,
            Settings {
                save_to: SaveTo::Desktop,
                show_pointer: true,
                show_magnifier: true,
                ..Settings::default()
            }
        );
        assert_eq!(loaded.problems.len(), 2);
        let aside = loaded.set_aside.unwrap();
        assert_eq!(fs::read_to_string(&aside).unwrap(), text);
        assert!(!path.exists());
    }

    #[test]
    fn garbage_gives_defaults_and_is_kept_aside() {
        let tmp = tempfile::tempdir().unwrap();
        let path = settings_path(tmp.path());
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "this is { not ron").unwrap();
        let loaded = Settings::load(&path);
        assert_eq!(loaded.settings, Settings::default());
        assert!(!loaded.problems.is_empty());
        assert_eq!(
            fs::read_to_string(loaded.set_aside.unwrap()).unwrap(),
            "this is { not ron"
        );
    }

    #[test]
    fn a_writer_waits_for_one_holding_its_copy() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.ron");
        let (inside, wait) = std::sync::mpsc::channel::<()>();
        let a = path.clone();
        let t1 = std::thread::spawn(move || {
            update(&a, |s| {
                inside.send(()).unwrap();
                std::thread::sleep(std::time::Duration::from_millis(300));
                s.timer = Timer::Secs5;
            })
            .unwrap();
        });
        wait.recv().unwrap();
        update(&path, |s| s.keys_offer_answered = true).unwrap();
        t1.join().unwrap();
        let got = Settings::load(&path).settings;
        assert_eq!((got.timer, got.keys_offer_answered), (Timer::Secs5, true));
    }

    #[test]
    fn a_file_that_cannot_be_read_is_never_replaced_by_an_update() {
        use std::os::unix::fs::PermissionsExt;
        assert_ne!(
            unsafe { libc::geteuid() },
            0,
            "permissions do not bind root"
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.ron");
        fs::write(&path, "(timer: Secs5)").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
        let err = update(&path, |s| s.show_pointer = true).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "(timer: Secs5)");
        assert!(
            fs::read_dir(dir.path()).unwrap().count() == 1,
            "no temp file is left behind"
        );
    }
}
