//! Cuts a recording to a part of it, or makes an animated picture of one. The recorder program does the work.

use std::io::{self, BufRead, BufReader};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

use record_link::{GIF, GIF_SIZE, TRIM};

use super::session::program;
use super::shrink::take_place;
use crate::editor::io::FileStamp;
use crate::thumb::actions::replaced;

/// The part that is kept, in nanoseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    pub from: u64,
    pub to: u64,
}

/// How an animated picture is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gif {
    pub width: u32,
    pub fps: u32,
}

/// Where a new recording goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum To {
    /// In place of the old one, which goes to the trash under this `$XDG_DATA_HOME`. It must still be the file with
    /// this stamp.
    Place(PathBuf, Option<FileStamp>),
    /// To a file of its own. A file there is replaced only if it may be.
    File(PathBuf, bool),
}

#[derive(Debug)]
pub enum Fault {
    Canceled,
    /// Another program changed the recording meanwhile.
    Changed,
    /// A file with this name exists.
    Taken,
    Io(io::Error),
}

impl From<io::Error> for Fault {
    fn from(e: io::Error) -> Fault {
        Fault::Io(e)
    }
}

/// The work that is running. Every clone stops the same.
#[derive(Clone, Default)]
pub struct Work(Arc<Mutex<(bool, Option<Child>)>>);

impl Work {
    pub fn cancel(&self) {
        let mut work = self.0.lock().unwrap();
        work.0 = true;
        if let Some(child) = &mut work.1 {
            let _ = child.kill();
        }
    }

    /// Runs the recorder program to its end. `tell` gets each line it says.
    fn run(&self, args: &[&std::ffi::OsStr], tell: &mut dyn FnMut(&str)) -> Result<(), Fault> {
        let mut command = Command::new(program()?);
        command
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        unsafe {
            command.pre_exec(|| {
                // It ends with the window, which would not put the new file in place any more.
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
                Ok(())
            });
        }
        let out = {
            let mut work = self.0.lock().unwrap();
            if work.0 {
                return Err(Fault::Canceled);
            }
            let mut child = command.spawn()?;
            let out = child.stdout.take();
            work.1 = Some(child);
            out
        };
        for line in out.map(BufReader::new).into_iter().flat_map(|o| o.lines()) {
            tell(&line?);
        }
        let mut work = self.0.lock().unwrap();
        let status = work.1.take().map(|mut c| c.wait()).transpose()?;
        match status {
            _ if work.0 => Err(Fault::Canceled),
            Some(s) if s.success() => Ok(()),
            _ => Err(io::Error::from(io::ErrorKind::Other).into()),
        }
    }
}

/// A hidden name beside `file` for what is not finished yet.
fn unfinished(file: &Path) -> Result<PathBuf, Fault> {
    let name = file.file_name().ok_or(io::ErrorKind::InvalidInput);
    let name = name.map_err(io::Error::from)?.to_string_lossy();
    remove_leftovers(file, &name);
    Ok(file.with_file_name(format!(".{name}.{}.part", std::process::id())))
}

/// Removes what a window that is gone left unfinished beside `file`.
fn remove_leftovers(file: &Path, name: &str) {
    let entries = file.parent().and_then(|d| std::fs::read_dir(d).ok());
    for entry in entries.into_iter().flatten().flatten() {
        let found = entry.file_name();
        let found = found.to_string_lossy();
        let id = found
            .strip_prefix(&format!(".{name}."))
            .and_then(|rest| rest.strip_suffix(".part"))
            .and_then(|id| id.parse::<u32>().ok());
        if id.is_some_and(|id| !Path::new(&format!("/proc/{id}")).exists()) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Moves a finished file to `to` unless that name is taken.
fn settle(new: &Path, to: &Path) -> io::Result<()> {
    match std::fs::hard_link(new, to) {
        Ok(()) => std::fs::remove_file(new),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Err(e),
        // A file system without links.
        Err(_) if to.symlink_metadata().is_err() => std::fs::rename(new, to),
        Err(_) => Err(io::ErrorKind::AlreadyExists.into()),
    }
}

/// Cuts `file` to `part`. `tell` hears how far it is, from 0 to 1.
pub fn trim(
    file: &Path,
    part: Part,
    to: &To,
    work: &Work,
    tell: &mut dyn FnMut(f32),
) -> Result<(), Fault> {
    let target = match to {
        To::Place(..) => file,
        To::File(path, _) => path,
    };
    let new = unfinished(target)?;
    let (from, until) = (part.from.to_string(), part.to.to_string());
    let args = [
        TRIM.as_ref(),
        file.as_os_str(),
        new.as_os_str(),
        from.as_ref(),
        until.as_ref(),
    ];
    let outcome = work
        .run(&args, &mut |line| tell(line.parse().unwrap_or(0.0)))
        .and_then(|()| match to {
            To::Place(_, stamp) if replaced(file, *stamp) => Err(Fault::Changed),
            To::Place(data_home, _) => Ok(take_place(&new, file, data_home)?),
            To::File(path, true) => Ok(std::fs::rename(&new, path)?),
            To::File(path, false) => settle(&new, path).map_err(|e| match e.kind() {
                io::ErrorKind::AlreadyExists => Fault::Taken,
                _ => Fault::Io(e),
            }),
        });
    let _ = std::fs::remove_file(&new);
    outcome
}

/// Makes an animated picture of `part` beside `file` and answers with its path.
pub fn gif(
    file: &Path,
    part: Part,
    gif: Gif,
    work: &Work,
    tell: &mut dyn FnMut(f32),
) -> Result<PathBuf, Fault> {
    let new = unfinished(&file.with_extension("gif"))?;
    let numbers = [
        part.from.to_string(),
        part.to.to_string(),
        gif.width.to_string(),
        gif.fps.to_string(),
    ];
    let mut args = vec![GIF.as_ref(), file.as_os_str(), new.as_os_str()];
    args.extend(numbers.iter().map(|n| n.as_ref() as &std::ffi::OsStr));
    let outcome = work
        .run(&args, &mut |line| tell(line.parse().unwrap_or(0.0)))
        .and_then(|()| {
            for name in free_names(file, "gif") {
                match settle(&new, &name) {
                    Ok(()) => return Ok(name),
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                    Err(e) => return Err(e.into()),
                }
            }
            Err(Fault::Taken)
        });
    let _ = std::fs::remove_file(&new);
    outcome
}

/// About how many bytes [`gif`] would make.
pub fn gif_size(file: &Path, part: Part, gif: Gif, work: &Work) -> Result<u64, Fault> {
    let numbers = [
        part.from.to_string(),
        part.to.to_string(),
        gif.width.to_string(),
        gif.fps.to_string(),
    ];
    let mut args = vec![GIF_SIZE.as_ref(), file.as_os_str()];
    args.extend(numbers.iter().map(|n| n.as_ref() as &std::ffi::OsStr));
    let mut bytes = None;
    work.run(&args, &mut |line| bytes = line.parse().ok())?;
    bytes.ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData).into())
}

/// The names beside `file` with another ending: `a.gif`, `a (1).gif` and so on.
pub fn free_names(file: &Path, ending: &str) -> impl Iterator<Item = PathBuf> {
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    (0u32..1000)
        .map(move |n| match n {
            0 => format!("{stem}.{ending}"),
            n => format!("{stem} ({n}).{ending}"),
        })
        .map(|name| file.with_file_name(name))
        .filter(|p| p.symlink_metadata().is_err())
}
