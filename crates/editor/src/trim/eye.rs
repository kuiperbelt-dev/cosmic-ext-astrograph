//! The recorder program showing a recording: it is asked for times and answers with pictures.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};

use cosmic::iced::futures::channel::mpsc::{UnboundedReceiver, unbounded};
use cosmic::iced::widget::image::Handle;
use cosmic_ext_astrograph::record::session::program;
use record_link::{LOOK, Look, Seen, line, read};

/// One picture of the recording, on show `from` a time `to` another, in nanoseconds.
#[derive(Clone, Debug)]
pub struct Picture {
    /// The time asked for, or `None` while it plays.
    pub asked: Option<u64>,
    pub from: u64,
    pub to: u64,
    pub handle: Handle,
}

#[derive(Clone, Debug)]
pub enum Sight {
    Open {
        width: u32,
        height: u32,
        length: u64,
    },
    Picture(Picture),
    /// Playing reached its end.
    Ended,
    /// It cannot be read, or the program is not there any more.
    Failed,
}

pub struct Eye {
    child: Child,
    asks: Option<ChildStdin>,
}

impl Eye {
    pub fn open(file: &Path, sound: bool) -> std::io::Result<(Eye, UnboundedReceiver<Sight>)> {
        let mut child = Command::new(program()?)
            .arg(LOOK)
            .arg(file)
            .args(sound.then_some("sound"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let asks = child.stdin.take();
        let (send, sights) = unbounded();
        if let Some(out) = child.stdout.take() {
            let mut out = BufReader::with_capacity(1 << 20, out);
            std::thread::spawn(move || {
                while let Some(sight) = next(&mut out) {
                    if send.unbounded_send(sight).is_err() {
                        return;
                    }
                }
                let _ = send.unbounded_send(Sight::Failed);
            });
        }
        Ok((Eye { child, asks }, sights))
    }

    pub fn ask(&mut self, look: &Look) {
        if let Some(asks) = &mut self.asks {
            // When the program is gone its reader says so.
            let _ = writeln!(asks, "{}", line(look)).and_then(|()| asks.flush());
        }
    }
}

impl Drop for Eye {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn next(out: &mut impl BufRead) -> Option<Sight> {
    let mut text = String::new();
    out.read_line(&mut text).ok()?;
    Some(match read::<Seen>(&text)? {
        Seen::Open {
            width,
            height,
            length,
        } => Sight::Open {
            width,
            height,
            length,
        },
        Seen::Picture {
            asked,
            from,
            to,
            width,
            height,
        } => {
            let mut pixels = vec![0; width as usize * height as usize * 4];
            out.read_exact(&mut pixels).ok()?;
            Sight::Picture(Picture {
                asked,
                from,
                to,
                handle: Handle::from_rgba(width, height, pixels),
            })
        }
        Seen::Ended => Sight::Ended,
        Seen::Failed => Sight::Failed,
    })
}
