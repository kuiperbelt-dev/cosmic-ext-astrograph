//! `keys install | remove | status`: binds Super + Shift + S and takes over COSMIC's Screenshot action, through
//! `cosmic-shortcuts`, and remembers how to undo it.
//!
//! The undo record (a `Receipt`) is stored in the state folder. Later installs merge into it, so `remove` goes
//! back to what the user had before the first install.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use cosmic_shortcuts::{Binding, Error, Lookup, Paths, Receipt, Request, Undone};

use crate::place::Place;

pub const BINARY: &str = env!("CARGO_PKG_NAME");
const RECEIPT_FILE: &str = "shortcuts-receipt";
const SCREENSHOT_ACTION: &str = "Screenshot";
const DESCRIPTION: &str = "Astrograph";

/// Directories every session's PATH has.
const SYSTEM_PATH: [&str; 3] = ["/usr/local/bin", "/usr/bin", "/bin"];

/// What one key should run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Want {
    pub key: &'static str,
    pub verb: &'static str,
}

/// Super + Shift + S, Shift + Print Screen (the desktop) and Alt + Print Screen (the active window), plus the
/// Mac-style trio when asked; then each with Ctrl, for the other place. Ctrl + Print Screen is among them: Print
/// Screen itself is COSMIC's Screenshot action.
pub fn wanted(mac: bool) -> Vec<Want> {
    let mut keys = vec![Want {
        key: "Super+Shift+S",
        verb: "region",
    }];
    keys.extend([
        Want {
            key: "Shift+Print",
            verb: "desktop",
        },
        Want {
            key: "Alt+Print",
            verb: "window --active",
        },
    ]);
    if mac {
        keys.extend([
            Want {
                key: "Super+Shift+3",
                verb: "desktop",
            },
            Want {
                key: "Super+Shift+4",
                verb: "region",
            },
            Want {
                key: "Super+Shift+5",
                verb: "region",
            },
        ]);
    }
    let ctrl = |key, verb| Want { key, verb };
    keys.extend([
        ctrl("Ctrl+Super+Shift+S", "region --other"),
        ctrl("Ctrl+Print", "region --other"),
        ctrl("Ctrl+Shift+Print", "desktop --other"),
        ctrl("Ctrl+Alt+Print", "window --active --other"),
    ]);
    if mac {
        keys.extend([
            ctrl("Ctrl+Super+Shift+3", "desktop --other"),
            ctrl("Ctrl+Super+Shift+4", "region --other"),
            ctrl("Ctrl+Super+Shift+5", "region --other"),
        ]);
    }
    keys
}

fn is_ctrl(want: &Want) -> bool {
    want.key.starts_with("Ctrl+")
}

/// The command to bind: the bare name when `exe` is the one a system PATH finds, else its absolute path.
pub fn command_base(exe: &Path, system_dirs: &[&str]) -> Result<String, String> {
    let canonical = exe
        .canonicalize()
        .map_err(|e| format!("cannot find the program: {e}"))?;
    let on_path = system_dirs.iter().any(|d| {
        Path::new(d)
            .join(BINARY)
            .canonicalize()
            .is_ok_and(|p| p == canonical)
    });
    if on_path {
        return Ok(BINARY.to_owned());
    }
    let text = canonical.to_string_lossy().into_owned();
    // The shortcut runs through a shell.
    if !text
        .chars()
        .all(|c| c.is_alphanumeric() || "/._-+".contains(c))
    {
        return Err(format!(
            "the program's path has spaces or other marks a shortcut cannot hold; install it in {} instead",
            SYSTEM_PATH[0]
        ));
    }
    Ok(text)
}

/// Where everything is, so tests can point it at a scratch folder.
pub struct Setup {
    pub paths: Paths,
    pub receipt: PathBuf,
    /// The command base from [`command_base`].
    pub program: String,
}

impl Setup {
    pub fn from_env() -> Result<Setup, String> {
        let paths = Paths::from_env().ok_or("no HOME or XDG_CONFIG_HOME")?;
        let dir = crate::log::state_dir().ok_or("no HOME or XDG_STATE_HOME")?;
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        Ok(Setup {
            paths,
            receipt: dir.join(RECEIPT_FILE),
            program: command_base(&exe, &SYSTEM_PATH)?,
        })
    }

    fn command(&self, verb: &str) -> String {
        format!("{} {verb}", self.program)
    }
}

fn read_receipt(path: &Path) -> Result<Option<Receipt>, String> {
    match fs::read_to_string(path) {
        Ok(text) => Receipt::from_text(&text)
            .map(Some)
            .map_err(|e| format!("{} is damaged ({e}); it was left alone", path.display())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("cannot read {}: {e}", path.display())),
    }
}

/// Writes the receipt through a temp file, so a crash never leaves half of one.
fn write_receipt(path: &Path, receipt: &Receipt) -> io::Result<()> {
    let dir = path.parent().ok_or_else(|| io::Error::other("no folder"))?;
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".receipt-{}.tmp", std::process::id()));
    let result = (|| {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(receipt.to_text().as_bytes())?;
        f.sync_all()?;
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// The lines `install` prints, and whether anything was refused.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub lines: Vec<String>,
    pub refused: bool,
}

/// What COSMIC's Screenshot action runs when nothing overrides it.
const COSMIC_SCREENSHOT: &str = "cosmic-screenshot";
/// Every capture command this program binds, including those of older versions, each with or without a place.
const VERBS: [&str; 5] = ["region", "window", "screen", "desktop", "window --active"];

fn is_our_verb(text: &str) -> bool {
    let verb = text
        .rsplit_once(' ')
        .filter(|(_, flag)| Place::from_flag(flag).is_some())
        .map_or(text, |(verb, _)| verb);
    VERBS.contains(&verb)
}

/// A command this program wrote into a shortcut, taken apart.
#[derive(Debug, PartialEq, Eq)]
struct Ours {
    program: String,
    /// What runs when the program is not there; `None` for the plain `program verb` form.
    fallback: Option<String>,
}

/// The command to bind. With a `fallback` it is a shell snippet (COSMIC runs shortcut commands
/// with `/bin/sh -c`): the program takes over when it exists and its exit status is the
/// command's, so a canceled screenshot never starts the fallback; otherwise the fallback runs.
/// `fi` sits on its own line so a fallback ending in `&` or a `# comment` stays valid.
fn build_command(program: &str, verb: &str, fallback: Option<&str>) -> String {
    match fallback {
        None => format!("{program} {verb}"),
        Some(f) => {
            format!("if command -v {program} >/dev/null; then exec {program} {verb}; else {f}\nfi")
        }
    }
}

/// Recognizes both forms [`build_command`] writes, whatever program path they hold.
fn parse_ours(command: &str) -> Option<Ours> {
    let is_ours_program = |p: &str| p.rsplit('/').next() == Some(BINARY) && !p.contains(' ');
    if let Some(rest) = command.strip_prefix("if command -v ") {
        let (program, rest) = rest.split_once(" >/dev/null; then exec ")?;
        let rest = rest.strip_prefix(program)?.strip_prefix(' ')?;
        let (verb, rest) = rest.split_once("; else ")?;
        let fallback = rest.strip_suffix("\nfi")?;
        return (is_ours_program(program) && is_our_verb(verb)).then(|| Ours {
            program: program.to_owned(),
            fallback: Some(fallback.to_owned()),
        });
    }
    let (program, verb) = command.split_once(' ')?;
    (is_ours_program(program) && is_our_verb(verb)).then(|| Ours {
        program: program.to_owned(),
        fallback: None,
    })
}

/// Whether `command` is one this program wrote: one of the receipt's, or either form.
fn is_ours(command: &str, recorded: &[String]) -> bool {
    recorded.iter().any(|c| c == command) || parse_ours(command).is_some()
}

/// What a command of ours falls back to: its own fallback, else what the record kept as the
/// user's earlier command.
fn fallback_of(command: &str, recorded_previous: Option<String>) -> Option<String> {
    parse_ours(command)
        .and_then(|o| o.fallback)
        .or(recorded_previous)
}

/// The shortcut changes one install would make, worked out from reads alone.
struct Plan {
    /// One request per wanted key, with the commands that count as ours on it.
    keys: Vec<(Want, Binding, String, Vec<String>)>,
    /// The change to the Screenshot action, when it is taken over too.
    action: Option<ActionPlan>,
}

struct ActionPlan {
    command: String,
    owned: Vec<String>,
    /// What the Screenshot action ran before and is not ours.
    was: Option<String>,
}

fn plan(setup: &Setup, stored: &Receipt, wants: Vec<Want>, action: bool) -> Result<Plan, String> {
    let mut keys = Vec::new();
    for want in wants {
        let binding = Binding::parse(want.key).map_err(|e| e.to_string())?;
        let name = binding.to_string();
        let mut owned = stored.key_commands(&name);
        let mut fallback = None;
        if let Lookup::Bound { action, .. } =
            cosmic_shortcuts::lookup(&setup.paths, &binding).map_err(|e| e.to_string())?
            && let Some(current) = cosmic_shortcuts::spawn_command(&action)
        {
            if is_ours(&current, &owned) {
                let previous = stored
                    .keys
                    .iter()
                    .find(|k| k.binding == name)
                    .and_then(|k| k.previous.as_deref())
                    .and_then(|p| p.split_once(':'))
                    .and_then(|(_, v)| cosmic_shortcuts::spawn_command(v));
                fallback = fallback_of(&current, previous);
                owned.push(current);
            } else {
                fallback = Some(current);
            }
        }
        let command = build_command(&setup.program, want.verb, fallback.as_deref());
        keys.push((want, binding, command, owned));
    }
    let action = action.then(|| plan_action(setup, stored)).transpose()?;
    Ok(Plan { keys, action })
}

fn plan_action(setup: &Setup, stored: &Receipt) -> Result<ActionPlan, String> {
    let current = cosmic_shortcuts::system_action(&setup.paths, SCREENSHOT_ACTION)
        .map_err(|e| e.to_string())?;
    let mut action_owned = stored.action_commands(SCREENSHOT_ACTION);
    let (fallback, action_was) = match current {
        Some(c) if is_ours(&c, &action_owned) => {
            let previous = stored
                .actions
                .iter()
                .find(|a| a.name == SCREENSHOT_ACTION)
                .and_then(|a| a.previous.clone());
            let fallback = fallback_of(&c, previous).unwrap_or_else(|| COSMIC_SCREENSHOT.into());
            action_owned.push(c);
            (fallback, None)
        }
        Some(c) => (c.clone(), Some(c)),
        None => (COSMIC_SCREENSHOT.to_owned(), None),
    };
    Ok(ActionPlan {
        command: build_command(&setup.program, "region", Some(&fallback)),
        owned: action_owned,
        was: action_was,
    })
}

fn store_receipt(path: &Path, receipt: Option<&Receipt>) -> io::Result<()> {
    match receipt {
        Some(r) => write_receipt(path, r),
        None => match fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        },
    }
}

/// Binds the keys and takes over the Screenshot action.
///
/// Everything is read and checked first (both shortcut files, the undo record). The merged
/// undo record is stored before the first shortcut file changes, so a record never lacks a
/// change. When a write fails, the files are put back and the record with them; if that fails
/// too, the record still lists every change and the error says so.
pub fn install(setup: &Setup, replace: bool, mac: bool) -> Result<Report, String> {
    install_with(setup, replace, wanted(mac), true, &mut |_| Ok(()))
}

/// Adds the Ctrl keys alone, for keys set up before there were any: with the number keys when those are set up.
/// Nothing else is bound again and nothing bound already is replaced.
pub fn install_ctrl(setup: &Setup) -> Result<Report, String> {
    let stored = read_receipt(&setup.receipt)?.unwrap_or_default();
    let number_key = Binding::parse("Super+Shift+4").map_err(|e| e.to_string())?;
    let mac = !stored.key_commands(&number_key.to_string()).is_empty();
    let wants = wanted(mac).into_iter().filter(is_ctrl).collect();
    install_with(setup, false, wants, false, &mut |_| Ok(()))
}

/// Whether the keys are set up and none of the Ctrl keys ever was.
pub fn lacks_ctrl_keys(setup: &Setup) -> bool {
    let Ok(stored) = read_receipt(&setup.receipt) else {
        return false;
    };
    let stored = stored.unwrap_or_default();
    is_set_up(setup)
        && wanted(true).iter().filter(|w| is_ctrl(w)).all(|want| {
            let Ok(binding) = Binding::parse(want.key) else {
                return false;
            };
            let ours = matches!(
                cosmic_shortcuts::lookup(&setup.paths, &binding),
                Ok(Lookup::Bound { action, .. })
                    if cosmic_shortcuts::spawn_command(&action).is_some_and(|c| parse_ours(&c).is_some())
            );
            !ours && stored.key_commands(&binding.to_string()).is_empty()
        })
}

/// The points of an install after which the hook runs; an `Err` from it ends the install on
/// the spot, as a crash would, so tests can look at the files and the record there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    RecordStored,
    KeysWritten,
    ActionWritten,
}

fn install_with(
    setup: &Setup,
    replace: bool,
    wants: Vec<Want>,
    action: bool,
    hook: &mut dyn FnMut(Step) -> Result<(), String>,
) -> Result<Report, String> {
    let stored = read_receipt(&setup.receipt)?;
    let before = stored.clone().unwrap_or_default();
    let plan = plan(setup, &before, wants, action)?;
    let mut report = Report::default();

    let mut requests: Vec<Request> = plan
        .keys
        .iter()
        .map(|(_, binding, command, owned)| Request {
            binding: binding.clone(),
            command,
            description: Some(DESCRIPTION),
            owned,
        })
        .collect();
    let mut taken: Vec<cosmic_shortcuts::Conflict> = Vec::new();
    let planned_keys = loop {
        match cosmic_shortcuts::plan_bind_set(&setup.paths, &requests, replace) {
            Ok(r) => break r,
            Err(Error::Taken(conflicts)) => {
                requests.retain(|r| !conflicts.iter().any(|c| c.binding == r.binding));
                taken.extend(conflicts);
            }
            Err(e) => return Err(e.to_string()),
        }
    };
    let planned_action = match &plan.action {
        Some(a) => {
            cosmic_shortcuts::plan_take_over(&setup.paths, SCREENSHOT_ACTION, &a.command, &a.owned)
                .map_err(|e| e.to_string())?
        }
        None => Receipt::default(),
    };

    let mut merged = before.clone();
    merged.merge(planned_keys);
    merged.merge(planned_action);
    let record_changes = merged != before;
    if record_changes {
        write_receipt(&setup.receipt, &merged)
            .map_err(|e| format!("cannot store the undo record, nothing was changed: {e}"))?;
    }
    hook(Step::RecordStored)?;
    let put_record_back = |why: String| -> String {
        match store_receipt(&setup.receipt, stored.as_ref()) {
            Ok(()) => why,
            Err(e) => format!(
                "{why}; the undo record could not be put back ({e}) and lists changes that may not have happened, which `keys remove` handles"
            ),
        }
    };

    let done_keys = if requests.is_empty() {
        Receipt::default()
    } else {
        cosmic_shortcuts::bind_set(&setup.paths, &requests, replace)
            .map_err(|e| put_record_back(e.to_string()))?
    };
    hook(Step::KeysWritten)?;
    let taken_over = match &plan.action {
        Some(a) => {
            cosmic_shortcuts::take_over(&setup.paths, SCREENSHOT_ACTION, &a.command, &a.owned)
        }
        None => Ok(Receipt::default()),
    };
    let done_action = match taken_over {
        Ok(r) => r,
        Err(e) => {
            let why = e.to_string();
            return Err(match cosmic_shortcuts::undo(&setup.paths, &done_keys) {
                Ok(_) => put_record_back(why),
                Err(undo) => format!(
                    "{why}; the key changes could not be taken back either ({undo}); they are in the undo record, `keys remove` undoes them"
                ),
            });
        }
    };
    hook(Step::ActionWritten)?;
    let mut actual = before;
    actual.merge(done_keys.clone());
    actual.merge(done_action.clone());
    if actual != merged {
        write_receipt(&setup.receipt, &actual).map_err(|e| {
            format!("the shortcuts changed but the undo record could not be updated: {e}")
        })?;
    }

    for (want, binding, _, _) in &plan.keys {
        let conflicts: Vec<_> = taken.iter().filter(|c| c.binding == *binding).collect();
        if !conflicts.is_empty() {
            report.refused = true;
            for c in conflicts {
                report.lines.push(format!(
                    "{} is already bound to {} ({}); not replaced, use --replace to take it",
                    c.binding,
                    c.action,
                    match c.source {
                        cosmic_shortcuts::Source::Custom => "your shortcuts",
                        cosmic_shortcuts::Source::Default => "COSMIC's defaults",
                    }
                ));
            }
            continue;
        }
        let shown = setup.command(want.verb);
        let changed = done_keys
            .keys
            .iter()
            .any(|k| k.binding == binding.to_string());
        report.lines.push(if changed {
            format!("{} now runs `{shown}`", want.key)
        } else {
            format!("{} already runs `{shown}`", want.key)
        });
    }
    if let Some(action) = plan.action {
        let shown = setup.command("region");
        report.lines.push(if done_action.is_empty() {
            format!("The Screenshot action (Print Screen) already runs `{shown}`")
        } else {
            format!(
                "The Screenshot action (Print Screen) now runs `{shown}`{}",
                action
                    .was
                    .map(|p| format!(" instead of `{p}`"))
                    .unwrap_or_default()
            )
        });
    }
    Ok(report)
}

pub fn remove(setup: &Setup) -> Result<Vec<String>, String> {
    let Some(record) = read_receipt(&setup.receipt)? else {
        return Ok(vec![
            "Nothing to remove: Astrograph has not changed any shortcuts.".into(),
        ]);
    };
    cosmic_shortcuts::undo_preview(&setup.paths, &record).map_err(|e| e.to_string())?;
    let report = cosmic_shortcuts::undo(&setup.paths, &record).map_err(|e| e.to_string())?;
    let mut lines = Vec::new();
    for (what, done) in undone_entries(&report) {
        match done {
            Undone::Restored => lines.push(format!("{what}: put back")),
            Undone::AlreadyRestored => lines.push(format!("{what}: already as it was")),
            Undone::ChangedByOther { .. } => {
                lines.push(format!("{what}: changed by you since, left alone"));
            }
        }
    }
    let mut rest = record;
    rest.keep_left_alone(&report);
    if rest.is_empty() {
        fs::remove_file(&setup.receipt)
            .map_err(|e| format!("cannot delete the undo record: {e}"))?;
    } else {
        write_receipt(&setup.receipt, &rest)
            .map_err(|e| format!("cannot update the undo record: {e}"))?;
        lines.push("Entries you changed since were left as they are.".into());
    }
    Ok(lines)
}

fn undone_entries(report: &cosmic_shortcuts::UndoReport) -> Vec<(String, &Undone)> {
    report
        .keys
        .iter()
        .map(|(k, u)| (k.clone(), u))
        .chain(
            report
                .actions
                .iter()
                .map(|(a, u)| (format!("the {a} action"), u)),
        )
        .collect()
}

pub fn status(setup: &Setup, mac: bool) -> Result<Vec<String>, String> {
    let record = read_receipt(&setup.receipt)?;
    let mut lines = Vec::new();
    for want in wanted(mac) {
        let binding = Binding::parse(want.key).map_err(|e| e.to_string())?;
        let recorded = record
            .as_ref()
            .map(|r| r.key_commands(&binding.to_string()))
            .unwrap_or_default();
        let state =
            match cosmic_shortcuts::lookup(&setup.paths, &binding).map_err(|e| e.to_string())? {
                Lookup::Free => "free".to_owned(),
                Lookup::Bound { action, .. }
                    if cosmic_shortcuts::spawn_command(&action)
                        .is_some_and(|c| is_ours(&c, &recorded)) =>
                {
                    "runs Astrograph".to_owned()
                }
                Lookup::Bound { action, .. } => format!("bound to {action}"),
                Lookup::Disabled { .. } => "switched off".to_owned(),
            };
        lines.push(format!("{}: {state}", want.key));
    }
    let recorded = record
        .as_ref()
        .map(|r| r.action_commands(SCREENSHOT_ACTION))
        .unwrap_or_default();
    let action = cosmic_shortcuts::system_action(&setup.paths, SCREENSHOT_ACTION)
        .map_err(|e| e.to_string())?;
    lines.push(format!(
        "Screenshot action (Print Screen): {}",
        match action {
            Some(c) if is_ours(&c, &recorded) => "runs Astrograph".to_owned(),
            Some(c) => format!("runs `{c}`"),
            None => "not set".to_owned(),
        }
    ));
    lines.push(match &record {
        Some(r) => format!(
            "Undo record: {} keys and {} actions stored",
            r.keys.len(),
            r.actions.len()
        ),
        None => "Undo record: none".to_owned(),
    });
    if let Some(r) = &record
        && let Ok(preview) = cosmic_shortcuts::undo_preview(&setup.paths, r)
    {
        let theirs: Vec<String> = undone_entries(&preview)
            .into_iter()
            .filter(|(_, u)| matches!(u, Undone::ChangedByOther { .. }))
            .map(|(what, _)| what)
            .collect();
        if !theirs.is_empty() {
            lines.push(format!(
                "Changed by you since, `keys remove` leaves it alone: {}",
                theirs.join(", ")
            ));
        }
    }
    Ok(lines)
}

/// Whether Super + Shift + S and the Print Screen action already start this program.
pub fn is_set_up(setup: &Setup) -> bool {
    let runs_here = |command: &str| parse_ours(command).is_some_and(|o| o.program == setup.program);
    let Ok(binding) = Binding::parse(wanted(false)[0].key) else {
        return false;
    };
    let key_ok = matches!(
        cosmic_shortcuts::lookup(&setup.paths, &binding),
        Ok(Lookup::Bound { action, .. })
            if cosmic_shortcuts::spawn_command(&action).is_some_and(|c| runs_here(&c))
    );
    let action_ok = matches!(
        cosmic_shortcuts::system_action(&setup.paths, SCREENSHOT_ACTION),
        Ok(Some(c)) if runs_here(&c)
    );
    key_ok && action_ok
}

/// The `keys` subcommand. Returns the exit code.
pub fn run(args: &[&str]) -> i32 {
    let setup = match Setup::from_env() {
        Ok(s) => s,
        Err(e) => {
            say!("cosmic-ext-astrograph: {e}");
            return 1;
        }
    };
    let flag = |name: &str| args.iter().skip(1).any(|a| *a == name);
    let known = |allowed: &[&str]| args.iter().skip(1).all(|a| allowed.contains(a));
    let result = match args.first().copied() {
        Some("install") if known(&["--replace", "--mac"]) => {
            install(&setup, flag("--replace"), flag("--mac")).map(|r| {
                let code = i32::from(r.refused);
                (r.lines, code)
            })
        }
        Some("remove") if known(&[]) => remove(&setup).map(|l| (l, 0)),
        Some("status") if known(&["--mac"]) => status(&setup, flag("--mac")).map(|l| (l, 0)),
        _ => {
            say!("usage: cosmic-ext-astrograph keys install [--replace] [--mac] | remove | status");
            return 2;
        }
    };
    match result {
        Ok((lines, code)) => {
            for l in lines {
                answer!("{l}");
            }
            code
        }
        Err(e) => {
            say!("cosmic-ext-astrograph: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Env {
        _dir: tempfile::TempDir,
        setup: Setup,
    }

    fn env() -> Env {
        let dir = tempfile::tempdir().unwrap();
        let setup = Setup {
            paths: Paths {
                user: dir.path().join("config/v1"),
                system: vec![dir.path().join("data/v1")],
            },
            receipt: dir.path().join("state/receipt"),
            program: "cosmic-ext-astrograph".into(),
        };
        Env { _dir: dir, setup }
    }

    impl Env {
        fn put(&self, path: &Path, text: &str) {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        fn custom(&self) -> String {
            fs::read_to_string(self.setup.paths.user.join("custom")).unwrap_or_default()
        }
        fn actions(&self) -> String {
            fs::read_to_string(self.setup.paths.user.join("system_actions")).unwrap_or_default()
        }
    }

    /// The four Ctrl keys as an install writes them.
    const CTRL_ENTRIES: &str = "    (modifiers: [Super, Ctrl, Shift], key: \"s\", description: Some(\"Astrograph\")): Spawn(\"cosmic-ext-astrograph region --other\"),\n    (modifiers: [Ctrl], key: \"Print\", description: Some(\"Astrograph\")): Spawn(\"cosmic-ext-astrograph region --other\"),\n    (modifiers: [Ctrl, Shift], key: \"Print\", description: Some(\"Astrograph\")): Spawn(\"cosmic-ext-astrograph desktop --other\"),\n    (modifiers: [Ctrl, Alt], key: \"Print\", description: Some(\"Astrograph\")): Spawn(\"cosmic-ext-astrograph window --active --other\"),\n";

    /// A shortcuts file's text with `more` entries at its end.
    fn with(map: &str, more: &[&str]) -> String {
        format!("{}{}}}\n", map.trim_end_matches("}\n"), more.concat())
    }

    const OTHER_S: &str =
        "{\n    (modifiers: [Super, Shift], key: \"s\"): Spawn(\"someone-else\"),\n}\n";

    /// `OTHER_S` with the two Print Screen keys an install adds beside it.
    fn other_s_with_extra_keys() -> String {
        format!(
            "{}    (modifiers: [Shift], key: \"Print\", description: Some(\"Astrograph\")): Spawn(\"cosmic-ext-astrograph desktop\"),\n    (modifiers: [Alt], key: \"Print\", description: Some(\"Astrograph\")): Spawn(\"cosmic-ext-astrograph window --active\"),\n}}\n",
            OTHER_S.trim_end_matches("}\n")
        )
    }

    #[test]
    fn install_binds_super_shift_s_and_takes_over_the_screenshot_action() {
        let e = env();
        let report = install(&e.setup, false, false).unwrap();
        assert_eq!(
            e.custom(),
            with(
                "{\n    (modifiers: [Super, Shift], key: \"s\", description: Some(\"Astrograph\")): Spawn(\"cosmic-ext-astrograph region\"),\n    (modifiers: [Shift], key: \"Print\", description: Some(\"Astrograph\")): Spawn(\"cosmic-ext-astrograph desktop\"),\n    (modifiers: [Alt], key: \"Print\", description: Some(\"Astrograph\")): Spawn(\"cosmic-ext-astrograph window --active\"),\n}\n",
                &[CTRL_ENTRIES]
            )
        );
        assert_eq!(
            e.actions(),
            "{\n    Screenshot: \"if command -v cosmic-ext-astrograph >/dev/null; then exec cosmic-ext-astrograph region; else cosmic-screenshot\\nfi\",\n}\n"
        );
        assert!(!report.refused);
        assert_eq!(
            report.lines,
            vec![
                "Super+Shift+S now runs `cosmic-ext-astrograph region`",
                "Shift+Print now runs `cosmic-ext-astrograph desktop`",
                "Alt+Print now runs `cosmic-ext-astrograph window --active`",
                "Ctrl+Super+Shift+S now runs `cosmic-ext-astrograph region --other`",
                "Ctrl+Print now runs `cosmic-ext-astrograph region --other`",
                "Ctrl+Shift+Print now runs `cosmic-ext-astrograph desktop --other`",
                "Ctrl+Alt+Print now runs `cosmic-ext-astrograph window --active --other`",
                "The Screenshot action (Print Screen) now runs `cosmic-ext-astrograph region`"
            ]
        );
        assert!(e.setup.receipt.exists());
    }

    const THEIR_PRINT: &str = "{\n    (modifiers: [Shift], key: \"Print\"): Spawn(\"their-shot\"),\n    (modifiers: [Alt], key: \"Print\"): Spawn(\"their-window\"),\n}\n";

    #[test]
    fn replace_takes_the_print_keys_and_remove_gives_them_back() {
        let e = env();
        e.put(&e.setup.paths.user.join("custom"), THEIR_PRINT);
        let report = install(&e.setup, true, false).unwrap();
        assert!(!report.refused, "{:?}", report.lines);
        assert!(e.custom().contains("else their-shot"));
        assert!(e.custom().contains("else their-window"));
        remove(&e.setup).unwrap();
        assert_eq!(e.custom(), THEIR_PRINT);
    }

    #[test]
    fn a_taken_key_is_reported_and_left_alone_but_the_action_is_still_taken_over() {
        let e = env();
        e.put(&e.setup.paths.user.join("custom"), OTHER_S);
        let report = install(&e.setup, false, false).unwrap();
        assert!(report.refused);
        assert_eq!(
            e.custom(),
            with(&other_s_with_extra_keys(), &[CTRL_ENTRIES])
        );
        assert_eq!(
            report.lines[0],
            "Super+Shift+s is already bound to Spawn(\"someone-else\") (your shortcuts); not replaced, use --replace to take it"
        );
        assert_eq!(
            e.actions(),
            "{\n    Screenshot: \"if command -v cosmic-ext-astrograph >/dev/null; then exec cosmic-ext-astrograph region; else cosmic-screenshot\\nfi\",\n}\n"
        );
    }

    #[test]
    fn remove_restores_the_users_own_screenshot_command() {
        let e = env();
        e.put(
            &e.setup.paths.user.join("system_actions"),
            "{\n    Screenshot: \"flameshot gui\",\n}\n",
        );
        let report = install(&e.setup, false, false).unwrap();
        assert!(report.lines[7].ends_with("instead of `flameshot gui`"));
        remove(&e.setup).unwrap();
        assert_eq!(e.actions(), "{\n    Screenshot: \"flameshot gui\",\n}\n");
    }

    #[test]
    fn installing_twice_changes_nothing_the_second_time() {
        let e = env();
        install(&e.setup, false, false).unwrap();
        let (custom, actions) = (e.custom(), e.actions());
        let again = install(&e.setup, false, false).unwrap();
        assert_eq!((e.custom(), e.actions()), (custom, actions));
        assert!(again.lines[0].contains("already runs"), "{:?}", again.lines);
        assert!(again.lines[1].contains("already runs"), "{:?}", again.lines);
        assert!(!again.refused);
        // The record from the first run still undoes everything.
        remove(&e.setup).unwrap();
        assert!(!e.custom().contains("Spawn"));
    }

    #[test]
    fn a_key_the_user_changed_after_install_is_left_alone_on_remove_and_said_so() {
        let e = env();
        install(&e.setup, false, false).unwrap();
        e.put(&e.setup.paths.user.join("custom"), OTHER_S);
        let lines = remove(&e.setup).unwrap();
        assert_eq!(e.custom(), OTHER_S);
        assert_eq!(lines[0], "Super+Shift+s: changed by you since, left alone");
        assert_eq!(
            lines.last().unwrap(),
            "Entries you changed since were left as they are."
        );
        assert!(
            !e.actions().contains("Screenshot"),
            "the action was ours and is given back"
        );
    }

    #[test]
    fn a_damaged_undo_record_is_never_overwritten_or_deleted() {
        let e = env();
        e.put(&e.setup.receipt, "not a receipt");
        assert!(
            install(&e.setup, false, false)
                .unwrap_err()
                .contains("damaged")
        );
        assert!(remove(&e.setup).unwrap_err().contains("damaged"));
        assert_eq!(
            fs::read_to_string(&e.setup.receipt).unwrap(),
            "not a receipt"
        );
    }

    #[test]
    fn an_unparseable_shortcuts_file_is_an_error_and_untouched() {
        let e = env();
        e.put(&e.setup.paths.user.join("custom"), "this is ( not a map");
        assert!(install(&e.setup, false, false).is_err());
        assert_eq!(e.custom(), "this is ( not a map");
        assert!(!e.setup.receipt.exists());
    }

    // ---- one install is all or nothing ----

    const FLAME: &str = "{\n    Screenshot: \"flameshot gui\",\n}\n";

    /// Makes a folder read-only until dropped, so the scratch folder can still be removed.
    struct ReadOnly(PathBuf);

    impl ReadOnly {
        fn new(path: &Path) -> Self {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o555)).unwrap();
            ReadOnly(path.to_path_buf())
        }
    }

    impl Drop for ReadOnly {
        fn drop(&mut self) {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755));
        }
    }

    fn read_only_file(path: &Path) {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o444)).unwrap();
    }

    #[test]
    fn when_the_record_cannot_be_written_the_shortcut_files_stay_as_they_were() {
        let e = env();
        e.put(&e.setup.paths.user.join("custom"), OTHER_S);
        e.put(&e.setup.paths.user.join("system_actions"), FLAME);
        fs::create_dir_all(e.setup.receipt.parent().unwrap()).unwrap();
        let _ro = ReadOnly::new(e.setup.receipt.parent().unwrap());
        assert!(install(&e.setup, true, false).is_err());
        assert_eq!(e.custom(), OTHER_S);
        assert_eq!(e.actions(), FLAME);
    }

    #[test]
    fn when_the_action_cannot_be_written_the_key_change_is_taken_back() {
        let e = env();
        e.put(&e.setup.paths.user.join("custom"), OTHER_S);
        let actions = e.setup.paths.user.join("system_actions");
        e.put(&actions, FLAME);
        read_only_file(&actions);
        assert!(install(&e.setup, true, false).is_err());
        assert_eq!(e.custom(), OTHER_S, "Super+Shift+S is the user's again");
        assert_eq!(e.actions(), FLAME);
        assert!(!e.setup.receipt.exists());
    }

    // ---- several installs, one undo ----

    fn at(e: &mut Env, program: &str) {
        e.setup.program = program.into();
    }

    #[test]
    fn a_second_install_from_another_path_still_undoes_to_the_original() {
        let mut e = env();
        e.put(&e.setup.paths.user.join("custom"), OTHER_S);
        e.put(&e.setup.paths.user.join("system_actions"), FLAME);
        at(&mut e, "/home/u/build/cosmic-ext-astrograph");
        install(&e.setup, true, false).unwrap();
        at(&mut e, "cosmic-ext-astrograph");
        let again = install(&e.setup, false, false).unwrap();
        assert!(!again.refused, "{:?}", again.lines);
        at(&mut e, "/opt/astro/cosmic-ext-astrograph");
        install(&e.setup, false, false).unwrap();
        let lines = remove(&e.setup).unwrap();
        assert_eq!(e.custom(), OTHER_S, "{lines:?}");
        assert_eq!(e.actions(), FLAME, "{lines:?}");
        assert!(!e.setup.receipt.exists());
    }

    // ---- the commands run, with the program there and gone ----

    struct Bin {
        _dir: tempfile::TempDir,
        path: PathBuf,
    }

    fn bin(programs: &[(&str, &str)]) -> Bin {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bin");
        fs::create_dir(&path).unwrap();
        for (name, body) in programs {
            crate::test_script::write(&path.join(name), body);
        }
        Bin { _dir: dir, path }
    }

    /// Runs a shortcut command the way COSMIC does, with only `bin` on the PATH.
    fn run(command: &str, bin: &Bin) -> (String, Option<i32>) {
        let out = std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(command)
            .env_clear()
            .env("PATH", &bin.path)
            .output()
            .unwrap();
        (String::from_utf8(out.stdout).unwrap(), out.status.code())
    }

    fn screenshot_command(e: &Env) -> String {
        cosmic_shortcuts::system_action(&e.setup.paths, "Screenshot")
            .unwrap()
            .unwrap()
    }

    #[test]
    fn print_screen_runs_astrograph_while_it_exists_and_the_users_old_command_when_it_is_gone() {
        let e = env();
        e.put(&e.setup.paths.user.join("system_actions"), FLAME);
        install(&e.setup, false, false).unwrap();
        let command = screenshot_command(&e);
        let with = bin(&[
            ("cosmic-ext-astrograph", "echo \"astro $1\""),
            ("flameshot", "echo \"flameshot $1\""),
        ]);
        assert_eq!(run(&command, &with), ("astro region\n".to_owned(), Some(0)));
        let without = bin(&[("flameshot", "echo \"flameshot $1\"")]);
        assert_eq!(
            run(&command, &without),
            ("flameshot gui\n".to_owned(), Some(0))
        );
    }

    #[test]
    fn a_canceled_astrograph_never_starts_the_fallback() {
        let e = env();
        e.put(&e.setup.paths.user.join("system_actions"), FLAME);
        install(&e.setup, false, false).unwrap();
        let command = screenshot_command(&e);
        let canceling = bin(&[
            ("cosmic-ext-astrograph", "echo \"astro $1\"; exit 1"),
            ("flameshot", "echo flameshot"),
            ("cosmic-screenshot", "echo cosmic"),
        ]);
        assert_eq!(
            run(&command, &canceling),
            ("astro region\n".to_owned(), Some(1))
        );
    }

    // ---- a crash between steps, and a user write between plan and apply ----

    fn install_until(e: &Env, replace: bool, stop: Step) {
        let result = install_with(&e.setup, replace, wanted(false), true, &mut |step| {
            if step == stop {
                Err("crash".into())
            } else {
                Ok(())
            }
        });
        assert_eq!(result.unwrap_err(), "crash");
    }

    #[test]
    fn a_crash_after_both_files_changed_is_undone_by_the_record() {
        let e = env();
        e.put(&e.setup.paths.user.join("custom"), OTHER_S);
        e.put(&e.setup.paths.user.join("system_actions"), FLAME);
        install_until(&e, true, Step::ActionWritten);
        assert!(e.actions().contains("Astrograph") || e.actions().contains("astrograph"));
        remove(&e.setup).unwrap();
        assert_eq!(
            (e.custom(), e.actions()),
            (OTHER_S.to_owned(), FLAME.to_owned())
        );
        assert!(!e.setup.receipt.exists());
    }
}
