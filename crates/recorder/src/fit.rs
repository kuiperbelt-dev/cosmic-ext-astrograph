//! Where the recorded pixels are in the compositor's buffer, and where they go in the video.

/// Left, top, width, height in pixels.
pub type Area = (u32, u32, u32, u32);

/// H.264 encoders refuse pictures smaller than this.
const SMALLEST: (u32, u32) = (160, 128);

/// How the compositor turned the upright picture, as `wl_output.transform` numbers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Turn(pub u32);

impl Turn {
    pub fn swaps_axes(self) -> bool {
        self.0 % 2 == 1
    }

    /// Where the upright point (x, y) lies in the buffer, both 0 to 1, as the factors of x and y and a constant for
    /// each coordinate.
    fn map(self) -> [[f64; 3]; 2] {
        match self.0 {
            1 => [[0., 1., 0.], [-1., 0., 1.]],
            2 => [[-1., 0., 1.], [0., -1., 1.]],
            3 => [[0., -1., 1.], [1., 0., 0.]],
            4 => [[-1., 0., 1.], [0., 1., 0.]],
            5 => [[0., 1., 0.], [1., 0., 0.]],
            6 => [[1., 0., 0.], [0., -1., 1.]],
            7 => [[0., -1., 1.], [-1., 0., 1.]],
            _ => [[1., 0., 0.], [0., 1., 0.]],
        }
    }

    /// The GStreamer `video-direction` that makes the buffer upright.
    pub fn undo(self) -> &'static str {
        match self.0 {
            1 => "90r",
            2 => "180",
            3 => "90l",
            4 => "horiz",
            5 => "ul-lr",
            6 => "vert",
            7 => "ur-ll",
            _ => "identity",
        }
    }
}

/// One recording's geometry. The video keeps its size; the source can change when a window is resized.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fit {
    /// The buffer's size as the compositor fills it.
    pub buffer: (u32, u32),
    pub turn: Turn,
    /// The recorded part, in upright pixels.
    pub part: Area,
    pub video: (u32, u32),
}

impl Fit {
    /// `region` is cut to the screen. Sizes are even, as the encoders want; `limit` is the longest side allowed.
    pub fn new(buffer: (u32, u32), turn: Turn, region: Option<Area>, limit: u32) -> Fit {
        let part = part(buffer, turn, region);
        let scale = (f64::from(limit) / f64::from(part.2.max(part.3))).min(1.0);
        let even = |v: u32, least: u32| ((f64::from(v) * scale) as u32 & !1).max(least);
        Fit {
            buffer,
            turn,
            part,
            video: (even(part.2, SMALLEST.0), even(part.3, SMALLEST.1)),
        }
    }

    /// The same video from a source of another size. Without a region all of it is shown, also an odd row or column.
    pub fn resized(self, buffer: (u32, u32), region: Option<Area>) -> Fit {
        Fit {
            buffer,
            part: match region {
                Some(_) => part(buffer, self.turn, region),
                None => {
                    let (w, h) = upright(buffer, self.turn);
                    (0, 0, w, h)
                }
            },
            ..self
        }
    }

    fn upright(&self) -> (u32, u32) {
        upright(self.buffer, self.turn)
    }

    /// The recorded part in the buffer's own pixels.
    pub fn buffer_part(&self) -> Area {
        let (uw, uh) = self.upright();
        let at = |x: u32, y: u32| {
            let (x, y) = (f64::from(x) / f64::from(uw), f64::from(y) / f64::from(uh));
            let m = self.turn.map();
            let to = |r: [f64; 3], size: u32| {
                ((r[0] * x + r[1] * y + r[2]) * f64::from(size)).round() as u32
            };
            (to(m[0], self.buffer.0), to(m[1], self.buffer.1))
        };
        let (a, b) = (
            at(self.part.0, self.part.1),
            at(self.part.0 + self.part.2, self.part.1 + self.part.3),
        );
        (
            a.0.min(b.0),
            a.1.min(b.1),
            a.0.abs_diff(b.0),
            a.1.abs_diff(b.1),
        )
    }

    pub fn whole_buffer(&self) -> bool {
        self.buffer_part() == (0, 0, self.buffer.0, self.buffer.1)
    }

    /// Where the part goes in the video: centered, never enlarged, black around it.
    fn place(&self) -> Area {
        let (w, h) = (f64::from(self.part.2), f64::from(self.part.3));
        let scale = (f64::from(self.video.0) / w)
            .min(f64::from(self.video.1) / h)
            .min(1.0);
        let (w, h) = (
            ((w * scale).round() as u32).min(self.video.0),
            ((h * scale).round() as u32).min(self.video.1),
        );
        ((self.video.0 - w) / 2, (self.video.1 - h) / 2, w, h)
    }

    /// An OpenGL fragment shader that crops, turns, scales and adds black, all in one step. Its numbers come as
    /// [`Fit::numbers`], so that a source of another size needs no new shader. Both textures have their first row at 0.
    pub fn shader(&self) -> String {
        let m = self.turn.map();
        format!(
            "#version 100\n\
             #ifdef GL_ES\nprecision highp float;\n#endif\n\
             varying vec2 v_texcoord; uniform sampler2D tex;\n\
             uniform float to_x, to_y, to_w, to_h, from_x, from_y, from_w, from_h;\n\
             uniform float wide, high, ring, ring_x, ring_y;\n\
             void main() {{\n\
             vec2 p = (v_texcoord - vec2(to_x, to_y)) / vec2(to_w, to_h);\n\
             if (p.x < 0.0 || p.y < 0.0 || p.x > 1.0 || p.y > 1.0) {{ gl_FragColor = vec4(0.0, 0.0, 0.0, 1.0); return; }}\n\
             vec2 u = vec2(from_x, from_y) + p * vec2(from_w, from_h);\n\
             vec2 t = vec2({:.1} * u.x + {:.1} * u.y + {:.1}, {:.1} * u.x + {:.1} * u.y + {:.1});\n\
             vec3 color = texture2D(tex, t).rgb;\n\
             if (ring > 0.0) {{\n\
             float off = length(t * vec2(wide, high) - vec2(ring_x, ring_y)) / ring;\n\
             float inside = 1.0 - smoothstep(0.94, 1.0, off);\n\
             float line = inside * smoothstep(0.78, 0.84, off);\n\
             color = mix(color, vec3(1.0, 0.78, 0.0), 0.25 * inside + 0.6 * line);\n}}\n\
             gl_FragColor = vec4(color, 1.0);\n}}\n",
            m[0][0], m[0][1], m[0][2], m[1][0], m[1][1], m[1][2],
        )
    }

    /// The shader's numbers by name, as shares of the video and of the upright source.
    pub fn numbers(&self) -> [(&'static str, f32); 10] {
        let share = |v: u32, of: u32| (f64::from(v) / f64::from(of)) as f32;
        let (to, from) = (self.place(), self.part);
        let ((vw, vh), (uw, uh)) = (self.video, self.upright());
        [
            ("to_x", share(to.0, vw)),
            ("to_y", share(to.1, vh)),
            ("to_w", share(to.2, vw)),
            ("to_h", share(to.3, vh)),
            ("from_x", share(from.0, uw)),
            ("from_y", share(from.1, uh)),
            ("from_w", share(from.2, uw)),
            ("from_h", share(from.3, uh)),
            ("wide", self.buffer.0 as f32),
            ("high", self.buffer.1 as f32),
        ]
    }
}

fn upright(buffer: (u32, u32), turn: Turn) -> (u32, u32) {
    if turn.swaps_axes() {
        (buffer.1, buffer.0)
    } else {
        buffer
    }
}

/// The region inside the upright picture, with an even size so that one screen pixel stays one video pixel.
fn part(buffer: (u32, u32), turn: Turn, region: Option<Area>) -> Area {
    let (uw, uh) = upright(buffer, turn);
    let (x, y, w, h) = region.unwrap_or((0, 0, uw, uh));
    let (x, y) = (x.min(uw.saturating_sub(2)), y.min(uh.saturating_sub(2)));
    let even = |v: u32| if v > 1 { v & !1 } else { 1 };
    (x, y, even(w.min(uw - x)), even(h.min(uh - y)))
}
