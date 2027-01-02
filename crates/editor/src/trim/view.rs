//! What the trim window shows.

use std::collections::HashMap;

use cosmic::iced::core::keyboard::{Key, Modifiers};
use cosmic::iced::widget::stack;
use cosmic::iced::{Alignment, ContentFit, Length, Padding};
use cosmic::widget::menu::key_bind::Modifier;
use cosmic::widget::menu::{self, ItemHeight, ItemWidth, KeyBind};
use cosmic::widget::{self, popover};
use cosmic::{Application, Apply, Element, theme};
use cosmic_ext_parts::drawer::{self, drawer as with};

use super::strip::{self, Strip};
use super::{App, BUBBLE, Cmd, Making, Message, RATES, SECOND, WIDTHS};
use crate::app::{CLOSE_CANCEL, CLOSE_DISCARD, CLOSE_SAVE};
use crate::help::{Drawer, NAME};

/// Below this width the buttons take a row of their own.
const NARROW: f32 = 600.0;
/// The times under the timeline.
const MARKS: usize = 5;

/// The commands with a key: whether it goes with Ctrl, with Shift, and its letter.
const KEYS: [(Cmd, bool, bool, char); 13] = [
    (Cmd::Save, true, false, 's'),
    (Cmd::SaveAs, true, true, 's'),
    (Cmd::Gif, true, false, 'g'),
    (Cmd::Close, true, false, 'q'),
    (Cmd::Close, true, false, 'w'),
    (Cmd::Undo, true, false, 'z'),
    (Cmd::Redo, true, true, 'z'),
    (Cmd::Redo, true, false, 'y'),
    (Cmd::StartHere, false, false, 'i'),
    (Cmd::StopHere, false, false, 'o'),
    (Cmd::KeepAll, true, false, 'a'),
    (Cmd::Play, false, false, ' '),
    (Cmd::Keys, true, false, '/'),
];

pub fn command_of(key: &Key, modifiers: Modifiers) -> Option<Cmd> {
    let Key::Character(c) = key else { return None };
    let letter = c.chars().next()?.to_ascii_lowercase();
    let held = (modifiers.control(), modifiers.shift());
    KEYS.iter()
        .find(|(_, ctrl, shift, l)| (*ctrl, *shift) == held && *l == letter)
        .filter(|_| !modifiers.alt())
        .map(|(cmd, ..)| *cmd)
}

impl menu::Action for Cmd {
    type Message = Message;

    fn message(&self) -> Message {
        Message::Run(*self)
    }
}

fn menu_keys() -> HashMap<KeyBind, Cmd> {
    let mut keys = HashMap::new();
    for (i, (cmd, ctrl, shift, letter)) in KEYS.iter().enumerate() {
        // The first key of a command is the one its menu entry names.
        if KEYS[..i].iter().any(|(c, ..)| c == cmd) {
            continue;
        }
        let modifiers = [(*ctrl, Modifier::Ctrl), (*shift, Modifier::Shift)];
        let bind = KeyBind {
            modifiers: modifiers
                .into_iter()
                .filter(|(h, _)| *h)
                .map(|(_, m)| m)
                .collect(),
            key: Key::Character(letter.to_string().into()),
        };
        keys.insert(bind, *cmd);
    }
    keys
}

static MENU_KEYS: std::sync::LazyLock<HashMap<KeyBind, Cmd>> = std::sync::LazyLock::new(menu_keys);

pub fn menu_bar(app: &App) -> Element<'_, Message> {
    let item = |label: String, cmd: Cmd, enabled: bool| match enabled {
        true => menu::Item::Button(label, None, cmd),
        false => menu::Item::ButtonDisabled(label, None, cmd),
    };
    let ready = app.open.is_some() && app.making.is_none();
    let file = vec![
        item(fl!("save"), Cmd::Save, ready && app.is_cut()),
        item(fl!("save-as-menu"), Cmd::SaveAs, ready),
        item(fl!("save-as-gif"), Cmd::Gif, ready),
        item(fl!("show-in-files"), Cmd::ShowInFiles, app.open.is_some()),
        menu::Item::Divider,
        item(fl!("quit"), Cmd::Close, true),
    ];
    let edit = vec![
        item(fl!("undo"), Cmd::Undo, ready && app.can_undo()),
        item(fl!("redo"), Cmd::Redo, ready && app.can_redo()),
        menu::Item::Divider,
        item(fl!("start-here"), Cmd::StartHere, ready),
        item(fl!("stop-here"), Cmd::StopHere, ready),
        item(fl!("keep-all"), Cmd::KeepAll, ready && app.is_cut()),
    ];
    let play = if app.playing {
        fl!("pause")
    } else {
        fl!("play")
    };
    let view = vec![
        item(play, Cmd::Play, app.open.is_some()),
        menu::Item::Divider,
        item(fl!("keys-menu"), Cmd::Keys, true),
        menu::Item::Divider,
        item(fl!("about-app", app = NAME), Cmd::About, true),
    ];
    widget::responsive_menu_bar()
        .item_height(ItemHeight::Dynamic(40))
        .item_width(ItemWidth::Uniform(280))
        .into_element(
            app.core(),
            &MENU_KEYS,
            app.menus.id(),
            Message::Surface,
            vec![
                (fl!("menu-file"), file),
                (fl!("menu-edit"), edit),
                (fl!("menu-view"), view),
            ],
        )
}

/// A time as `1:02.3`, with `digits` after the point.
fn clock(time: u64, digits: usize) -> String {
    let unit = 10u64.pow(9 - digits as u32);
    let units = (time + unit / 2) / unit;
    let per_second = 10u64.pow(digits as u32);
    let whole = std::time::Duration::from_secs(units / per_second);
    let whole = cosmic_ext_astrograph::words::clock(whole);
    match digits {
        0 => whole,
        _ => format!("{whole}.{:0digits$}", units % per_second),
    }
}

fn megabytes(bytes: u64) -> String {
    let megabytes = bytes as f64 / 1e6;
    match megabytes {
        m if m < 9.95 => format!("{:.1}", m.max(0.1)),
        m => format!("{m:.0}"),
    }
}

pub fn window(app: &App) -> Element<'_, Message> {
    let drawer = app.drawer.map(|which| match which {
        Drawer::Keys => {
            with(keys_list(), fl!("close"), Message::CloseDrawer).title(fl!("keys-title"))
        }
        Drawer::About => with(
            widget::about(&app.about, |url| Message::OpenUrl(url.to_owned())),
            fl!("close"),
            Message::CloseDrawer,
        ),
    });
    drawer::with(content(app), drawer, drawer::place(app.size.width, 700.0))
}

fn content(app: &App) -> Element<'_, Message> {
    if app.failed {
        let page = widget::column::with_capacity(2)
            .spacing(theme::spacing().space_xs)
            .align_x(Alignment::Center)
            .push(widget::text::title3(fl!("cannot-open")))
            .push(widget::text::body(fl!("recording-unreadable")));
        return widget::container(page).center(Length::Fill).into();
    }
    let space = theme::spacing();
    let picture: Element<'_, Message> = match &app.picture {
        Some(handle) => widget::image(handle.clone())
            .content_fit(ContentFit::Contain)
            .width(Length::Fill)
            .height(Length::Fill)
            .into(),
        None => widget::Space::new()
            .width(Length::Fill)
            .height(Length::Fill)
            .into(),
    };
    let mut page = widget::column::with_capacity(5);
    if let Some(text) = &app.banner {
        let row = widget::row::with_capacity(2)
            .spacing(space.space_xxs)
            .align_y(Alignment::Center)
            .push(widget::text::body(text.clone()).width(Length::Fill))
            .push(widget::button::text(fl!("dismiss")).on_press(Message::DismissBanner));
        page = page.push(
            widget::container(row)
                .padding([space.space_xxs, space.space_xs])
                .width(Length::Fill)
                .class(theme::Container::Card),
        );
    }
    let aspect = app.open.as_ref().map_or(1.6, |o| o.aspect);
    let timeline = Strip {
        scale: app.scale,
        aspect,
        pictures: &app.pictures,
        part: app.part,
        at: app.active.is_none().then_some(app.at),
        hover: app.hover,
        active: app.active,
        on_input: Message::Strip,
    };
    let page = page
        .push(
            widget::container(picture)
                .padding([0, space.space_s])
                .height(Length::Fill),
        )
        .push(controls(app))
        .push(widget::container(Element::from(timeline)).padding([0, SIDE]))
        .push(marks(app));
    let mut layers = vec![page.into()];
    if let Some(bubble) = bubble(app) {
        layers.push(bubble);
    }
    widget::toaster(&app.toasts, stack(layers))
}

/// Beside the timeline, which has room for its handles itself.
const SIDE: u16 = 10;
/// The line of times, with the space under it.
const MARKS_HEIGHT: f32 = 28.0;

fn marks(app: &App) -> Element<'_, Message> {
    let (from, to) = app.scale.window;
    let digits = usize::from(to - from < 40 * SECOND);
    let row = (0..MARKS).fold(widget::row::with_capacity(2 * MARKS), |row, i| {
        let time = from + (to - from) * i as u64 / (MARKS as u64 - 1);
        let row = match i {
            0 => row,
            _ => row.push(widget::Space::new().width(Length::Fill)),
        };
        row.push(widget::text::caption(clock(time, digits)))
    });
    let side = f32::from(SIDE) + strip::HANDLE;
    let row = widget::container(row)
        .padding(Padding::ZERO.left(side).right(side))
        .height(MARKS_HEIGHT);
    match app.open {
        Some(_) => row.into(),
        None => widget::Space::new().height(MARKS_HEIGHT).into(),
    }
}

/// Over the timeline: the time of a handle that is moved, or what is under the pointer.
fn bubble(app: &App) -> Option<Element<'_, Message>> {
    let (time, pictured) = app.bubble()?;
    let space = theme::spacing();
    let mut inside = widget::column::with_capacity(2)
        .spacing(space.space_xxxs)
        .align_x(Alignment::Center);
    let mut width = 88.0;
    if pictured {
        width = BUBBLE.0 + 2.0 * f32::from(space.space_xxs);
        inside = inside.push(
            widget::image(app.nearest(time)?.clone())
                .content_fit(ContentFit::Contain)
                .width(BUBBLE.0)
                .height(BUBBLE.1),
        );
    }
    let digits = if app.scale.window.1 - app.scale.window.0 < 40 * SECOND {
        2
    } else {
        1
    };
    inside = inside.push(widget::text::heading(clock(time, digits)));
    let card = widget::container(inside)
        .padding(space.space_xxs)
        .center_x(width)
        .class(theme::Container::Dialog(false));
    let x = f32::from(SIDE) + app.scale.x(time) - width / 2.0;
    let x = x.clamp(4.0, (app.size.width - width - 4.0).max(4.0));
    Some(
        widget::container(card)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_y(Alignment::End)
            .padding(
                Padding::ZERO
                    .left(x)
                    .bottom(MARKS_HEIGHT + strip::HEIGHT + 2.0),
            )
            .into(),
    )
}

fn controls(app: &App) -> Element<'_, Message> {
    let space = theme::spacing();
    let ready = app.open.is_some();
    let (glyph, tip) = match app.playing {
        true => ("media-playback-pause-symbolic", fl!("tip-pause")),
        false => ("media-playback-start-symbolic", fl!("tip-play")),
    };
    let play = widget::tooltip(
        widget::button::icon(widget::icon::from_name(glyph).symbolic(true))
            .class(theme::Button::Standard)
            .on_press_maybe(ready.then_some(Message::Run(Cmd::Play))),
        widget::text::body(tip),
        widget::tooltip::Position::Top,
    );
    let mut row = widget::row::with_capacity(6)
        .spacing(space.space_xs)
        .align_y(Alignment::Center)
        .push(play);
    if let Some(open) = &app.open {
        let length = match app.is_cut() {
            true => fl!(
                "part-of",
                part = clock(app.part.to - app.part.from, 1),
                all = clock(open.length, 1)
            ),
            false => clock(open.length, 1),
        };
        row = row
            .push(widget::text::body(clock(app.at, 1)))
            .push(widget::Space::new().width(Length::Fill))
            .push(widget::text::body(length));
    }
    let buttons = buttons(app);
    let all: Element<'_, Message> = if app.size.width < NARROW {
        widget::column::with_capacity(2)
            .spacing(space.space_xxs)
            .push(row)
            .push(
                widget::container(buttons)
                    .width(Length::Fill)
                    .align_x(Alignment::End),
            )
            .into()
    } else {
        row.push(buttons).into()
    };
    let side = f32::from(SIDE) + strip::HANDLE;
    widget::container(all)
        .padding(Padding {
            top: f32::from(space.space_xs),
            bottom: f32::from(space.space_xxs),
            left: side - f32::from(space.space_xxs),
            right: side,
        })
        .into()
}

fn buttons(app: &App) -> Element<'_, Message> {
    let space = theme::spacing();
    let row = widget::row::with_capacity(3)
        .spacing(space.space_xxs)
        .align_y(Alignment::Center);
    if let Some((making, done)) = app.making {
        let words = match making {
            Making::Gif => fl!("making-gif"),
            Making::Recording { .. } => fl!("saving"),
        };
        return row
            .push(widget::text::body(words))
            .push(widget::determinate_linear(done).width(120.0))
            .push(widget::button::standard(fl!("cancel")).on_press(Message::Cancel))
            .into();
    }
    let ready = app.open.is_some();
    let gif = widget::button::standard(fl!("save-as-gif"))
        .on_press_maybe(ready.then_some(Message::Run(Cmd::Gif)));
    let gif: Element<'_, Message> = match app.gif_open {
        true => popover(gif)
            .position(popover::Position::Top)
            .popup(gif_choices(app))
            .on_close(Message::CloseGif)
            .into(),
        false => gif.into(),
    };
    let save = widget::button::suggested(fl!("save"))
        .on_press_maybe(app.is_cut().then_some(Message::Run(Cmd::Save)));
    row.push(gif)
        .push(widget::tooltip(
            save,
            widget::text::body(fl!("tip-trim-save")),
            widget::tooltip::Position::Top,
        ))
        .into()
}

fn gif_choices(app: &App) -> Element<'_, Message> {
    let space = theme::spacing();
    let choices = |all: [u32; 3], chosen: u32, message: fn(u32) -> Message| {
        all.into_iter().fold(
            widget::row::with_capacity(3).spacing(space.space_xxs),
            |row, n| {
                let class = match n == chosen {
                    true => theme::Button::Suggested,
                    false => theme::Button::Standard,
                };
                let button = widget::button::text(n.to_string()).class(class);
                row.push(button.width(Length::Fill).on_press(message(n)))
            },
        )
    };
    let length = clock(app.part.to - app.part.from, 0);
    let size = match app.gif_bytes {
        Some(bytes) => fl!("about-megabytes", size = megabytes(bytes), length = length),
        None if app.gif_unknown => length,
        None => fl!("measuring"),
    };
    let last = widget::row::with_capacity(2)
        .align_y(Alignment::Center)
        .push(widget::text::body(size).width(Length::Fill))
        .push(widget::button::suggested(fl!("save-gif")).on_press(Message::SaveGif));
    widget::column::with_capacity(5)
        .spacing(space.space_xxs)
        .push(widget::text::caption(fl!("gif-width")))
        .push(choices(WIDTHS, app.gif.width, Message::GifWidth))
        .push(widget::text::caption(fl!("gif-rate")))
        .push(choices(RATES, app.gif.fps, Message::GifRate))
        .push(widget::Space::new().height(f32::from(space.space_xxxs)))
        .push(last)
        .apply(widget::container)
        .padding(space.space_s)
        .width(320.0)
        .class(theme::Container::Dialog(false))
        .into()
}

pub fn close_question(app: &App) -> Element<'_, Message> {
    let length = clock(app.part.to - app.part.from, 1);
    widget::dialog()
        .title(fl!("save-changes"))
        .body(fl!("close-trim", length = length))
        .primary_action(
            widget::button::suggested(fl!("save"))
                .id(CLOSE_SAVE.clone())
                .on_press(Message::CloseSave),
        )
        .secondary_action(
            widget::button::standard(fl!("cancel"))
                .id(CLOSE_CANCEL.clone())
                .on_press(Message::DialogCancel),
        )
        .tertiary_action(
            widget::button::standard(fl!("discard"))
                .id(CLOSE_DISCARD.clone())
                .on_press(Message::CloseDiscard),
        )
        .into()
}

fn keys_list<'a>() -> Element<'a, Message> {
    let section = |title: String, rows: Vec<(String, String)>| {
        rows.into_iter().fold(
            widget::settings::section().title(title),
            |section, (label, keys)| {
                section.add(widget::settings::item(label, widget::text::body(keys)))
            },
        )
    };
    widget::settings::view_column(vec![
        section(
            fl!("group-file"),
            vec![
                (fl!("save"), "Ctrl+S".into()),
                (fl!("key-save-as"), "Ctrl+Shift+S".into()),
                (fl!("key-save-as-gif"), "Ctrl+G".into()),
                (fl!("quit"), "Ctrl+Q, Ctrl+W".into()),
            ],
        )
        .into(),
        section(
            fl!("group-edit"),
            vec![
                (fl!("undo"), "Ctrl+Z".into()),
                (fl!("redo"), "Ctrl+Shift+Z".into()),
                (fl!("start-here"), "I".into()),
                (fl!("stop-here"), "O".into()),
                (fl!("keep-all"), "Ctrl+A".into()),
                (fl!("key-step"), fl!("key-step-keys")),
            ],
        )
        .into(),
        section(
            fl!("group-view"),
            vec![
                (fl!("key-play"), fl!("key-play-keys")),
                (fl!("key-ends"), fl!("key-ends-keys")),
                (fl!("keys-title"), "Ctrl+/".into()),
            ],
        )
        .into(),
    ])
    .into()
}
