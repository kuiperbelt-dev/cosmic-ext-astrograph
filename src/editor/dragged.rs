//! The files a picture is dragged out of the editor as, and the ones dropped onto it.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use super::io::Picture;
use super::session::RenderJob;
use crate::save;

/// How long a dragged file stays, since a program may read it late.
const KEPT: Duration = Duration::from_secs(60 * 60);
/// The longest side of the small copy that hangs on the pointer.
const LOOKS: u32 = 320;

/// A picture that is ready to be dragged.
#[derive(Clone, Debug)]
pub struct Dragged {
    /// The picture as a PNG, complete.
    pub file: PathBuf,
    /// The small copy: width, height and RGBA pixels.
    pub looks: (u32, u32, Vec<u8>),
}

/// The folder for dragged files, the user's own: in the runtime folder, else in the cache.
pub fn folder() -> Option<PathBuf> {
    let set = |name: &str| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let base = set("XDG_RUNTIME_DIR")
        .or_else(|| set("XDG_CACHE_HOME"))
        .or_else(|| Some(set("HOME")?.join(".cache")))?;
    Some(base.join("cosmic-ext-astrograph-drag"))
}

/// `Screenshot ….png` for `opened`: the name of the file that was opened, as a PNG.
pub fn name(opened: &Path) -> OsString {
    let mut name = opened.file_stem().unwrap_or_default().to_os_string();
    name.push(".png");
    name
}

/// Writes the picture as it is now into a folder of its own below `root`, so that no file given out earlier is
/// written over, and clears away the folders that are old enough.
pub fn write(job: &RenderJob, root: &Path, opened: &Path) -> io::Result<Dragged> {
    let mut private = fs::DirBuilder::new();
    private.mode(0o700).recursive(true);
    private.create(root)?;
    clear_old(root);
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    let own = root.join(format!("{}-{}", std::process::id(), now.as_nanos()));
    private.create(&own)?;
    let file = own.join(name(opened));
    let picture = job.png_picture();
    save::create_new(&file, &super::io::encode(&picture)?)?;
    let looks = small(picture);
    Ok(Dragged { file, looks })
}

/// The picture no larger than what hangs on the pointer, as RGBA.
fn small(picture: Picture) -> (u32, u32, Vec<u8>) {
    let Picture {
        width,
        height,
        channels,
        data,
        ..
    } = picture;
    let whole = match channels {
        4 => image::RgbaImage::from_raw(width, height, data).map(image::DynamicImage::from),
        _ => image::RgbImage::from_raw(width, height, data).map(image::DynamicImage::from),
    };
    let small = whole
        .unwrap_or_default()
        .thumbnail(LOOKS, LOOKS)
        .into_rgba8();
    (small.width(), small.height(), small.into_raw())
}

/// Removes a file that was made for a drag that never began.
pub fn discard(file: &Path) {
    let _ = fs::remove_file(file);
    if let Some(own) = file.parent() {
        let _ = fs::remove_dir(own);
    }
}

/// Puts `png`, the picture with what is covered now, in place of each dragged file that is still there. One that
/// cannot be replaced does not keep the others from it; the first error is returned.
pub fn cover(files: &[PathBuf], png: &[u8]) -> io::Result<()> {
    files
        .iter()
        .filter(|f| f.exists())
        .map(|file| save::replace(file, png).map(drop))
        .fold(Ok(()), Result::and)
}

fn clear_old(root: &Path) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > KEPT);
        if old {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// Whether `file` lies in a folder of a program's own, which may clear it away or go on using it: a hidden folder of
/// the home folder, or the folders for temporary files and for the session. The portal's files are the person's.
pub fn is_passing(file: &Path) -> bool {
    let set = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let hidden = set("HOME")
        .and_then(|home| file.strip_prefix(home).ok()?.components().next())
        .is_some_and(|first| first.as_os_str().as_encoded_bytes().starts_with(b"."));
    let session = set("XDG_RUNTIME_DIR")
        .is_some_and(|dir| file.starts_with(&dir) && !file.starts_with(dir.join("doc")));
    hidden || session || file.starts_with(std::env::temp_dir())
}

/// Whether `file` starts as a picture the editor reads.
pub fn is_picture(file: &Path) -> bool {
    use std::io::Read;
    let mut head = [0; 32];
    let read = fs::File::open(file).and_then(|mut f| f.read(&mut head));
    read.is_ok_and(|n| {
        matches!(
            image::guess_format(&head[..n]),
            Ok(image::ImageFormat::Png
                | image::ImageFormat::Jpeg
                | image::ImageFormat::WebP
                | image::ImageFormat::Gif)
        )
    })
}
