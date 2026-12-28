//! Colors and font from the active COSMIC theme, read straight from its settings files. Anything missing or
//! unreadable falls back to the dark theme's defaults.

use serde::Deserialize;
use std::path::Path;

/// 8-bit sRGB.
pub type Rgb = [u8; 3];

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    /// The border around the selection.
    pub accent: Rgb,
    /// Behind the size label.
    pub panel: Rgb,
    /// The size label's text.
    pub text: Rgb,
    /// The interface font's family: COSMIC's default, Open Sans, when no font is configured.
    pub font_family: Option<String>,
    /// The interface font's weight.
    pub font_weight: Weight,
    /// Corner radius of buttons and panels, in logical pixels.
    pub radius: f32,
    /// COSMIC's compact interface density.
    pub compact: bool,
    /// Whether the theme is the dark one.
    pub dark: bool,
}

impl Default for Theme {
    fn default() -> Theme {
        Theme {
            accent: [0xa1, 0xc0, 0xeb],
            panel: [0x25, 0x21, 0x21],
            text: [0xf1, 0xf1, 0xf1],
            font_family: Some(DEFAULT_FONT.to_owned()),
            font_weight: Weight::Normal,
            radius: 8.0,
            compact: false,
            dark: true,
        }
    }
}

/// The interface font when `CosmicTk` names none (libcosmic's `SANS_FAMILY_DEFAULT`).
pub const DEFAULT_FONT: &str = "Open Sans";

/// A font weight as `CosmicTk` spells it.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
pub enum Weight {
    Thin,
    ExtraLight,
    Light,
    #[default]
    Normal,
    Medium,
    Semibold,
    Bold,
    ExtraBold,
    Black,
}

impl Weight {
    /// The weight's name in a fontconfig pattern.
    fn fontconfig(self) -> &'static str {
        match self {
            Weight::Thin => "thin",
            Weight::ExtraLight => "extralight",
            Weight::Light => "light",
            Weight::Normal => "regular",
            Weight::Medium => "medium",
            Weight::Semibold => "semibold",
            Weight::Bold => "bold",
            Weight::ExtraBold => "extrabold",
            Weight::Black => "black",
        }
    }
}

/// How dark the area outside the selection is, 0 to 255 of black.
pub const DIM_ALPHA: u8 = 102;
/// Opacity of the label's background.
pub const PANEL_ALPHA: u8 = 235;

/// A color as COSMIC writes it: `"#RRGGBBAA"` in `v2` files, `(red, green, blue)` floats in `v1` files.
#[derive(Deserialize)]
#[serde(untagged)]
enum Color {
    Hex(String),
    Floats { red: f32, green: f32, blue: f32 },
}

impl Color {
    fn rgb(&self) -> Option<Rgb> {
        match self {
            Color::Hex(text) => {
                let hex = text.strip_prefix('#')?;
                let channel = |at: usize| u8::from_str_radix(hex.get(at..at + 2)?, 16).ok();
                if hex.len() != 6 && hex.len() != 8 {
                    return None;
                }
                Some([channel(0)?, channel(2)?, channel(4)?])
            }
            Color::Floats { red, green, blue } => {
                let q = |v: &f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                Some([q(red), q(green), q(blue)])
            }
        }
    }
}

#[derive(Deserialize)]
struct Accent {
    base: Color,
}

#[derive(Deserialize)]
struct Background {
    base: Color,
    on: Color,
}

#[derive(Deserialize)]
struct CornerRadii {
    radius_m: (f32, f32, f32, f32),
}

#[derive(Deserialize)]
struct InterfaceFont {
    family: String,
    #[serde(default)]
    weight: Weight,
}

impl Theme {
    /// Reads the theme under a config home (`~/.config`).
    pub fn load(config_home: &Path) -> Theme {
        let read = |p: &str| std::fs::read_to_string(config_home.join("cosmic").join(p)).ok();
        // The current format first; files an older COSMIC left behind are the fallback.
        let read_theme = |mode: &str, file: &str| {
            ["v2", "v1"]
                .iter()
                .find_map(|v| read(&format!("com.system76.CosmicTheme.{mode}/{v}/{file}")))
        };
        let is_dark = read("com.system76.CosmicTheme.Mode/v1/is_dark");
        let mut theme = Theme::from_texts(
            is_dark.as_deref(),
            |mode| read_theme(mode, "accent"),
            |mode| read_theme(mode, "background"),
            read("com.system76.CosmicTk/v1/interface_font").as_deref(),
        );
        let mode = if theme.dark { "Dark" } else { "Light" };
        theme.apply_shape(
            read_theme(mode, "corner_radii").as_deref(),
            read("com.system76.CosmicTk/v1/interface_density").as_deref(),
        );
        theme
    }

    /// Reads the corner radius and the interface density; a missing or unreadable text keeps the default.
    pub fn apply_shape(&mut self, radii: Option<&str>, density: Option<&str>) {
        if let Some(r) = radii.and_then(|t| ron::from_str::<CornerRadii>(t).ok()) {
            self.radius = r.radius_m.0.clamp(0.0, 32.0);
        }
        self.compact = density.is_some_and(|d| d.trim() == "Compact");
    }

    /// Builds a theme from the files' texts. `accent` and `background` are asked for by mode name, "Dark" or
    /// "Light".
    pub fn from_texts(
        is_dark: Option<&str>,
        accent: impl Fn(&str) -> Option<String>,
        background: impl Fn(&str) -> Option<String>,
        font: Option<&str>,
    ) -> Theme {
        let mut theme = Theme::default();
        let mode = match is_dark.map(str::trim) {
            Some("false") => "Light",
            _ => "Dark",
        };
        theme.dark = mode == "Dark";
        if mode == "Light" {
            theme.panel = [0xf0, 0xf0, 0xf0];
            theme.text = [0x1c, 0x1c, 0x1c];
        }
        if let Some(a) = accent(mode).and_then(|t| ron::from_str::<Accent>(&t).ok())
            && let Some(rgb) = a.base.rgb()
        {
            theme.accent = rgb;
        }
        if let Some(b) = background(mode).and_then(|t| ron::from_str::<Background>(&t).ok())
            && let (Some(panel), Some(text)) = (b.base.rgb(), b.on.rgb())
        {
            theme.panel = panel;
            theme.text = text;
        }
        if let Some(f) = font
            .and_then(|t| ron::from_str::<InterfaceFont>(t).ok())
            .filter(|f| !f.family.is_empty())
        {
            theme.font_family = Some(f.family);
            theme.font_weight = f.weight;
        }
        theme
    }

    /// The fontconfig pattern for the interface font: the family, with the weight when it is not regular.
    pub fn font_pattern(&self) -> Option<String> {
        let family = self.font_family.as_deref()?;
        Some(match self.font_weight {
            Weight::Normal => family.to_owned(),
            w => format!("{family}:weight={}", w.fontconfig()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACCENT: &str = "(base: (red: 0.5, green: 1.0, blue: 0.0, alpha: 1.0), hover: (red: 0.1, green: 0.1, blue: 0.1, alpha: 1.0))";
    #[test]
    fn unreadable_files_keep_the_defaults() {
        let t = Theme::from_texts(
            None,
            |_| Some("garbage".into()),
            |_| Some("(".into()),
            Some("x"),
        );
        assert_eq!(t, Theme::default());
    }

    const ACCENT_V2: &str =
        "(\n    base: \"#FF7A00FF\",\n    hover: \"#E07514FF\",\n    on: \"#000000FF\",\n)";
    const BACKGROUND_V2: &str = "(\n    base: \"#1B1B1BFF\",\n    component: (\n        base: \"#2E2E2EFF\",\n        on: \"#C0C0C0FF\",\n    ),\n    divider: \"#444444FF\",\n    on: \"#E7E7E7FF\",\n    small_widget: \"#27272740\",\n)";
    const RADII_V2: &str = "(\n    radius_0: (0.0, 0.0, 0.0, 0.0),\n    radius_xs: (2.0, 2.0, 2.0, 2.0),\n    radius_s: (4.0, 4.0, 4.0, 4.0),\n    radius_m: (6.0, 6.0, 6.0, 6.0),\n    radius_l: (8.0, 8.0, 8.0, 8.0),\n    radius_xl: (160.0, 160.0, 160.0, 160.0),\n)";

    #[test]
    fn load_prefers_v2_files_over_stale_v1_files() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("cosmic");
        for (name, text) in [
            ("com.system76.CosmicTheme.Mode/v1/is_dark", "true"),
            ("com.system76.CosmicTheme.Dark/v1/accent", ACCENT),
            ("com.system76.CosmicTheme.Dark/v2/accent", ACCENT_V2),
            ("com.system76.CosmicTheme.Dark/v2/background", BACKGROUND_V2),
            ("com.system76.CosmicTheme.Dark/v2/corner_radii", RADII_V2),
        ] {
            let p = base.join(name);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        let t = Theme::load(dir.path());
        assert_eq!(t.accent, [0xff, 0x7a, 0x00]);
        assert_eq!(t.panel, [0x1b, 0x1b, 0x1b]);
        assert_eq!(t.radius, 6.0);
    }
}
