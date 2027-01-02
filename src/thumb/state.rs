//! What the thumbnails do: how long each stays, how the stack grows, what hovering, clicking, swiping and dragging
//! mean. Time and pointer positions come in as plain numbers and decisions go out as [`Effect`]s, so none of it
//! needs a compositor.

use std::time::Duration;

use super::layout::{
    MAX_CARDS, SLIDE_MS, button_rects, card_rect, deleted_rect, slide_in_offset, slide_out_offset,
    undo_rect,
};
use crate::geometry::{Point, Rect};
use crate::overlay::icons::Icon;

/// Milliseconds on a clock the caller chooses; only differences matter.
pub type Ms = u64;

/// How long an ignored thumbnail stays.
pub const SHOW_MS: Ms = 5000;
/// A press that moves less than this is still a click.
const SLOP: f64 = 6.0;
/// A swipe that ends this far to the right dismisses.
const SWIPE_DISMISS_DX: f64 = 80.0;
/// A shorter swipe dismisses if it was this fast, in logical pixels per millisecond.
const FLICK_MIN_DX: f64 = 24.0;
const FLICK_SPEED: f64 = 0.5;
/// How much of the end of a swipe counts as its speed.
const FLICK_WINDOW: Ms = 100;
/// A frame at 60 Hz, for as long as something moves.
const FRAME_MS: Ms = 16;
/// Presses are ignored this long after cards changed places, so a click aimed at one card cannot land on another.
const SHIFT_GUARD_MS: Ms = 400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Copy,
    CopyText,
    Pin,
    /// Shows the file in the file manager.
    Show,
    /// Opens the window that cuts a recording.
    Trim,
    /// Encodes a recording again, smaller.
    Shrink,
    Delete,
    /// On a picture that is only copied, in place of Delete.
    Save,
    /// On a deleted card only.
    Undo,
}

/// A card's buttons, top to bottom.
pub const BUTTONS: [Button; 5] = [
    Button::Copy,
    Button::CopyText,
    Button::Pin,
    Button::Show,
    Button::Delete,
];
/// Those of a picture that is only on the clipboard.
pub const UNSAVED_BUTTONS: [Button; 4] =
    [Button::Copy, Button::CopyText, Button::Pin, Button::Save];
/// Those of a recording.
pub const VIDEO_BUTTONS: [Button; 4] = [Button::Show, Button::Trim, Button::Shrink, Button::Delete];

/// What a card stands for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Contents {
    #[default]
    Saved,
    /// A picture that is only on the clipboard.
    Unsaved,
    Video(Option<Duration>),
}

impl Contents {
    fn buttons(self) -> &'static [Button] {
        match self {
            Contents::Saved => &BUTTONS,
            Contents::Unsaved => &UNSAVED_BUTTONS,
            Contents::Video(_) => &VIDEO_BUTTONS,
        }
    }

    /// The line a card has while it has nothing else to say.
    fn note(self) -> Option<Note> {
        match self {
            Contents::Saved => None,
            Contents::Unsaved => Some(Note::Unsaved),
            Contents::Video(length) => length.map(Note::Length),
        }
    }
}

/// A line on a card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    Saved,
    Copied,
    TextCopied,
    /// The picture is only on the clipboard.
    Unsaved,
    /// How long the recording is.
    Length(Duration),
    /// The recording is being made smaller.
    Shrinking,
}

impl Note {
    pub fn words(self) -> String {
        match self {
            Note::Saved => fl!("saved"),
            Note::Copied => fl!("copied"),
            Note::TextCopied => fl!("text-copied"),
            Note::Unsaved => fl!("copied-not-saved"),
            Note::Shrinking => fl!("making-smaller"),
            Note::Length(length) => crate::words::clock(length),
        }
    }
}

/// How long a line that answers a button stays.
pub const NOTE_MS: Ms = 2000;

/// The buttons of what is drawn at `card`, and where they are.
fn buttons_on(card: Rect, deleted: bool, contents: Contents) -> Vec<(Button, Rect)> {
    if deleted {
        vec![(Button::Undo, undo_rect(card))]
    } else {
        let buttons = contents.buttons();
        buttons
            .iter()
            .copied()
            .zip(button_rects(card, buttons.len()))
            .collect()
    }
}

impl Button {
    /// Its name, shown beside it under the pointer.
    pub fn label(self) -> String {
        match self {
            Button::Copy => fl!("copy"),
            Button::CopyText => fl!("copy-text"),
            Button::Pin => fl!("pin"),
            Button::Show => fl!("show-in-files"),
            Button::Trim => fl!("trim"),
            Button::Shrink => fl!("make-smaller"),
            Button::Delete => fl!("delete"),
            Button::Save => fl!("save"),
            Button::Undo => fl!("undo"),
        }
    }

    /// Its icon; Undo is written out instead.
    pub fn icon(self) -> Option<Icon> {
        let icon = match self {
            Button::Copy => Icon::Copy,
            Button::CopyText => Icon::CopyText,
            Button::Pin => Icon::Pin,
            Button::Show => Icon::Folder,
            Button::Trim => Icon::Trim,
            Button::Shrink => Icon::Shrink,
            Button::Delete => Icon::Delete,
            Button::Save => Icon::Save,
            Button::Undo => return None,
        };
        Some(icon)
    }
}

/// What a press that moved turns into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    /// The card follows the pointer to the right and goes away.
    Swipe,
    /// The picture is dragged into another app.
    Drag,
}

/// A press that moved `dx`, `dy` from where it began. Mostly rightward is a swipe; any other direction is a drag.
pub fn classify(dx: f64, dy: f64) -> Gesture {
    if dx > 0.0 && dx >= 2.0 * dy.abs() {
        Gesture::Swipe
    } else {
        Gesture::Drag
    }
}

/// Whether a swipe that ended `dx` to the right, moving at `speed` (logical pixels per millisecond), dismisses.
pub fn swipe_dismisses(dx: f64, speed: f64) -> bool {
    dx >= SWIPE_DISMISS_DX || (dx >= FLICK_MIN_DX && speed >= FLICK_SPEED)
}

/// What the caller must do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Open the picture in the editor.
    Open(u32),
    Copy(u32),
    /// Read the text in the picture and put it on the clipboard.
    CopyText(u32),
    Pin(u32),
    Delete(u32),
    /// Show the card's file in the file manager.
    Show(u32),
    /// Open the window that cuts the card's recording.
    Trim(u32),
    /// Make the card's recording smaller.
    Shrink(u32),
    /// Give a picture that is only copied its file.
    Save(u32),
    /// Take the picture back out of the trash.
    Undo(u32),
    /// Start dragging the picture into another app.
    Drag(u32),
    /// The card has left the screen; free what it held.
    Gone(u32),
}

struct Item {
    id: u32,
    /// The place it rests in, 0 the lowest. Places keep their gaps while the pointer is over the stack or a button
    /// is held, so a card never moves under the pointer.
    slot: usize,
    born: Ms,
    expires: Ms,
    /// When it began to slide out, and where it was then.
    leaving: Option<(Ms, f64)>,
    swipe_dx: f64,
    /// Being dragged into another app, or worked on; it stays until that ends.
    dragging: bool,
    /// Its picture is in the trash: it shows as "Deleted" with Undo.
    deleted: bool,
    /// The picture has no file.
    contents: Contents,
    /// A line said for a while, and until when.
    note: Option<(Note, Ms)>,
    /// The pointer has moved since the card appeared. A card that appears under a resting pointer is not hovered.
    armed: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Target {
    Body,
    Button(Button),
}

struct Press {
    id: u32,
    target: Target,
    start: Point,
    swiping: bool,
    /// Recent pointer x positions with their times, newest last.
    samples: Vec<(Ms, f64)>,
}

/// One card as it is drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub id: u32,
    pub slot: usize,
    pub card: Rect,
    pub hovered: bool,
    /// `card` is the box that says the picture was deleted.
    pub deleted: bool,
    /// Each button, where it is, and whether the pointer is on it.
    pub buttons: Vec<(Button, Rect, bool)>,
    /// A line across the foot of the picture.
    pub note: Option<Note>,
}

/// The cards of one screen.
#[derive(Default)]
pub struct Stack {
    items: Vec<Item>,
    next_id: u32,
    pointer: Option<Point>,
    press: Option<Press>,
    /// When cards last changed places.
    shifted: Option<Ms>,
}

impl Stack {
    pub fn new() -> Stack {
        Stack::default()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Adds a card above the others and returns its id and the ids of cards pushed off the bottom. A stack holds
    /// [`MAX_CARDS`]; the oldest goes at once.
    pub fn add(&mut self, now: Ms) -> (u32, Vec<u32>) {
        self.refresh_hover(now);
        let mut evicted = Vec::new();
        while self.items.len() >= MAX_CARDS {
            evicted.push(self.items.remove(0).id);
        }
        if self.press.as_ref().is_some_and(|p| evicted.contains(&p.id)) {
            self.press = None;
        }
        let top = self.items.iter().map(|i| i.slot + 1).max().unwrap_or(0);
        // A newer card goes above every older one; when there is no room left above, the others close up.
        let slot = if top < MAX_CARDS {
            top
        } else {
            self.compact(now);
            self.items.len()
        };
        let id = self.next_id;
        self.next_id += 1;
        self.items.push(Item {
            id,
            slot,
            dragging: false,
            deleted: false,
            contents: Contents::Saved,
            note: None,
            armed: false,
            born: now,
            expires: now + SHOW_MS,
            leaving: None,
            swipe_dx: 0.0,
        });
        (id, evicted)
    }

    /// Moves every card down into the lowest free places, keeping their order.
    fn compact(&mut self, now: Ms) {
        let mut moved = false;
        for (n, item) in self.items.iter_mut().enumerate() {
            moved |= item.slot != n;
            item.slot = n;
        }
        if moved {
            self.shifted = Some(now);
        }
    }

    /// The pointer is over the stack or a button is held: cards stay where they are.
    fn frozen(&self) -> bool {
        self.pointer.is_some() || self.press.is_some()
    }

    /// Says what a card stands for, which decides its buttons and its line.
    pub fn set_contents(&mut self, id: u32, contents: Contents) {
        if let Some(i) = self.index_of(id) {
            self.items[i].contents = contents;
        }
    }

    /// A copied picture got its file: the card is a saved one from now, and says so.
    pub fn saved(&mut self, id: u32, now: Ms) {
        self.set_contents(id, Contents::Saved);
        self.say(id, Note::Saved, now);
        // The second click of a double click must not press the button that took Save's place.
        self.shifted = Some(now);
    }

    /// Says `text` on a card for [`NOTE_MS`], and keeps the card [`SHOW_MS`] from now.
    pub fn say(&mut self, id: u32, text: Note, now: Ms) {
        if let Some(i) = self.index_of(id) {
            let item = &mut self.items[i];
            item.note = Some((text, now + NOTE_MS));
            item.expires = now + SHOW_MS;
        }
    }

    /// Takes every card off at once and returns their ids.
    pub fn clear(&mut self) -> Vec<u32> {
        self.press = None;
        self.items.drain(..).map(|i| i.id).collect()
    }

    /// Turns a card into "Deleted" with Undo, for [`SHOW_MS`].
    pub fn deleted(&mut self, id: u32, now: Ms) {
        self.turn(id, now, true);
    }

    /// Turns a deleted card back into its picture.
    pub fn restored(&mut self, id: u32, now: Ms) {
        self.turn(id, now, false);
    }

    fn turn(&mut self, id: u32, now: Ms, deleted: bool) {
        let Some(i) = self.index_of(id) else {
            return;
        };
        let item = &mut self.items[i];
        item.deleted = deleted;
        item.dragging = false;
        item.leaving = None;
        item.swipe_dx = 0.0;
        item.expires = now + SHOW_MS;
        // The second click of a double click must not press what has just appeared.
        self.shifted = Some(now);
        if self.press.as_ref().is_some_and(|p| p.id == id) {
            self.press = None;
        }
    }

    /// Marks a card as being dragged away or worked on, so it does not expire meanwhile, or clears the mark.
    pub fn set_dragging(&mut self, id: u32, on: bool) {
        if let Some(i) = self.index_of(id) {
            self.items[i].dragging = on;
        }
    }

    /// Gives every card that is not leaving a fresh [`SHOW_MS`], for when they come back after being hidden.
    pub fn restart_timers(&mut self, now: Ms) {
        for item in self.items.iter_mut().filter(|i| i.leaving.is_none()) {
            item.expires = now + SHOW_MS;
        }
    }

    /// How far right of its resting place the card is drawn.
    fn offset(&self, item: &Item, now: Ms) -> f64 {
        match item.leaving {
            Some((since, from)) => slide_out_offset(from, now.saturating_sub(since)),
            None if item.swipe_dx > 0.0 => item.swipe_dx,
            None => slide_in_offset(now.saturating_sub(item.born)),
        }
    }

    fn card(&self, index: usize, now: Ms) -> Rect {
        let mut r = card_rect(self.items[index].slot);
        if self.items[index].deleted {
            r = deleted_rect(r);
        }
        r.x += self.offset(&self.items[index], now);
        r
    }

    fn index_of(&self, id: u32) -> Option<usize> {
        self.items.iter().position(|i| i.id == id)
    }

    /// The live card under `p`.
    fn hit(&self, p: Point, now: Ms) -> Option<usize> {
        (0..self.items.len())
            .find(|&i| self.items[i].leaving.is_none() && self.card(i, now).contains(p))
    }

    fn hovered_index(&self, now: Ms) -> Option<usize> {
        self.pointer
            .and_then(|p| self.hit(p, now))
            .filter(|&i| self.items[i].armed)
    }

    /// A card under the pointer, or held by a press, has [`SHOW_MS`] left from now.
    fn refresh_hover(&mut self, now: Ms) {
        let hovered = self.hovered_index(now);
        let held = self.press.as_ref().and_then(|p| self.index_of(p.id));
        for i in [hovered, held].into_iter().flatten() {
            if self.items[i].leaving.is_none() {
                self.items[i].expires = now + SHOW_MS;
            }
        }
    }

    fn begin_leaving(&mut self, index: usize, now: Ms) {
        if self.items[index].leaving.is_none() {
            let from = self.offset(&self.items[index], now);
            self.items[index].leaving = Some((now, from));
            self.items[index].swipe_dx = 0.0;
        }
    }

    /// Slides a card away, as after one of its buttons.
    pub fn dismiss(&mut self, id: u32, now: Ms) {
        if let Some(i) = self.index_of(id) {
            self.begin_leaving(i, now);
        }
    }

    /// Starts the slide of cards whose time is up and removes those that have slid out.
    pub fn tick(&mut self, now: Ms) -> Vec<Effect> {
        self.refresh_hover(now);
        for i in 0..self.items.len() {
            if self.items[i].leaving.is_none()
                && !self.items[i].dragging
                && now >= self.items[i].expires
            {
                self.begin_leaving(i, now);
            }
        }
        let mut gone = Vec::new();
        self.items.retain(|item| match item.leaving {
            Some((since, _)) if now >= since + SLIDE_MS => {
                gone.push(Effect::Gone(item.id));
                false
            }
            _ => true,
        });
        if let Some(p) = &self.press
            && self.index_of(p.id).is_none()
        {
            self.press = None;
        }
        if !self.frozen() {
            self.compact(now);
        }
        gone
    }

    /// When the caller should call [`tick`](Stack::tick) next, as milliseconds from `now`; `None` when only an
    /// input event can change anything.
    pub fn next_wake(&self, now: Ms) -> Option<Ms> {
        let mut wake: Option<Ms> = None;
        let mut sooner = |ms: Ms| wake = Some(wake.map_or(ms, |w| w.min(ms)));
        let hovered = self.hovered_index(now);
        for (i, item) in self.items.iter().enumerate() {
            if let Some((_, until)) = item.note.filter(|(_, until)| *until > now) {
                sooner(until - now);
            }
            let animating =
                item.leaving.is_some() || now < item.born + SLIDE_MS || item.swipe_dx > 0.0;
            if animating {
                sooner(FRAME_MS);
            } else if hovered != Some(i)
                && !item.dragging
                && self.press.as_ref().is_none_or(|p| p.id != item.id)
            {
                sooner(item.expires.saturating_sub(now));
            }
        }
        wake
    }

    /// Everything to draw, lowest card first.
    pub fn views(&self, now: Ms) -> Vec<View> {
        let hovered = self.hovered_index(now);
        (0..self.items.len())
            .map(|i| {
                let card = self.card(i, now);
                let pointer = self.pointer.filter(|_| hovered == Some(i));
                let deleted = self.items[i].deleted;
                let item = &self.items[i];
                let note = item
                    .note
                    .filter(|(_, until)| *until > now)
                    .map(|(text, _)| text)
                    .or_else(|| item.contents.note());
                let buttons = buttons_on(card, deleted, item.contents)
                    .into_iter()
                    .map(|(b, r)| (b, r, pointer.is_some_and(|p| r.contains(p))))
                    .collect();
                View {
                    id: self.items[i].id,
                    slot: self.items[i].slot,
                    card,
                    hovered: hovered == Some(i),
                    deleted,
                    buttons,
                    note: note.filter(|_| !deleted),
                }
            })
            .collect()
    }

    /// The pointer moved to `p`. `at` is the compositor's time stamp of the event, which is what a flick's speed
    /// is measured with; `now` is the caller's clock.
    pub fn pointer_move(&mut self, now: Ms, at: Ms, p: Point) -> Vec<Effect> {
        self.refresh_hover(now);
        if self.pointer != Some(p) {
            for item in &mut self.items {
                item.armed = true;
            }
        }
        self.pointer = Some(p);
        self.refresh_hover(now);
        let mut effects = Vec::new();
        let Some(press) = &mut self.press else {
            return effects;
        };
        if press.target != Target::Body {
            return effects;
        }
        // With no file there is nothing to drag into another app; the card can still be swiped away.
        let unsaved = self
            .items
            .iter()
            .any(|i| i.id == press.id && i.contents == Contents::Unsaved);
        let (dx, dy) = (p.x - press.start.x, p.y - press.start.y);
        if !press.swiping && dx.hypot(dy) > SLOP {
            match classify(dx, dy) {
                Gesture::Swipe => press.swiping = true,
                Gesture::Drag if unsaved => {}
                Gesture::Drag => {
                    effects.push(Effect::Drag(press.id));
                    self.press = None;
                    return effects;
                }
            }
        }
        if press.swiping {
            press.samples.push((at, p.x));
            press
                .samples
                .retain(|(t, _)| at.saturating_sub(*t) <= FLICK_WINDOW);
            let id = press.id;
            if let Some(i) = self.index_of(id) {
                self.items[i].swipe_dx = dx.max(0.0);
            }
        }
        effects
    }

    /// The pointer entered the screen's surface at `p`. It does not count as hovering until it moves.
    pub fn pointer_enter(&mut self, p: Point) {
        self.pointer = Some(p);
    }

    /// The pointer left the screen's surface.
    pub fn pointer_leave(&mut self, now: Ms) {
        self.refresh_hover(now);
        self.pointer = None;
    }

    /// The surface is gone, so is every pointer and button state it had; a card is hovered again only after the
    /// pointer moves.
    pub fn forget_pointer(&mut self) {
        self.pointer = None;
        self.press = None;
        for item in &mut self.items {
            item.armed = false;
        }
    }

    /// The primary button went down at `p`. Returns whether a card took it.
    pub fn press(&mut self, now: Ms, at: Ms, p: Point) -> bool {
        self.refresh_hover(now);
        self.pointer = Some(p);
        if self.shifted.is_some_and(|t| now < t + SHIFT_GUARD_MS) {
            return false;
        }
        let Some(i) = self.hit(p, now) else {
            return false;
        };
        self.items[i].armed = true;
        let card = self.card(i, now);
        let target = buttons_on(card, self.items[i].deleted, self.items[i].contents)
            .into_iter()
            .find(|(_, r)| r.contains(p))
            .map_or(Target::Body, |(b, _)| Target::Button(b));
        // The body of a deleted card is no picture: it does not open, drag or swipe.
        if self.items[i].deleted && target == Target::Body {
            return false;
        }
        self.press = Some(Press {
            id: self.items[i].id,
            target,
            start: p,
            swiping: false,
            samples: vec![(at, p.x)],
        });
        true
    }

    /// The primary button went up at `p`. A button's effect leaves the card where it is; the caller dismisses it
    /// once the action has worked.
    pub fn release(&mut self, now: Ms, at: Ms, p: Point) -> Vec<Effect> {
        self.refresh_hover(now);
        self.pointer = Some(p);
        let Some(press) = self.press.take() else {
            return Vec::new();
        };
        let Some(i) = self.index_of(press.id) else {
            return Vec::new();
        };
        let id = press.id;
        if press.swiping {
            let dx = self.items[i].swipe_dx;
            // Only the last moments before the release count: a swipe that stopped and was held is not a flick.
            let recent: Vec<&(Ms, f64)> = press
                .samples
                .iter()
                .filter(|(t, _)| at.saturating_sub(*t) <= FLICK_WINDOW)
                .collect();
            let speed = match (recent.first(), recent.last()) {
                (Some((t0, x0)), Some((t1, x1))) if t1 > t0 => (x1 - x0) / (t1 - t0) as f64,
                // Two samples in the same millisecond: as fast as the clock can say.
                (Some((_, x0)), Some((_, x1))) if x1 != x0 => (x1 - x0) / 1.0,
                _ => 0.0,
            };
            if swipe_dismisses(dx, speed) {
                self.begin_leaving(i, now);
            } else {
                self.items[i].swipe_dx = 0.0;
            }
            return Vec::new();
        }
        let card = self.card(i, now);
        let effect = match press.target {
            // The editor works on a file, so a picture without one does not open until it is saved.
            Target::Body if card.contains(p) && self.items[i].contents != Contents::Unsaved => {
                Some(Effect::Open(id))
            }
            Target::Button(b) => {
                let on = buttons_on(card, self.items[i].deleted, self.items[i].contents)
                    .into_iter()
                    .any(|(x, r)| x == b && r.contains(p));
                on.then_some(match b {
                    Button::Copy => Effect::Copy(id),
                    Button::CopyText => Effect::CopyText(id),
                    Button::Pin => Effect::Pin(id),
                    Button::Show => Effect::Show(id),
                    Button::Trim => Effect::Trim(id),
                    Button::Shrink => Effect::Shrink(id),
                    Button::Delete => Effect::Delete(id),
                    Button::Save => Effect::Save(id),
                    Button::Undo => Effect::Undo(id),
                })
            }
            Target::Body => None,
        };
        effect.into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(slot: usize, dx: f64, dy: f64) -> Point {
        let r = card_rect(slot);
        Point::new(r.x + dx, r.y + dy)
    }

    /// A stack with one card that has finished sliding in.
    fn one() -> (Stack, u32) {
        let mut s = Stack::new();
        let (id, _) = s.add(0);
        (s, id)
    }

    #[test]
    fn an_ignored_card_slides_out_after_five_seconds_and_is_gone_after_the_slide() {
        let (mut s, id) = one();
        assert!(s.tick(4999).is_empty());
        assert!(s.views(4999)[0].card.x == card_rect(0).x);
        assert!(s.tick(5000).is_empty());
        assert!(s.views(5100)[0].card.x > card_rect(0).x);
        assert!(s.tick(5000 + SLIDE_MS - 1).is_empty());
        assert_eq!(s.tick(5000 + SLIDE_MS), vec![Effect::Gone(id)]);
        assert!(s.is_empty());
    }

    #[test]
    fn hovering_keeps_a_card_and_leaving_gives_it_five_more_seconds() {
        let (mut s, id) = one();
        s.pointer_move(1000, 1000, at(0, 50.0, 50.0));
        assert!(s.tick(8000).is_empty());
        assert!(s.tick(20000).is_empty());
        assert_eq!(s.views(20000)[0].card, card_rect(0));
        s.pointer_leave(30000);
        assert!(s.tick(34999).is_empty());
        assert_eq!(s.views(34999)[0].card, card_rect(0));
        s.tick(35000);
        assert!(s.views(35100)[0].card.x > card_rect(0).x);
        assert_eq!(s.tick(35000 + SLIDE_MS), vec![Effect::Gone(id)]);
    }

    #[test]
    fn the_hovered_card_does_not_move_when_the_cards_below_expire() {
        // The pointer rests on the upper of two settled cards while the lower one expires.
        let mut s = Stack::new();
        s.add(0);
        let (b, _) = s.add(1000);
        s.tick(2000);
        s.pointer_move(2000, 2000, at(1, 100.0, 30.0));
        s.tick(SHOW_MS + 1);
        s.tick(SHOW_MS + 1 + SLIDE_MS);
        let v = s.views(SHOW_MS + 1 + SLIDE_MS);
        assert_eq!((v.len(), v[0].id, v[0].card), (1, b, card_rect(1)));
    }

    #[test]
    fn a_second_capture_stacks_above_and_a_fourth_pushes_the_first_off() {
        let mut s = Stack::new();
        let (a, _) = s.add(0);
        let (b, _) = s.add(1000);
        let (c, _) = s.add(2000);
        let v = s.views(3000);
        assert_eq!(v.iter().map(|x| x.id).collect::<Vec<_>>(), vec![a, b, c]);
        assert_eq!(v[1].card, card_rect(1));
        assert_eq!(v[2].card, card_rect(2));
        let (d, evicted) = s.add(3000);
        assert_eq!(evicted, vec![a]);
        let v = s.views(4000);
        assert_eq!(v.iter().map(|x| x.id).collect::<Vec<_>>(), vec![b, c, d]);
        assert_eq!(v[0].card, card_rect(0));
        assert_eq!(s.len(), 3);
    }

    fn center(r: Rect) -> Point {
        Point::new(r.x + r.w / 2.0, r.y + r.h / 2.0)
    }

    #[test]
    fn each_button_gives_its_own_effect_when_pressed_and_released_on_it() {
        for (slot, want) in [
            (0, Effect::Copy(0)),
            (1, Effect::CopyText(0)),
            (2, Effect::Pin(0)),
            (3, Effect::Show(0)),
            (4, Effect::Delete(0)),
        ] {
            let (mut s, id) = one();
            s.tick(1000);
            s.pointer_move(1000, 1000, at(0, 100.0, 30.0));
            let p = center(s.views(1000)[0].buttons[slot].1);
            s.pointer_move(1000, 1000, p);
            assert!(s.press(1000, 1000, p));
            assert_eq!(s.release(1050, 1050, p), vec![want]);
            assert_eq!(s.views(1300)[0].card, card_rect(0), "stays until dismissed");
            s.dismiss(id, 1050);
            assert!(
                s.views(1300)[0].card.x > card_rect(0).x,
                "button {slot} leaves the card"
            );
        }
    }

    #[test]
    fn a_button_press_released_elsewhere_does_nothing() {
        let (mut s, _) = one();
        s.tick(1000);
        s.pointer_move(1000, 1000, at(0, 100.0, 30.0));
        let p = center(s.views(1000)[0].buttons[2].1);
        s.pointer_move(1000, 1000, p);
        s.press(1000, 1000, p);
        assert!(s.release(1050, 1050, at(0, 100.0, 30.0)).is_empty());
        assert_eq!(s.views(1300)[0].card, card_rect(0));
    }

    #[test]
    fn a_press_outside_every_card_is_not_taken() {
        let (mut s, _) = one();
        assert!(!s.press(10, 10, Point::new(1.0, 1.0)));
        assert!(s.release(20, 20, Point::new(1.0, 1.0)).is_empty());
    }

    #[test]
    fn a_slow_short_swipe_snaps_back_and_a_long_one_dismisses() {
        let (mut s, id) = one();
        s.tick(1000);
        let p = at(0, 100.0, 30.0);
        s.pointer_move(1000, 1000, p);
        s.press(1000, 1000, p);
        s.pointer_move(1500, 1500, Point::new(p.x + 10.0, p.y));
        s.pointer_move(2500, 2500, Point::new(p.x + 40.0, p.y + 3.0));
        // The card follows the pointer.
        assert_eq!(s.views(2500)[0].card.x, card_rect(0).x + 40.0);
        assert!(
            s.release(3000, 3000, Point::new(p.x + 40.0, p.y + 3.0))
                .is_empty()
        );
        assert_eq!(s.views(3000)[0].card, card_rect(0));

        s.pointer_move(3100, 3100, p);
        s.press(3100, 3100, p);
        s.pointer_move(3600, 3600, Point::new(p.x + 50.0, p.y));
        s.pointer_move(4100, 4100, Point::new(p.x + 90.0, p.y));
        s.release(4200, 4200, Point::new(p.x + 90.0, p.y));
        // It carries on from where the swipe left it.
        assert_eq!(s.views(4200)[0].card.x, card_rect(0).x + 90.0);
        assert_eq!(s.tick(4200 + SLIDE_MS), vec![Effect::Gone(id)]);
    }

    #[test]
    fn a_press_right_after_cards_changed_places_is_ignored_for_400_ms() {
        let mut s = Stack::new();
        for t in [0, 100, 200] {
            s.add(t);
        }
        s.tick(1000);
        // The fourth evicts the oldest and everything closes up.
        s.add(2000);
        s.tick(2300);
        let p = at(0, 100.0, 30.0);
        assert!(!s.press(2300, 2300, p), "399 ms after the shift");
        assert!(!s.press(2399, 2399, p));
        assert!(s.press(2400, 2400, p));
    }

    #[test]
    fn a_dragged_card_does_not_expire_until_the_drag_ends() {
        let (mut s, id) = one();
        s.set_dragging(id, true);
        s.tick(60_000);
        assert_eq!(s.len(), 1);
        assert_eq!(s.next_wake(60_000), None);
        s.set_dragging(id, false);
        s.restart_timers(60_000);
        s.tick(60_000 + SHOW_MS);
        s.tick(60_000 + SHOW_MS + SLIDE_MS);
        assert_eq!(s.len(), 0);
    }

    fn click(s: &mut Stack, now: Ms, p: Point) -> Vec<Effect> {
        s.press(now, now, p);
        s.release(now + 20, now + 20, p)
    }

    #[test]
    fn undo_is_pressed_on_the_deleted_box_and_the_card_comes_back() {
        let (mut s, id) = one();
        s.deleted(id, 1000);
        // Undo is 64 x 28, 6 in from the box's right end.
        let undo = at(0, 274.0 - 38.0, 94.0);
        assert_eq!(click(&mut s, 2000, undo), vec![Effect::Undo(id)]);
        // The words beside it do nothing, and neither does the empty part of the card's place.
        assert!(click(&mut s, 2100, at(0, 130.0, 94.0)).is_empty());
        assert!(click(&mut s, 2200, at(0, 50.0, 20.0)).is_empty());
        s.restored(id, 3000);
        let v = &s.views(3000)[0];
        assert!(!v.deleted);
        assert_eq!(v.card, card_rect(0));
        assert!(s.tick(7999).is_empty());
        assert_eq!(s.views(7999)[0].card, card_rect(0));
    }

    #[test]
    fn a_second_click_right_after_delete_does_not_press_undo() {
        let (mut s, id) = one();
        s.deleted(id, 1000);
        assert!(click(&mut s, 1300, at(0, 274.0 - 38.0, 94.0)).is_empty());
    }
}
