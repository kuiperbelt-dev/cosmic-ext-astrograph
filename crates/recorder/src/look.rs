//! Shows a file to the trim window: single pictures at any time, or playing, with sound.

use std::io::{BufRead, Write};
use std::path::Path;
use std::sync::mpsc::{self, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result};
use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as app;
use record_link::{Look, Seen, line, read};

use crate::cut::{Running, Tracks, in_stream, launch};
use crate::encoders::decoder;

/// When each compressed picture since the last seek appears, and when the next one does. A decoder moves the time of the
/// picture a seek lands in to the time asked for.
type Times = Arc<Mutex<Vec<(u64, u64)>>>;

pub fn run(file: &Path, sound: bool) -> Result<()> {
    gst::init()?;
    let mut opened = false;
    let mut outcome = show(file, sound, &mut opened);
    if let Err(e) = &outcome
        && sound
        && !opened
    {
        cosmic_ext_log::debug!("look-silent", "shown without sound: {e:#}");
        outcome = show(file, false, &mut opened);
    }
    if outcome.is_err() {
        say(&Seen::Failed, &[]);
    }
    outcome
}

/// `false` when nobody listens any more.
fn say(what: &Seen, pixels: &[u8]) -> bool {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{}", line(what))
        .and_then(|()| out.write_all(pixels))
        .and_then(|()| out.flush())
        .is_ok()
}

/// With `until` it is the last picture and stays on show to that time.
fn picture(
    sample: &gst::Sample,
    asked: Option<u64>,
    times: &Times,
    until: Option<u64>,
) -> Option<bool> {
    let s = sample.caps()?.structure(0)?;
    let (width, height) = (s.get::<i32>("width").ok()?, s.get::<i32>("height").ok()?);
    let buffer = sample.buffer()?;
    let at = in_stream(sample.segment(), buffer.pts()?).nseconds();
    let end = at + buffer.duration().map_or(1, |d| d.nseconds().max(1));
    let (from, to) = times
        .lock()
        .unwrap()
        .iter()
        .copied()
        .filter(|(from, _)| *from <= at)
        .max()
        .unwrap_or((at, end));
    let seen = Seen::Picture {
        asked,
        from,
        to: until.unwrap_or(to),
        width: width as u32,
        height: height as u32,
    };
    Some(say(&seen, &buffer.map_readable().ok()?))
}

fn show(file: &Path, sound: bool, opened: &mut bool) -> Result<()> {
    let tracks = Tracks::of(file)?;
    let (width, height) = tracks.size()?;
    let heard = if sound && tracks.sound {
        " demux.audio_0 ! queue ! aacparse ! avdec_aac ! audioconvert ! audioresample ! pulsesink name=speaker client-name=Astrograph"
    } else {
        ""
    };
    let words = format!(
        "filesrc name=file ! qtdemux name=demux demux.video_0 ! {} name=decoder \
             ! queue max-size-buffers=3 ! videorate drop-only=true max-rate=30 skip-to-first=true \
             ! videoconvertscale method=bilinear2 n-threads=4 ! capsfilter name=size \
             ! appsink name=out max-buffers=1 drop=true{heard}",
        decoder(&tracks.media())
    );
    let running = launch(&words, Some(file))?;
    let times: Times = Times::default();
    let pad = running
        .by_name("decoder")
        .and_then(|d| d.static_pad("sink"));
    pad.context("no decoder")?.add_probe(
        gst::PadProbeType::BUFFER
            | gst::PadProbeType::EVENT_DOWNSTREAM
            | gst::PadProbeType::EVENT_FLUSH,
        {
            let times = times.clone();
            let segment = Mutex::new(None);
            move |_, info| {
                let (mut times, mut segment) = (times.lock().unwrap(), segment.lock().unwrap());
                match info.event().map(|e| e.view()) {
                    Some(gst::EventView::Segment(e)) => *segment = Some(e.segment().clone()),
                    Some(gst::EventView::FlushStop(_)) => times.clear(),
                    _ => {}
                }
                if let Some((at, length)) = info.buffer().and_then(|b| b.pts().zip(b.duration())) {
                    // While playing only the last few matter.
                    if times.len() > 4000 {
                        times.drain(..2000);
                    }
                    let at = in_stream(segment.as_ref(), at).nseconds();
                    times.push((at, at + length.nseconds()));
                }
                gst::PadProbeReturn::Ok
            }
        },
    );
    let size = running.by_name("size").context("no size")?;
    let fit = |most: (u32, u32)| {
        let by = (f64::from(most.0) / f64::from(width))
            .min(f64::from(most.1) / f64::from(height))
            .min(1.0);
        let to = |side: u32| ((f64::from(side) * by).round() as i32).max(2);
        let caps = gst::Caps::builder("video/x-raw")
            .field("format", "RGBA")
            .field("width", to(width))
            .field("height", to(height))
            .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
            .build();
        size.set_property("caps", caps);
    };
    fit((640, 360));
    let sink = running.sink()?;
    sink.set_callbacks(
        app::AppSinkCallbacks::builder()
            .new_sample({
                let times = times.clone();
                move |sink| {
                    let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                    match picture(&sample, None, &times, None) {
                        Some(false) => Err(gst::FlowError::Eos),
                        _ => Ok(gst::FlowSuccess::Ok),
                    }
                }
            })
            .build(),
    );
    running.0.set_state(gst::State::Paused)?;
    running.settle()?;
    let length = running.0.query_duration::<gst::ClockTime>();
    let length = length.context("no length")?.nseconds();
    say(
        &Seen::Open {
            width,
            height,
            length,
        },
        &[],
    );
    *opened = true;
    serve(&running, &sink, &times, &fit, length)
}

fn serve(
    running: &Running,
    sink: &app::AppSink,
    times: &Times,
    fit: &dyn Fn((u32, u32)),
    length: u64,
) -> Result<()> {
    let (send, looks) = mpsc::channel();
    std::thread::spawn(move || {
        for text in std::io::stdin().lock().lines().map_while(Result::ok) {
            if let Some(look) = read::<Look>(&text)
                && send.send(look).is_err()
            {
                return;
            }
        }
    });
    let mut wanted: std::collections::VecDeque<u64> = Default::default();
    let mut playing = false;
    loop {
        // Everything already asked for is read first: while a handle is dragged, only the newest place counts.
        loop {
            let look = if wanted.is_empty() && !playing {
                looks.recv().map_err(|_| TryRecvError::Disconnected)
            } else {
                looks.try_recv()
            };
            match look {
                Ok(Look::Size(w, h)) => fit((w, h)),
                Ok(Look::At(list)) => wanted = list.into(),
                Ok(Look::Play { from, to }) => {
                    wanted.clear();
                    running.seek(gst::SeekFlags::ACCURATE, from, Some(to))?;
                    running.0.set_state(gst::State::Playing)?;
                    playing = true;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        }
        if let Some(at) = wanted.pop_front() {
            if playing {
                running.0.set_state(gst::State::Paused)?;
                playing = false;
            }
            let shown = |time: u64| -> Result<Option<gst::Sample>> {
                running.seek(gst::SeekFlags::ACCURATE, time, None)?;
                Ok(sink.try_pull_preroll(gst::ClockTime::from_seconds(20)))
            };
            let time = at.min(length.saturating_sub(1));
            let (mut sample, mut until) = (shown(time)?, None);
            // The sound can be longer than the pictures: then it is the last one.
            let mut back = 10_000_000;
            while sample.is_none() && back / 2 < time {
                until = Some(length);
                times.lock().unwrap().clear();
                sample = shown(time.saturating_sub(back))?;
                back *= 2;
            }
            if until.is_some() {
                let last = times.lock().unwrap().iter().map(|(from, _)| *from).max();
                if let Some(last) = last {
                    sample = shown(last)?.or(sample);
                }
            }
            if let Some(false) = sample.and_then(|s| picture(&s, Some(at), times, until)) {
                return Ok(());
            }
        } else if playing {
            let bus = running.0.bus().context("no bus")?;
            let kinds = [gst::MessageType::Eos, gst::MessageType::Error];
            if let Some(m) = bus.timed_pop_filtered(gst::ClockTime::from_mseconds(15), &kinds) {
                if let gst::MessageView::Error(e) = m.view() {
                    anyhow::bail!("{}", crate::pipeline::said(&e.error()));
                }
                playing = false;
                running.0.set_state(gst::State::Paused)?;
                say(&Seen::Ended, &[]);
            }
        } else {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}
