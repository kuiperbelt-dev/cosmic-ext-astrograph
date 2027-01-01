//! One encoder at work, from captured pictures to the file.

use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;
use gstreamer_gl::{self as gst_gl, prelude::*};
use gstreamer_video as gst_video;
use record_link::{Job, Target};

use crate::encoders::{Candidate, Sound};
use crate::fit::Fit;
use crate::gate::Gate;
use crate::slots::{Slot, Slots};

/// An event counter that wakes the main loop.
#[derive(Clone)]
pub struct Bell(Arc<OwnedFd>);

impl Bell {
    pub fn new() -> Result<Bell> {
        let fd = unsafe { libc::eventfd(0, libc::EFD_NONBLOCK | libc::EFD_CLOEXEC) };
        if fd < 0 {
            return Err(std::io::Error::last_os_error()).context("eventfd");
        }
        Ok(Bell(Arc::new(unsafe { OwnedFd::from_raw_fd(fd) })))
    }

    pub fn ring(&self) {
        let one = 1u64.to_ne_bytes();
        unsafe { libc::write(self.0.as_raw_fd(), one.as_ptr().cast(), 8) };
    }

    pub fn quiet(&self) {
        let mut count = [0u8; 8];
        unsafe { libc::read(self.0.as_raw_fd(), count.as_mut_ptr().cast(), 8) };
    }

    pub fn fd(&self) -> i32 {
        self.0.as_raw_fd()
    }
}

/// A buffer's time in the pipeline, in nanoseconds, and what it was worked out from. Encoders count from a number of
/// their own.
fn running_time(
    pad: &gst::Pad,
    buffer: &gst::BufferRef,
) -> Option<(gst::FormattedSegment<gst::ClockTime>, u64)> {
    let event = pad.sticky_event::<gst::event::Segment>(0)?;
    let segment = event.segment().downcast_ref::<gst::ClockTime>()?.clone();
    let at = segment.to_running_time(buffer.pts()?)?;
    Some((segment, at.nseconds()))
}

/// Waits until the graphics card has carried out what OpenGL was told for this buffer. Nothing else keeps the
/// compositor from writing into a picture that is still being read.
fn finish_drawing(buffer: &gst::BufferRef) {
    let Some(memory) = (buffer.n_memory() > 0).then(|| buffer.peek_memory(0)) else {
        return;
    };
    let Some(memory) = memory.downcast_memory_ref::<gst_gl::GLBaseMemory>() else {
        return;
    };
    memory.context().thread_add(|context| {
        let finish = context.proc_address("glFinish");
        if finish != 0 {
            let finish: extern "system" fn() = unsafe { std::mem::transmute(finish) };
            finish();
        }
    });
}

/// What the encoder has been given and has given back.
#[derive(Default)]
struct Work {
    /// Pictures not yet converted, by time. Each keeps its buffer from being filled again.
    pending: Vec<(u64, Arc<()>)>,
    given: u64,
    encoded: u64,
    last_answer: Option<Instant>,
}

pub struct Pipeline {
    pipeline: gst::Pipeline,
    source: gst_app::AppSrc,
    pub gate: Arc<Mutex<Gate>>,
    work: Arc<Mutex<Work>>,
    /// Time of the last picture given, in nanoseconds of the pipeline.
    last: Option<u64>,
}

pub struct Counts {
    pub given: u64,
    pub encoded: u64,
}

impl Pipeline {
    pub fn start(
        candidate: &Candidate,
        fit: &Fit,
        fps: u32,
        slots: &Slots,
        job: &Job,
        file: &Path,
        bell: &Bell,
    ) -> Result<Pipeline> {
        let sound =
            Sound::new(job.microphone.as_deref(), job.system_sound).context("no AAC encoder")?;
        // Written in pieces of a second, each complete in itself, so that a crash loses only the last one.
        let description = format!(
            "appsrc name=source is-live=true format=time max-buffers=0 max-bytes=0 block=false ! {} \
             ! queue max-size-buffers=0 max-size-bytes=0 max-size-time=10000000000 ! mux. \
             mp4mux name=mux fragment-duration=1000 \
             ! filesink name=file buffer-mode=unbuffered sync=false async=false{}",
            candidate.describe(fit, matches!(job.target, Target::Window(_))),
            sound.description
        );
        let pipeline = gst::parse::launch(&description)?
            .downcast::<gst::Pipeline>()
            .map_err(|_| anyhow!("not a pipeline"))?;
        candidate.set_up(&pipeline, fit, fps);
        sound.set_up(&pipeline);
        let element = |name: &str| pipeline.by_name(name).with_context(|| format!("no {name}"));
        element("file")?.set_property("location", file);
        let source = element("source")?
            .downcast::<gst_app::AppSrc>()
            .map_err(|_| anyhow!("not an appsrc"))?;
        source.set_caps(Some(&slots.caps));
        // The compositor times pictures with the same clock.
        pipeline.use_clock(Some(&gst::SystemClock::obtain()));

        let gate = Arc::new(Mutex::new(Gate::default()));
        let work = Arc::new(Mutex::new(Work::default()));
        let converted = element("converted")?.static_pad("src").context("no pad")?;
        converted.add_probe(gst::PadProbeType::BUFFER, {
            let (work, bell) = (work.clone(), bell.clone());
            move |pad, info| {
                if let Some(buffer) = info.buffer()
                    && let Some((_, at)) = running_time(pad, buffer)
                {
                    finish_drawing(buffer);
                    work.lock().unwrap().pending.retain(|(time, _)| *time > at);
                    bell.ring();
                }
                gst::PadProbeReturn::Ok
            }
        });
        let encoded = element("encoder")?.static_pad("src").context("no pad")?;
        encoded.add_probe(gst::PadProbeType::BUFFER, {
            let (gate, work, bell) = (gate.clone(), work.clone(), bell.clone());
            move |pad, info| {
                let Some(buffer) = info.buffer_mut() else {
                    return gst::PadProbeReturn::Ok;
                };
                let Some((segment, at)) = running_time(pad, buffer) else {
                    return gst::PadProbeReturn::Drop;
                };
                {
                    let mut work = work.lock().unwrap();
                    work.encoded += 1;
                    work.last_answer = Some(Instant::now());
                }
                bell.ring();
                let key = !buffer.flags().contains(gst::BufferFlags::DELTA_UNIT);
                match gate.lock().unwrap().picture(at, key) {
                    Some(time) => {
                        let time =
                            segment.position_from_running_time(gst::ClockTime::from_nseconds(time));
                        let buffer = buffer.make_mut();
                        buffer.set_pts(time);
                        buffer.set_dts(time);
                        buffer.set_duration(gst::ClockTime::NONE);
                        gst::PadProbeReturn::Ok
                    }
                    None => gst::PadProbeReturn::Drop,
                }
            }
        });
        if let Some(heard) = pipeline.by_name("heard") {
            let pad = heard.static_pad("src").context("no pad")?;
            pad.add_probe(gst::PadProbeType::BUFFER, {
                let (gate, delay) = (gate.clone(), sound.delay);
                move |pad, info| {
                    let Some(buffer) = info.buffer_mut() else {
                        return gst::PadProbeReturn::Ok;
                    };
                    let Some((segment, at)) = running_time(pad, buffer) else {
                        return gst::PadProbeReturn::Drop;
                    };
                    let length = buffer.duration().map_or(0, |d| d.nseconds());
                    match gate.lock().unwrap().sound(at.saturating_sub(delay), length) {
                        Some(time) => {
                            let time = gst::ClockTime::from_nseconds(time);
                            buffer
                                .make_mut()
                                .set_pts(segment.position_from_running_time(time));
                            gst::PadProbeReturn::Ok
                        }
                        None => gst::PadProbeReturn::Drop,
                    }
                }
            });
        }
        let pipeline = Pipeline {
            pipeline,
            source,
            gate,
            work,
            last: None,
        };
        pipeline.pipeline.set_state(gst::State::Playing)?;
        Ok(pipeline)
    }

    /// The pipeline's time for a moment of the monotonic clock.
    fn time(&self, monotonic: u64) -> Option<u64> {
        monotonic.checked_sub(self.pipeline.base_time()?.nseconds())
    }

    /// Gives a picture to the encoder. One that is not newer than the last is left out.
    pub fn give(
        &mut self,
        slot: &Slot,
        shown: u64,
        crop: Option<crate::fit::Area>,
    ) -> Result<bool> {
        let Some(at) = self.time(shown) else {
            return Ok(false);
        };
        if self.last.is_some_and(|last| at <= last) {
            return Ok(false);
        }
        self.last = Some(at);
        let picture = slot.picture(gst::ClockTime::from_nseconds(at), crop)?;
        {
            let mut work = self.work.lock().unwrap();
            work.pending.push((at, slot.hold()));
            work.given += 1;
        }
        self.source
            .push_buffer(picture)
            .map_err(|e| anyhow!("the pipeline took no picture: {e:?}"))?;
        Ok(true)
    }

    /// Encodes one picture many times over and returns the seconds each took. The gate is shut meanwhile.
    pub fn measure(&mut self, slot: &Slot, crop: Option<crate::fit::Area>) -> Result<f64> {
        // A graphics card that was idle takes a while to get up to speed.
        const WARM: u64 = 20;
        const PICTURES: u64 = 36;
        const LONGEST: Duration = Duration::from_millis(2500);
        let begun = Instant::now();
        let first = crate::monotonic();
        for i in 0..PICTURES {
            self.give(slot, first + i * 1_000, crop)?;
        }
        let mut warm = None;
        loop {
            self.trouble()?;
            let encoded = self.work.lock().unwrap().encoded;
            if encoded >= WARM && warm.is_none() {
                warm = Some((Instant::now(), encoded));
            }
            if encoded >= PICTURES {
                let (since, from) = warm.expect("more than the warm ones");
                return Ok(since.elapsed().as_secs_f64() / (encoded - from).max(1) as f64);
            }
            if begun.elapsed() > LONGEST {
                bail!("only {encoded} pictures encoded in {LONGEST:?}");
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// The source changed its size.
    pub fn refit(&self, candidate: &Candidate, fit: &Fit, slots: &Slots) {
        candidate.refit(&self.pipeline, fit);
        self.source.set_caps(Some(&slots.caps));
    }

    /// Lets pictures and sound into the file from the next picture on.
    pub fn open(&self) {
        self.gate.lock().unwrap().open();
        if let Some(encoder) = self.pipeline.by_name("encoder") {
            let ask = gst_video::UpstreamForceKeyUnitEvent::builder()
                .all_headers(true)
                .build();
            encoder.send_event(ask);
        }
    }

    pub fn shut(&self) {
        self.gate.lock().unwrap().shut();
    }

    /// An error if the pipeline has reported one or the encoder has stopped answering.
    pub fn trouble(&self) -> Result<()> {
        let bus = self.pipeline.bus().context("no bus")?;
        while let Some(message) = bus.pop_filtered(&[gst::MessageType::Error]) {
            if let gst::MessageView::Error(e) = message.view() {
                let from = message.src().map(|s| s.name().to_string());
                bail!("{}: {}", from.unwrap_or_default(), e.error());
            }
        }
        Ok(())
    }

    /// How long the encoder has owed an answer.
    pub fn silent_for(&self) -> Duration {
        let work = self.work.lock().unwrap();
        match work.last_answer {
            Some(at) if work.given > work.encoded + 2 => at.elapsed(),
            _ => Duration::ZERO,
        }
    }

    pub fn counts(&self) -> Counts {
        let work = self.work.lock().unwrap();
        Counts {
            given: work.given,
            encoded: work.encoded,
        }
    }

    /// Finishes the file.
    pub fn finish(self) -> Result<()> {
        self.pipeline.send_event(gst::event::Eos::new());
        let bus = self.pipeline.bus().context("no bus")?;
        let wanted = [gst::MessageType::Eos, gst::MessageType::Error];
        match bus.timed_pop_filtered(gst::ClockTime::from_seconds(30), &wanted) {
            Some(m) => match m.view() {
                gst::MessageView::Error(e) => bail!("finishing: {}", e.error()),
                _ => Ok(()),
            },
            None => bail!("finishing took too long"),
        }
    }
}

impl Drop for Pipeline {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

/// Turns a file written in pieces into an ordinary one, which every program can seek in and edit. The streams are
/// copied as they are. Until the new file is whole the old one stays.
pub fn tidy(file: &Path) -> Result<()> {
    let name = file.file_name().context("no file name")?.to_string_lossy();
    let new = file.with_file_name(format!(".{name}.part"));
    let outcome = copy_streams(file, &new)
        .and_then(|()| std::fs::File::open(&new)?.sync_all().context("sync"))
        .and_then(|()| std::fs::rename(&new, file).context("rename"));
    if outcome.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    outcome
}

fn copy_streams(from: &Path, to: &Path) -> Result<()> {
    let pipeline = gst::Pipeline::new();
    let make = |kind: &str| {
        gst::ElementFactory::make(kind)
            .build()
            .context("missing element")
    };
    let (source, demux, mux, sink) = (
        make("filesrc")?,
        make("qtdemux")?,
        make("mp4mux")?,
        make("filesink")?,
    );
    source.set_property("location", from);
    sink.set_property("location", to);
    sink.set_property("sync", false);
    // A start that differs by less than a picture would otherwise cost the first picture, and with it two seconds.
    mux.set_property("start-gap-threshold", 50_000_000u64);
    pipeline.add_many([&source, &demux, &mux, &sink])?;
    source.link(&demux)?;
    mux.link(&sink)?;
    demux.connect_pad_added({
        let (pipeline, mux) = (pipeline.downgrade(), mux.downgrade());
        move |demux, pad| {
            let (Some(pipeline), Some(mux)) = (pipeline.upgrade(), mux.upgrade()) else {
                return;
            };
            let parser = match pad.name().as_str() {
                n if n.starts_with("audio") => "aacparse",
                _ if pad
                    .current_caps()
                    .is_some_and(|c| c.to_string().starts_with("video/x-h265")) =>
                {
                    "h265parse"
                }
                _ => "h264parse",
            };
            let linked = (|| -> Result<()> {
                let parser = gst::ElementFactory::make(parser).build()?;
                let queue = gst::ElementFactory::make("queue")
                    .property("max-size-buffers", 0u32)
                    .property("max-size-bytes", 0u32)
                    .property("max-size-time", 5_000_000_000u64)
                    .build()?;
                pipeline.add_many([&parser, &queue])?;
                gst::Element::link_many([&parser, &queue, &mux])?;
                pad.link(&parser.static_pad("sink").context("no pad")?)?;
                parser.sync_state_with_parent()?;
                queue.sync_state_with_parent()?;
                Ok(())
            })();
            if let Err(e) = linked {
                gst::element_error!(demux, gst::StreamError::Failed, ["{e:#}"]);
            }
        }
    });
    let outcome = (|| -> Result<()> {
        pipeline.set_state(gst::State::Playing)?;
        let wanted = [gst::MessageType::Eos, gst::MessageType::Error];
        match pipeline
            .bus()
            .context("no bus")?
            .timed_pop_filtered(gst::ClockTime::from_seconds(120), &wanted)
        {
            Some(m) => match m.view() {
                gst::MessageView::Error(e) => bail!("{} {:?}", e.error(), e.debug()),
                _ => Ok(()),
            },
            None => bail!("took too long"),
        }
    })();
    let _ = pipeline.set_state(gst::State::Null);
    outcome
}
