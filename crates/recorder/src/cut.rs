//! Cuts a finished recording to a part of it, exact to the picture.
//!
//! A stream can only be entered at a key picture, and those are up to two minutes apart. So the pictures from the cut to
//! the next key picture are encoded again, with the settings the recording was made with, and the rest is copied as it
//! is. That needs an encoder that writes the same header; without one all that is kept is encoded again. Nothing from
//! outside the kept part stays in the file.

use std::collections::VecDeque;
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as app;
use record_link::Codec;

use crate::again::{AV1, H265};
use crate::encoders::{self, decoder};
use crate::pipeline::said;

/// The rates a recording can have been made with; the header can depend on them.
const RATES: [u32; 2] = [60, 30];
const PATIENCE: gst::ClockTime = gst::ClockTime::from_seconds(600);

/// The part of a file that is kept, in nanoseconds.
#[derive(Clone, Copy, Debug)]
pub struct Part {
    pub from: u64,
    pub to: u64,
}

impl Part {
    /// When something shown from `start` to `end` is shown in the new file, or `None` if it is cut off.
    fn place(&self, start: u64, end: u64) -> Option<(u64, u64)> {
        let (start, end) = (start.max(self.from), end.min(self.to));
        (start < end).then(|| (start - self.from, end - self.from))
    }
}

/// What a file holds.
pub struct Tracks {
    pub video: gst::Caps,
    pub sound: bool,
    /// In nanoseconds, if the file says so.
    pub length: Option<u64>,
}

impl Tracks {
    pub fn of(file: &Path) -> Result<Tracks> {
        let pipeline = launch("filesrc name=file ! qtdemux name=demux", Some(file))?;
        let demux = pipeline.by_name("demux").context("no demuxer")?;
        let (found, pads) = std::sync::mpsc::channel();
        let done = found.clone();
        demux.connect_pad_added(move |_, pad| {
            let _ = found.send(pad.current_caps());
        });
        demux.connect_no_more_pads(move |_| {
            let _ = done.send(None);
        });
        pipeline.0.set_state(gst::State::Paused)?;
        let mut tracks: Vec<gst::Caps> = Vec::new();
        let until = Instant::now() + Duration::from_secs(20);
        loop {
            match pads.recv_timeout(Duration::from_millis(50)) {
                Ok(Some(caps)) => tracks.push(caps),
                Ok(None) => break,
                Err(_) => {
                    if let Some(e) = pipeline.trouble() {
                        return Err(e);
                    }
                    if Instant::now() > until {
                        bail!("the file cannot be read");
                    }
                }
            }
        }
        let is =
            |c: &gst::Caps, kind: &str| c.structure(0).is_some_and(|s| s.name().starts_with(kind));
        let pads = demux.src_pads();
        let length = pads
            .iter()
            .filter_map(|p| p.query_duration::<gst::ClockTime>())
            .max();
        Ok(Tracks {
            length: length.map(|l| l.nseconds()),
            video: tracks
                .iter()
                .find(|c| is(c, "video/"))
                .cloned()
                .context("no pictures")?,
            sound: tracks.iter().any(|c| is(c, "audio/")),
        })
    }

    pub fn media(&self) -> String {
        let name = self.video.structure(0).map(|s| s.name().to_string());
        name.unwrap_or_default()
    }

    pub fn size(&self) -> Result<(u32, u32)> {
        let s = self.video.structure(0).context("no size")?;
        Ok((
            s.get::<i32>("width")? as u32,
            s.get::<i32>("height")? as u32,
        ))
    }
}

/// A pipeline that ends with the value.
pub struct Running(pub gst::Pipeline);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.set_state(gst::State::Null);
    }
}

impl Running {
    pub fn by_name(&self, name: &str) -> Option<gst::Element> {
        self.0.by_name(name)
    }

    fn source(&self, name: &str) -> Result<app::AppSrc> {
        let found = self.by_name(name).and_then(|e| e.downcast().ok());
        found.context("no source")
    }

    pub fn sink(&self) -> Result<app::AppSink> {
        let found = self.by_name("out").and_then(|e| e.downcast().ok());
        found.context("no sink")
    }

    /// The error that stopped it.
    pub fn trouble(&self) -> Option<anyhow::Error> {
        let message = self.0.bus()?.pop_filtered(&[gst::MessageType::Error])?;
        match message.view() {
            gst::MessageView::Error(e) => Some(anyhow!("{}", said(&e.error()))),
            _ => None,
        }
    }

    /// Seeks and waits until the first picture is there.
    pub fn seek(&self, flags: gst::SeekFlags, from: u64, to: Option<u64>) -> Result<()> {
        self.0.seek(
            1.0,
            flags | gst::SeekFlags::FLUSH,
            gst::SeekType::Set,
            gst::ClockTime::from_nseconds(from),
            // Without an end this clears the one of an earlier seek.
            gst::SeekType::Set,
            to.map(gst::ClockTime::from_nseconds),
        )?;
        self.settle()
    }

    /// Waits for a change of state or place to be through.
    pub fn settle(&self) -> Result<()> {
        match self.0.state(gst::ClockTime::from_seconds(60)).0 {
            Ok(gst::StateChangeSuccess::Async) => bail!("took too long"),
            Ok(_) => Ok(()),
            Err(e) => Err(self.trouble().unwrap_or(e.into())),
        }
    }
}

/// A pipeline of `words`, whose `file` element reads or writes `file`.
pub fn launch(words: &str, file: Option<&Path>) -> Result<Running> {
    let pipeline = gst::parse::launch(words)?
        .downcast::<gst::Pipeline>()
        .map_err(|_| anyhow!("not a pipeline"))?;
    if let (Some(element), Some(file)) = (pipeline.by_name("file"), file) {
        element.set_property("location", file);
    }
    Ok(Running(pipeline))
}

/// Reads one stream of a file as it is, from the key picture before a time on.
struct Reader {
    running: Running,
    sink: app::AppSink,
    /// The last one and everything up to the next key picture.
    ahead: VecDeque<gst::Buffer>,
}

impl Reader {
    fn open(file: &Path, track: &str, from: u64) -> Result<Reader> {
        let running = launch(
            &format!(
                "filesrc name=file ! qtdemux name=demux demux.{track} \
                 ! appsink name=out sync=false max-buffers=30"
            ),
            Some(file),
        )?;
        running.0.set_state(gst::State::Paused)?;
        running.settle()?;
        running.seek(
            gst::SeekFlags::KEY_UNIT | gst::SeekFlags::SNAP_BEFORE,
            from,
            None,
        )?;
        running.0.set_state(gst::State::Playing)?;
        let sink = running.sink()?;
        Ok(Reader {
            running,
            sink,
            ahead: VecDeque::new(),
        })
    }

    /// The next piece of the stream, with the times of the file.
    fn next(&mut self) -> Result<Option<gst::Buffer>> {
        if let Some(b) = self.ahead.pop_front() {
            return Ok(Some(b));
        }
        let Some(sample) = self.sink.try_pull_sample(PATIENCE) else {
            return match self.running.trouble() {
                Some(e) => Err(e),
                None if self.sink.is_eos() => Ok(None),
                None => bail!("reading took too long"),
            };
        };
        Ok(Some(timed(&sample)?))
    }
}

/// `time` counted from the start of the stream. Some encoders, and files with pictures out of order, count from
/// elsewhere.
pub fn in_stream(segment: Option<&gst::Segment>, time: gst::ClockTime) -> gst::ClockTime {
    segment
        .and_then(|s| s.downcast_ref::<gst::ClockTime>())
        .and_then(|s| s.to_stream_time(time))
        .unwrap_or(time)
}

/// What is in `sample`, with its time in the stream.
fn timed(sample: &gst::Sample) -> Result<gst::Buffer> {
    let mut buffer = sample.buffer_owned().context("an empty sample")?;
    let time = buffer.pts().map(|t| in_stream(sample.segment(), t));
    buffer.make_mut().set_pts(time);
    // Not on the same scale, and worked out anew where pictures are out of order.
    buffer.make_mut().set_dts(gst::ClockTime::NONE);
    Ok(buffer)
}

fn key(buffer: &gst::Buffer) -> bool {
    !buffer.flags().contains(gst::BufferFlags::DELTA_UNIT)
}

/// When a buffer starts and ends, in nanoseconds.
fn span(buffer: &gst::BufferRef) -> (u64, u64) {
    let start = buffer.pts().map_or(0, |t| t.nseconds());
    let length = buffer.duration().map_or(1, |d| d.nseconds().max(1));
    (start, start + length)
}

/// Some encoders leave out how long a picture is shown, and a player then skips the last one. `at` is the buffer's time and
/// `end` the end of the stream.
fn until(buffer: &mut gst::BufferRef, at: gst::ClockTime, end: u64) {
    if buffer.duration().is_none_or(|d| d.is_zero()) {
        let rest = end.saturating_sub(at.nseconds()).max(1);
        buffer.set_duration(gst::ClockTime::from_nseconds(rest));
    }
}

fn stamp(buffer: &mut gst::BufferRef, (start, end): (u64, u64)) {
    buffer.set_pts(gst::ClockTime::from_nseconds(start));
    // None of these streams has its pictures out of order.
    buffer.set_dts(gst::ClockTime::NONE);
    buffer.set_duration(gst::ClockTime::from_nseconds(end - start));
}

/// A chain that encodes what `part` holds again. It is fed through its source from a key picture on, with the times of
/// the old file, and answers with those of the new one.
fn again(media: &str, encoder: &str) -> String {
    format!(
        "appsrc name=pictures format=time block=true max-bytes=8000000 ! {} name=decoder \
         ! videoconvert n-threads=2 ! {encoder}",
        decoder(media)
    )
}

/// Lets only the pictures of `part` through, at their new times.
fn only(running: &Running, part: Part) -> Result<()> {
    let decoder = running.by_name("decoder").context("no decoder")?;
    let pad = decoder.static_pad("src").context("no pad")?;
    pad.add_probe(gst::PadProbeType::BUFFER, move |_, info| {
        let Some(buffer) = info.buffer_mut() else {
            return gst::PadProbeReturn::Ok;
        };
        let (start, end) = span(buffer);
        match part.place(start, end) {
            Some(at) => {
                stamp(buffer.make_mut(), at);
                gst::PadProbeReturn::Ok
            }
            None => gst::PadProbeReturn::Drop,
        }
    });
    Ok(())
}

fn header(caps: &gst::CapsRef) -> Option<Vec<u8>> {
    let data = caps.structure(0)?.get::<gst::Buffer>("codec_data").ok()?;
    Some(data.map_readable().ok()?.to_vec())
}

/// The encoder, in words, that writes what `tracks` already has.
fn same_encoder(tracks: &Tracks) -> Result<Option<String>> {
    let codec = match tracks.media().as_str() {
        "video/x-h264" => Codec::H264,
        "video/x-h265" => Codec::H265,
        _ => return Ok(None),
    };
    let (w, h) = tracks.size()?;
    let wanted = header(&tracks.video);
    if wanted.is_none() {
        return Ok(None);
    }
    let format = tracks.video.structure(0).context("no format")?;
    let format = format.get::<String>("stream-format")?;
    let writes = |words: &str| -> Result<Option<Vec<u8>>> {
        let running = launch(
            &format!(
                "videotestsrc num-buffers=1 pattern=black \
                 ! video/x-raw,width={w},height={h},framerate=60/1,colorimetry=bt709,pixel-aspect-ratio=1/1 \
                 ! videoconvert ! {words} ! {},stream-format={format},alignment=au ! appsink name=out sync=false",
                tracks.media()
            ),
            None,
        )?;
        running.0.set_state(gst::State::Playing)?;
        let sample = running
            .sink()?
            .try_pull_sample(gst::ClockTime::from_seconds(5));
        Ok(sample.and_then(|s| header(s.caps()?)))
    };
    let all: Vec<String> = encoders::all(codec)
        .iter()
        .flat_map(|c| RATES.map(|fps| c.words_from_memory((w, h), fps)))
        .collect();
    Ok(std::thread::scope(|scope| {
        let tried: Vec<_> = all
            .iter()
            .map(|words| scope.spawn(|| writes(words).is_ok_and(|found| found == wanted)))
            .collect();
        let same = tried.into_iter().map(|t| t.join().unwrap_or(false));
        // All are waited for.
        let same: Vec<bool> = same.collect();
        all.iter()
            .zip(same)
            .find(|(_, same)| *same)
            .map(|(words, _)| words.clone())
    }))
}

/// The pictures of `part`, encoded again.
fn encode(
    tracks: &Tracks,
    encoder: &str,
    pictures: &[gst::Buffer],
    part: Part,
) -> Result<Vec<gst::Buffer>> {
    let format = tracks.video.structure(0).context("no format")?;
    let format = format.get::<String>("stream-format")?;
    let media = tracks.media();
    let running = launch(
        &format!(
            "{} ! {media},stream-format={format},alignment=au ! appsink name=out sync=false",
            again(&media, encoder)
        ),
        None,
    )?;
    only(&running, part)?;
    let kept = pictures.iter().filter_map(|b| {
        let (start, end) = span(b);
        part.place(start, end)
    });
    let (wanted, last) = kept.fold((0, 0), |(n, last), (_, end)| (n + 1, end.max(last)));
    let (source, sink) = (running.source("pictures")?, running.sink()?);
    source.set_caps(Some(&tracks.video));
    running.0.set_state(gst::State::Playing)?;
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for b in pictures {
                if source.push_buffer(b.clone()).is_err() {
                    return;
                }
            }
            let _ = source.end_of_stream();
        });
        let mut made = Vec::new();
        while let Some(sample) = sink.try_pull_sample(gst::ClockTime::from_seconds(60)) {
            let same = sample.caps().and_then(header) == header(&tracks.video);
            if !same {
                let _ = running.0.set_state(gst::State::Null);
                bail!("the encoder wrote another header");
            }
            let mut b = timed(&sample)?;
            let time = b.pts().context("no time")?;
            until(b.make_mut(), time, last);
            let at = span(&b);
            stamp(b.make_mut(), at);
            made.push(b);
        }
        // Lets the thread that feeds it go.
        let _ = running.0.set_state(gst::State::Null);
        if made.len() != wanted || !made.first().is_none_or(key) {
            return Err(running
                .trouble()
                .unwrap_or_else(|| anyhow!("{wanted} pictures became {}", made.len())));
        }
        Ok(made)
    })
}

/// How the pictures get into the new file.
enum Way {
    /// Copied; the encoder is for the pictures before the first key picture.
    Copy(Option<String>),
    /// All of them through this encoder.
    Again(String),
}

/// Writes `part` of a recording to a new file. `tell` hears how far it is, from 0 to 1.
pub fn trim(from: &Path, to: &Path, part: Part, tell: &(dyn Fn(f64) + Sync)) -> Result<()> {
    gst::init()?;
    if part.from >= part.to {
        bail!("nothing is kept");
    }
    let tracks = Tracks::of(from)?;
    let media = tracks.media();
    let mut ways = Vec::new();
    if let Some(encoder) = same_encoder(&tracks)? {
        ways.push(Way::Copy(Some(encoder)));
    } else if media == "video/x-av1" && part.from == 0 {
        // A piece of AV1 shows nothing that a later piece has to explain.
        ways.push(Way::Copy(None));
    }
    let size = tracks.size()?;
    let smaller = |words: &str| Way::Again(words.to_owned());
    match media.as_str() {
        "video/x-h264" => {}
        "video/x-h265" => ways.extend(H265.map(smaller)),
        _ => {
            ways.push(smaller(AV1));
            ways.extend(H265.map(smaller));
        }
    }
    let like_a_recording = encoders::all(Codec::H264)
        .into_iter()
        .map(|c| Way::Again(c.words_from_memory(size, RATES[0])));
    ways.extend(like_a_recording);
    let mut last = anyhow!("no encoder is installed");
    for way in ways {
        match write(from, to, part, &tracks, &way, tell) {
            Ok(()) => {
                readable(to, part)?;
                return std::fs::File::open(to)?.sync_all().context("sync");
            }
            // Another encoder does not help a full disk.
            Err(e) if e.is::<Disk>() => return Err(e),
            Err(e) => {
                cosmic_ext_log::warning!("cut-refused", "One way to cut does not work here: {e:#}");
                last = e;
            }
        }
    }
    Err(last)
}

/// The new file could not be written.
#[derive(Debug)]
struct Disk(String);

impl std::fmt::Display for Disk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Disk {}

/// An error unless `file` opens and is about as long as `part`. It may take the place of the original.
fn readable(file: &Path, part: Part) -> Result<()> {
    let length = Tracks::of(file)?.length.context("no length")?;
    if length < (part.to - part.from) / 2 {
        bail!("the new file is too short");
    }
    Ok(())
}

fn write(
    from: &Path,
    to: &Path,
    part: Part,
    tracks: &Tracks,
    way: &Way,
    tell: &(dyn Fn(f64) + Sync),
) -> Result<()> {
    let chain = match way {
        Way::Copy(_) => "appsrc name=pictures format=time block=true max-bytes=8000000".to_owned(),
        Way::Again(encoder) => again(&tracks.media(), encoder),
    };
    let queue = "queue max-size-buffers=0 max-size-bytes=0 max-size-time";
    let mut kept_sound = match tracks.sound {
        true => sound_of(from, part)?,
        false => None,
    };
    let sound = if kept_sound.is_some() {
        format!(
            " appsrc name=sound format=time block=true max-bytes=4000000 ! {queue}=0 ! mux.audio_0"
        )
    } else {
        String::new()
    };
    let running = launch(
        &format!(
            "mp4mux name=mux start-gap-threshold=50000000 ! filesink name=file sync=false \
             {chain} ! {queue}=10000000000 ! mux.video_0{sound}"
        ),
        Some(to),
    )?;
    if matches!(way, Way::Again(_)) {
        only(&running, part)?;
        let mux = running.by_name("mux").and_then(|m| m.static_pad("video_0"));
        let end = part.to - part.from;
        mux.context("no pad")?
            .add_probe(gst::PadProbeType::BUFFER, move |pad, info| {
                let segment = pad.sticky_event::<gst::event::Segment>(0);
                if let Some(buffer) = info.buffer_mut()
                    && let Some(time) = buffer.pts()
                {
                    let time = in_stream(segment.as_ref().map(|s| s.segment()), time);
                    until(buffer.make_mut(), time, end);
                }
                gst::PadProbeReturn::Ok
            });
    }
    let mut pictures = Reader::open(from, "video_0", part.from)?;
    let source = running.source("pictures")?;
    source.set_caps(Some(&tracks.video));
    let length = (part.to - part.from) as f64;
    let done = |time: u64| tell((time.saturating_sub(part.from) as f64 / length).min(1.0));

    std::thread::scope(|scope| -> Result<()> {
        let feed_sound = kept_sound.take().map(|sound| {
            let source = running.source("sound");
            scope.spawn(move || copy_sound(sound, part, source?))
        });
        running.0.set_state(gst::State::Playing)?;
        let feed_pictures = scope.spawn(|| {
            let fed = match way {
                Way::Copy(encoder) => copy_pictures(
                    &mut pictures,
                    &source,
                    tracks,
                    encoder.as_deref(),
                    part,
                    &done,
                ),
                Way::Again(_) => feed(&mut pictures, &source, part, &done),
            };
            // After a fault the file is not finished: the pipeline is taken down instead.
            if fed.is_ok() {
                let _ = source.end_of_stream();
            } else {
                gst::element_error!(
                    source,
                    gst::StreamError::Failed,
                    ["the pictures ended early"]
                );
            }
            fed
        });
        let bus = running.0.bus().context("no bus")?;
        let wanted = [gst::MessageType::Eos, gst::MessageType::Error];
        let ended = match bus.timed_pop_filtered(None, &wanted) {
            Some(m) => match m.view() {
                gst::MessageView::Error(e) => {
                    let said = said(&e.error());
                    Err(match m.src().is_some_and(|s| s.name() == "file") {
                        true => Disk(said).into(),
                        false => anyhow!("{said}"),
                    })
                }
                _ => Ok(()),
            },
            None => Err(anyhow!("no answer")),
        };
        let _ = running.0.set_state(gst::State::Null);
        // What a thread says about a fault is closer to its cause.
        let joined = feed_pictures
            .join()
            .map_err(|_| anyhow!("a thread stopped"));
        let heard = feed_sound.map(|t| t.join().map_err(|_| anyhow!("a thread stopped")));
        if ended.as_ref().is_err_and(|e| e.is::<Disk>()) {
            return ended;
        }
        joined??;
        heard.transpose()?.transpose()?;
        ended
    })
}

/// Gives the stream from the key picture before `part` to its end to an encoder's chain.
fn feed(pictures: &mut Reader, source: &app::AppSrc, part: Part, done: &dyn Fn(u64)) -> Result<()> {
    while let Some(b) = pictures.next()? {
        // Later pictures can still be needed for earlier ones, up to the next key picture.
        if key(&b) && span(&b).0 >= part.to {
            break;
        }
        done(span(&b).0);
        source.push_buffer(b)?;
    }
    Ok(())
}

fn copy_pictures(
    pictures: &mut Reader,
    source: &app::AppSrc,
    tracks: &Tracks,
    encoder: Option<&str>,
    part: Part,
    done: &dyn Fn(u64),
) -> Result<()> {
    let first = pictures.next()?.context("no pictures")?;
    if span(&first).0 < part.from {
        // The pictures from the key picture before the cut to the next one.
        let mut group = vec![first];
        while let Some(b) = pictures.next()? {
            let start = span(&b).0;
            // A key picture before the cut starts over: a seek can land on an earlier one.
            if key(&b) && start <= part.from {
                group.clear();
            } else if key(&b) || start >= part.to {
                pictures.ahead.push_front(b);
                break;
            }
            group.push(b);
        }
        if span(&group[0]).0 == part.from {
            group
                .into_iter()
                .rev()
                .for_each(|b| pictures.ahead.push_front(b));
        } else {
            let encoder = encoder.context("no encoder for the start")?;
            let made = encode(tracks, encoder, &group, part)?;
            cosmic_ext_log::debug!("cut-start", "{} pictures encoded for the start", made.len());
            for b in made {
                source.push_buffer(b)?;
            }
        }
    } else {
        pictures.ahead.push_front(first);
    }
    while let Some(mut b) = pictures.next()? {
        let (start, end) = span(&b);
        let Some(at) = part.place(start, end) else {
            break;
        };
        done(start);
        stamp(b.make_mut(), at);
        source.push_buffer(b)?;
    }
    Ok(())
}

/// The sound of `part`, or `None` if it has none: a track without a single piece makes a file unreadable.
fn sound_of(from: &Path, part: Part) -> Result<Option<Reader>> {
    let mut sound = Reader::open(from, "audio_0", part.from)?;
    while let Some(b) = sound.next()? {
        let middle = middle(&b);
        if middle >= part.to {
            break;
        }
        if middle >= part.from {
            sound.ahead.push_front(b);
            return Ok(Some(sound));
        }
    }
    Ok(None)
}

fn middle(b: &gst::BufferRef) -> u64 {
    let (start, end) = span(b);
    start + (end - start) / 2
}

/// Copies the pieces of sound whose larger half is kept. Each is about a fiftieth of a second.
fn copy_sound(mut sound: Reader, part: Part, source: app::AppSrc) -> Result<()> {
    let outcome = (|| {
        let caps = sound.sink.static_pad("sink").and_then(|p| p.current_caps());
        source.set_caps(caps.as_ref());
        while let Some(mut b) = sound.next()? {
            if middle(&b) >= part.to {
                break;
            }
            let (start, end) = span(&b);
            let at = start.saturating_sub(part.from);
            stamp(b.make_mut(), (at, at + (end - start)));
            source.push_buffer(b)?;
        }
        Ok(())
    })();
    if outcome.is_ok() {
        let _ = source.end_of_stream();
    } else {
        gst::element_error!(source, gst::StreamError::Failed, ["the sound ended early"]);
    }
    outcome
}
