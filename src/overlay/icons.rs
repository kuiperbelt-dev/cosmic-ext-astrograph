//! The symbolic icons of the toolbar and the thumbnail: small SVGs drawn in one color and rasterized at the exact size needed, so they
//! are sharp at every scale.

use super::theme::Rgb;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    Photo,
    Video,
    Record,
    Screen,
    Window,
    Region,
    Options,
    Check,
    Copy,
    CopyText,
    Pin,
    Delete,
    Save,
    Folder,
    Shrink,
    Trim,
    Close,
}

/// The icon's SVG on a 24 x 24 grid; `COLOR` stands for the stroke color.
fn svg(icon: Icon) -> &'static str {
    match icon {
        Icon::Photo => {
            r#"<path d="M3.5 8.5a1.5 1.5 0 0 1 1.5-1.5h3l1.5-2.5h5L16 7h3a1.5 1.5 0 0 1 1.5 1.5v9A1.5 1.5 0 0 1 19 19H5a1.5 1.5 0 0 1-1.5-1.5z"/><circle cx="12" cy="13" r="3.5"/>"#
        }
        Icon::Video => {
            r#"<rect x="3" y="6.5" width="12.5" height="11" rx="2"/><path d="M15.5 10.5l5.5-3v9l-5.5-3"/>"#
        }
        Icon::Record => {
            r#"<circle cx="12" cy="12" r="8.5"/><path d="M12 9.5a2.5 2.5 0 1 1 0 5 2.5 2.5 0 0 1 0-5M11 12h2"/>"#
        }
        Icon::Screen => {
            r#"<rect x="3" y="4.5" width="18" height="12" rx="2"/><path d="M9 20h6M12 16.5v3.5"/>"#
        }
        Icon::Window => r#"<rect x="3" y="5" width="18" height="14" rx="2"/><path d="M3 9.5h18"/>"#,
        Icon::Region => {
            r#"<rect x="4.5" y="5.5" width="15" height="13" rx="1" stroke-dasharray="3.2 2.6"/>"#
        }
        Icon::Options => {
            r#"<path d="M4 7h9M17 7h3M4 17h3M11 17h9"/><circle cx="15" cy="7" r="2"/><circle cx="9" cy="17" r="2"/>"#
        }
        Icon::Check => r#"<path d="M5 12.5l4.5 4.5L19 7.5"/>"#,
        Icon::Copy => {
            r#"<rect x="8.5" y="8.5" width="12" height="12" rx="2"/><path d="M15.5 8.5V5.5a2 2 0 0 0-2-2h-8a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h3"/>"#
        }
        Icon::CopyText => {
            r#"<path d="M3.5 8V5.5a2 2 0 0 1 2-2H8M16 3.5h2.5a2 2 0 0 1 2 2V8M20.5 16v2.5a2 2 0 0 1-2 2H16M8 20.5H5.5a2 2 0 0 1-2-2V16"/><path d="M8 9h8M8 12.25h8M8 15.5h5"/>"#
        }
        Icon::Pin => r#"<path d="M8.5 3.5h7M9.5 3.5v6L6.5 13v1.5h11V13l-3-3.5v-6M12 14.5v6"/>"#,
        Icon::Close => r#"<path d="M6 6l12 12M18 6L6 18"/>"#,
        Icon::Folder => {
            r#"<path d="M3.5 6A1.5 1.5 0 0 1 5 4.5h4.5l2 2.5H19a1.5 1.5 0 0 1 1.5 1.5V18a1.5 1.5 0 0 1-1.5 1.5H5A1.5 1.5 0 0 1 3.5 18z"/>"#
        }
        Icon::Shrink => r#"<path d="M20 4l-6 6M14 5v5h5M4 20l6-6M10 19v-5H5"/>"#,
        Icon::Trim => {
            r#"<circle cx="6" cy="6.5" r="2.5"/><circle cx="6" cy="17.5" r="2.5"/><path d="M8.2 7.9L20 16M8.2 16.1L20 8"/>"#
        }
        Icon::Save => {
            r#"<path d="M5 3.5h11l4.5 4.5v11a1.5 1.5 0 0 1-1.5 1.5H5a1.5 1.5 0 0 1-1.5-1.5V5A1.5 1.5 0 0 1 5 3.5z"/><path d="M8 3.5v5h7v-5M7.5 20.5v-6h9v6"/>"#
        }
        Icon::Delete => {
            r#"<path d="M4 6.5h16M9 6.5v-1a2 2 0 0 1 2-2h2a2 2 0 0 1 2 2v1M6 6.5l.8 12a2 2 0 0 0 2 2h6.4a2 2 0 0 0 2-2l.8-12M10 10.5v6M14 10.5v6"/>"#
        }
    }
}

fn document(icon: Icon, color: Rgb) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#{:02x}{:02x}{:02x}" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">{}</svg>"##,
        color[0],
        color[1],
        color[2],
        svg(icon)
    )
}

/// Rasterized icons, kept for the life of one selection.
#[derive(Default)]
pub struct Icons {
    cache: HashMap<(Icon, Rgb, u32), Vec<u8>>,
}

impl Icons {
    /// The icon as premultiplied RGBA, `px` x `px`.
    pub fn get(&mut self, icon: Icon, color: Rgb, px: u32) -> &[u8] {
        self.cache
            .entry((icon, color, px))
            .or_insert_with(|| render(icon, color, px))
    }
}

pub fn render(icon: Icon, color: Rgb, px: u32) -> Vec<u8> {
    render_svg(&document(icon, color), px)
}

/// A built-in drawing on a 24 x 24 grid as premultiplied RGBA, `px` x `px`.
pub fn render_svg(document: &str, px: u32) -> Vec<u8> {
    let px = px.max(1);
    let tree = resvg::usvg::Tree::from_str(document, &resvg::usvg::Options::default())
        .expect("the built-in icons are valid SVG");
    let mut pixmap = resvg::tiny_skia::Pixmap::new(px, px).expect("a non-empty pixmap");
    let scale = px as f32 / 24.0;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    pixmap.take()
}
