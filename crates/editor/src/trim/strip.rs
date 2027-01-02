//! The timeline: small pictures of the recording side by side, a handle at each end of what is kept, and the line where
//! the large picture is.

use cosmic::iced::advanced::image::{self, Renderer as _};
use cosmic::iced::advanced::renderer::{Quad, Renderer as _};
use cosmic::iced::advanced::widget::{Tree, tree};
use cosmic::iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, renderer};
use cosmic::iced::widget::image::Handle;
use cosmic::iced::{Background, Border, Color, Element, Event, Length, Rectangle, Size};
use cosmic_ext_astrograph::record::trim::Part;

/// The height of the small pictures.
pub const PICTURES: f32 = 60.0;
/// What the frame and the line stand out above and below them.
const OUT: f32 = 6.0;
pub const HEIGHT: f32 = PICTURES + 2.0 * OUT;
/// A handle, which sits outside of what is kept. The timeline leaves as much room at its ends.
pub const HANDLE: f32 = 14.0;
/// How far beside a handle a press still takes it.
const REACH: f32 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Start,
    Stop,
}

/// Which part of the recording the timeline shows, on how many pixels.
#[derive(Clone, Copy, Debug)]
pub struct Scale {
    pub window: (u64, u64),
    pub width: f32,
}

impl Scale {
    fn span(&self) -> f64 {
        self.window.1.saturating_sub(self.window.0).max(1) as f64
    }

    /// The width of the pictures together.
    pub fn inner(&self) -> f32 {
        (self.width - 2.0 * HANDLE).max(1.0)
    }

    pub fn x(&self, time: u64) -> f32 {
        let share = (time as f64 - self.window.0 as f64) / self.span();
        HANDLE + share as f32 * self.inner()
    }

    pub fn time(&self, x: f32) -> u64 {
        let share = f64::from(((x - HANDLE) / self.inner()).clamp(0.0, 1.0));
        self.window.0 + (share * self.span()).round() as u64
    }

    /// The handle a press at `x` takes, and how far beside its edge the press is.
    pub fn grab(&self, x: f32, part: Part) -> Option<(End, f32)> {
        let (start, stop) = (self.x(part.from), self.x(part.to));
        let first = x >= start - HANDLE - REACH && x <= start + REACH;
        let last = x >= stop - REACH && x <= stop + HANDLE + REACH;
        match (first, last) {
            (true, true) if x > (start + stop) / 2.0 => Some((End::Stop, x - stop)),
            (true, _) => Some((End::Start, x - start)),
            (false, true) => Some((End::Stop, x - stop)),
            (false, false) => None,
        }
    }

    /// The moments of the small pictures, which are `aspect` times as wide as high.
    pub fn moments(&self, aspect: f32) -> Vec<u64> {
        let each = (PICTURES * aspect).clamp(24.0, 400.0);
        let count = (self.inner() / each).ceil().max(1.0) as usize;
        (0..count)
            .map(|i| self.time(HANDLE + (i as f32 + 0.5) * each))
            .collect()
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Input {
    Width(f32),
    Press(f32),
    Move(f32),
    Release,
    Leave,
}

pub struct Strip<'a, Message> {
    pub scale: Scale,
    pub aspect: f32,
    /// The pictures there are, by their time.
    pub pictures: &'a [(u64, Handle)],
    pub part: Part,
    /// Where the large picture is, unless a handle says it.
    pub at: Option<u64>,
    /// Where the pointer looks.
    pub hover: Option<u64>,
    /// The handle the arrow keys move.
    pub active: Option<End>,
    pub on_input: fn(Input) -> Message,
}

#[derive(Default)]
struct State {
    width: Option<f32>,
    held: bool,
    inside: bool,
    /// Where the last move put the pointer. A press happens there, not where the pointer has got to by the time the
    /// press is handled.
    at: Option<f32>,
}

impl<Message: Clone> Widget<Message, cosmic::Theme, cosmic::Renderer> for Strip<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fixed(HEIGHT))
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &cosmic::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(limits.height(HEIGHT).max())
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &cosmic::Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let state: &mut State = tree.state.downcast_mut();
        if state.width != Some(bounds.width) {
            state.width = Some(bounds.width);
            shell.publish((self.on_input)(Input::Width(bounds.width)));
        }
        let Event::Mouse(event) = event else { return };
        let x = state.at.or(cursor.position().map(|p| p.x - bounds.x));
        let inside = cursor.is_over(bounds);
        match event {
            mouse::Event::ButtonPressed(mouse::Button::Left) if inside => {
                state.held = true;
                if let Some(x) = x {
                    shell.publish((self.on_input)(Input::Press(x)));
                }
                shell.capture_event();
            }
            mouse::Event::ButtonReleased(mouse::Button::Left) if state.held => {
                state.held = false;
                shell.publish((self.on_input)(Input::Release));
                shell.capture_event();
            }
            mouse::Event::CursorMoved { position } if state.held || bounds.contains(*position) => {
                state.inside = true;
                let x = position.x - bounds.x;
                state.at = Some(x);
                shell.publish((self.on_input)(Input::Move(x)));
            }
            mouse::Event::CursorMoved { .. } | mouse::Event::CursorLeft if state.inside => {
                state.inside = false;
                state.at = None;
                shell.publish((self.on_input)(Input::Leave));
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &cosmic::Renderer,
    ) -> mouse::Interaction {
        let bounds = layout.bounds();
        let held = tree.state.downcast_ref::<State>().held;
        match cursor.position_over(bounds) {
            Some(p) if self.scale.grab(p.x - bounds.x, self.part).is_some() => {
                mouse::Interaction::ResizingHorizontally
            }
            Some(_) if !held => mouse::Interaction::Pointer,
            _ => mouse::Interaction::None,
        }
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut cosmic::Renderer,
        theme: &cosmic::Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let colors = theme.cosmic();
        let (accent, on_accent) = (
            Color::from(colors.accent_color()),
            Color::from(colors.on_accent_color()),
        );
        let (text, behind) = (
            Color::from(colors.on_bg_color()),
            Color::from(colors.bg_color()),
        );
        let scale = self.scale;
        let (left, right) = (HANDLE, HANDLE + scale.inner());
        let place = |x: f32, width: f32, out: f32| Rectangle {
            x: bounds.x + x,
            y: bounds.y + OUT - out,
            width,
            height: PICTURES + 2.0 * out,
        };
        let fill = |renderer: &mut cosmic::Renderer, bounds: Rectangle, color: Color, radius| {
            if bounds.width > 0.0 {
                let quad = Quad {
                    bounds,
                    border: Border {
                        radius,
                        ..Border::default()
                    },
                    ..Quad::default()
                };
                renderer.fill_quad(quad, Background::Color(color));
            }
        };
        let all = place(left, scale.inner(), 0.0);
        let each = (PICTURES * self.aspect).clamp(24.0, 400.0);
        renderer.with_layer(all, |renderer| {
            fill(
                renderer,
                all,
                Color::from(colors.bg_component_color()),
                0.0.into(),
            );
            for (i, moment) in scale.moments(self.aspect).into_iter().enumerate() {
                // Until its own picture is there, the nearest one stands in.
                let nearest = self.pictures.iter().min_by_key(|(t, _)| t.abs_diff(moment));
                let Some((_, handle)) = nearest else {
                    break;
                };
                let tile = place(left + i as f32 * each, each, 0.0);
                renderer.draw_image(image::Image::new(handle.clone()), tile, all);
            }
        });
        // Another layer, because pictures are drawn over the quads of their own.
        renderer.with_layer(bounds, |renderer| {
            let (start, stop) = (scale.x(self.part.from), scale.x(self.part.to));
            let (from, to) = (start.clamp(left, right), stop.clamp(left, right));
            let dim = Color { a: 0.74, ..behind };
            fill(renderer, place(left, from - left, 0.0), dim, 0.0.into());
            fill(renderer, place(to, right - to, 0.0), dim, 0.0.into());
            for y in [OUT - 3.0, OUT + PICTURES] {
                let line = Rectangle {
                    y: bounds.y + y,
                    height: 3.0,
                    ..place(from, to - from, 0.0)
                };
                fill(renderer, line, accent, 0.0.into());
            }
            for (end, x, edge) in [(End::Start, start - HANDLE, start), (End::Stop, stop, stop)] {
                if edge < left - 0.5 || edge > right + 0.5 {
                    continue;
                }
                let radius = match end {
                    End::Start => [8.0, 0.0, 0.0, 8.0],
                    End::Stop => [0.0, 8.0, 8.0, 0.0],
                };
                if self.active == Some(end) {
                    let ring = place(x - 2.0, HANDLE + 4.0, 5.0);
                    let radius = radius.map(|r: f32| if r > 0.0 { r + 2.0 } else { 2.0 });
                    fill(renderer, ring, text, radius.into());
                }
                fill(renderer, place(x, HANDLE, 3.0), accent, radius.into());
                let mark = place(x + HANDLE / 2.0 - 1.0, 2.0, -20.0);
                fill(renderer, mark, on_accent, 1.0.into());
            }
            let mut upright = |time: Option<u64>, color: Color, out: f32| {
                let x = time
                    .map(|t| scale.x(t))
                    .filter(|x| *x >= left && *x <= right);
                if let Some(x) = x {
                    fill(
                        renderer,
                        place(x - 2.0, 4.0, out),
                        Color { a: 0.5, ..behind },
                        0.0.into(),
                    );
                    fill(renderer, place(x - 1.0, 2.0, out), color, 0.0.into());
                }
            };
            upright(self.hover, Color { a: 0.6, ..text }, 0.0);
            upright(self.at, text, OUT);
        });
    }
}

impl<'a, Message: Clone + 'a> From<Strip<'a, Message>>
    for Element<'a, Message, cosmic::Theme, cosmic::Renderer>
{
    fn from(s: Strip<'a, Message>) -> Self {
        Element::new(s)
    }
}
