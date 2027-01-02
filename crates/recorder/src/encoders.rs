//! Which encoders to try, in order, and the piece of pipeline each needs.

use gstreamer as gst;
use gstreamer::prelude::*;
use record_link::Codec;

use crate::fit::Fit;
use crate::slots::Kind;

/// How pictures are cropped, turned and converted on the way to the encoder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Road {
    /// OpenGL, which NVIDIA's encoder reads from, and the only one that draws the ring around the pointer.
    Gl,
    /// The video part of AMD and Intel graphics.
    Va,
    Processor,
}

#[derive(Clone, Debug)]
pub struct Candidate {
    pub name: String,
    maker: Maker,
    road: Road,
    pub kind: Kind,
    converter: String,
    pub codec: Codec,
    /// The most pictures a second, whatever was asked for.
    pub most: u32,
}

/// The longest side an encoder takes.
fn limit(codec: Codec) -> u32 {
    match codec {
        Codec::H264 => record_link::H264_MOST,
        Codec::H265 => 8192,
    }
}

fn there(name: &str) -> bool {
    gst::ElementFactory::find(name).is_some()
}

/// Parser and decoder for a stream by its media type, in `gst-launch` words. They work in ordinary memory.
pub fn decoder(media: &str) -> String {
    let (parser, known): (_, &[&str]) = match media {
        "video/x-h265" => ("h265parse", &["avdec_h265", "libde265dec"]),
        "video/x-av1" => ("av1parse", &["dav1ddec", "av1dec", "vaav1dec", "nvav1dec"]),
        // Fedora leaves H.264 out of its libav.
        _ => ("h264parse", &["avdec_h264", "openh264dec"]),
    };
    let found = known.iter().find(|name| there(name)).unwrap_or(&known[0]);
    // With a thread for every core the first picture after a seek waits for as many more to be read.
    let threads = match found.starts_with("avdec") {
        true => " max-threads=8",
        false => "",
    };
    format!("{parser} ! {found}{threads}")
}

/// An element of the `va` plugin for the card at `node`. The first card's elements have no number in their name.
fn va(node: &str, kind: &str) -> Option<String> {
    let numbered = format!("va{}{kind}", node.rsplit('/').next()?);
    let plain = format!("va{kind}");
    [numbered, plain].into_iter().find(|name| {
        gst::ElementFactory::find(name)
            .and_then(|f| f.create().build().ok())
            .is_some_and(|e| {
                e.find_property("device-path").is_some()
                    && e.property::<Option<String>>("device-path").as_deref() == Some(node)
            })
    })
}

/// The layouts a converter can read for this format name.
fn modifiers(element: &str) -> Vec<u64> {
    let Some(factory) = gst::ElementFactory::find(element) else {
        return Vec::new();
    };
    factory
        .static_pad_templates()
        .iter()
        .filter(|t| t.direction() == gst::PadDirection::Sink)
        .flat_map(|t| {
            t.caps()
                .to_string()
                .split("R24:0x")
                .skip(1)
                .filter_map(|rest| {
                    let digits: String = rest.chars().take_while(char::is_ascii_hexdigit).collect();
                    u64::from_str_radix(&digits, 16).ok()
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Who made the encoder; each has settings of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Maker {
    Nvidia,
    Va,
    Processor,
}

/// The encoders of this computer for a card, best first: its own from its memory, its own from shared memory, the
/// processor. With a `ring`, those that can draw it come before the same ones without.
pub fn candidates(card: Option<&(String, String)>, codec: Codec, ring: bool) -> Vec<Candidate> {
    let mut list = of_card(card, codec);
    if codec == Codec::H265 {
        list.extend(of_card(card, Codec::H264));
    }
    if there("openh264enc") {
        list.push(Candidate {
            name: "openh264enc".into(),
            maker: Maker::Processor,
            road: Road::Processor,
            kind: Kind::Memory,
            converter: String::new(),
            codec: Codec::H264,
            most: 30,
        });
    }
    if !ring || !there("glupload") {
        return list;
    }
    list.into_iter()
        .flat_map(|plain| {
            let drawing = (plain.road != Road::Gl).then(|| Candidate {
                road: Road::Gl,
                kind: match plain.kind {
                    Kind::Card { .. } => Kind::Card { only: None },
                    Kind::Memory => Kind::Memory,
                },
                ..plain.clone()
            });
            [drawing, Some(plain)].into_iter().flatten()
        })
        .collect()
}

/// The encoders of every card in this computer, and of the processor, one of each.
pub fn all(codec: Codec) -> Vec<Candidate> {
    let mut nodes: Vec<String> = std::fs::read_dir("/dev/dri")
        .into_iter()
        .flatten()
        .filter_map(|e| Some(e.ok()?.file_name().to_string_lossy().into_owned()))
        .filter(|n| n.starts_with("renderD"))
        .collect();
    nodes.sort();
    let mut list: Vec<Candidate> = Vec::new();
    for node in nodes {
        let driver = std::fs::read_link(format!("/sys/class/drm/{node}/device/driver"));
        let Some(driver) = driver.ok().and_then(|d| Some(d.file_name()?.to_owned())) else {
            continue;
        };
        let card = (
            format!("/dev/dri/{node}"),
            driver.to_string_lossy().into_owned(),
        );
        list.extend(of_card(Some(&card), codec));
    }
    list.extend(candidates(None, codec, false));
    let mut seen = Vec::new();
    list.retain(|c| {
        let new = c.codec == codec && !seen.contains(&c.name);
        seen.push(c.name.clone());
        new
    });
    list
}

fn of_card(card: Option<&(String, String)>, codec: Codec) -> Vec<Candidate> {
    let mut list = Vec::new();
    let word = match codec {
        Codec::H264 => "h264enc",
        Codec::H265 => "h265enc",
    };
    let mut both = |name: String, maker, road, converter: String, only| {
        for kind in [Kind::Card { only }, Kind::Memory] {
            list.push(Candidate {
                name: name.clone(),
                maker,
                road,
                kind,
                converter: converter.clone(),
                codec,
                most: u32::MAX,
            });
        }
    };
    match card {
        Some((_, driver)) if driver == "nvidia" => {
            let name = format!("nv{word}");
            if there(&name) && there("glupload") {
                both(name, Maker::Nvidia, Road::Gl, String::new(), None);
            }
        }
        Some((node, _)) => {
            if let (Some(name), Some(converter)) = (va(node, word), va(node, "postproc")) {
                let only = modifiers(&converter);
                both(name, Maker::Va, Road::Va, converter, Some(only));
            }
        }
        None => {}
    }
    list
}

impl Candidate {
    pub fn hardware(&self) -> bool {
        self.maker != Maker::Processor
    }

    pub fn limit(&self) -> u32 {
        limit(self.codec)
    }

    /// Draws the ring around the pointer.
    pub fn draws(&self) -> bool {
        self.road == Road::Gl
    }

    /// Kilobits a second: about 20,000 for 3440x1440 at 60, and for H.265 three fifths of that. A still screen takes
    /// far less.
    fn bitrate(&self, video: (u32, u32), fps: u32) -> u32 {
        let pixels = u64::from(video.0) * u64::from(video.1) * u64::from(fps);
        let rate = (pixels * 7 / 100_000).clamp(2_000, 60_000);
        match self.codec {
            Codec::H264 => rate as u32,
            Codec::H265 => (rate * 3 / 5) as u32,
        }
    }

    /// The crop a picture has to carry, for the converters that read it there.
    pub fn crop(&self, fit: &Fit) -> Option<crate::fit::Area> {
        (self.road == Road::Va && !fit.whole_buffer()).then(|| fit.buffer_part())
    }

    /// From the captured picture to the finished stream, in `gst-launch` words. The element called `converted` is the
    /// last that reads the captured picture. A window can be resized while it is recorded.
    pub fn describe(&self, fit: &Fit, window: bool) -> String {
        let (w, h) = fit.video;
        let size = format!("width={w},height={h},pixel-aspect-ratio=1/1");
        let turn = fit.turn.undo();
        let name = &self.name;
        let road = match self.road {
            Road::Gl => {
                let format = match self.maker {
                    Maker::Processor => "I420",
                    _ => "NV12",
                };
                let fetch = match self.maker {
                    Maker::Nvidia => "",
                    _ => " ! gldownload ! video/x-raw ! queue max-size-buffers=2",
                };
                format!(
                    "glupload ! glcolorconvert ! video/x-raw(memory:GLMemory),format=RGBA,texture-target=2D \
                     ! glshader name=converted ! video/x-raw(memory:GLMemory),format=RGBA,{size} \
                     ! glcolorconvert ! video/x-raw(memory:GLMemory),format={format},colorimetry=bt709{fetch}"
                )
            }
            Road::Va => {
                let converter = &self.converter;
                let (bw, bh) = if fit.turn.swaps_axes() {
                    (h, w)
                } else {
                    (w, h)
                };
                // Cropping and turning in one step reads the wrong part.
                let second = if turn == "identity" {
                    String::new()
                } else {
                    format!(
                        " ! {converter} video-direction={turn} ! video/x-raw(memory:VAMemory),format=NV12,{size}"
                    )
                };
                // Borders added to NV12 come out green. RGBA, because the captured BGRA would pass through untouched, and
                // the converter would miss a later change of size.
                let first = if window {
                    format!(
                        "{converter} name=converted ! video/x-raw(memory:VAMemory),format=RGBA,\
                         width={bw},height={bh},pixel-aspect-ratio=1/1 ! {converter}"
                    )
                } else {
                    format!("{converter} name=converted")
                };
                format!(
                    "{first} ! video/x-raw(memory:VAMemory),format=NV12,colorimetry=bt709,\
                     width={bw},height={bh},pixel-aspect-ratio=1/1{second}"
                )
            }
            Road::Processor => {
                let (x, y, cw, ch) = fit.buffer_part();
                let (right, bottom) = (
                    fit.buffer.0.saturating_sub(x + cw),
                    fit.buffer.1.saturating_sub(y + ch),
                );
                format!(
                    "videocrop name=cut left={x} top={y} right={right} bottom={bottom} \
                     ! videoflip video-direction={turn} ! videoconvertscale name=converted add-borders=true n-threads=4 \
                     ! video/x-raw,format=I420,colorimetry=bt709,{size} ! queue max-size-buffers=2"
                )
            }
        };
        let out = self.finish();
        format!("{road} ! {name} name=encoder ! {out}")
    }

    /// The encoder's settings by name.
    fn settings(&self, video: (u32, u32), fps: u32) -> Vec<(&'static str, String)> {
        let rate = self.bitrate(video, fps);
        let gop = (fps * 2).to_string();
        match self.maker {
            Maker::Nvidia => vec![
                ("bitrate", rate.to_string()),
                ("max-bitrate", (rate * 2).to_string()),
                ("rc-mode", "vbr".into()),
                ("gop-size", gop),
                ("bframes", "0".into()),
                ("zerolatency", "true".into()),
            ],
            Maker::Va => vec![
                ("rate-control", "vbr".into()),
                ("bitrate", rate.to_string()),
                ("key-int-max", gop),
                ("b-frames", "0".into()),
            ],
            Maker::Processor => vec![
                ("rate-control", "bitrate".into()),
                ("bitrate", (rate * 1000).to_string()),
                ("gop-size", gop),
                ("complexity", "low".into()),
                ("usage-type", "screen".into()),
                ("multi-thread", "4".into()),
            ],
        }
    }

    /// From pictures in ordinary memory to the same kind of stream a recording of this size and rate has, in
    /// `gst-launch` words.
    pub fn words_from_memory(&self, video: (u32, u32), fps: u32) -> String {
        let format = match self.maker {
            Maker::Processor => "I420",
            _ => "NV12",
        };
        let known = gst::ElementFactory::find(&self.name).and_then(|f| f.create().build().ok());
        let mut words = format!(
            "video/x-raw,format={format} ! capssetter caps=video/x-raw,framerate=0/1 ! {}",
            self.name
        );
        for (name, value) in self.settings(video, fps) {
            if known
                .as_ref()
                .is_some_and(|e| e.find_property(name).is_some())
            {
                words += &format!(" {name}={value}");
            }
        }
        format!("{words} ! {}", self.finish())
    }

    /// What follows the encoder.
    fn finish(&self) -> &'static str {
        match (self.codec, self.maker) {
            (Codec::H264, Maker::Processor) => "h264parse",
            (Codec::H264, _) => "video/x-h264,profile=high ! h264parse",
            (Codec::H265, _) => "h265parse",
        }
    }

    /// Settings by name; the ones this version of the encoder lacks are left alone.
    pub fn set_up(&self, pipeline: &gst::Pipeline, fit: &Fit, fps: u32) {
        let Some(encoder) = pipeline.by_name("encoder") else {
            return;
        };
        let settings = self.settings(fit.video, fps);
        for (name, value) in settings {
            if encoder.find_property(name).is_some() {
                encoder.set_property_from_str(name, &value);
            }
        }
        if let (Road::Gl, Some(shader)) = (self.road, pipeline.by_name("converted")) {
            shader.set_property("fragment", fit.shader());
        }
        self.refit(pipeline, fit);
    }

    /// Follows a source that changed its size. The pictures after it must already have the new size.
    pub fn refit(&self, pipeline: &gst::Pipeline, fit: &Fit) {
        let Some(converter) = pipeline.by_name("converted") else {
            return;
        };
        match self.road {
            Road::Gl => converter.set_property("uniforms", uniforms(&fit.numbers())),
            // It measures the whole picture, not the cropped part, so a region must go without.
            Road::Va => converter.set_property("add-borders", fit.whole_buffer()),
            Road::Processor => {}
        }
    }
}

/// The shader's numbers, as it takes them.
pub fn uniforms(numbers: &[(&'static str, f32)]) -> gst::Structure {
    let mut all = gst::Structure::new_empty("uniforms");
    for (name, value) in numbers {
        all.set(*name, *value);
    }
    all
}

/// The sound half of a pipeline.
pub struct Sound {
    /// Empty without sound.
    pub description: String,
    /// The sources' names, set as properties so that none is read as part of the description.
    sources: Vec<String>,
    /// How much later than its time the encoder's output plays, in nanoseconds.
    pub delay: u64,
}

/// The AAC encoders and the samples each puts before the first.
const SOUND_ENCODERS: [(&str, u64); 3] =
    [("fdkaacenc", 2048), ("avenc_aac", 1024), ("voaacenc", 1600)];
const RATE: u64 = 48_000;

impl Sound {
    /// An empty name is the default microphone. `None` when no AAC encoder is installed.
    pub fn new(microphone: Option<&str>, system: bool) -> Option<Sound> {
        let mut sources: Vec<String> = microphone.map(str::to_owned).into_iter().collect();
        if system {
            sources.push("@DEFAULT_MONITOR@".to_owned());
        }
        if sources.is_empty() {
            return Some(Sound {
                description: String::new(),
                sources,
                delay: 0,
            });
        }
        let (encoder, samples) = SOUND_ENCODERS.into_iter().find(|(name, _)| there(name))?;
        let raw = format!("audio/x-raw,rate={RATE},channels=2");
        let mut description = format!(
            " audiomixer name=mixer ! audioconvert ! audioresample ! {raw} ! identity name=heard \
             ! {encoder} bitrate=160000 ! aacparse \
             ! queue max-size-buffers=0 max-size-bytes=0 max-size-time=10000000000 ! mux."
        );
        for i in 0..sources.len() {
            description += &format!(
                " pulsesrc name=sound{i} client-name=Astrograph provide-clock=false \
                 ! audioconvert ! audioresample ! {raw} ! queue ! mixer."
            );
        }
        Some(Sound {
            description,
            sources,
            delay: samples * 1_000_000_000 / RATE,
        })
    }

    pub fn set_up(&self, pipeline: &gst::Pipeline) {
        for (i, name) in self.sources.iter().enumerate() {
            if let Some(source) = pipeline.by_name(&format!("sound{i}"))
                && !name.is_empty()
            {
                source.set_property("device", name);
            }
        }
    }
}
