//! [`ScreenSigns`]: one thread with its own connection to the compositor and to the session bus, from the start of
//! a recording to its end.

use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use super::board::Board;
use super::tray::Tray;
use super::{Area, Ask, Signs, Stage};

/// How long `open` and `close` wait for the thread.
const PATIENCE: Duration = Duration::from_secs(5);

enum Cmd {
    Stage(Stage),
    Close(Sender<()>),
}

/// Which of the signs a person can stop the recording with are up.
#[derive(Default)]
pub(super) struct Up {
    pub pill: AtomicBool,
    pub icon: AtomicBool,
}

struct Running {
    tx: Sender<Cmd>,
    bell: Arc<OwnedFd>,
    up: Arc<Up>,
    thread: JoinHandle<()>,
}

/// The signs on the real screens and panel.
pub struct ScreenSigns {
    /// `$XDG_CONFIG_HOME`, for the theme.
    config_home: PathBuf,
    running: Mutex<Option<Running>>,
}

impl ScreenSigns {
    pub fn new(config_home: PathBuf) -> ScreenSigns {
        ScreenSigns {
            config_home,
            running: Mutex::new(None),
        }
    }

    /// Whether the person can see that a recording is on and stop it: the pill has a place, or the panel icon is
    /// up. Right from the moment `open` returns.
    pub fn any_sign(&self) -> bool {
        self.running
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|r| r.up.pill.load(Ordering::Acquire) || r.up.icon.load(Ordering::Acquire))
    }
}

fn ring(bell: &OwnedFd) {
    let one = 1u64.to_ne_bytes();
    unsafe { libc::write(bell.as_raw_fd(), one.as_ptr().cast(), 8) };
}

impl Signs for ScreenSigns {
    fn open(&self, area: Area, stage: Stage, asks: Sender<Ask>) {
        self.close();
        let fd = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC) };
        if fd < 0 {
            cosmic_ext_log::error!("signs-failed", "The recording signs could not start");
            return;
        }
        let bell = Arc::new(unsafe { OwnedFd::from_raw_fd(fd) });
        let up = Arc::new(Up::default());
        let (tx, rx) = mpsc::channel();
        let (ready_tx, ready) = mpsc::channel();
        let (config_home, thread_bell, thread_up) =
            (self.config_home.clone(), bell.clone(), up.clone());
        let spawned = std::thread::Builder::new()
            .name("record-signs".into())
            .spawn(move || {
                let work = Work {
                    area,
                    stage,
                    asks,
                    rx,
                    bell: thread_bell,
                    up: thread_up,
                };
                work.run(&config_home, ready_tx);
            });
        let Ok(thread) = spawned else {
            cosmic_ext_log::error!("thread-failed", "The recording signs could not start");
            return;
        };
        if ready.recv_timeout(PATIENCE).is_err() {
            cosmic_ext_log::warning!("signs-slow", "The recording signs are slow to start");
        }
        *self.running.lock().unwrap() = Some(Running {
            tx,
            bell,
            up,
            thread,
        });
    }

    fn stage(&self, stage: Stage) {
        if let Some(r) = self.running.lock().unwrap().as_ref()
            && r.tx.send(Cmd::Stage(stage)).is_ok()
        {
            ring(&r.bell);
        }
    }

    fn close(&self) {
        let Some(r) = self.running.lock().unwrap().take() else {
            return;
        };
        let (ack, done) = mpsc::channel();
        if r.tx.send(Cmd::Close(ack)).is_ok() {
            ring(&r.bell);
            if done.recv_timeout(PATIENCE).is_err() {
                cosmic_ext_log::warning!("signs-slow", "The recording signs are slow to close");
                return;
            }
        }
        let _ = r.thread.join();
    }
}

impl Drop for ScreenSigns {
    fn drop(&mut self) {
        self.close();
    }
}

struct Work {
    area: Area,
    stage: Stage,
    asks: Sender<Ask>,
    rx: Receiver<Cmd>,
    bell: Arc<OwnedFd>,
    up: Arc<Up>,
}

impl Work {
    fn run(mut self, config_home: &Path, ready: Sender<()>) {
        let stage = Arc::new(Mutex::new(self.stage));
        let tray = Tray::register(self.asks.clone(), stage.clone());
        self.up.icon.store(tray.is_some(), Ordering::Release);
        let mut board = match Board::open(config_home, &self.area, self.asks.clone()) {
            Ok(board) => Some(board),
            Err(e) => {
                cosmic_ext_log::error!("signs-failed", "Nothing can be shown on the screen: {e}");
                None
            }
        };
        let mut ready = Some(ready);
        loop {
            loop {
                let cmd = match &board {
                    // With nothing on the screen there is nothing to do but wait for the next order.
                    None if ready.is_none() => self.rx.recv().ok(),
                    _ => match self.rx.try_recv() {
                        Ok(cmd) => Some(cmd),
                        Err(mpsc::TryRecvError::Empty) => break,
                        Err(mpsc::TryRecvError::Disconnected) => None,
                    },
                };
                match cmd {
                    Some(Cmd::Stage(next)) => {
                        self.stage = next;
                        *stage.lock().unwrap() = next;
                    }
                    Some(Cmd::Close(ack)) => {
                        if let Some(board) = board.take() {
                            board.take_down();
                        }
                        drop(tray);
                        let _ = ack.send(());
                        return;
                    }
                    None => return,
                }
            }
            let mut lost = None;
            if let Some(b) = &mut board {
                let wait = b.update(self.stage);
                self.up.pill.store(b.has_pill(), Ordering::Release);
                if let Some(ready) = ready.take() {
                    let _ = ready.send(());
                }
                if let Err(e) = b.turn(wait, self.bell.as_raw_fd()) {
                    lost = Some(e);
                }
            } else if let Some(ready) = ready.take() {
                let _ = ready.send(());
            }
            if let Some(e) = lost {
                cosmic_ext_log::error!("signs-failed", "The signs lost the compositor: {e}");
                self.up.pill.store(false, Ordering::Release);
                board = None;
            }
        }
    }
}
