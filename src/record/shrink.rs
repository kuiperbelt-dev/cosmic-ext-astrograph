//! Makes a finished recording smaller in the background: the recorder program encodes it again, and the new file takes
//! the place of the old one, which goes to the trash.

use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

use record_link::SHRINK;

use crate::editor::io::FileStamp;
use crate::notify::Notifier;
use crate::thumb::actions::{move_to_trash, replaced, restore_from_trash};

/// The files being worked on or waiting. One is encoded at a time.
static WAITING: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
/// What to make smaller, and how.
#[derive(Clone)]
pub struct Smaller {
    pub file: PathBuf,
    /// AV1, the smallest, instead of H.265, which more players know.
    pub av1: bool,
    /// `$XDG_DATA_HOME`, for the trash.
    pub data_home: PathBuf,
}

/// The files that are done, and whether they are AV1.
static DONE: Mutex<Vec<(PathBuf, bool)>> = Mutex::new(Vec::new());
static TURN: Mutex<()> = Mutex::new(());

/// The end of the name of a new file that is not in place yet.
const UNFINISHED: &str = ".smaller";

enum Outcome {
    /// Bytes before and after.
    Smaller(u64, u64),
    /// The new file was not smaller, so the old one stays.
    AlreadySmall,
    /// The recording was deleted or changed meanwhile.
    Overtaken,
}

/// Starts on `file` and returns. A notification says how it went; when it was not `asked` for, a file that was small
/// already is not worth one.
pub fn start(job: Smaller, notifier: Arc<dyn Notifier>, asked: bool) {
    let file = job.file.clone();
    let small = {
        let notifier = notifier.clone();
        move || {
            if asked {
                notifier.news(&fl!("already-small"), &fl!("already-small-body"));
            }
        }
    };
    // AV1 does not get smaller as H.265.
    let done = |(f, av1): &(PathBuf, bool)| *f == file && (*av1 || !job.av1);
    if DONE.lock().unwrap().iter().any(done) {
        return small();
    }
    {
        let mut waiting = WAITING.lock().unwrap();
        if waiting.contains(&file) {
            return;
        }
        waiting.push(file.clone());
    }
    let spawned = std::thread::Builder::new()
        .name("shrink".into())
        .spawn(move || {
            let outcome = {
                let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
                shrink(&job)
            };
            if matches!(outcome, Ok(Outcome::Smaller(..) | Outcome::AlreadySmall)) {
                DONE.lock().unwrap().push((file.clone(), job.av1));
            }
            WAITING.lock().unwrap().retain(|f| *f != file);
            match outcome {
                Ok(Outcome::Smaller(before, after)) => {
                    cosmic_ext_log::debug!("made-smaller", "{before} bytes to {after}");
                    notifier.news(
                        &fl!("made-smaller"),
                        &fl!(
                            "made-smaller-body",
                            before = megabytes(before),
                            after = megabytes(after)
                        ),
                    );
                }
                Ok(Outcome::AlreadySmall) => small(),
                Ok(Outcome::Overtaken) => {
                    cosmic_ext_log::debug!("shrink-overtaken", "the recording changed meanwhile");
                }
                Err(e) => {
                    cosmic_ext_log::error!(
                        "shrink-failed",
                        "A recording could not be made smaller: {:?}",
                        e.kind()
                    );
                    notifier.failure(&fl!("not-made-smaller"), &fl!("not-made-smaller-body"));
                }
            }
        });
    if let Err(e) = spawned {
        cosmic_ext_log::error!("thread-failed", "An action could not start: {:?}", e.kind());
    }
}

fn megabytes(bytes: u64) -> String {
    let megabytes = bytes as f64 / 1e6;
    if megabytes < 9.95 {
        format!("{megabytes:.1}")
    } else {
        format!("{megabytes:.0}")
    }
}

fn shrink(job: &Smaller) -> io::Result<Outcome> {
    let file = job.file.as_path();
    let stamp = FileStamp::of(file);
    if stamp.is_none() {
        return Ok(Outcome::Overtaken);
    }
    remove_leftovers(file);
    let name = file.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    let new = file.with_file_name(format!(".{}{UNFINISHED}", name.to_string_lossy()));
    let outcome = encode(file, &new, job.av1).and_then(|()| {
        let (before, after) = (
            std::fs::metadata(file).map_or(0, |m| m.len()),
            std::fs::metadata(&new)?.len(),
        );
        if replaced(file, stamp) {
            return Ok(Outcome::Overtaken);
        }
        if after >= before / 10 * 9 {
            return Ok(Outcome::AlreadySmall);
        }
        take_place(&new, file, &job.data_home)?;
        Ok(Outcome::Smaller(before, after))
    });
    let _ = std::fs::remove_file(&new);
    outcome
}

/// Moves `new` to where `file` is, which goes to the trash.
pub(super) fn take_place(new: &Path, file: &Path, data_home: &Path) -> io::Result<()> {
    let trashed = move_to_trash(file, data_home, &chrono::Local::now().naive_local())?;
    if let Err(e) = std::fs::rename(new, file) {
        restore_from_trash(&trashed, file)?;
        return Err(e);
    }
    Ok(())
}

/// Removes what a service that ended in the middle left beside `file`. Only one file is worked on at a time, so none of
/// it is in use.
fn remove_leftovers(file: &Path) {
    let entries = file.parent().and_then(|d| std::fs::read_dir(d).ok());
    for entry in entries.into_iter().flatten().flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') && name.ends_with(&format!(".mp4{UNFINISHED}")) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Runs the recorder program for it, behind everything else the computer does.
fn encode(from: &Path, to: &Path, av1: bool) -> io::Result<()> {
    let mut command = Command::new(super::session::program()?);
    command
        .arg(SHRINK)
        .arg(if av1 { "av1" } else { "h265" })
        .args([from, to])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);
    unsafe {
        command.pre_exec(|| {
            libc::setpriority(libc::PRIO_PROCESS, 0, 19);
            // It ends with the service, which would not put the new file in place any more.
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
            Ok(())
        });
    }
    if command.status()?.success() {
        Ok(())
    } else {
        Err(io::ErrorKind::Other.into())
    }
}
