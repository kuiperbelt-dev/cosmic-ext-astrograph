//! Work on a finished file: an ordinary MP4 out of one written in pieces, and a smaller version.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use gstreamer as gst;
use gstreamer::prelude::*;

use crate::encoders::there;
use crate::pipeline::said;

/// Encoding again is given up when nothing has come out for this long.
const STUCK: Duration = Duration::from_secs(600);

/// Turns a file written in pieces into an ordinary one, which every program can seek in and edit. The streams are
/// copied as they are. Until the new file is whole the old one stays.
pub fn tidy(file: &Path) -> Result<()> {
    let name = file.file_name().context("no file name")?.to_string_lossy();
    let new = file.with_file_name(format!(".{name}.part"));
    let outcome = copy_streams(file, &new, None, Some(Duration::from_secs(120)))
        .and_then(|()| std::fs::File::open(&new)?.sync_all().context("sync"))
        .and_then(|()| std::fs::rename(&new, file).context("rename"));
    if outcome.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    outcome
}

/// Keeps to a few cores, and is made for what screens show.
const AV1: &str = "video/x-raw,format=I420 ! svtav1enc crf=34 preset=10 intra-period-length=300 \
     parameters-string=\"scm=1:lp=2:lookahead=0\" ! av1parse";
/// Best first. Each looks at a second or more at a time, which a recorder has no time for.
const H265: [&str; 3] = [
    "video/x-raw,format=NV12 ! nvh265enc rc-mode=vbr bitrate=0 const-quality=31 preset=p6 bframes=2 rc-lookahead=20 \
     gop-size=300 ! h265parse",
    "video/x-raw,format=NV12 ! vah265enc rate-control=cqp qpi=28 qpp=28 key-int-max=300 ! h265parse",
    // The pictures keep their own times; x265 only refuses to start without a rate.
    "video/x-raw,format=I420 ! capssetter caps=video/x-raw,framerate=60/1 ! x265enc speed-preset=veryfast key-int-max=300 \
     option-string=\"crf=24:pools=4\" ! h265parse",
];

/// Writes a smaller version of a finished recording, in H.265 or as `av1`. The sound is copied as it is. Without an
/// encoder for the one it is the other; plain Fedora has none for H.265 on the processor.
pub fn shrink(from: &Path, to: &Path, av1: bool) -> Result<()> {
    gst::init()?;
    let mut last = anyhow!("no encoder is installed");
    let order = match av1 {
        true => [AV1, H265[0], H265[1], H265[2]],
        false => [H265[0], H265[1], H265[2], AV1],
    };
    for encoder in order {
        match copy_streams(from, to, Some(encoder), None) {
            Ok(()) => return std::fs::File::open(to)?.sync_all().context("sync"),
            Err(e) => {
                let name = encoder
                    .split(' ')
                    .find(|w| w.ends_with("enc"))
                    .unwrap_or_default();
                cosmic_ext_log::warning!("encoder-refused", "{name} does not work here: {e:#}");
                last = e;
            }
        }
    }
    Err(last)
}

/// Lets a track begin at zero. The reader of a file in pieces gives both tracks the later of their two starts, and the
/// writer throws away what is earlier: the first picture, without which two seconds are gray.
fn from_zero(pad: &gst::Pad) {
    pad.add_probe(gst::PadProbeType::EVENT_DOWNSTREAM, |_, info| {
        if let Some(event) = info.event_mut()
            && let gst::EventView::Segment(segment) = event.view()
            && let Some(segment) = segment.segment().downcast_ref::<gst::ClockTime>()
            && let (Some(start), Some(time)) = (segment.start(), segment.time())
        {
            let early = start.min(time);
            let mut segment = segment.clone();
            segment.set_start(start - early);
            segment.set_time(time - early);
            segment.set_position(start - early);
            *event = gst::event::Segment::builder(&segment)
                .seqnum(event.seqnum())
                .build();
        }
        gst::PadProbeReturn::Ok
    });
}

/// Copies sound and pictures to a new file. With `encoder`, in `gst-launch` words, the pictures are encoded again, and
/// it is an error if one is missing afterwards. Without a limit it goes on for as long as pictures come out.
fn copy_streams(
    from: &Path,
    to: &Path,
    encoder: Option<&'static str>,
    limit: Option<Duration>,
) -> Result<()> {
    let counts: Arc<[AtomicU64; 2]> = Arc::default();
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
        let counts = counts.clone();
        move |demux, pad| {
            let (Some(pipeline), Some(mux)) = (pipeline.upgrade(), mux.upgrade()) else {
                return;
            };
            let h265 = pad
                .current_caps()
                .is_some_and(|c| c.to_string().starts_with("video/x-h265"));
            let sound = pad.name().starts_with("audio");
            let (parser, decoder) = match sound {
                true => ("aacparse", None),
                false if h265 => ("h265parse", Some("avdec_h265")),
                false if there("avdec_h264") => ("h264parse", Some("avdec_h264")),
                // Fedora leaves H.264 out of its libav.
                false => ("h264parse", Some("openh264dec")),
            };
            let again = encoder.zip(decoder);
            let words = match again {
                Some((encoder, decoder)) => {
                    format!("{parser} ! {decoder} ! videoconvert n-threads=2 ! {encoder}")
                }
                None => parser.to_owned(),
            };
            // Pictures can be seconds apart, and an encoder holds back dozens. A limit on the sound that waits for them
            // would keep the next picture from being read.
            let most = if sound { 0u64 } else { 10_000_000_000 };
            let linked = (|| -> Result<()> {
                let part = gst::parse::bin_from_description(
                    &format!(
                        "{words} ! queue max-size-buffers=0 max-size-bytes=0 max-size-time={most}"
                    ),
                    true,
                )?;
                pipeline.add(&part)?;
                part.link(&mux)?;
                let (sink, src) = (part.static_pad("sink"), part.static_pad("src"));
                let sink = sink.context("no pad")?;
                if again.is_some() {
                    for (i, pad) in [Some(&sink), src.as_ref()]
                        .into_iter()
                        .flatten()
                        .enumerate()
                    {
                        let counts = counts.clone();
                        pad.add_probe(gst::PadProbeType::BUFFER, move |_, _| {
                            counts[i].fetch_add(1, Ordering::Relaxed);
                            gst::PadProbeReturn::Ok
                        });
                    }
                }
                from_zero(&sink);
                pad.link(&sink)?;
                part.sync_state_with_parent()?;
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
        let bus = pipeline.bus().context("no bus")?;
        let (mut since, mut out) = (Instant::now(), 0);
        loop {
            match bus.timed_pop_filtered(gst::ClockTime::from_seconds(1), &wanted) {
                Some(m) => match m.view() {
                    gst::MessageView::Error(e) => bail!("{}", said(&e.error())),
                    _ => return Ok(()),
                },
                None => {
                    let now_out = counts[1].load(Ordering::Relaxed);
                    if limit.is_none() && now_out != out {
                        (since, out) = (Instant::now(), now_out);
                    }
                    if since.elapsed() > limit.unwrap_or(STUCK) {
                        bail!("took too long");
                    }
                }
            }
        }
    })();
    let _ = pipeline.set_state(gst::State::Null);
    outcome?;
    let [before, after] = [0, 1].map(|i| counts[i].load(Ordering::Relaxed));
    if before != after {
        bail!("{before} pictures became {after}");
    }
    Ok(())
}
