//! The menus, and the drawer that shows the list of keys or what this program is. All of them read the editor's
//! one table of keys.

use std::collections::HashMap;

use cosmic::iced::keyboard::Key as IcedKey;
use cosmic::widget::menu::key_bind::Modifier;
use cosmic::widget::menu::{self, ItemHeight, ItemWidth, KeyBind};
use cosmic::widget::{self, about::About};
use cosmic::{Application, Apply, Element};
use cosmic_ext_parts::drawer::{self as panel, drawer as with};
use cosmic_ext_parts::feedback::feedback_link;

use cosmic_ext_astrograph::editor::keys::{Cmd, Press, SHORTCUTS, Tool};

use crate::app::{App, Message};
use crate::words;

const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
/// The name people see, in the menu and in About.
pub const NAME: &str = "Astrograph";
/// The installed icon, shared by both programs.
const ICON: &str = cosmic_ext_astrograph::carried::APP_ID;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drawer {
    Keys,
    About,
}

/// A menu entry: a command from the table of keys, or About.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    /// An index into [`SHORTCUTS`].
    Run(usize),
    ShowInFiles,
    About,
}

impl menu::Action for Entry {
    type Message = Message;

    fn message(&self) -> Message {
        match self {
            Entry::Run(i) => Message::Run(SHORTCUTS[*i].cmd.clone()),
            Entry::ShowInFiles => Message::ShowInFiles,
            Entry::About => Message::Show(Drawer::About),
        }
    }
}

pub fn about() -> About {
    About::default()
        .name(NAME)
        .icon(widget::icon::from_name(ICON))
        .version(env!("CARGO_PKG_VERSION"))
        .author("Preston Brown")
        .comments(fl!("about-comments"))
        .license(env!("CARGO_PKG_LICENSE"))
        .license_url("https://spdx.org/licenses/GPL-3.0-or-later")
        .links([
            (fl!("source-code"), REPOSITORY.to_string()),
            (
                fl!("send-feedback"),
                feedback_link("astrograph", env!("CARGO_PKG_VERSION")),
            ),
        ])
}

/// The first table row of a command.
fn row_of(cmd: &Cmd) -> Option<usize> {
    SHORTCUTS.iter().position(|s| s.cmd == *cmd)
}

/// The keys the menus write beside their entries.
pub fn menu_keys() -> HashMap<KeyBind, Entry> {
    let mut keys = HashMap::new();
    for (i, s) in SHORTCUTS.iter().enumerate() {
        let Press::Letters(letters) = s.press else {
            continue;
        };
        if row_of(&s.cmd) != Some(i) {
            continue;
        }
        let mut modifiers = vec![Modifier::Ctrl];
        if s.shift == Some(true) {
            modifiers.push(Modifier::Shift);
        }
        keys.insert(
            KeyBind {
                modifiers,
                key: IcedKey::Character(letters[0].to_string().into()),
            },
            Entry::Run(i),
        );
    }
    keys
}

pub fn menu_bar<'a>(app: &App) -> Element<'a, Message> {
    let item = |label: String, cmd: Cmd, enabled: bool| {
        let entry = Entry::Run(row_of(&cmd).expect("every menu command is in the table"));
        if enabled {
            menu::Item::Button(label, None, entry)
        } else {
            menu::Item::ButtonDisabled(label, None, entry)
        }
    };
    let s = app.session.as_ref();
    let open = s.is_some();
    let file = vec![
        item(fl!("open"), Cmd::Open, true),
        item(fl!("save"), Cmd::Save, open),
        item(fl!("save-as-menu"), Cmd::SaveAs, open),
        if open {
            menu::Item::Button(fl!("show-in-files"), None, Entry::ShowInFiles)
        } else {
            menu::Item::ButtonDisabled(fl!("show-in-files"), None, Entry::ShowInFiles)
        },
        menu::Item::Divider,
        item(fl!("quit"), Cmd::Close, true),
    ];
    let edit = vec![
        item(fl!("undo"), Cmd::Undo, s.is_some_and(|s| s.can_undo())),
        item(fl!("redo"), Cmd::Redo, s.is_some_and(|s| s.can_redo())),
        menu::Item::Divider,
        item(fl!("copy-picture"), Cmd::Copy, open),
        item(fl!("copy-text"), Cmd::CopyText, open),
        item(
            fl!("delete-mark"),
            Cmd::DeleteSelected,
            s.is_some_and(|s| s.selected.is_some()),
        ),
    ];
    let view = vec![
        item(fl!("fit-window"), Cmd::ZoomFit, open),
        item(fl!("zoom-in"), Cmd::ZoomIn, open),
        item(fl!("zoom-out"), Cmd::ZoomOut, open),
        menu::Item::Divider,
        item(fl!("keys-menu"), Cmd::Shortcuts, true),
        menu::Item::Divider,
        menu::Item::Button(fl!("about-app", app = NAME), None, Entry::About),
    ];
    widget::responsive_menu_bar()
        .item_height(ItemHeight::Dynamic(40))
        .item_width(ItemWidth::Uniform(280))
        .into_element(
            app.core(),
            &app.menu_keys,
            app.menus.id(),
            Message::Surface,
            vec![
                (fl!("menu-file"), file),
                (fl!("menu-edit"), edit),
                (fl!("menu-view"), view),
            ],
        )
}

/// The drawer that shows `which`.
pub fn drawer(app: &App, which: Drawer) -> panel::Drawer<'_, Message> {
    match which {
        Drawer::Keys => {
            with(keys_list(), fl!("close"), Message::CloseDrawer).title(fl!("keys-title"))
        }
        Drawer::About => with(
            widget::about(&app.about, |url| Message::OpenUrl(url.to_owned())),
            fl!("close"),
            Message::CloseDrawer,
        ),
    }
}

/// The list of keys, by group.
fn keys_list<'a>() -> Element<'a, Message> {
    // One row per label, its keys joined: a command with two keys is listed once.
    let mut groups: Vec<(String, Vec<(String, String)>)> = Vec::new();
    let mut add = |group: String, label: String, keys: String| {
        let at = match groups.iter().position(|(g, _)| *g == group) {
            Some(at) => at,
            None => {
                groups.push((group, Vec::new()));
                groups.len() - 1
            }
        };
        match groups[at].1.iter_mut().find(|(l, _)| *l == label) {
            Some(row) => {
                row.1.push_str(", ");
                row.1.push_str(&keys);
            }
            None => groups[at].1.push((label, keys)),
        }
    };
    for s in SHORTCUTS {
        add(words::group(s.group), words::command(&s.cmd), words::key(s));
    }
    for t in Tool::ALL {
        add(
            fl!("group-tools"),
            words::tool(t),
            t.key().to_ascii_uppercase().to_string(),
        );
    }
    for (group, label, keys) in words::other_keys() {
        add(group, label, keys);
    }
    groups
        .into_iter()
        .fold(
            widget::settings::view_column(Vec::new()),
            |col, (name, rows)| {
                col.push(rows.into_iter().fold(
                    widget::settings::section().title(name),
                    |section, (label, keys)| {
                        section.add(widget::settings::item(label, widget::text::body(keys)))
                    },
                ))
            },
        )
        .apply(Element::from)
}
