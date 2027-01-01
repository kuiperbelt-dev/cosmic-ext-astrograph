//! One recording from the countdown to the finished file: runs the recorder program, keeps the signs on the screen in
//! step with it, and hands over the file.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use record_link::{Command as Order, End, Job, PROGRAM, Report, Trouble, line, read};

use super::shrink::Smaller;
use super::signs::{Area, Ask, NoSigns, Signs, Stage};
use crate::notify::Notifier;
use crate::thumb::{NewShot, NoThumbnails, Thumbnails};

/// From the selection to the start.
const COUNTDOWN: Duration = Duration::from_secs(3);
/// How long the recorder may take to finish the file. Its own limits for that add up to less.
const SAVING: Duration = Duration::from_secs(180);
/// How long it may take to give up during the countdown, and to end after its last report.
const ENDING: Duration = Duration::from_secs(15);

/// What a recording needs. `shot` is the card for the finished file, `None` for no card.
pub struct Wanted {
    pub job: Job,
    pub area: Area,
    pub shot: Option<NewShot>,
    /// How to make the finished file smaller, `None` to leave it.
    pub shrink: Option<Smaller>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Counting,
    Recording,
    Saving,
}

enum Event {
    Report(Report),
    Ask(Ask),
    /// The recorder is gone.
    Ended,
}

struct Running {
    state: State,
    events: Sender<Event>,
}

/// The recording in progress, if there is one.
pub struct Recordings {
    signs: Arc<dyn Signs>,
    notifier: Arc<dyn Notifier>,
    thumbs: Arc<dyn Thumbnails>,
    running: Arc<Mutex<Option<Running>>>,
}

impl Recordings {
    pub fn new(
        signs: Arc<dyn Signs>,
        notifier: Arc<dyn Notifier>,
        thumbs: Arc<dyn Thumbnails>,
    ) -> Recordings {
        Recordings {
            signs,
            notifier,
            thumbs,
            running: Arc::default(),
        }
    }

    /// Without signs and cards: for tests without a compositor.
    pub fn unseen(notifier: Arc<dyn Notifier>) -> Recordings {
        Recordings::new(Arc::new(NoSigns), notifier, Arc::new(NoThumbnails))
    }

    /// Whether a recording is being made or saved.
    pub fn active(&self) -> bool {
        self.running.lock().unwrap().is_some()
    }

    /// Stops the recording in progress, or its countdown. Says what it did, `None` with nothing to stop; one that is
    /// being saved is stopped already.
    pub fn stop(&self) -> Option<&'static str> {
        let running = self.running.lock().unwrap();
        let running = running.as_ref()?;
        let answer = match running.state {
            State::Counting => "canceled",
            State::Recording => "recording stopped",
            State::Saving => return None,
        };
        let _ = running.events.send(Event::Ask(Ask::Stop));
        Some(answer)
    }

    /// Starts the countdown and returns. What goes wrong from here on is a notification.
    pub fn begin(&self, wanted: Wanted) {
        let (events, queue) = mpsc::channel();
        {
            let mut running = self.running.lock().unwrap();
            if running.is_some() {
                drop(running);
                remove_empty(&wanted.job.file);
                self.notifier
                    .failure(&fl!("recording-failed"), &fl!("recording-still-saving"));
                return;
            }
            *running = Some(Running {
                state: State::Counting,
                events: events.clone(),
            });
        }
        // A window is recorded by itself; anything else would have the thumbnails in the picture.
        let covered = !wanted.area.window;
        if covered {
            self.thumbs.hide();
        }
        let session = Session {
            signs: self.signs.clone(),
            notifier: self.notifier.clone(),
            thumbs: self.thumbs.clone(),
            running: self.running.clone(),
        };
        std::thread::Builder::new()
            .name("recording".into())
            .spawn(move || session.run(wanted, events, queue, covered))
            .expect("start the recording thread");
    }
}

/// How a recording came out.
enum Outcome {
    Saved {
        length: Duration,
        end: End,
    },
    Canceled,
    Failed(Trouble),
    /// The recorder ended without a word; what it had written is in the file.
    Crashed,
}

struct Session {
    signs: Arc<dyn Signs>,
    notifier: Arc<dyn Notifier>,
    thumbs: Arc<dyn Thumbnails>,
    running: Arc<Mutex<Option<Running>>>,
}

/// Frees the place for the next recording and the screen, also when the thread panics.
struct Place {
    running: Arc<Mutex<Option<Running>>>,
    signs: Arc<dyn Signs>,
    /// The thumbnails to bring back.
    hidden: Option<Arc<dyn Thumbnails>>,
}

impl Drop for Place {
    fn drop(&mut self) {
        self.signs.close();
        if let Some(thumbs) = &self.hidden {
            thumbs.show();
        }
        if let Ok(mut running) = self.running.lock() {
            *running = None;
        }
    }
}

impl Session {
    fn run(self, wanted: Wanted, events: Sender<Event>, queue: Receiver<Event>, covered: bool) {
        let Wanted {
            job,
            area,
            shot,
            shrink,
        } = wanted;
        let place = Place {
            running: self.running.clone(),
            signs: self.signs.clone(),
            hidden: covered.then(|| self.thumbs.clone()),
        };
        let until = Instant::now() + COUNTDOWN;
        let (asks, asked) = mpsc::channel();
        self.signs.open(area, Stage::Counting { until }, asks);
        if !self.signs.any_sign() {
            cosmic_ext_log::error!(
                "recording-unseen",
                "No sign of the recording could be shown"
            );
            drop(place);
            self.notifier
                .failure(&fl!("recording-failed"), &fl!("recording-no-sign"));
            return remove_empty(&job.file);
        }
        let forward = events.clone();
        std::thread::spawn(move || {
            for ask in asked {
                if forward.send(Event::Ask(ask)).is_err() {
                    break;
                }
            }
        });
        let outcome = match start(&job, events) {
            Ok((mut child, orders)) => {
                let outcome = self.follow(orders, &queue, until);
                reap(&mut child);
                outcome
            }
            Err(e) => {
                cosmic_ext_log::error!(
                    "recorder-start-failed",
                    "The recorder could not be started: {:?}",
                    e.kind()
                );
                Outcome::Crashed
            }
        };
        drop(place);
        self.finish(outcome, &job.file, shot, shrink);
    }

    fn state(&self, state: State) {
        if let Some(running) = self.running.lock().unwrap().as_mut() {
            running.state = state;
        }
    }

    /// Passes what the person wants to the recorder and what the recorder says to the signs, until it is over.
    fn follow(&self, mut orders: impl Write, queue: &Receiver<Event>, until: Instant) -> Outcome {
        // A recorder that no longer listens has ended, which `Event::Ended` says.
        let mut order = |o: Order| {
            let _ = writeln!(orders, "{}", line(&o)).and_then(|()| orders.flush());
        };
        let (mut ready, mut sent) = (false, false);
        let mut before = Duration::ZERO;
        let mut since: Option<Instant> = None;
        // When the recorder has to be done, once it was told to stop or to give up.
        let mut due: Option<Instant> = None;
        loop {
            let start = (ready && !sent && due.is_none()).then_some(until);
            let event = match due.or(start) {
                Some(at) => {
                    match queue.recv_timeout(at.saturating_duration_since(Instant::now())) {
                        Ok(event) => event,
                        Err(RecvTimeoutError::Timeout) if due.is_none() => {
                            order(Order::Start);
                            sent = true;
                            continue;
                        }
                        Err(RecvTimeoutError::Timeout) => {
                            cosmic_ext_log::error!("recorder-stuck", "The recorder did not end");
                            return if sent {
                                Outcome::Crashed
                            } else {
                                Outcome::Canceled
                            };
                        }
                        Err(RecvTimeoutError::Disconnected) => return Outcome::Crashed,
                    }
                }
                None => match queue.recv() {
                    Ok(event) => event,
                    Err(_) => return Outcome::Crashed,
                },
            };
            match event {
                Event::Report(report) => match report {
                    Report::Ready {
                        width,
                        height,
                        fps,
                        hardware,
                    } => {
                        ready = true;
                        cosmic_ext_log::debug!(
                            "recorder-ready",
                            "recording {width}x{height}, {fps} a second, on the graphics card: {hardware}"
                        );
                    }
                    Report::Started | Report::Resumed => {
                        let now = Instant::now();
                        since = Some(now);
                        self.state(State::Recording);
                        self.signs.stage(Stage::Running { since: now, before });
                    }
                    Report::Paused => {
                        before += since.take().map_or(Duration::ZERO, |s| s.elapsed());
                        self.signs.stage(Stage::Paused { length: before });
                    }
                    Report::Done { milliseconds, end } => {
                        return Outcome::Saved {
                            length: Duration::from_millis(milliseconds),
                            end,
                        };
                    }
                    Report::Canceled => return Outcome::Canceled,
                    Report::Failed(trouble) => return Outcome::Failed(trouble),
                },
                Event::Ask(Ask::Stop) if sent => {
                    order(Order::Stop);
                    due.get_or_insert_with(|| Instant::now() + SAVING);
                    self.state(State::Saving);
                    self.signs.stage(Stage::Saving);
                }
                Event::Ask(Ask::Stop) => {
                    order(Order::Cancel);
                    due.get_or_insert_with(|| Instant::now() + ENDING);
                    self.signs.close();
                }
                Event::Ask(Ask::Pause) => order(Order::Pause),
                Event::Ask(Ask::Resume) => order(Order::Resume),
                Event::Ended => return Outcome::Crashed,
            }
        }
    }

    fn finish(
        &self,
        outcome: Outcome,
        file: &Path,
        shot: Option<NewShot>,
        shrink: Option<Smaller>,
    ) {
        let problem = |text: String| self.notifier.failure(&fl!("recording-problem"), &text);
        // Nothing more is written after a recording that broke off or filled the disk.
        let whole = matches!(
            outcome,
            Outcome::Saved {
                end: End::Asked | End::Gone,
                ..
            }
        );
        let length = match outcome {
            Outcome::Canceled => {
                cosmic_ext_log::debug!("recording-canceled", "recording canceled");
                return remove_empty(file);
            }
            Outcome::Failed(trouble) => {
                cosmic_ext_log::error!("recording-failed", "No recording: {trouble:?}");
                self.notifier
                    .failure(&fl!("recording-failed"), &describe(trouble));
                return remove_empty(file);
            }
            Outcome::Crashed => {
                cosmic_ext_log::error!("recorder-crashed", "The recorder stopped on a fault");
                remove_empty(file);
                if !file.exists() {
                    self.notifier
                        .failure(&fl!("recording-failed"), &fl!("recorder-stopped"));
                    return;
                }
                problem(fl!("recording-broke-off"));
                None
            }
            Outcome::Saved { length, end } => {
                cosmic_ext_log::debug!(
                    "recording-saved",
                    "recording saved, {} s, ended: {end:?}",
                    length.as_secs()
                );
                match end {
                    End::Asked | End::Gone => {}
                    End::LowDisk => problem(fl!("recording-low-disk")),
                    End::Broken => problem(fl!("recording-broke-off")),
                }
                Some(length)
            }
        };
        if let Some(mut shot) = shot {
            shot.source.set_length(length);
            self.thumbs.add(shot);
        }
        if let Some(job) = shrink.filter(|_| whole) {
            super::shrink::start(job, self.notifier.clone(), false);
        }
    }
}

/// Starts the recorder, gives it the job and passes on what it says.
fn start(job: &Job, events: Sender<Event>) -> std::io::Result<(Child, impl Write + use<>)> {
    let mut child = Command::new(program()?)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()?;
    let mut orders = child.stdin.take().expect("piped");
    let said = child.stdout.take().expect("piped");
    writeln!(orders, "{}", line(job))?;
    std::thread::spawn(move || {
        for text in BufReader::new(said).lines().map_while(Result::ok) {
            if let Some(report) = read(&text)
                && events.send(Event::Report(report)).is_err()
            {
                return;
            }
        }
        let _ = events.send(Event::Ended);
    });
    Ok((child, orders))
}

/// Waits for the recorder, whose last report is read or is not coming. One that stays is killed.
fn reap(child: &mut Child) {
    let until = Instant::now() + ENDING;
    while matches!(child.try_wait(), Ok(None)) {
        if Instant::now() >= until {
            cosmic_ext_log::warning!("recorder-killed", "The recorder had to be killed");
            let _ = child.kill();
            let _ = child.wait();
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The recorder beside this program, else the one on the search path.
pub(super) fn program() -> std::io::Result<PathBuf> {
    let beside = std::env::current_exe()?.with_file_name(PROGRAM);
    Ok(if beside.exists() {
        beside
    } else {
        PathBuf::from(PROGRAM)
    })
}

/// Removes the file that held the name, if nothing was written to it.
fn remove_empty(file: &Path) {
    if std::fs::metadata(file).is_ok_and(|m| m.len() == 0) {
        let _ = std::fs::remove_file(file);
    }
}

fn describe(trouble: Trouble) -> String {
    match trouble {
        Trouble::Gone => fl!("recording-target-gone"),
        Trouble::Capture => fl!("recording-refused"),
        Trouble::Encoder => fl!("recording-no-encoder"),
        Trouble::Sound => fl!("recording-no-sound"),
        Trouble::File => fl!("recording-no-file"),
    }
}
