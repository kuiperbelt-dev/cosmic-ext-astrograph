//! An animated picture out of a part of a recording.

use std::io::{BufWriter, Write};
use std::path::Path;

use anyhow::{Context, Result};
use gstreamer as gst;
use gstreamer::prelude::*;

use crate::cut::{Part, Running, Tracks, in_stream, launch};
use crate::encoders::decoder;

/// A change of color smaller than this, of 255, is noise of the video and is not painted.
const NOISE: u8 = 10;
/// A painted color further than this from the real one is painted again.
const ASTRAY: u8 = 40;
const SECOND: u64 = 1_000_000_000;

/// Writes `part` of a recording as a picture that repeats for ever. `tell` hears how far it is, from 0 to 1.
pub fn write(
    from: &Path,
    to: &Path,
    part: Part,
    width: u32,
    fps: u32,
    tell: &dyn Fn(f64),
) -> Result<()> {
    gst::init()?;
    let out = BufWriter::new(std::fs::File::create(to)?);
    let length = (part.to - part.from) as f64;
    let out = paint(from, out, part, width, fps, &mut |time, _| {
        tell(((time - part.from) as f64 / length).min(1.0));
    })?;
    let file = out.into_inner().map_err(|e| e.into_error())?;
    file.sync_all().context("sync")
}

/// About how many bytes [`write`] would take: a long part is judged by a few short pieces of it.
pub fn size(from: &Path, part: Part, width: u32, fps: u32) -> Result<u64> {
    gst::init()?;
    const PIECES: u64 = 6;
    let length = part.to - part.from;
    let pieces: Vec<Part> = if length <= PIECES * SECOND {
        vec![part]
    } else {
        (0..PIECES)
            .map(|i| {
                let from = part.from + (length - SECOND) * i / (PIECES - 1);
                Part {
                    from,
                    to: from + SECOND,
                }
            })
            .collect()
    };
    let weigh = |piece: Part| -> Result<(u64, u64)> {
        let mut start = None;
        let all = paint(from, Count(0), piece, width, fps, &mut |_, out: &Count| {
            start.get_or_insert(out.0);
        })?;
        let start = start.unwrap_or(all.0);
        Ok((start, all.0 - start))
    };
    let seen: u64 = pieces.iter().map(|p| p.to - p.from).sum();
    let mut weights = Vec::new();
    // Each one takes the memory of a decoder.
    for some in pieces.chunks(3) {
        weights.extend(std::thread::scope(|scope| {
            let running: Vec<_> = some.iter().map(|p| scope.spawn(|| weigh(*p))).collect();
            let weights = running.into_iter().map(|t| match t.join() {
                Ok(weight) => weight,
                Err(_) => anyhow::bail!("a thread stopped"),
            });
            weights.collect::<Result<Vec<_>>>()
        })?);
    }
    let first = weights.iter().map(|(first, _)| *first).max().unwrap_or(0);
    let rest: u64 = weights.iter().map(|(_, rest)| rest).sum();
    Ok(first + (rest as f64 * length as f64 / seen as f64) as u64)
}

/// Counts what is written and forgets it.
struct Count(u64);

impl Write for Count {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 += bytes.len() as u64;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The picture on show, painted when it is known how long it stays.
struct Waiting {
    frame: gif::Frame<'static>,
    since: u64,
}

fn paint<W: Write>(
    from: &Path,
    out: W,
    part: Part,
    width: u32,
    fps: u32,
    after: &mut dyn FnMut(u64, &W),
) -> Result<W> {
    let tracks = Tracks::of(from)?;
    let (w, h) = tracks.size()?;
    let width = width.min(w).max(2);
    let height = (u64::from(h) * u64::from(width) / u64::from(w)).max(2) as u32;
    let running = open(from, &tracks, width, height, part)?;
    let sink = running.sink()?;

    let mut encoder = gif::Encoder::new(out, width as u16, height as u16, &[])?;
    encoder.set_repeat(gif::Repeat::Infinite)?;
    let mut shown = Shown::new(width, height)?;
    let mut waiting: Option<Waiting> = None;
    // Hundredths of a second from the start, which is what the format counts in.
    let hundredths = |tick: u64| (tick * 100 + u64::from(fps) / 2) / u64::from(fps);
    let ticks = ((part.to - part.from) * u64::from(fps))
        .div_ceil(SECOND)
        .max(1);
    let mut next = 0;
    while let Some(sample) = sink.try_pull_sample(gst::ClockTime::from_seconds(60)) {
        let buffer = sample.buffer().context("an empty sample")?;
        let start = buffer.pts().map(|t| in_stream(sample.segment(), t));
        let start = start.map_or(part.from, |t| t.nseconds());
        let end = start + buffer.duration().map_or(1, |d| d.nseconds().max(1));
        // The first moment of the new picture at which this one is on show.
        let tick = (start.saturating_sub(part.from) * u64::from(fps)).div_ceil(SECOND);
        let tick = tick.max(next);
        if tick >= ticks || part.from + tick * SECOND / u64::from(fps) >= end {
            continue;
        }
        next = tick + 1;
        let pixels = buffer.map_readable()?;
        let Some(frame) = shown.change(&pixels)? else {
            continue;
        };
        let since = if waiting.is_none() {
            0
        } else {
            hundredths(tick)
        };
        if let Some(mut old) = waiting.replace(Waiting { frame, since }) {
            old.frame.delay = (since - old.since) as u16;
            encoder.write_frame(&old.frame)?;
            after(start, encoder.get_ref());
        }
    }
    if let Some(e) = running.trouble() {
        return Err(e);
    }
    let mut last = waiting.context("no pictures")?;
    last.frame.delay = (hundredths(ticks) - last.since).clamp(2, 65_535) as u16;
    encoder.write_frame(&last.frame)?;
    after(part.to, encoder.get_ref());
    Ok(encoder.into_inner()?)
}

/// The picture on show.
struct Shown {
    row: usize,
    /// What it stands for. Empty before the first.
    meant: Vec<u8>,
    /// The colors it has, which are at most 256.
    painted: Vec<u8>,
    colors: imagequant::Attributes,
}

impl Shown {
    fn new(width: u32, height: u32) -> Result<Shown> {
        let mut colors = imagequant::new();
        colors.set_speed(8)?;
        Ok(Shown {
            row: width as usize * 4,
            meant: Vec::new(),
            painted: vec![0; (width * height * 4) as usize],
            colors,
        })
    }

    /// Whether the pixel at `at` has to be painted to show `now`.
    fn stale(&self, now: &[u8], at: usize) -> bool {
        let far = |old: &[u8], most: u8| (at..at + 3).any(|i| now[i].abs_diff(old[i]) > most);
        self.meant.is_empty() || far(&self.meant, NOISE) || far(&self.painted, ASTRAY)
    }

    /// What has to be painted over the old picture to show `now`, or `None` if nothing differs.
    fn change(&mut self, now: &[u8]) -> Result<Option<gif::Frame<'static>>> {
        let (mut left, mut right, mut top, mut bottom) = (usize::MAX, 0, usize::MAX, 0);
        let stale: Vec<bool> = (0..now.len())
            .step_by(4)
            .map(|at| self.stale(now, at))
            .collect();
        for (y, row) in stale.chunks_exact(self.row / 4).enumerate() {
            let Some(start) = row.iter().position(|s| *s) else {
                continue;
            };
            left = left.min(start);
            right = right.max(row.iter().rposition(|s| *s).unwrap_or(start));
            top = top.min(y);
            bottom = y;
        }
        if top == usize::MAX {
            return Ok(None);
        }
        if self.meant.is_empty() {
            self.meant = vec![0; now.len()];
        }
        let (w, h) = (right - left + 1, bottom - top + 1);
        let places: Vec<usize> = (top..=bottom)
            .flat_map(|y| (left..=right).map(move |x| (y, x)))
            .map(|(y, x)| y * self.row + x * 4)
            .collect();
        let pixels: Vec<imagequant::RGBA> = places
            .iter()
            .map(|at| match stale[at / 4] {
                true => imagequant::RGBA::new(now[*at], now[at + 1], now[at + 2], 255),
                false => imagequant::RGBA::new(0, 0, 0, 0),
            })
            .collect();
        let mut image = self.colors.new_image(pixels, w, h, 0.0)?;
        let mut palette = self.colors.quantize(&mut image)?;
        palette.set_dithering_level(0.4)?;
        let (palette, indexes) = palette.remapped(&mut image)?;
        for (at, index) in places.iter().zip(&indexes) {
            if stale[at / 4] {
                let c = palette[usize::from(*index)];
                self.painted[*at..at + 3].copy_from_slice(&[c.r, c.g, c.b]);
                self.meant[*at..at + 3].copy_from_slice(&now[*at..at + 3]);
            }
        }
        Ok(Some(gif::Frame {
            left: left as u16,
            top: top as u16,
            width: w as u16,
            height: h as u16,
            dispose: gif::DisposalMethod::Keep,
            transparent: palette.iter().position(|c| c.a == 0).map(|i| i as u8),
            palette: Some(palette.iter().flat_map(|c| [c.r, c.g, c.b]).collect()),
            buffer: indexes.into(),
            ..gif::Frame::default()
        }))
    }
}

/// Delivers the pictures of `part` in this size, one after the other.
fn open(from: &Path, tracks: &Tracks, width: u32, height: u32, part: Part) -> Result<Running> {
    let running = launch(
        &format!(
            "filesrc name=file ! qtdemux name=demux demux.video_0 ! {} \
             ! videoconvertscale method=bilinear2 n-threads=4 \
             ! video/x-raw,format=RGBA,width={width},height={height},pixel-aspect-ratio=1/1 \
             ! appsink name=out sync=false max-buffers=4",
            decoder(&tracks.media())
        ),
        Some(from),
    )?;
    running.0.set_state(gst::State::Paused)?;
    running.settle()?;
    running.seek(gst::SeekFlags::ACCURATE, part.from, Some(part.to))?;
    running.0.set_state(gst::State::Playing)?;
    Ok(running)
}
