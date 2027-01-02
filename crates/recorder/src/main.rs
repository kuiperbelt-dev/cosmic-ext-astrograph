//! Records a screen, a region or a window into an MP4 file.
//!
//! The service starts one of these for each recording and talks to it as `record_link` describes. It is a program of
//! its own, so that a fault in a graphics driver or an encoder cannot take the service down.

mod again;
mod cut;
mod encoders;
mod fit;
mod gate;
mod gif;
mod look;
mod pipeline;
mod slots;
mod wayland;

use std::io::{BufRead, Write};
use std::os::fd::{AsFd, AsRawFd};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use gstreamer as gst;
use record_link::{
    Command, End, GIF, GIF_SIZE, Job, LOOK, Report, SHRINK, TRIM, Target, Trouble, line, read,
};
use wayland_client::{Connection, EventQueue, Proxy, QueueHandle};
use wayland_protocols::ext::image_capture_source::v1::client::ext_image_capture_source_v1::ExtImageCaptureSourceV1;
use wayland_protocols::ext::image_copy_capture::v1::client::{
    ext_image_copy_capture_frame_v1::ExtImageCopyCaptureFrameV1,
    ext_image_copy_capture_manager_v1::Options,
    ext_image_copy_capture_session_v1::ExtImageCopyCaptureSessionV1,
};

use encoders::Candidate;
use fit::{Fit, Turn};
use pipeline::{Bell, Pipeline};
use slots::Slots;
use wayland::{Answer, SESSIONS, State};

/// How long the compositor may take to answer.
const PATIENCE: Duration = Duration::from_secs(2);
/// A still screen is repeated this often, so that the file on disk keeps up.
const REPEAT: u64 = 1_000_000_000;
/// After a picture, this long passes before the next is asked for, so that the two sessions do not get the same one.
const APART: Duration = Duration::from_millis(4);
/// Two pictures closer together than this, in nanoseconds, are one: a window's are timed anew for each session.
const SAME: u64 = 4_000_000;
const AFTER_SAME: Duration = Duration::from_millis(25);
const AFTER_NOTHING: Duration = Duration::from_millis(2);
/// The compositor tells the pointer's place up to this long after the picture with it is drawn, in nanoseconds.
const TOLD_LATE: u64 = 5_000_000;
/// Recording stops with less than this free.
const LOW_DISK: u64 = 1_000_000_000;
/// A file larger than this is left in pieces, because copying it would keep the person waiting.
const TIDY_UP_TO: u64 = 4_000_000_000;

/// Nanoseconds of the clock the compositor times pictures with.
pub fn monotonic() -> u64 {
    let mut t: libc::timespec = unsafe { std::mem::zeroed() };
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t) };
    t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
}

fn report(what: &Report) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{}", line(what));
    let _ = out.flush();
}

/// A capture asked for and not yet answered.
struct Asked {
    frame: ExtImageCopyCaptureFrameV1,
    slot: usize,
}

struct Capture {
    connection: Connection,
    queue: EventQueue<State>,
    qh: QueueHandle<State>,
    state: State,
    source: ExtImageCaptureSourceV1,
    options: Options,
    sessions: Vec<ExtImageCopyCaptureSessionV1>,
}

impl Capture {
    fn open(job: &Job) -> Result<Capture, (Trouble, anyhow::Error)> {
        let refused = |e: anyhow::Error| (Trouble::Capture, e);
        let gone = || (Trouble::Gone, anyhow::anyhow!("the target is not there"));
        let connection = Connection::connect_to_env()
            .context("connect")
            .map_err(refused)?;
        let mut queue = connection.new_event_queue();
        let qh = queue.handle();
        let mut state = State::default();
        connection.display().get_registry(&qh, ());
        for _ in 0..3 {
            queue
                .roundtrip(&mut state)
                .context("roundtrip")
                .map_err(refused)?;
        }
        let missing = |what: &'static str| refused(anyhow::anyhow!("the compositor lacks {what}"));
        let source = match &job.target {
            Target::Screen(name) => {
                let output = state.outputs.iter().find(|o| o.2 == *name);
                state
                    .screen_sources
                    .as_ref()
                    .ok_or_else(|| missing("screen capture"))?
                    .create_source(&output.ok_or_else(gone)?.1, &qh, ())
            }
            Target::Window(id) => {
                let window = state.windows.iter().find(|w| w.1 == *id);
                state
                    .window_sources
                    .as_ref()
                    .ok_or_else(|| missing("window capture"))?
                    .create_source(&window.ok_or_else(gone)?.0, &qh, ())
            }
        };
        let options = if job.pointer {
            Options::PaintCursors
        } else {
            Options::empty()
        };
        let copy = state
            .copy
            .as_ref()
            .ok_or_else(|| missing("image capture"))?;
        let sessions = (0..SESSIONS)
            .map(|i| copy.create_session(&source, options, &qh, i))
            .collect();
        // It tells where the pointer is. Its pictures are not asked for.
        if let (Some(_), Some(seat)) = (job.ring, &state.seat) {
            let pointer = seat.get_pointer(&qh, ());
            copy.create_pointer_cursor_session(&source, &pointer, &qh, ());
        }
        let mut capture = Capture {
            connection,
            queue,
            qh,
            state,
            source,
            options,
            sessions,
        };
        capture.wait(|s| s.constraints.is_some()).map_err(refused)?;
        Ok(capture)
    }

    /// Starts the sessions anew for a source that changed its size. The compositor draws only the old size for a session
    /// that has not failed by itself.
    fn renew(&mut self) -> Result<()> {
        let copy = self.state.copy.clone().context("no image capture")?;
        for session in self.sessions.drain(..) {
            session.destroy();
        }
        self.state.forget_constraints();
        self.sessions = (0..SESSIONS)
            .map(|i| copy.create_session(&self.source, self.options, &self.qh, i))
            .collect();
        self.wait(|s| s.constraints.is_some())
    }

    /// Reads events until `done`, for at most [`PATIENCE`].
    fn wait(&mut self, done: impl Fn(&State) -> bool) -> Result<()> {
        let until = Instant::now() + PATIENCE;
        while !done(&self.state) {
            if self.state.stopped {
                bail!("the compositor ended the capture");
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                bail!("no answer from the compositor");
            }
            self.poll(left, None)?;
        }
        Ok(())
    }

    /// Reads events, waiting at most `longest` for the first or for the bell.
    fn poll(&mut self, longest: Duration, bell: Option<&Bell>) -> Result<()> {
        self.queue.dispatch_pending(&mut self.state)?;
        self.connection.flush()?;
        if let Some(guard) = self.queue.prepare_read() {
            let mut fds = [
                libc::pollfd {
                    fd: self.connection.as_fd().as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                },
                libc::pollfd {
                    fd: bell.map_or(-1, Bell::fd),
                    events: libc::POLLIN,
                    revents: 0,
                },
            ];
            let wait = longest.as_micros().div_ceil(1000).min(1000) as i32;
            unsafe { libc::poll(fds.as_mut_ptr(), 2, wait) };
            if fds[0].revents != 0 {
                match guard.read() {
                    Ok(_) => {}
                    Err(wayland_client::backend::WaylandError::Io(e))
                        if e.kind() == std::io::ErrorKind::WouldBlock => {}
                    Err(e) => return Err(e.into()),
                }
            }
            if fds[1].revents != 0
                && let Some(bell) = bell
            {
                bell.quiet();
            }
        }
        self.queue.dispatch_pending(&mut self.state)?;
        Ok(())
    }

    fn slots(&self, candidate: &Candidate) -> Result<Slots> {
        let constraints = self.state.constraints.as_ref().context("no constraints")?;
        slots::allocate(
            &self.state,
            constraints,
            &candidate.kind,
            SESSIONS,
            &self.qh,
        )
    }

    /// Asks a session to fill its buffer. Each session has one of its own, because the compositor writes only what
    /// changed since that session's last picture. `whole` is for a buffer that does not hold that picture.
    fn ask(&mut self, session: usize, slots: &Slots, whole: bool) -> Asked {
        // The compositor can write the changed parts of a turned screen in the wrong place, so a turned one is asked
        // for whole.
        let turned = self.state.frames.iter().any(|f| f.turn != 0);
        self.state.frames[session] = wayland::Frame::default();
        let frame = self.sessions[session].create_frame(&self.qh, session);
        frame.attach_buffer(&slots.slots[session].buffer);
        if (turned || whole)
            && let Some(c) = &self.state.constraints
        {
            frame.damage_buffer(0, 0, c.size.0 as i32, c.size.1 as i32);
        }
        frame.capture();
        Asked {
            frame,
            slot: session,
        }
    }

    /// One whole picture in the first slot, and how it is turned.
    fn first(&mut self, slots: &Slots) -> Result<Turn> {
        let asked = self.ask(0, slots, true);
        let waited = self.wait(|s| s.frames[0].answer != Answer::Waiting);
        asked.frame.destroy();
        waited?;
        match self.state.frames[0].answer {
            Answer::Ready => Ok(Turn(self.state.frames[0].turn)),
            other => bail!("the first capture failed: {other:?}"),
        }
    }

    fn close(&mut self) {
        for session in &self.sessions {
            session.destroy();
        }
        self.source.destroy();
        let _ = self.connection.flush();
        debug_assert!(!self.source.is_alive());
    }
}

/// Everything ready to record: an encoder that has proved itself on a picture of this size.
struct Ready {
    candidate: Candidate,
    slots: Slots,
    fit: Fit,
    fps: u32,
    pipeline: Pipeline,
}

/// Tries the encoders in order. Each encodes a few pictures, which also shows how many a second it can do.
fn choose(
    capture: &mut Capture,
    job: &Job,
    file: &Path,
    bell: &Bell,
) -> Result<Ready, (Trouble, anyhow::Error)> {
    let constraints = capture.state.constraints.clone().unwrap_or_default();
    let card = slots::card(&constraints);
    let mut last = (Trouble::Encoder, anyhow::anyhow!("no encoder is installed"));
    // For looking into a fault: try only the encoder with this name.
    let only = std::env::var("ASTROGRAPH_ENCODER").ok();
    for candidate in encoders::candidates(card.as_ref(), job.codec, job.ring.is_some()) {
        if only.as_ref().is_some_and(|o| *o != candidate.name) {
            continue;
        }
        let mut attempt = || -> Result<Ready> {
            let slots = capture.slots(&candidate)?;
            let turn = capture.first(&slots)?;
            let fit = Fit::new(constraints.size, turn, job.region, candidate.limit());
            let asked = job.fps.clamp(1, 60).min(candidate.most);
            let mut pipeline = Pipeline::start(&candidate, &fit, asked, &slots, job, file, bell)?;
            let each = pipeline.measure(&slots.slots[0], candidate.crop(&fit))?;
            // An encoder that falls behind only loses pictures, so a near miss counts.
            let able = (1.15 / each.max(1e-6)) as u32;
            let fps = [asked, 30, 20, 15, 10]
                .into_iter()
                .find(|f| *f <= asked && *f <= able)
                .with_context(|| format!("{:.0} ms for a picture is too slow", each * 1e3))?;
            cosmic_ext_log::debug!(
                "encoder-chosen",
                "{} {:?}: {}x{} from {}x{}, {:.1} ms a picture, {fps} a second",
                candidate.name,
                candidate.kind,
                fit.video.0,
                fit.video.1,
                constraints.size.0,
                constraints.size.1,
                each * 1e3
            );
            Ok(Ready {
                candidate: candidate.clone(),
                slots,
                fit,
                fps,
                pipeline,
            })
        };
        match attempt() {
            Ok(ready) => return Ok(ready),
            Err(e) => {
                cosmic_ext_log::warning!(
                    "encoder-refused",
                    "The encoder {} does not work here: {e:#}",
                    candidate.name
                );
                let trouble = trouble(&e, &capture.state);
                last = (trouble, e);
                if trouble != Trouble::Encoder {
                    break;
                }
            }
        }
    }
    Err(last)
}

/// What to tell the person about an error before anything was recorded. The pipeline's errors begin with the name of the
/// element they come from.
fn trouble(e: &anyhow::Error, state: &State) -> Trouble {
    let text = format!("{e:#}");
    if state.stopped {
        Trouble::Gone
    } else if text.starts_with("sound") {
        Trouble::Sound
    } else if text.starts_with("file") {
        Trouble::File
    } else {
        Trouble::Encoder
    }
}

fn free_space(file: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let dir = std::ffi::CString::new(file.parent()?.as_os_str().as_bytes()).ok()?;
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    (unsafe { libc::statvfs(dir.as_ptr(), &mut s) } == 0).then(|| s.f_bavail * s.f_frsize)
}

/// What the recording comes to.
enum Ending {
    Saved(End),
    Canceled,
}

/// Decides when a picture is due, so that a fast screen is recorded at the chosen rate. A tenth more is let through,
/// because a screen of 60 pictures a second often shows a few more.
struct Pace {
    step: u64,
    due: u64,
}

impl Pace {
    fn new(fps: u32) -> Pace {
        Pace {
            step: 10_000_000_000 / (u64::from(fps) * 11),
            due: 0,
        }
    }

    /// Screens are never exactly on time, so a picture may come a quarter of a step early.
    fn take(&mut self, shown: u64) -> bool {
        if shown + self.step / 4 < self.due {
            return false;
        }
        self.due = (self.due + self.step).max(shown + self.step / 2);
        true
    }
}

fn record(
    capture: &mut Capture,
    ready: &mut Ready,
    job: &Job,
    commands: &Receiver<Command>,
    bell: &Bell,
) -> Result<Ending> {
    let mut asked: [Option<Asked>; SESSIONS] = [const { None }; SESSIONS];
    let mut not_before = [Instant::now(); SESSIONS];
    let mut pace = Pace::new(ready.fps);
    let (mut last_shown, mut last_given) = (0u64, 0u64);
    let (mut started, mut told, mut paused) = (false, false, false);
    let mut stop: Option<(End, Instant)> = None;
    let mut disk_checked = Instant::now();
    let mut resize = false;
    // The next answer is used even if nothing changed.
    let mut repeat = false;
    let mut failures = 0;
    loop {
        // What the service wants. A closed input means that the service is gone: finish the file.
        loop {
            match commands.try_recv() {
                Ok(Command::Start) => {
                    started = true;
                    repeat = true;
                    ready.pipeline.open();
                }
                Ok(Command::Pause) if started && !paused => {
                    paused = true;
                    ready.pipeline.shut();
                    report(&Report::Paused);
                }
                Ok(Command::Resume) if paused => {
                    paused = false;
                    told = false;
                    repeat = true;
                    ready.pipeline.open();
                }
                Ok(Command::Pause | Command::Resume) => {}
                Ok(Command::Cancel) => return Ok(Ending::Canceled),
                Ok(Command::Stop) | Err(mpsc::TryRecvError::Disconnected) => {
                    if !started {
                        return Ok(Ending::Canceled);
                    }
                    stop.get_or_insert((End::Asked, Instant::now()));
                    break;
                }
                Err(mpsc::TryRecvError::Empty) => break,
            }
        }
        if started && !told && !paused && ready.pipeline.gate.lock().unwrap().is_open() {
            report(
                if last_given == 0 || ready.pipeline.gate.lock().unwrap().length() < REPEAT / 10 {
                    &Report::Started
                } else {
                    &Report::Resumed
                },
            );
            told = true;
        }
        ready.pipeline.trouble()?;
        if ready.pipeline.silent_for() > PATIENCE {
            bail!("the encoder stopped answering");
        }
        if capture.state.stopped {
            if !started {
                bail!("the target went away");
            }
            return Ok(Ending::Saved(End::Gone));
        }
        if disk_checked.elapsed() > Duration::from_secs(1) {
            disk_checked = Instant::now();
            if started && free_space(&job.file).is_some_and(|free| free < LOW_DISK) {
                stop.get_or_insert((End::LowDisk, Instant::now()));
            }
        }
        // Without a last picture the file is a little short, which is better than waiting for one.
        if let Some((end, since)) = stop
            && (paused || since.elapsed() > Duration::from_millis(200))
        {
            return Ok(Ending::Saved(end));
        }

        if resize && asked.iter().all(Option::is_none) {
            if let Err(e) = capture.renew() {
                if capture.state.stopped {
                    continue;
                }
                return Err(e);
            }
            // The pipeline keeps what it still reads of the old buffers alive.
            let slots = capture.slots(&ready.candidate)?;
            let size = capture.state.constraints.as_ref().context("no size")?.size;
            ready.fit = ready.fit.resized(size, job.region);
            cosmic_ext_log::debug!("source-resized", "the source is {}x{} now", size.0, size.1);
            ready.pipeline.refit(&ready.candidate, &ready.fit, &slots);
            ready.slots = slots;
            resize = false;
        }
        let now = Instant::now();
        for i in 0..SESSIONS {
            if asked[i].is_none() && !resize && now >= not_before[i] && ready.slots.slots[i].free()
            {
                asked[i] = Some(capture.ask(i, &ready.slots, false));
            }
        }
        let wait = (0..SESSIONS)
            .filter(|i| asked[*i].is_none() && ready.slots.slots[*i].free())
            .map(|i| not_before[i].saturating_duration_since(now))
            .min()
            .unwrap_or(Duration::from_millis(100));
        capture.poll(wait, Some(bell))?;

        let mut answers: Vec<usize> = (0..SESSIONS)
            .filter(|i| asked[*i].is_some() && capture.state.frames[*i].answer != Answer::Waiting)
            .collect();
        answers.sort_by_key(|i| capture.state.frames[*i].shown);
        for i in answers {
            let Some(Asked { frame, slot }) = asked[i].take() else {
                continue;
            };
            frame.destroy();
            let answer = capture.state.frames[i];
            let now = monotonic();
            match answer.answer {
                Answer::WrongSize => {
                    resize = true;
                    continue;
                }
                Answer::Failed => {
                    failures += 1;
                    if failures > 5 {
                        bail!("capturing keeps failing");
                    }
                    not_before[i] = Instant::now() + AFTER_SAME;
                    continue;
                }
                _ => failures = 0,
            }
            let crop = ready.candidate.crop(&ready.fit);
            let closing = stop.is_some();
            if !answer.changed {
                // The buffer still shows the screen as it is. The time that comes with this answer is not usable.
                not_before[i] = Instant::now() + AFTER_NOTHING;
                if closing || repeat || now.saturating_sub(last_given) >= REPEAT {
                    repeat = false;
                    ready.pipeline.give(
                        &ready.slots.slots[slot],
                        now,
                        crop,
                        capture.state.pointer_at(now),
                    )?;
                    last_given = now;
                }
            } else {
                // A window's pictures can come with a time of another clock.
                let shown = if answer.shown.abs_diff(now) < REPEAT {
                    answer.shown
                } else {
                    now
                };
                if shown < last_shown + SAME {
                    not_before[i] = Instant::now() + AFTER_SAME;
                    continue;
                }
                not_before[i] = Instant::now() + APART;
                last_shown = shown;
                if pace.take(shown) || closing {
                    let pointer = capture.state.pointer_at(shown + TOLD_LATE);
                    ready
                        .pipeline
                        .give(&ready.slots.slots[slot], shown, crop, pointer)?;
                    last_given = now;
                }
            }
            if let Some((end, _)) = stop {
                return Ok(Ending::Saved(end));
            }
        }
    }
}

/// Makes an ordinary file of a finished recording if there is room. One left in pieces plays as well.
fn tidy(file: &Path) {
    let size = std::fs::metadata(file).map_or(u64::MAX, |m| m.len());
    if size > TIDY_UP_TO || free_space(file).is_none_or(|free| free < size + LOW_DISK / 2) {
        return;
    }
    if let Err(e) = again::tidy(file) {
        cosmic_ext_log::warning!("recording-in-pieces", "The file stays in pieces: {e:#}");
    }
}

/// The job and then the commands, from the service.
fn listen(bell: Bell) -> Result<(Job, Receiver<Command>)> {
    let mut first = String::new();
    std::io::stdin().lock().read_line(&mut first)?;
    let job = read::<Job>(&first).context("that is not a recording job")?;
    let (send, commands) = mpsc::channel();
    std::thread::Builder::new()
        .name("commands".into())
        .spawn(move || {
            for text in std::io::stdin().lock().lines().map_while(Result::ok) {
                if let Some(command) = read::<Command>(&text)
                    && send.send(command).is_err()
                {
                    return;
                }
                bell.ring();
            }
            drop(send);
            bell.ring();
        })?;
    Ok((job, commands))
}

fn run() -> Result<(), (Trouble, anyhow::Error, Option<PathBuf>)> {
    let bell = Bell::new().map_err(|e| (Trouble::Encoder, e, None))?;
    let (job, commands) = listen(bell.clone()).map_err(|e| (Trouble::Encoder, e, None))?;
    gst::init().map_err(|e| (Trouble::Encoder, e.into(), None))?;
    let mut capture = Capture::open(&job).map_err(|(t, e)| (t, e, None))?;
    let left_over = Some(job.file.clone());
    let mut ready =
        choose(&mut capture, &job, &job.file, &bell).map_err(|(t, e)| (t, e, left_over.clone()))?;
    report(&Report::Ready {
        width: ready.fit.video.0,
        height: ready.fit.video.1,
        fps: ready.fps,
        hardware: ready.candidate.hardware(),
    });
    let outcome = record(&mut capture, &mut ready, &job, &commands, &bell);
    capture.close();
    let gate = ready.pipeline.gate.clone();
    let length = || gate.lock().unwrap().length() / 1_000_000;
    let counts = ready.pipeline.counts();
    cosmic_ext_log::debug!(
        "recording-ended",
        "{} pictures given, {} encoded, {} ms",
        counts.given,
        counts.encoded,
        length()
    );
    match outcome {
        Ok(Ending::Canceled) => {
            drop(ready);
            let _ = std::fs::remove_file(&job.file);
            report(&Report::Canceled);
        }
        Ok(Ending::Saved(end)) => {
            let end = match ready.pipeline.finish() {
                // Stopped before the first picture was through.
                Ok(()) if length() == 0 => {
                    let _ = std::fs::remove_file(&job.file);
                    report(&Report::Canceled);
                    return Ok(());
                }
                Ok(()) => {
                    tidy(&job.file);
                    end
                }
                Err(e) => {
                    cosmic_ext_log::error!(
                        "recording-unfinished",
                        "Finishing the file failed: {e:#}"
                    );
                    End::Broken
                }
            };
            report(&Report::Done {
                milliseconds: length(),
                end,
            });
        }
        Err(e) if length() == 0 => {
            return Err((trouble(&e, &capture.state), e, left_over));
        }
        Err(e) => {
            cosmic_ext_log::error!("recording-broke", "The recording broke off: {e:#}");
            // The pieces already on disk play without this; it only tidies the file.
            let _ = ready.pipeline.finish();
            report(&Report::Done {
                milliseconds: length(),
                end: End::Broken,
            });
        }
    }
    Ok(())
}

/// The jobs on a finished file, named by the first argument. `None` is a recording.
fn on_a_file(args: &[std::ffi::OsString]) -> Option<Result<()>> {
    let word = |i: usize| args.get(i).map(|a| a.to_string_lossy()).unwrap_or_default();
    let file = |i: usize| args.get(i).map(Path::new).context("a file is missing");
    let number = |i: usize| word(i).parse::<u64>().context("a number is missing");
    let part = |i: usize| {
        anyhow::Ok(cut::Part {
            from: number(i)?,
            to: number(i + 1)?,
        })
    };
    let tell = |done: f64| {
        let mut out = std::io::stdout().lock();
        // Nobody has to listen.
        let _ = writeln!(out, "{done:.3}").and_then(|()| out.flush());
    };
    Some(match word(0).as_ref() {
        SHRINK => (|| again::shrink(file(2)?, file(3)?, word(1) == "av1"))(),
        TRIM => (|| cut::trim(file(1)?, file(2)?, part(3)?, &tell))(),
        GIF => (|| {
            let (width, fps) = (number(5)? as u32, number(6)? as u32);
            gif::write(file(1)?, file(2)?, part(3)?, width, fps.max(1), &tell)
        })(),
        GIF_SIZE => (|| {
            let (width, fps) = (number(4)? as u32, number(5)? as u32);
            let bytes = gif::size(file(1)?, part(2)?, width, fps.max(1))?;
            writeln!(std::io::stdout(), "{bytes}")?;
            Ok(())
        })(),
        LOOK => (|| look::run(file(1)?, word(2) == "sound"))(),
        _ => return None,
    })
}

fn main() -> ExitCode {
    cosmic_ext_log::start_quietly("cosmic-ext-astrograph", env!("CARGO_PKG_VERSION"));
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    if let Some(outcome) = on_a_file(&args) {
        return match outcome {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                let what = args[0].to_string_lossy();
                cosmic_ext_log::error!("file-work-failed", "The {what} job failed: {e:#}");
                ExitCode::FAILURE
            }
        };
    }
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err((trouble, e, file)) => {
            cosmic_ext_log::error!("recording-failed", "The recording did not start: {e:#}");
            if let Some(file) = file {
                let _ = std::fs::remove_file(file);
            }
            report(&Report::Failed(trouble));
            ExitCode::FAILURE
        }
    }
}
