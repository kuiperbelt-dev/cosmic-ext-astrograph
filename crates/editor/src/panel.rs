//! The editor's controls: tools along the top, style on the right (in a popover when narrow), the notice line
//! and the dialogs.

use cosmic::iced::{Alignment, Background, Border, Color as IcedColor, Length};
use cosmic::widget::{self, popover};
use cosmic::{Application, Element, theme};
use cosmic_ext_parts::transfer::{self, Wants};

use cosmic_ext_astrograph::editor::keys::{Cmd, Tool};
use cosmic_ext_astrograph::editor::marks::{RedactStyle, Shape, YELLOW};
use cosmic_ext_astrograph::editor::session::Session;

use crate::app::{App, CLOSE_CANCEL, CLOSE_DISCARD, CLOSE_SAVE, Message, OPEN_ANOTHER, OWN_DRAG};
use crate::icons;
use crate::words;

const SWATCHES: [[u8; 3]; 8] = [
    [0xe5, 0x39, 0x35],
    [0xfb, 0x8c, 0x00],
    // The color the highlighter starts with.
    YELLOW,
    [0x43, 0xa0, 0x47],
    [0x1e, 0x88, 0xe5],
    [0x8e, 0x24, 0xaa],
    [0xff, 0xff, 0xff],
    [0x00, 0x00, 0x00],
];

/// Which style controls matter for what is being drawn or selected.
struct Relevant {
    color: bool,
    thickness: bool,
    text_size: bool,
    redact: bool,
}

fn relevant(s: &Session) -> Relevant {
    let shape = match (s.tool, s.selected.and_then(|id| s.doc.get(id))) {
        (Tool::Select, Some(m)) => Some(m.shape.clone()),
        _ => None,
    };
    let tool = s.tool;
    let is = |t: Tool| tool == t;
    let sel = |f: fn(&Shape) -> bool| shape.as_ref().is_some_and(f);
    Relevant {
        color: !is(Tool::Crop) && !is(Tool::Grab) && !is(Tool::Select) || shape.is_some(),
        thickness: is(Tool::Arrow)
            || is(Tool::Line)
            || is(Tool::Rect)
            || is(Tool::Ellipse)
            || is(Tool::Pen)
            || is(Tool::Highlighter)
            || sel(|s| {
                matches!(
                    s,
                    Shape::Arrow { .. }
                        | Shape::Line { .. }
                        | Shape::Rect { .. }
                        | Shape::Ellipse { .. }
                        | Shape::Pen { .. }
                        | Shape::Highlight { .. }
                )
            }),
        text_size: is(Tool::Text)
            || is(Tool::Step)
            || sel(|s| matches!(s, Shape::Text { .. } | Shape::Step { .. })),
        redact: is(Tool::Redact) || sel(|s| matches!(s, Shape::Redact { .. })),
    }
}

fn swatch(rgb: [u8; 3], current: [u8; 3]) -> Element<'static, Message> {
    let color = IcedColor::from_rgb8(rgb[0], rgb[1], rgb[2]);
    let ring = if rgb == current { 3.0 } else { 1.0 };
    let chip = widget::container(
        widget::Space::new()
            .width(Length::Fixed(22.0))
            .height(Length::Fixed(22.0)),
    )
    .class(theme::Container::custom(move |t| {
        let c = t.cosmic();
        cosmic::iced::widget::container::Style {
            background: Some(Background::Color(color)),
            // Round, or as square as the desktop's buttons.
            border: Border {
                radius: c.corner_radii.radius_xl.into(),
                width: ring,
                color: if ring > 1.0 {
                    IcedColor::from(c.accent_color())
                } else {
                    IcedColor::from(c.bg_divider())
                },
            },
            ..Default::default()
        }
    }));
    widget::button::custom(chip)
        .padding(2)
        .on_press(Message::Color(rgb))
        .class(theme::Button::Transparent)
        .into()
}

fn has_style(s: &Session) -> bool {
    let rel = relevant(s);
    rel.color || rel.thickness || rel.text_size || rel.redact || s.tool == Tool::Crop
}

/// The style controls for what the current tool draws.
fn style_controls(s: &Session) -> Element<'_, Message> {
    let rel = relevant(s);
    let space = cosmic::theme::spacing();
    let mut col = widget::column::with_capacity(8)
        .spacing(space.space_xs)
        .padding(space.space_xs)
        .width(Length::Fixed(220.0));
    if rel.color {
        let swatches = SWATCHES.chunks(4).fold(
            widget::column::with_capacity(8).spacing(space.space_xxxs),
            |col, row| {
                col.push(row.iter().fold(
                    widget::row::with_capacity(8).spacing(space.space_xxxs),
                    |r, c| r.push(swatch(*c, s.style.color)),
                ))
            },
        );
        col = col.push(widget::text::caption(fl!("color"))).push(swatches);
    }
    if rel.thickness {
        col = col.push(widget::text::caption(fl!("thickness"))).push(
            widget::slider(
                1.0..=(24.0 * s.unit()).round(),
                s.style.thickness,
                Message::Thickness,
            )
            .step(1.0),
        );
    }
    if rel.text_size {
        col = col.push(widget::text::caption(fl!("text-size"))).push(
            widget::slider(
                10.0..=(120.0 * s.unit()).round(),
                s.style.text_size,
                Message::TextSize,
            )
            .step(1.0),
        );
    }
    if rel.redact {
        let pick = |label: String, r: RedactStyle| {
            let b = widget::button::text(label).on_press(Message::Redact(r));
            if s.style.redact == r {
                b.class(theme::Button::Suggested)
            } else {
                b.class(theme::Button::Standard)
            }
        };
        col = col.push(widget::text::caption(fl!("hide"))).push(
            widget::row::with_capacity(8)
                .spacing(space.space_xxs)
                .push(pick(fl!("solid"), RedactStyle::Solid))
                .push(pick(fl!("blocks"), RedactStyle::Blocks)),
        );
    }
    if s.tool == Tool::Crop {
        col = col.push(
            widget::row::with_capacity(2)
                .spacing(cosmic::theme::spacing().space_xxs)
                .push(widget::button::suggested(fl!("crop")).on_press(Message::ApplyCrop))
                .push(widget::button::standard(fl!("cancel")).on_press(Message::CancelCrop)),
        );
    }
    col.into()
}

/// The button the picture is dragged out of. Anywhere else in the window the pointer draws.
fn drag_handle(app: &App) -> Element<'_, Message> {
    let button =
        widget::button::icon(widget::icon::from_name("document-send-symbolic").symbolic(true))
            .on_press(Message::DragHint);
    let dragged = transfer::source(button, app.core().main_window_id(), move || app.drag_load())
        .on_begin(Message::DragBegin)
        .on_start(Message::DragStarted)
        .on_end(Message::DragEnd);
    widget::tooltip(
        dragged,
        widget::text::body(fl!("tip-drag")),
        widget::tooltip::Position::Bottom,
    )
    .into()
}

fn toolbar<'a>(app: &'a App, s: &'a Session) -> Element<'a, Message> {
    let space = cosmic::theme::spacing();
    let mut row = widget::row::with_capacity(20)
        .spacing(if app.narrow { 0 } else { space.space_xxxs })
        .align_y(Alignment::Center)
        .padding([
            space.space_xxs,
            if app.narrow {
                space.space_xxxs
            } else {
                space.space_xxs
            },
        ]);
    for t in Tool::ALL {
        let picked = s.tool == t;
        let press = Message::Tool(t);
        let b: Element<'_, Message> = match icons::tool(t) {
            Some(glyph) => {
                let b = widget::button::icon(glyph).on_press(press);
                if picked {
                    b.class(theme::Button::Suggested).into()
                } else {
                    b.into()
                }
            }
            None => {
                let b = widget::button::text(words::tool(t)).on_press(press);
                if picked {
                    b.class(theme::Button::Suggested).into()
                } else {
                    b.class(theme::Button::Standard).into()
                }
            }
        };
        let tip = fl!(
            "tool-tip",
            name = words::tool(t),
            key = t.key().to_ascii_uppercase().to_string()
        );
        row = row.push(widget::tooltip(
            b,
            widget::text::body(tip),
            widget::tooltip::Position::Bottom,
        ));
    }
    // In a very narrow window the actions take a row of their own.
    let tools = app.two_rows.then(|| {
        std::mem::replace(
            &mut row,
            widget::row::with_capacity(8)
                .align_y(Alignment::Center)
                .padding([0, space.space_xxxs, space.space_xxxs, space.space_xxxs]),
        )
    });
    row = row.push(widget::Space::new().width(Length::Fill));
    if app.reading_text() && !app.narrow {
        row = row.push(widget::text::caption(fl!("reading-text")));
    }
    if app.narrow {
        let button = widget::button::text(fl!("style")).on_press(Message::ToggleStyle);
        let base: Element<'_, Message> = button.into();
        row = row.push(if app.style_open {
            popover(base)
                .position(widget::popover::Position::Bottom)
                .popup(widget::container(style_controls(s)).class(theme::Container::Dialog(false)))
                .on_close(Message::ToggleStyle)
                .into()
        } else {
            base
        });
    }
    let named = |glyph: widget::icon::Handle, tip: String, m: Option<Message>| {
        let b = widget::button::icon(glyph).on_press_maybe(m);
        widget::tooltip(
            b,
            widget::text::body(tip),
            widget::tooltip::Position::Bottom,
        )
    };
    row = row
        .push(named(
            widget::icon::from_name("edit-undo-symbolic")
                .symbolic(true)
                .into(),
            fl!("tip-undo"),
            s.can_undo().then_some(Message::Undo),
        ))
        .push(named(
            widget::icon::from_name("edit-redo-symbolic")
                .symbolic(true)
                .into(),
            fl!("tip-redo"),
            s.can_redo().then_some(Message::Redo),
        ))
        .push(named(
            widget::icon::from_name("edit-copy-symbolic")
                .symbolic(true)
                .into(),
            fl!("tip-copy"),
            Some(Message::Copy),
        ))
        .push(drag_handle(app))
        .push(widget::tooltip(
            widget::button::suggested(fl!("save")).on_press(Message::Save),
            widget::text::body(fl!("tip-save")),
            widget::tooltip::Position::Bottom,
        ));
    match tools {
        Some(tools) => widget::column::with_capacity(2)
            .push(tools.wrap())
            .push(row)
            .into(),
        None => row.into(),
    }
}

fn banner(app: &App) -> Option<Element<'_, Message>> {
    let text = widget::text::body(app.banner.clone()?).width(Length::Fill);
    let space = cosmic::theme::spacing();
    let row = widget::row::with_capacity(8)
        .spacing(space.space_xxs)
        .align_y(Alignment::Center)
        .push(text)
        .push(widget::button::text(fl!("dismiss")).on_press(Message::DismissBanner));
    Some(
        widget::container(row)
            .padding([space.space_xxs, space.space_xs])
            .width(Length::Fill)
            .class(theme::Container::Card)
            .into(),
    )
}

/// The window's content, which takes a dropped picture.
pub fn content(app: &App) -> Element<'_, Message> {
    let takes = Wants::new().files().pictures().not(OWN_DRAG);
    transfer::area(page(app), takes, Message::Dropped)
}

fn page(app: &App) -> Element<'_, Message> {
    let Some(s) = &app.session else {
        let msg = app.open_error.clone().unwrap_or_default();
        let space = cosmic::theme::spacing();
        let mut col = widget::column::with_capacity(8)
            .spacing(space.space_xs)
            .padding(space.space_s)
            .align_x(Alignment::Center)
            .push(widget::text::title3(fl!("cannot-open")))
            .push(widget::text::body(msg))
            .push(
                widget::button::suggested(fl!("open-another"))
                    .id(OPEN_ANOTHER.clone())
                    .on_press(Message::Run(Cmd::Open)),
            )
            .push(widget::button::standard(fl!("close")).on_press(Message::CloseDiscard));
        if let Some(b) = banner(app) {
            col = col.push(b);
        }
        return widget::toaster(&app.toasts, widget::container(col).center(Length::Fill));
    };
    let mut col = widget::column::with_capacity(8).push(toolbar(app, s));
    if let Some(b) = banner(app) {
        col = col.push(b);
    }
    let mut body = widget::row::with_capacity(8).push(crate::app::surface(app));
    // A drawer takes the panel's place. With nothing to set the room is kept, so the picture stays put.
    if !app.narrow && !app.drawer_open() {
        let class = if has_style(s) {
            theme::Container::Secondary
        } else {
            theme::Container::Transparent
        };
        body = body.push(
            widget::container(style_controls(s))
                .class(class)
                .height(Length::Fill),
        );
    }
    widget::toaster(&app.toasts, col.push(body.height(Length::Fill)))
}

pub fn dialog(app: &App) -> Option<Element<'_, Message>> {
    let question = app.dialog.as_ref()?;
    Some(
        widget::dialog()
            .title(fl!("save-changes"))
            .body(question.body.clone())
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
            .into(),
    )
}
