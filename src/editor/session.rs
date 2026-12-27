//! One editing session: the picture, the marks, and what pointer and key input do to them. No windows: the
//! interface hands in positions in window pixels and shows the frame it gets back.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::chrome;
use super::constrain;
use super::history::History;
use super::hit::{self, Handle};
use super::io::{FileStamp, Picture};
use super::keys::{self, Cmd, Key, Mods, Tool};
use super::marks::{Doc, LINE_HEIGHT_FACTOR, Pt, Rect, RedactStyle, Shape, Style};
use super::render::{self, View};
use super::textedit::TextEdit;
use super::view::{Display, Viewport};
use crate::overlay::text::Text;
use cropping::CropHandle;

/// Pointer reach for picking a mark and for its handles, in window pixels.
const PICK_REACH: f32 = 6.0;
const HANDLE_REACH: f32 = 9.0;
/// A drag shorter than this, in window pixels, draws nothing.
const MIN_DRAG: f32 = 3.0;
/// Pen points closer than this, in window pixels, are dropped.
/// Two presses this close in time and place are a double click.
const DOUBLE_CLICK: Duration = Duration::from_millis(450);
/// Logical pixels kept free around a fitted picture.
pub const FIT_MARGIN: f32 = 24.0;
const PEN_STEP: f32 = 1.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
    Other,
}

enum Drag {
    /// Drawing the mark `id`, which began at `start`.
    Draw {
        id: u32,
        start: Pt,
        before: Doc,
    },
    Move {
        id: u32,
        last: Pt,
        before: Doc,
    },
    Resize {
        id: u32,
        handle: Handle,
        /// From the pointer at the press to the handle, so a press beside a handle does not move it.
        grab: Pt,
        before: Doc,
    },
    /// A new frame dragged out; `was` is the one before, kept if the drag is too small.
    Crop {
        start: Pt,
        was: Rect,
    },
    CropHandle {
        handle: CropHandle,
        /// From where the handle was grabbed to the handle itself.
        grab: Pt,
    },
    /// Dragging out the area whose text is read.
    Grab {
        start: Pt,
    },
    Pan {
        last: (f32, f32),
    },
    /// Dragging a selection through the text being edited.
    TextSelect,
}

/// A text mark being typed into.
struct Editing {
    id: u32,
    before: Doc,
    edit: TextEdit,
}

pub struct Session {
    pub path: PathBuf,
    /// The file that was opened. Saving to another name leaves it as it was.
    original: PathBuf,
    /// How `path` looked when last read or written; `None` when there is no such file.
    stamp: Option<FileStamp>,
    outcome: SaveOutcome,
    /// The button that began the drag, and the last pointer position in viewport pixels.
    drag_button: Button,
    pointer: (f32, f32),
    pic: Arc<Picture>,
    pub doc: Doc,
    history: History,
    saved: Doc,
    /// The marks of the last picture the user copied to a clipboard that outlives the window.
    copied: Option<Doc>,
    /// Something was redacted at some time, so a save must keep nothing of what the picture was before.
    covered_something: bool,
    pub tool: Tool,
    /// The current tool's style.
    pub style: Style,
    /// What each tool used last, restored when it is picked again.
    styles: HashMap<Tool, Style>,
    pub selected: Option<u32>,
    /// Space is held: a left drag moves the picture and draws nothing.
    pub hand: bool,
    /// The crop frame while the crop tool is picked, and the tool to go back to from it.
    cropping: Option<Rect>,
    crop_from: Tool,
    /// The area of the copy-text tool, in picture pixels, while it is dragged out and after.
    pub grab: Option<Rect>,
    /// The area to read, finished by a drag and not yet taken.
    text_request: Option<Rect>,
    drag: Option<Drag>,
    editing: Option<Editing>,
    last_click: Option<(Instant, Pt)>,
    pub viewport: Viewport,
    logical: (f32, f32),
    dpr: f32,
    /// Logical pixels kept free around a fitted picture.
    pub fit_margin: f32,
    display: Display,
    font: Text,
    /// Color around the picture.
    pub background: [u8; 3],
    /// Color of the selection outline, handles, caret and crop outline.
    pub accent: [u8; 3],
}

impl Session {
    pub fn new(pic: Picture, path: PathBuf, font: Text) -> Session {
        let style = Style::starting(Tool::Arrow, pic.width, pic.height);
        Session {
            stamp: FileStamp::of(&path),
            original: path.clone(),
            outcome: SaveOutcome::default(),
            drag_button: Button::Left,
            pointer: (0.0, 0.0),
            path,
            viewport: Viewport::new(pic.width, pic.height),
            logical: (1.0, 1.0),
            dpr: 1.0,
            fit_margin: FIT_MARGIN,
            pic: Arc::new(pic),
            doc: Doc::default(),
            history: History::default(),
            saved: Doc::default(),
            copied: None,
            covered_something: false,
            tool: Tool::Arrow,
            style,
            styles: HashMap::new(),
            selected: None,
            hand: false,
            cropping: None,
            crop_from: Tool::Arrow,
            grab: None,
            text_request: None,
            drag: None,
            editing: None,
            last_click: None,
            display: Display::new(),
            font,
            background: [0x20, 0x20, 0x20],
            accent: [0xa1, 0xc0, 0xeb],
        }
    }

    pub fn picture(&self) -> &Picture {
        &self.pic
    }

    /// The area's size in logical pixels.
    pub fn resize(&mut self, w: f32, h: f32) {
        self.logical = (w, h);
        self.apply_size();
    }

    /// Device pixels per logical pixel. The frame is drawn at device pixels, so a fractional scale shows the
    /// picture without a second resampling by the compositor; pointer input arrives in logical pixels.
    pub fn set_scale(&mut self, dpr: f32) {
        let dpr = dpr.max(0.1);
        if dpr != self.dpr {
            self.dpr = dpr;
            self.apply_size();
        }
    }

    fn apply_size(&mut self) {
        self.viewport.width = (self.logical.0 * self.dpr).round().max(1.0);
        self.viewport.height = (self.logical.1 * self.dpr).round().max(1.0);
        self.viewport.margin = (self.fit_margin * self.dpr).round();
    }

    fn view(&self) -> View {
        let k = self.kept();
        let (w, h) = self.kept_size();
        let mut view = self.viewport.view(w, h);
        view.ox += k.x0 * view.scale;
        view.oy += k.y0 * view.scale;
        view
    }

    fn at(&self, x: f32, y: f32) -> Pt {
        self.view().to_picture(Pt::new(x, y))
    }

    /// Window pixels per picture pixel, for turning pixel reaches into picture distances.
    fn px(&self, window_px: f32) -> f32 {
        window_px * self.dpr / self.view().scale
    }

    pub fn dirty(&self) -> bool {
        self.doc != self.saved || self.chosen_crop() != self.doc.crop
    }

    /// The marks a save or copy made now would draw.
    pub fn result_doc(&self) -> Doc {
        let mut doc = self.doc.clone();
        doc.crop = self.chosen_crop();
        doc
    }

    /// The user's copy of the picture with the marks `doc` is on the clipboard and stays there without this window;
    /// `None` when the clipboard no longer holds it.
    pub fn set_copied(&mut self, doc: Option<Doc>) {
        self.copied = doc;
    }

    /// True when closing would lose marks: they are neither in the file nor on the clipboard.
    pub fn lost_on_close(&self) -> bool {
        self.dirty() && self.copied.as_ref() != Some(&self.result_doc())
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    pub fn editing_text(&self) -> bool {
        self.editing.is_some()
    }

    // ---- tools and style ----

    /// Picture pixels per "looks right on a 1200 px picture" pixel; the style sliders scale by it.
    pub fn unit(&self) -> f32 {
        Style::unit(self.pic.width, self.pic.height)
    }

    pub fn set_tool(&mut self, tool: Tool) {
        self.finish_drag();
        self.finish_text();
        if tool == self.tool {
            return;
        }
        let was = self.kept();
        if self.tool == Tool::Crop {
            let chosen = self.chosen_crop();
            self.set_crop(chosen);
        } else if tool == Tool::Crop {
            self.crop_from = self.tool;
        }
        self.styles.insert(self.tool, self.style);
        self.tool = tool;
        self.reset_crop_frame();
        self.style = self
            .styles
            .get(&tool)
            .copied()
            .unwrap_or_else(|| Style::starting(tool, self.pic.width, self.pic.height));
        if tool != Tool::Select {
            self.selected = None;
        }
        if tool != Tool::Grab {
            self.grab = None;
        }
        self.refit(was);
    }

    /// The area a finished drag of the copy-text tool wants read, once.
    pub fn take_text_request(&mut self) -> Option<Rect> {
        self.text_request.take()
    }

    /// Changes the style for new marks and for the selected mark.
    pub fn restyle(&mut self, change: impl Fn(&mut Style)) {
        change(&mut self.style);
        let target = self.selected.or(self.editing.as_ref().map(|e| e.id));
        if let Some(id) = target {
            let before = self.doc.clone();
            if let Some(m) = self.doc.get_mut(id) {
                change(&mut m.style);
                if self.doc != before {
                    self.history.record(before);
                }
            }
        }
    }

    pub fn set_redact_style(&mut self, style: RedactStyle) {
        self.restyle(|s| s.redact = style);
    }

    // ---- pointer ----

    pub fn press(&mut self, x: f32, y: f32, button: Button) {
        self.press_px(x * self.dpr, y * self.dpr, button);
    }

    pub fn motion(&mut self, x: f32, y: f32, mods: Mods) {
        self.motion_px(x * self.dpr, y * self.dpr, mods);
    }

    /// The left button went up.
    pub fn release(&mut self, x: f32, y: f32, mods: Mods) {
        self.release_button(x, y, mods, Button::Left);
    }

    /// A button went up. Only the button that began a drag ends it.
    pub fn release_button(&mut self, x: f32, y: f32, mods: Mods, button: Button) {
        if self.drag.is_some() && button != self.drag_button {
            return;
        }
        self.release_px(x * self.dpr, y * self.dpr, mods);
    }

    /// Ends the drag under way where the pointer last was, as a release there would. Anything that changes the
    /// marks or the picture calls this first, so a half-made mark is a whole one before it.
    pub fn finish_drag(&mut self) {
        if self.drag.is_some() {
            let (x, y) = self.pointer;
            self.release_px(x, y, Mods::default());
        }
    }

    fn press_px(&mut self, x: f32, y: f32, button: Button) {
        if self.drag.is_some() {
            return;
        }
        self.drag_button = button;
        self.pointer = (x, y);
        if button == Button::Middle || (button == Button::Left && self.hand) {
            self.drag = Some(Drag::Pan { last: (x, y) });
            return;
        }
        if button != Button::Left {
            return;
        }
        let p = self.at(x, y);
        let double = self
            .last_click
            .is_some_and(|(t, q)| t.elapsed() < DOUBLE_CLICK && q.dist(p) <= self.px(PICK_REACH));
        self.last_click = Some((Instant::now(), p));
        if let Some(e) = &self.editing
            && self.text_mark_at(p) == Some(e.id)
        {
            let id = e.id;
            self.place_caret(id, p, false);
            self.drag = Some(Drag::TextSelect);
            return;
        }
        if self.editing.is_some() {
            self.finish_text();
        }
        if double && let Some(id) = self.text_mark_at(p) {
            self.drag = None;
            self.begin_text(id, p);
            return;
        }
        let before = self.doc.clone();
        let style = self.style;
        // A drawing tool draws here; the mark made last is left alone from now.
        if self.tool != Tool::Select {
            self.selected = None;
        }
        match self.tool {
            Tool::Select => self.press_select(p, before),
            Tool::Arrow | Tool::Line => {
                let shape = if self.tool == Tool::Arrow {
                    Shape::Arrow { from: p, to: p }
                } else {
                    Shape::Line { from: p, to: p }
                };
                let id = self.doc.add(shape, style);
                self.drag = Some(Drag::Draw {
                    id,
                    start: p,
                    before,
                });
            }
            Tool::Rect | Tool::Ellipse | Tool::Redact => {
                let shape = match self.tool {
                    Tool::Rect => Shape::Rect { a: p, b: p },
                    Tool::Ellipse => Shape::Ellipse { a: p, b: p },
                    _ => Shape::Redact { a: p, b: p },
                };
                let id = self.doc.add(shape, style);
                self.drag = Some(Drag::Draw {
                    id,
                    start: p,
                    before,
                });
            }
            Tool::Pen | Tool::Highlighter => {
                let pts = vec![p];
                let shape = if self.tool == Tool::Pen {
                    Shape::Pen { pts }
                } else {
                    Shape::Highlight { pts }
                };
                let id = self.doc.add(shape, style);
                self.drag = Some(Drag::Draw {
                    id,
                    start: p,
                    before,
                });
            }
            Tool::Step => {
                self.selected = Some(self.doc.add(Shape::Step { at: p }, style));
                self.history.record(before);
            }
            Tool::Text => self.press_text(p, before),
            Tool::Crop => {
                let Some(frame) = self.crop_frame() else {
                    return;
                };
                self.drag = Some(match cropping::handle_at(frame, p, self.px(HANDLE_REACH)) {
                    Some(handle) => {
                        let at = cropping::handles(frame)
                            .into_iter()
                            .find(|(h, _)| *h == handle)
                            .map_or(p, |(_, at)| at);
                        Drag::CropHandle {
                            handle,
                            grab: Pt::new(at.x - p.x, at.y - p.y),
                        }
                    }
                    None => Drag::Crop {
                        start: p,
                        was: frame,
                    },
                });
            }
            Tool::Grab => {
                self.grab = Some(Rect::from_corners(p, p));
                self.drag = Some(Drag::Grab { start: p });
            }
        }
    }

    fn press_select(&mut self, p: Pt, before: Doc) {
        let hit_reach = self.px(HANDLE_REACH);
        if let Some(id) = self.selected
            && let Some(m) = self.doc.get(id)
            && let Some(handle) = hit::handle_at(m, p, hit_reach, &self.font)
        {
            let grab = hit::handles(m, &self.font)
                .into_iter()
                .find(|(h, _)| *h == handle)
                .map_or(Pt::new(0.0, 0.0), |(_, at)| Pt::new(at.x - p.x, at.y - p.y));
            self.drag = Some(Drag::Resize {
                id,
                handle,
                grab,
                before,
            });
            return;
        }
        self.selected = hit::topmost(&self.doc, p, self.px(PICK_REACH), &self.font);
        if let Some(id) = self.selected {
            self.drag = Some(Drag::Move {
                id,
                last: p,
                before,
            });
        }
    }

    /// The text mark under `p`, if the topmost mark there is one.
    fn text_mark_at(&self, p: Pt) -> Option<u32> {
        hit::topmost(&self.doc, p, 0.0, &self.font)
            .and_then(|id| self.doc.get(id))
            .filter(|m| matches!(m.shape, Shape::Text { .. }))
            .map(|m| m.id)
    }

    /// Starts editing the text mark `id` with the caret where `p` is.
    fn begin_text(&mut self, id: u32, p: Pt) {
        self.selected = None;
        self.editing = Some(Editing {
            id,
            before: self.doc.clone(),
            edit: TextEdit::at_end(""),
        });
        self.place_caret(id, p, false);
    }

    /// Moves the caret of the text being edited to the character nearest `p`; with `extend` the selection grows.
    fn place_caret(&mut self, id: u32, p: Pt, extend: bool) {
        let Some(m) = self.doc.get(id) else { return };
        let Shape::Text { at, text } = &m.shape else {
            return;
        };
        let size = m.style.text_size;
        let line = ((p.y - at.y) / (size * LINE_HEIGHT_FACTOR))
            .floor()
            .max(0.0) as usize;
        let index = TextEdit::index_at(text, line, p.x - at.x, size, &self.font);
        if let Some(e) = &mut self.editing {
            e.edit.caret = index;
            if !extend {
                e.edit.anchor = index;
            }
        }
    }

    fn press_text(&mut self, p: Pt, before: Doc) {
        let existing = self.text_mark_at(p);
        if let Some(id) = existing {
            self.begin_text(id, p);
            return;
        }
        let style = self.style;
        let id = self.doc.add(
            Shape::Text {
                at: p,
                text: String::new(),
            },
            style,
        );
        self.editing = Some(Editing {
            id,
            before,
            edit: TextEdit::at_end(""),
        });
    }

    fn motion_px(&mut self, x: f32, y: f32, mods: Mods) {
        self.pointer = (x, y);
        let p = self.at(x, y);
        let pen_step = self.px(PEN_STEP);
        let (w, h) = (self.pic.width as f32, self.pic.height as f32);
        let kept = self.kept_size();
        match &mut self.drag {
            None => {}
            Some(Drag::TextSelect) => {
                if let Some(id) = self.editing.as_ref().map(|e| e.id) {
                    self.place_caret(id, p, true);
                }
            }
            Some(Drag::Pan { last }) => {
                let (dx, dy) = (x - last.0, y - last.1);
                *last = (x, y);
                self.viewport.pan_by(dx, dy, kept.0, kept.1);
            }
            Some(Drag::Draw { id, start, .. }) => {
                let (id, start) = (*id, *start);
                if let Some(m) = self.doc.get_mut(id) {
                    match &mut m.shape {
                        Shape::Arrow { from, to } | Shape::Line { from, to } => {
                            *from = start;
                            *to = if mods.shift {
                                constrain::straight(start, p)
                            } else {
                                p
                            };
                        }
                        Shape::Rect { a, b } | Shape::Ellipse { a, b } | Shape::Redact { a, b } => {
                            *a = start;
                            *b = if mods.shift {
                                constrain::square(start, p)
                            } else {
                                p
                            };
                        }
                        Shape::Pen { pts } | Shape::Highlight { pts }
                            if pts
                                .last()
                                .is_none_or(|l| constrain::far_enough(*l, p, pen_step)) =>
                        {
                            pts.push(p);
                        }
                        _ => {}
                    }
                }
            }
            Some(Drag::Move { id, last, .. }) => {
                let (dx, dy) = (p.x - last.x, p.y - last.y);
                *last = p;
                let id = *id;
                if let Some(m) = self.doc.get_mut(id) {
                    m.translate(dx, dy);
                }
            }
            Some(Drag::Resize {
                id, handle, grab, ..
            }) => {
                let (id, handle) = (*id, *handle);
                let to = Pt::new(p.x + grab.x, p.y + grab.y);
                if let Some(mut m) = self.doc.get(id).cloned() {
                    hit::drag_handle(&mut m, handle, to, mods.shift, &self.font);
                    if let Some(slot) = self.doc.get_mut(id) {
                        *slot = m;
                    }
                }
            }
            Some(Drag::Grab { start }) => {
                let clamp = |p: Pt| Pt::new(p.x.clamp(0.0, w), p.y.clamp(0.0, h));
                self.grab = Some(Rect::from_corners(clamp(*start), clamp(p)));
            }
            Some(Drag::Crop { start, .. }) => {
                let mut q = if mods.shift {
                    constrain::square(*start, p)
                } else {
                    p
                };
                q = Pt::new(q.x.clamp(0.0, w), q.y.clamp(0.0, h));
                self.cropping = Some(Rect::from_corners(
                    Pt::new(start.x.clamp(0.0, w), start.y.clamp(0.0, h)),
                    q,
                ));
            }
            Some(Drag::CropHandle { handle, grab }) => {
                let to = Pt::new(p.x + grab.x, p.y + grab.y);
                if let Some(frame) = self.cropping {
                    self.cropping = Some(cropping::drag_handle(frame, *handle, to, w, h));
                }
            }
        }
    }

    fn release_px(&mut self, x: f32, y: f32, mods: Mods) {
        self.motion_px(x, y, mods);
        let min = self.px(MIN_DRAG);
        match self.drag.take() {
            None | Some(Drag::Pan { .. }) | Some(Drag::TextSelect) => {}
            Some(Drag::Draw { id, before, .. }) => {
                let big_enough = self.doc.get(id).is_some_and(|m| {
                    let b = m.bounds(&self.font);
                    match &m.shape {
                        Shape::Pen { pts } | Shape::Highlight { pts } => {
                            pts.len() > 1 || pts.is_empty()
                        }
                        Shape::Arrow { .. } | Shape::Line { .. } => {
                            b.width().hypot(b.height()) >= min
                        }
                        _ => b.width() >= min && b.height() >= min,
                    }
                });
                if big_enough {
                    self.covered_something |= self
                        .doc
                        .get(id)
                        .is_some_and(|m| matches!(m.shape, Shape::Redact { .. }));
                    self.history.record(before);
                    // The new mark stays selected: color, thickness and Delete act on it.
                    self.selected = Some(id);
                } else {
                    self.doc.remove(id);
                }
            }
            Some(Drag::Move { before, .. }) | Some(Drag::Resize { before, .. }) => {
                if self.doc != before {
                    self.history.record(before);
                }
            }
            Some(Drag::Grab { .. }) => {
                let area = self.grab.filter(|a| a.width() >= min && a.height() >= min);
                self.text_request = area;
                if area.is_none() {
                    self.grab = None;
                }
            }
            Some(Drag::Crop { was, .. }) => {
                if self.too_small(min) {
                    self.cropping = Some(was);
                }
            }
            Some(Drag::CropHandle { .. }) => {
                // A frame squeezed to nothing would keep nothing.
                if self.too_small(min) {
                    self.reset_crop_frame();
                }
            }
        }
    }

    fn too_small(&self, min: f32) -> bool {
        self.cropping
            .is_none_or(|c| c.width() < min || c.height() < min)
    }

    /// Wheel: zooms around the pointer. `lines` is positive when scrolling up (zoom in).
    pub fn wheel(&mut self, x: f32, y: f32, lines: f32) {
        let factor = 1.15f32.powf(lines.clamp(-10.0, 10.0));
        let (w, h) = self.kept_size();
        self.viewport
            .zoom_at(x * self.dpr, y * self.dpr, factor, w, h);
    }

    /// Two fingers or the wheel move a picture that does not fit: `dx` and `dy` are how far the picture goes, in
    /// logical pixels. A direction in which all of it shows stays where it is.
    pub fn scroll(&mut self, dx: f32, dy: f32) {
        let (w, h) = self.kept_size();
        let scale = self.viewport.view(w, h).scale;
        let across = w as f32 * scale > self.viewport.width;
        let down = h as f32 * scale > self.viewport.height;
        let dx = if across { dx * self.dpr } else { 0.0 };
        let dy = if down { dy * self.dpr } else { 0.0 };
        self.viewport.pan_by(dx, dy, w, h);
    }

    /// Selects the mark under the pointer, for its menu. False, and nothing changes, where there is none.
    pub fn select_at(&mut self, x: f32, y: f32) -> bool {
        self.finish_drag();
        self.finish_text();
        let p = self.at(x * self.dpr, y * self.dpr);
        let under = hit::topmost(&self.doc, p, self.px(PICK_REACH), &self.font);
        if under.is_some() {
            self.selected = under;
        }
        under.is_some()
    }

    // ---- keys and commands ----

    /// Runs the commands for a key press and returns the ones the interface carries out itself
    /// (copy, save, save as).
    pub fn key(&mut self, mods: Mods, key: Key) -> Vec<Cmd> {
        keys::route(self.editing.is_some(), mods, key)
            .into_iter()
            .filter_map(|c| self.apply(c))
            .collect()
    }

    /// Applies a command; those needing the file system or clipboard come back for the interface.
    pub fn apply(&mut self, cmd: Cmd) -> Option<Cmd> {
        match cmd {
            Cmd::Tool(t) => self.set_tool(t),
            Cmd::Undo => self.undo(),
            Cmd::Redo => self.redo(),
            Cmd::DeleteSelected => self.delete_selected(),
            Cmd::Deselect => {
                self.selected = None;
                self.cancel_crop();
                self.grab = None;
            }
            Cmd::ApplyCrop => self.apply_crop(),
            Cmd::Type(s) => self.edit_text(|t, e| e.insert(t, &s)),
            Cmd::Newline => self.edit_text(|t, e| e.insert(t, "\n")),
            Cmd::EraseChar => self.edit_text(|t, e| e.backspace(t)),
            Cmd::DeleteChar => self.edit_text(|t, e| e.delete(t)),
            Cmd::Caret(m, extend) => self.edit_text(|t, e| e.motion(t, m, extend)),
            Cmd::SelectAll => self.edit_text(|t, e| e.select_all(t)),
            Cmd::Paste => return Some(cmd),
            Cmd::FinishText => self.finish_text(),
            Cmd::CancelText => self.cancel_text(),
            Cmd::ZoomFit => {
                let (w, h) = self.kept_size();
                self.viewport.fit(w, h);
            }
            Cmd::ZoomIn => self.zoom(3.0),
            Cmd::ZoomOut => self.zoom(-3.0),
            Cmd::Copy
            | Cmd::CopyText
            | Cmd::Save
            | Cmd::SaveAs
            | Cmd::Open
            | Cmd::Close
            | Cmd::Shortcuts => return Some(cmd),
        }
        None
    }

    /// Zooms about the middle of the window by `lines` of the wheel.
    fn zoom(&mut self, lines: f32) {
        let (w, h) = (self.viewport.width, self.viewport.height);
        self.wheel(w / 2.0, h / 2.0, lines);
    }

    pub fn undo(&mut self) {
        self.finish_drag();
        self.finish_text();
        let was = self.kept();
        if self.history.undo(&mut self.doc) {
            self.drop_stale_selection();
            self.reset_crop_frame();
            self.refit(was);
        }
    }

    pub fn redo(&mut self) {
        self.finish_drag();
        self.finish_text();
        let was = self.kept();
        if self.history.redo(&mut self.doc) {
            self.drop_stale_selection();
            self.reset_crop_frame();
            self.refit(was);
        }
    }

    fn drop_stale_selection(&mut self) {
        if self.selected.is_some_and(|id| self.doc.get(id).is_none()) {
            self.selected = None;
        }
    }

    pub fn delete_selected(&mut self) {
        self.finish_drag();
        if let Some(id) = self.selected.take() {
            let before = self.doc.clone();
            if self.doc.remove(id) {
                self.history.record(before);
            }
        }
    }

    pub fn set_crop(&mut self, crop: Option<Rect>) {
        self.finish_drag();
        if self.doc.crop != crop {
            let was = self.kept();
            self.history.record(self.doc.clone());
            self.doc.crop = crop;
            self.reset_crop_frame();
            self.refit(was);
        }
    }

    fn edit_text(&mut self, change: impl FnOnce(&mut String, &mut TextEdit)) {
        let Some(e) = &mut self.editing else { return };
        if let Some(Shape::Text { text, .. }) = self.doc.get_mut(e.id).map(|m| &mut m.shape) {
            change(text, &mut e.edit);
        }
    }

    /// Types clipboard text into the text being edited.
    pub fn paste(&mut self, s: &str) {
        self.edit_text(|t, e| e.insert(t, s));
    }

    /// Keeps the typed text. An empty text mark is removed.
    pub fn finish_text(&mut self) {
        let Some(e) = self.editing.take() else { return };
        let empty = matches!(self.doc.get(e.id).map(|m| &m.shape), Some(Shape::Text { text, .. }) if text.is_empty());
        if empty {
            self.doc.remove(e.id);
        } else {
            self.selected = Some(e.id);
        }
        if self.doc != e.before {
            self.history.record(e.before);
        }
    }

    /// Throws away what this edit typed.
    pub fn cancel_text(&mut self) {
        let Some(e) = self.editing.take() else { return };
        self.doc = e.before;
    }

    // ---- result ----

    /// True when the marks include a redaction.
    pub fn has_redaction(&self) -> bool {
        self.doc
            .marks
            .iter()
            .any(|m| matches!(m.shape, Shape::Redact { .. }))
    }

    /// The redactions as they are now, or `None` while a drag is still moving things.
    pub fn redactions(&self) -> Option<Vec<(Shape, Style)>> {
        self.drag.is_none().then(|| {
            self.doc
                .marks
                .iter()
                .filter(|m| matches!(m.shape, Shape::Redact { .. }))
                .map(|m| (m.shape.clone(), m.style))
                .collect()
        })
    }

    // ---- drawing ----

    /// The window's pixels: the picture, the marks and the editing aids, as straight-alpha RGBA.
    pub fn frame(&mut self) -> (u32, u32, Vec<u8>) {
        let (w, h) = (
            self.viewport.width.round() as u32,
            self.viewport.height.round() as u32,
        );
        let view = self.view();
        let mut out = self
            .display
            .base(&self.pic, view, w, h, self.background)
            .to_vec();
        let mut layer = render::render_layer(&self.doc, view, w, h, &self.font);
        let size = (self.pic.width, self.pic.height);
        if let Some(frame) = self.crop_frame() {
            chrome::crop(&mut layer, frame, size, view, [0, 0, 0, 140]);
            chrome::crop_handles(&mut layer, frame, view, self.accent);
        } else if self.doc.crop.is_some() {
            let [r, g, b] = self.background;
            chrome::crop(&mut layer, self.kept(), size, view, [r, g, b, 255]);
        }
        if let Some(area) = self.grab {
            chrome::grab(&mut layer, area, view, self.accent);
        }
        if let Some(m) = self.selected.and_then(|id| self.doc.get(id)) {
            let handles = self.tool == Tool::Select;
            chrome::selection(&mut layer, m, view, &self.font, self.accent, handles);
        }
        if let Some((e, m)) = self
            .editing
            .as_ref()
            .and_then(|e| self.doc.get(e.id).map(|m| (e, m)))
        {
            chrome::caret(&mut layer, m, &e.edit, view, &self.font, self.accent);
        }
        render::composite(&mut out, 4, &layer);
        (w, h, out)
    }
}

#[path = "cropping.rs"]
pub(crate) mod cropping;
#[path = "session_saving.rs"]
mod saving;
pub use saving::{RenderJob, SaveDone, SaveJob, SaveOutcome, Saved};

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "session_text_tests.rs"]
mod text_tests;
