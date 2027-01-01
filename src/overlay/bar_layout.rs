//! Where every part of the toolbar goes, in logical pixels on the screen that shows it. Pure arithmetic on whole
//! pixels in multiples of four, so edges land on real pixels at scales 1, 1.25, 1.5 and 2.

use super::keys::help;
use super::layout::IRect;
use super::theme::Spacing;
use super::toolbar::KeysDone;
use crate::geometry::Point;
use crate::settings::{MakeSmaller, SaveTo, Timer};

/// Which of the four places "save to" can point at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Dest {
    Screenshots,
    Desktop,
    Clipboard,
    Other,
}

impl Dest {
    pub fn of(save_to: &SaveTo) -> Dest {
        match save_to {
            SaveTo::Screenshots => Dest::Screenshots,
            SaveTo::Desktop => Dest::Desktop,
            SaveTo::Clipboard => Dest::Clipboard,
            SaveTo::Folder(_) => Dest::Other,
        }
    }
}

/// The sound of a video.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sound {
    #[default]
    None,
    System,
    Microphone,
    Both,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PointerInVideo {
    Hide,
    #[default]
    Show,
    /// With a ring around it.
    Highlight,
}

/// The choices of which one is on, side by side in one row of the panel.
const SOUNDS: [Item; 4] = [
    Item::Sound(Sound::None),
    Item::Sound(Sound::System),
    Item::Sound(Sound::Microphone),
    Item::Sound(Sound::Both),
];
const POINTERS: [Item; 3] = [
    Item::PointerInVideo(PointerInVideo::Hide),
    Item::PointerInVideo(PointerInVideo::Show),
    Item::PointerInVideo(PointerInVideo::Highlight),
];
const SMALLER: [Item; 3] = [
    Item::Smaller(MakeSmaller::Off),
    Item::Smaller(MakeSmaller::H265),
    Item::Smaller(MakeSmaller::Av1),
];
const TIMERS: [Item; 3] = [
    Item::Timer(Timer::None),
    Item::Timer(Timer::Secs5),
    Item::Timer(Timer::Secs10),
];

/// The row of choices `item` is in, if it is in one.
pub fn choices(item: Item) -> Option<&'static [Item]> {
    match item {
        Item::Sound(_) => Some(&SOUNDS),
        Item::PointerInVideo(_) => Some(&POINTERS),
        Item::Smaller(_) => Some(&SMALLER),
        Item::Timer(_) => Some(&TIMERS),
        _ => None,
    }
}

/// The words on one of a row of choices.
pub fn choice_label(item: Item) -> String {
    match item {
        Item::Sound(Sound::None) => fl!("sound-none"),
        Item::Sound(Sound::System) => fl!("sound-system"),
        Item::Sound(Sound::Microphone) => fl!("sound-microphone"),
        Item::Sound(Sound::Both) => fl!("sound-both"),
        Item::PointerInVideo(PointerInVideo::Hide) => fl!("pointer-hide"),
        Item::PointerInVideo(PointerInVideo::Show) => fl!("pointer-show"),
        Item::PointerInVideo(PointerInVideo::Highlight) => fl!("pointer-highlight"),
        Item::Smaller(MakeSmaller::Off) => fl!("smaller-off"),
        Item::Smaller(MakeSmaller::H265) => "H.265".into(),
        Item::Smaller(MakeSmaller::Av1) => "AV1".into(),
        Item::Timer(t) => timer_label(t),
        _ => String::new(),
    }
}

/// Everything that can be pointed at or reached by key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Photo,
    Video,
    /// Records the region on show; only there for a video.
    Record,
    Screen,
    Window,
    Region,
    Options,
    /// The bar's last button: ends the selection, as Esc does.
    Cancel,
    Save(Dest),
    /// The row that opens the list under "With Ctrl".
    CtrlMenu,
    /// A choice in that list.
    CtrlTo(Dest),
    Timer(Timer),
    Sound(Sound),
    PointerInVideo(PointerInVideo),
    Smaller(MakeSmaller),
    /// Record in H.265; only there on a screen that H.264 cannot record at full size.
    H265,
    ShowPointer,
    Remember,
    ShowThumbnail,
    ShowMagnifier,
    CopyToClipboard,
    ShutterSound,
    /// The switch for the shortcuts that open this program.
    KeysSwitch,
    /// Opens the list of keys.
    Keys,
    SetUp,
    NotNow,
    Close,
    /// Takes back the shortcuts that were just set.
    Undo,
}

/// What the first-run line says.
#[derive(Clone, Debug, PartialEq)]
pub enum Offer {
    None,
    /// Asking whether to set up the keys.
    Ask,
    /// Asking whether to add the Ctrl keys to keys set up before them.
    AskCtrl,
    /// Showing what setting them up did.
    Done(KeysDone),
}

/// What a piece of text is for, which decides its size and color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextKind {
    Heading,
    Body,
    Muted,
    /// A key's name in the list of keys.
    Key,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub text: String,
    pub rect: IRect,
    pub kind: TextKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Metrics {
    pub pad: i32,
    pub inner: i32,
    pub item_h: i32,
    pub icon: i32,
    pub gap: i32,
    pub x_pad: i32,
    pub row_h: i32,
    pub panel_pad: i32,
    pub stack_gap: i32,
    pub margin_bottom: i32,
    pub margin_side: i32,
    pub tip_h: i32,
}

impl Metrics {
    pub fn new(space: &Spacing) -> Metrics {
        let [xxxs, xxs, xs, s, l, xl] =
            [space.xxxs, space.xxs, space.xs, space.s, space.l, space.xl].map(i32::from);
        // The bar's buttons and the panel's rows never get as small as the desktop's compact buttons.
        Metrics {
            pad: xxs,
            inner: xxxs,
            item_h: l.max(28),
            icon: if l < 32 { 16 } else { 20 },
            gap: xxs,
            x_pad: xs,
            row_h: (l + xxxs).max(28),
            panel_pad: xs,
            stack_gap: xxs,
            margin_bottom: xl,
            margin_side: s,
            tip_h: 20 + xxs,
        }
    }

    pub fn bar_h(&self) -> i32 {
        2 * self.pad + self.item_h + 2 * self.inner
    }
}

/// The part of the toolbar the screen shows, from a snapshot of its state.
pub struct Inputs<'a> {
    pub screen: (i32, i32),
    /// The selection is for a video.
    pub video: bool,
    /// The screen is too wide for H.264.
    pub wide: bool,
    pub offer: &'a Offer,
    /// Whether the options panel is open.
    pub panel_open: bool,
    /// Whether the open panel is the list of keys instead of the options.
    pub keys_open: bool,
    /// The first-run line is reserved in the surface even when it is closed again, so the surface keeps its size.
    pub reserve_offer: bool,
    /// What the keys switch says instead of its name.
    pub keys_note: Option<&'a str>,
    pub folder_name: Option<&'a str>,
    /// Whether the list under "With Ctrl" is open.
    pub ctrl_list: bool,
    /// Where Ctrl sends a picture now.
    pub ctrl_dest: Dest,
    pub ctrl_folder_name: Option<&'a str>,
    /// What the Options button says.
    pub options_label: &'a str,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    /// The toolbar's surface: everything below fits in it.
    pub bounds: IRect,
    pub bar: IRect,
    /// The wells of Photo and Video, and of the three modes.
    pub kinds: IRect,
    pub segments: IRect,
    pub offer: Option<IRect>,
    pub panel: Option<IRect>,
    /// The open list under "With Ctrl", which covers part of the panel.
    pub popup: Option<IRect>,
    /// Buttons and rows in the order Tab visits them.
    pub items: Vec<(Item, IRect)>,
    pub labels: Vec<Label>,
    /// What lies behind each row of choices.
    pub choice_rows: Vec<IRect>,
    pub icons_only: bool,
    pub options_label: String,
}

/// The Options button's label: a choice that changes what the next picture does is named beside it.
pub fn options_label(timer_seconds: u32, clipboard_only: bool) -> String {
    match (timer_seconds, clipboard_only) {
        (0, false) => fl!("options"),
        (0, true) => fl!("options-clipboard"),
        (seconds, false) => fl!("options-timed", seconds = seconds),
        (seconds, true) => fl!("options-timed-clipboard", seconds = seconds),
    }
}

pub fn up4(v: i32) -> i32 {
    (v + 3) / 4 * 4
}

/// The label of a bar button.
pub fn bar_label(item: Item) -> String {
    match item {
        Item::Photo => fl!("photo"),
        Item::Video => fl!("video"),
        Item::Record => fl!("record"),
        Item::Screen => fl!("screen"),
        Item::Window => fl!("window"),
        Item::Region => fl!("region"),
        _ => fl!("options"),
    }
}

/// The hint under a bar button.
pub fn tooltip(item: Item) -> Option<String> {
    Some(match item {
        Item::Photo => fl!("tip-photo"),
        Item::Video => fl!("tip-video"),
        Item::Record => fl!("tip-record"),
        Item::Screen => fl!("tip-screen"),
        Item::Window => fl!("tip-window"),
        Item::Region => fl!("tip-region"),
        Item::Options => fl!("tip-options"),
        Item::Cancel => fl!("tip-cancel"),
        _ => return None,
    })
}

pub fn save_label(dest: Dest, folder_name: Option<&str>) -> String {
    match dest {
        Dest::Screenshots => fl!("save-screenshots"),
        Dest::Desktop => fl!("desktop"),
        Dest::Clipboard => fl!("clipboard-only"),
        Dest::Other => match folder_name {
            Some(n) => fl!("other-folder-named", name = n),
            None => fl!("other-folder"),
        },
    }
}

/// The mark after its value that says a list opens.
pub const CTRL_ARROW: &str = "\u{203a}";

/// The value on the "With Ctrl" row.
pub fn ctrl_value(dest: Dest, folder_name: Option<&str>) -> String {
    let name = match dest {
        // The row is named, so the folder's own name is enough.
        Dest::Other => folder_name.map_or_else(|| save_label(dest, None), str::to_owned),
        _ => save_label(dest, None),
    };
    format!("{name}  {CTRL_ARROW}")
}

pub fn timer_label(t: Timer) -> String {
    match t {
        Timer::None => fl!("timer-none"),
        Timer::Secs5 => fl!("timer-seconds", seconds = 5),
        Timer::Secs10 => fl!("timer-seconds", seconds = 10),
    }
}

const HELP_LINE: i32 = 20;

/// Lays everything out. `width` is the logical width of body text; small text is measured with `small`.
pub fn layout(
    m: &Metrics,
    input: &Inputs,
    width: &dyn Fn(&str) -> i32,
    small: &dyn Fn(&str) -> i32,
) -> Layout {
    let (sw, sh) = input.screen;
    let max_w = (sw - 2 * m.margin_side).max(0);
    let button_w = |label: &str, icons_only: bool| {
        if icons_only {
            up4(2 * m.x_pad + m.icon)
        } else {
            up4(2 * m.x_pad + m.icon + m.gap + width(label))
        }
    };
    const KINDS: [Item; 2] = [Item::Photo, Item::Video];
    const MODES: [Item; 3] = [Item::Screen, Item::Window, Item::Region];
    let well_w = |items: &[Item], icons_only: bool| {
        let buttons: i32 = items
            .iter()
            .map(|i| button_w(&bar_label(*i), icons_only))
            .sum();
        buttons + 2 * m.inner
    };
    let bar_w = |icons_only: bool, options: &str, record: bool| {
        let record = if record {
            m.inner + button_w(&bar_label(Item::Record), icons_only)
        } else {
            0
        };
        m.pad
            + well_w(&KINDS, icons_only)
            + m.gap
            + well_w(&MODES, icons_only)
            + m.gap
            + button_w(options, icons_only)
            + record
            + m.inner
            + button_w("", true)
            + m.pad
    };
    let icons_only = bar_w(false, input.options_label, input.video) > max_w;
    let total_w = bar_w(icons_only, input.options_label, input.video);
    let plain_w = bar_w(icons_only, &fl!("options"), false);
    let bar_h = m.bar_h();
    // Centered as with the plain label: a longer one grows to the right, and nothing else moves.
    let plain_x = ((sw - plain_w) / 2).max(0) / 4 * 4;
    let bar_x = plain_x.min(((sw - total_w) / 4 * 4).max(0));
    let plain_right = plain_x + plain_w;
    let bar_y = (sh - m.margin_bottom - bar_h).max(0) / 4 * 4;
    let bar = IRect::new(bar_x, bar_y, total_w, bar_h);

    let mut items = Vec::new();
    let mut labels = Vec::new();
    let well_h = m.item_h + 2 * m.inner;
    let kinds = IRect::new(
        bar.x + m.pad,
        bar.y + m.pad,
        well_w(&KINDS, icons_only),
        well_h,
    );
    let segments = IRect::new(
        kinds.right() + m.gap,
        kinds.y,
        well_w(&MODES, icons_only),
        well_h,
    );
    for (well, inside) in [(kinds, &KINDS[..]), (segments, &MODES[..])] {
        let mut x = well.x + m.inner;
        for item in inside {
            let w = button_w(&bar_label(*item), icons_only);
            items.push((*item, IRect::new(x, well.y + m.inner, w, m.item_h)));
            x += w;
        }
    }
    let mut x = segments.right() + m.gap;
    let mut button = |item: Item, w: i32| {
        items.push((item, IRect::new(x, segments.y, w, segments.h)));
        x += w + m.inner;
    };
    button(Item::Options, button_w(input.options_label, icons_only));
    if input.video {
        button(Item::Record, button_w(&bar_label(Item::Record), icons_only));
    }
    button(Item::Cancel, button_w("", true));

    // The first-run line sits right above the bar: a line of text over its buttons, the same height before and
    // after the answer.
    let offer_h = up4(2 * m.panel_pad + 20 + m.stack_gap + m.item_h);
    let answer = match input.offer {
        Offer::Done(done) => done.text.as_str(),
        _ => "",
    };
    let question = match input.offer {
        Offer::AskCtrl => fl!("offer-question-ctrl"),
        _ => fl!("offer-question"),
    };
    let offer_w = up4((width(&question).max(width(answer)) + 2 * m.panel_pad)
        .max(plain_w)
        .min(max_w));
    let offer_rect = IRect::new(
        (plain_x + (plain_w - offer_w) / 2).clamp(0, (sw - offer_w).max(0)) / 4 * 4,
        (bar.y - m.stack_gap - offer_h).max(0),
        offer_w,
        offer_h,
    );
    let show_offer = !matches!(input.offer, Offer::None);
    let mut offer_items = Vec::new();
    let mut offer_labels = Vec::new();
    if show_offer {
        let inner_w = offer_rect.w - 2 * m.panel_pad;
        let text = match input.offer {
            Offer::Done(done) => done.text.clone(),
            _ => question,
        };
        offer_labels.push(Label {
            text,
            rect: IRect::new(
                offer_rect.x + m.panel_pad,
                offer_rect.y + m.panel_pad,
                inner_w,
                20,
            ),
            kind: TextKind::Body,
        });
        // The buttons, from the right edge.
        let buttons: Vec<(Item, String)> = match input.offer {
            Offer::Ask | Offer::AskCtrl => {
                vec![(Item::SetUp, fl!("set-up")), (Item::NotNow, fl!("not-now"))]
            }
            Offer::Done(done) => {
                let mut b = Vec::new();
                if done.failed {
                    b.push((Item::Close, fl!("ok")));
                }
                if done.undo {
                    b.push((Item::Undo, fl!("undo")));
                }
                b
            }
            Offer::None => Vec::new(),
        };
        let by = offer_rect.bottom() - m.panel_pad - m.item_h;
        let mut right = offer_rect.right() - m.panel_pad;
        // A lone Undo stays clear of where Set up was, so a double click cannot take the keys back.
        if matches!(input.offer, Offer::Done(done) if !done.failed) {
            right -= up4(width(&fl!("set-up")) + 2 * m.x_pad).max(64) + m.gap;
        }
        for (item, label) in buttons {
            let w = up4(width(&label) + 2 * m.x_pad).max(64);
            offer_items.push((item, IRect::new(right - w, by, w, m.item_h)));
            right -= w + m.gap;
        }
        offer_items.reverse();
    }

    // The options panel sits above the first-run line, or above the bar when there is none.
    let radio = m.icon;
    let rows: Vec<Dest> = vec![
        Dest::Screenshots,
        Dest::Desktop,
        Dest::Clipboard,
        Dest::Other,
    ];
    let row_text_w = rows
        .iter()
        .map(|d| width(&save_label(*d, input.folder_name)))
        .max()
        .unwrap_or(0);
    // A video has no timer, clipboard, shutter or choice of folder, and a photo has no sound, ring or codec. What both
    // have and a video hardly needs is under Photo only.
    let switches: Vec<Item> = [
        Item::H265,
        Item::ShowPointer,
        Item::Remember,
        Item::ShowThumbnail,
        Item::ShowMagnifier,
        Item::CopyToClipboard,
        Item::ShutterSound,
        Item::KeysSwitch,
    ]
    .into_iter()
    .filter(|i| match i {
        Item::H265 => input.video && input.wide,
        Item::ShowPointer
        | Item::ShowMagnifier
        | Item::CopyToClipboard
        | Item::ShutterSound
        | Item::KeysSwitch => !input.video,
        _ => true,
    })
    .collect();
    let toggles: Vec<String> = switches
        .iter()
        .map(|i| match i {
            Item::ShowPointer => fl!("show-pointer"),
            Item::H265 => fl!("record-h265"),
            Item::Remember => fl!("remember-selection"),
            Item::ShowThumbnail => fl!("show-thumbnail"),
            Item::ShowMagnifier => fl!("show-magnifier"),
            Item::CopyToClipboard => fl!("copy-to-clipboard"),
            Item::ShutterSound => fl!("shutter-sound"),
            _ => input
                .keys_note
                .map_or_else(|| fl!("keys-switch"), str::to_owned),
        })
        .collect();
    let toggle_w = toggles.iter().map(|t| width(t)).max().unwrap_or(0);
    let ctrl_text = ctrl_value(input.ctrl_dest, input.ctrl_folder_name);
    let ctrl_w = width(&fl!("with-ctrl")) + 2 * m.gap + width(&ctrl_text) - radio;
    let ctrl_list_w = rows
        .iter()
        .map(|d| width(&save_label(*d, input.ctrl_folder_name)))
        .max()
        .unwrap_or(0);
    // The rows of choices of a video, with their headings. The cells of a row are equally wide.
    let video_rows: [(String, &[Item]); 3] = [
        (fl!("sound"), &SOUNDS),
        (fl!("pointer"), &POINTERS),
        (fl!("make-smaller-when-done"), &SMALLER),
    ];
    let choices_w = video_rows
        .iter()
        .map(|(_, items)| {
            let cell = items.iter().map(|i| width(&choice_label(*i))).max();
            items.len() as i32 * up4(cell.unwrap_or(0) + 2 * m.gap) + 2 * m.inner - radio - m.gap
        })
        .max()
        .unwrap_or(0);
    let widest = if input.video {
        toggle_w.max(choices_w)
    } else {
        row_text_w.max(toggle_w).max(ctrl_w).max(ctrl_list_w)
    };
    let panel_w = up4((2 * m.panel_pad + radio + m.gap + widest)
        .max(280)
        .min(max_w.max(160)));
    let inner_w = panel_w - 2 * m.panel_pad;
    let heading_h = 24;
    // The first heading shares its line with the Keys button.
    let top_h = m.item_h;
    let timer_h = m.item_h + 2 * m.inner;
    let places_h = if input.video {
        // The first heading is in the top line, with room under the Keys button.
        top_h + m.inner - heading_h + 3 * (heading_h + timer_h + m.stack_gap)
    } else {
        top_h + 5 * m.row_h + m.stack_gap + heading_h + timer_h
    };
    let switches_h = toggles.len() as i32 * m.row_h;
    let between = if input.video { 0 } else { m.stack_gap };
    let tall_h = 2 * m.panel_pad + places_h + between + switches_h;
    // On a screen too short for one column above the bar, the switches go in a second one.
    let columns = if !input.video && tall_h > bar.y - m.stack_gap && 2 * panel_w <= max_w {
        2
    } else {
        1
    };
    let panel_h = if columns == 2 {
        2 * m.panel_pad + places_h.max(top_h + switches_h)
    } else {
        tall_h
    };
    // The list of keys: a heading and one line a key, in two columns.
    let help = help();
    let help_key_w = help.iter().map(|(k, _)| small(k)).max().unwrap_or(0);
    let help_what_w = help.iter().map(|(_, w)| small(w)).max().unwrap_or(0);
    let sheet_w = up4((2 * m.panel_pad + help_key_w + m.x_pad + help_what_w).min(max_w.max(160)));
    let sheet_h = 2 * m.panel_pad + heading_h + HELP_LINE * help.len() as i32;
    let shown_h = if input.keys_open { sheet_h } else { panel_h };
    // On a screen too short for the panel above the line, the line steps aside while the panel is open.
    let offer_shown = show_offer && !(input.panel_open && offer_rect.y - m.stack_gap - shown_h < 0);
    if offer_shown {
        items.extend(offer_items);
        labels.extend(offer_labels);
    }
    let stack_top = if offer_shown || (input.reserve_offer && !show_offer) {
        offer_rect.y
    } else {
        bar.y
    };
    let panel_rect = IRect::new(
        (plain_right - columns * panel_w).clamp(0, (sw - columns * panel_w).max(0)) / 4 * 4,
        (stack_top - m.stack_gap - panel_h).max(0),
        columns * panel_w,
        panel_h,
    );
    let mut panel_items = Vec::new();
    let mut panel_labels = Vec::new();
    let mut choice_rows = Vec::new();
    let mut popup = None;
    let mut popup_items = Vec::new();
    let mut choice_row = |items: &[Item], x: i32, y: i32, into: &mut Vec<(Item, IRect)>| {
        choice_rows.push(IRect::new(x, y, inner_w, timer_h));
        let cell = (inner_w - 2 * m.inner) / items.len() as i32 / 4 * 4;
        for (i, item) in items.iter().enumerate() {
            let x = x + m.inner + i as i32 * cell;
            into.push((*item, IRect::new(x, y + m.inner, cell, m.item_h)));
        }
    };
    {
        let px = panel_rect.x + m.panel_pad;
        let mut y = panel_rect.y + m.panel_pad;
        panel_labels.push(Label {
            text: if input.video {
                video_rows[0].0.clone()
            } else {
                fl!("save-to")
            },
            rect: IRect::new(px, y, inner_w, top_h),
            kind: TextKind::Heading,
        });
        y += top_h;
        if !input.video {
            for d in &rows {
                panel_items.push((Item::Save(*d), IRect::new(px, y, inner_w, m.row_h)));
                y += m.row_h;
            }
            panel_items.push((Item::CtrlMenu, IRect::new(px, y, inner_w, m.row_h)));
            y += m.row_h;
            if input.ctrl_list {
                let list_h = rows.len() as i32 * m.row_h + 2 * m.inner;
                // Over its row instead where the panel ends before the list does.
                let under = y + list_h <= panel_rect.bottom();
                let top = if under { y } else { y - m.row_h - list_h };
                let list = IRect::new(px, top, inner_w, list_h);
                popup = Some(list);
                for (i, d) in rows.iter().enumerate() {
                    popup_items.push((
                        Item::CtrlTo(*d),
                        IRect::new(
                            px + m.inner,
                            top + m.inner + i as i32 * m.row_h,
                            inner_w - 2 * m.inner,
                            m.row_h,
                        ),
                    ));
                }
            }
            y += m.stack_gap;
            panel_labels.push(Label {
                text: fl!("timer"),
                rect: IRect::new(px, y, inner_w, heading_h),
                kind: TextKind::Heading,
            });
            y += heading_h;
            choice_row(&TIMERS, px, y, &mut panel_items);
            y += timer_h + m.stack_gap;
        } else {
            y += m.inner;
            for (i, (heading, items)) in video_rows.iter().enumerate() {
                if i > 0 {
                    panel_labels.push(Label {
                        text: heading.clone(),
                        rect: IRect::new(px, y, inner_w, heading_h),
                        kind: TextKind::Heading,
                    });
                    y += heading_h;
                }
                choice_row(items, px, y, &mut panel_items);
                y += timer_h + m.stack_gap;
            }
        }
        let mut x = px;
        if columns == 2 {
            x += panel_w;
            y = panel_rect.y + m.panel_pad + top_h;
        }
        for item in &switches {
            panel_items.push((*item, IRect::new(x, y, inner_w, m.row_h)));
            y += m.row_h;
        }
        // The list of keys opens from the corner beside the first heading.
        let keys_w = up4(width(&fl!("keys-button")) + 2 * m.x_pad);
        panel_items.push((
            Item::Keys,
            IRect::new(
                panel_rect.right() - m.panel_pad - keys_w,
                panel_rect.y + m.panel_pad,
                keys_w,
                top_h,
            ),
        ));
    }
    let sheet_rect = IRect::new(
        (plain_right - sheet_w).clamp(0, (sw - sheet_w).max(0)) / 4 * 4,
        (stack_top - m.stack_gap - sheet_h).max(0),
        sheet_w,
        sheet_h,
    );
    let shown_rect = if input.keys_open {
        sheet_rect
    } else {
        panel_rect
    };
    let panel = input.panel_open.then_some(shown_rect);
    if input.panel_open && input.keys_open {
        let x = sheet_rect.x + m.panel_pad;
        let mut y = sheet_rect.y + m.panel_pad;
        let inner = sheet_w - 2 * m.panel_pad;
        labels.push(Label {
            text: fl!("keys-heading"),
            rect: IRect::new(x, y, inner, heading_h),
            kind: TextKind::Heading,
        });
        y += heading_h;
        let what_x = x + help_key_w + m.x_pad;
        for (key, what) in &help {
            labels.push(Label {
                text: key.clone(),
                rect: IRect::new(x, y, help_key_w, HELP_LINE),
                kind: TextKind::Key,
            });
            labels.push(Label {
                text: what.clone(),
                rect: IRect::new(what_x, y, (sheet_rect.right() - what_x).max(0), HELP_LINE),
                kind: TextKind::Muted,
            });
            y += HELP_LINE;
        }
    } else if input.panel_open {
        items.extend(panel_items);
        items.extend(popup_items);
        labels.extend(panel_labels);
    }

    let mut bounds = bar;
    let mut extend = |r: &IRect| {
        let x0 = bounds.x.min(r.x);
        let y0 = bounds.y.min(r.y);
        let x1 = bounds.right().max(r.right());
        let y1 = bounds.bottom().max(r.bottom());
        bounds = IRect::new(x0, y0, x1 - x0, y1 - y0);
    };
    extend(&panel_rect);
    extend(&sheet_rect);
    if input.reserve_offer || offer_shown {
        extend(&offer_rect);
    }
    // Room for the hint under a button.
    extend(&IRect::new(
        bar.x,
        bar.bottom(),
        bar.w,
        (sh - bar.bottom()).clamp(0, m.tip_h + 8),
    ));
    let bounds = IRect::new(bounds.x, bounds.y, up4(bounds.w), up4(bounds.h));
    Layout {
        bounds,
        bar,
        kinds,
        segments,
        offer: offer_shown.then_some(offer_rect),
        panel,
        popup: popup.filter(|_| input.panel_open && !input.keys_open),
        items,
        labels,
        choice_rows: if input.panel_open && !input.keys_open {
            choice_rows
        } else {
            Vec::new()
        },
        icons_only,
        options_label: input.options_label.to_owned(),
    }
}

/// Where the hint for `item` goes: under it, centered, kept on the screen.
pub fn tooltip_rect(
    layout: &Layout,
    item: Item,
    screen: (i32, i32),
    text_w: i32,
    m: &Metrics,
) -> Option<IRect> {
    let (_, r) = layout.items.iter().find(|(i, _)| *i == item)?;
    tooltip(item)?;
    let w = up4(text_w + 2 * m.x_pad);
    // The surface ends with the bar on the right, so the last button's hint stops there.
    let right = screen.0.min(layout.bar.right());
    let x = (r.x + (r.w - w) / 2).clamp(0, (right - w).max(0));
    Some(IRect::new(x, layout.bar.bottom() + 4, w, m.tip_h))
}

impl Layout {
    /// The item under `p`, if any.
    pub fn item_at(&self, p: Point) -> Option<Item> {
        // The open list lies over rows of the panel, which are not to be had through it.
        let listed = self.popup.as_ref().is_some_and(|r| contains(r, p));
        self.items
            .iter()
            .filter(|(i, _)| !listed || matches!(i, Item::CtrlTo(_)))
            .find(|(_, r)| contains(r, p))
            .map(|(i, _)| *i)
    }

    /// Whether `p` is on any visible part of the toolbar, buttons or not.
    pub fn covers(&self, p: Point) -> bool {
        self.boxes().any(|r| contains(&r, p))
    }

    /// The visible parts of the toolbar.
    pub fn boxes(&self) -> impl Iterator<Item = IRect> {
        [Some(self.bar), self.panel, self.offer]
            .into_iter()
            .flatten()
    }

    #[cfg(test)]
    pub fn rect_of(&self, item: Item) -> Option<IRect> {
        self.items.iter().find(|(i, _)| *i == item).map(|(_, r)| *r)
    }
}

fn contains(r: &IRect, p: Point) -> bool {
    p.x >= f64::from(r.x)
        && p.x < f64::from(r.right())
        && p.y >= f64::from(r.y)
        && p.y < f64::from(r.bottom())
}
