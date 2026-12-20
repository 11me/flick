use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use toml::{Table, Value};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shortcut {
    OptionSpace,
    #[default]
    CommandSpace,
}

impl Shortcut {
    fn parse(text: &str) -> Option<Self> {
        let (modifier, key) = text.split_once('+')?;
        if !key.trim().eq_ignore_ascii_case("space") {
            return None;
        }
        match modifier.trim().to_ascii_lowercase().as_str() {
            "option" | "alt" => Some(Self::OptionSpace),
            "command" | "cmd" => Some(Self::CommandSpace),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::OptionSpace => "Option+Space",
            Self::CommandSpace => "Command+Space",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    #[default]
    Macos,
    Omarchy,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Auto,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color(u32);

impl Color {
    fn parse(hex: &str) -> Option<Self> {
        let hex = hex.strip_prefix('#')?;
        (hex.len() == 6)
            .then(|| u32::from_str_radix(hex, 16).ok().map(Self))
            .flatten()
    }

    pub fn rgb(self) -> [f64; 3] {
        [16, 8, 0].map(|shift| ((self.0 >> shift) & 255) as f64 / 255.0)
    }
}

pub struct Palette {
    pub background: Color,
    pub foreground: Color,
    pub dim: Color,
    pub selection: Color,
    pub selection_text: Color,
    pub matched: Color,
    pub border: Color,
    pub separator: Color,
}

impl Palette {
    fn preset(theme: Theme, dark: bool) -> Self {
        let hex = match (theme, dark) {
            (Theme::Macos, false) => [
                0xf6f6f6, 0x1d1d1f, 0x6c6c70, 0x0063e1, 0xffffff, 0x005ccf, 0xd2d2d4, 0xe0e0e2,
            ],
            (Theme::Macos, true) => [
                0x2c2c2e, 0xf2f2f7, 0x98989f, 0x0a5fd6, 0xffffff, 0x91bdff, 0x48484a, 0x424244,
            ],
            (Theme::Omarchy, false) => [
                0xe1e2e7, 0x343b58, 0x565f89, 0x2e7de9, 0xffffff, 0x8c4700, 0x2e7de9, 0xc4c8da,
            ],
            (Theme::Omarchy, true) => [
                0x1a1b26, 0xc0caf5, 0x828bb6, 0x7aa2f7, 0x15161e, 0xff9e64, 0x7aa2f7, 0x24283b,
            ],
        };
        let [
            background,
            foreground,
            dim,
            selection,
            selection_text,
            matched,
            border,
            separator,
        ] = hex.map(Color);
        Self {
            background,
            foreground,
            dim,
            selection,
            selection_text,
            matched,
            border,
            separator,
        }
    }
}

#[derive(Default)]
struct ColorOverrides {
    background: Option<Color>,
    foreground: Option<Color>,
    selection: Option<Color>,
    selection_text: Option<Color>,
    matched: Option<Color>,
    border: Option<Color>,
}

pub struct Config {
    pub hotkey: Shortcut,
    pub instant: bool,
    pub priority: Vec<String>,
    pub hidden: Vec<String>,
    pub theme: Theme,
    pub mode: Mode,
    pub width: f64,
    pub max_results: usize,
    pub show_icons: bool,
    pub icon_size: f64,
    pub corner_radius: f64,
    pub border_width: f64,
    pub shadow: bool,
    pub blur: bool,
    pub font_family: String,
    pub font_size: f64,
    pub input_size: f64,
    colors: ColorOverrides,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigError {
    Hotkey,
    Other(&'static str),
}

impl ConfigError {
    pub fn message(self) -> &'static str {
        match self {
            Self::Hotkey => {
                "Invalid hotkey in Flick config. Use \"Command+Space\" or \"Option+Space\"."
            }
            Self::Other(message) => message,
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self::from_table(&Table::new(), Shortcut::default())
    }
}

impl Config {
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        match fs::read_to_string(path) {
            Ok(text) => Self::parse(&text),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(_) => Err(ConfigError::Other("Could not read Flick config.")),
        }
    }

    fn parse(text: &str) -> Result<Self, ConfigError> {
        let table = text
            .parse::<Table>()
            .map_err(|_| ConfigError::Other("Invalid TOML in Flick config."))?;
        let hotkey = match table.get("hotkey") {
            None => Shortcut::default(),
            Some(value) => value
                .as_str()
                .and_then(Shortcut::parse)
                .ok_or(ConfigError::Hotkey)?,
        };
        Ok(Self::from_table(&table, hotkey))
    }

    fn from_table(table: &Table, hotkey: Shortcut) -> Self {
        let appearance = table.get("appearance").and_then(Value::as_table);
        let font = table.get("font").and_then(Value::as_table);
        let colors = table.get("colors").and_then(Value::as_table);
        let extra = |key| string(colors, key).and_then(Color::parse);
        let theme = match string(appearance, "theme") {
            Some("omarchy") => Theme::Omarchy,
            _ => Theme::Macos,
        };
        let mode = match string(appearance, "mode") {
            Some("light") => Mode::Light,
            Some("dark") => Mode::Dark,
            _ => Mode::Auto,
        };
        let macos = theme == Theme::Macos;

        Self {
            hotkey,
            instant: boolean(Some(table), "instant", false),
            priority: app_list(table, "priority"),
            hidden: app_list(table, "hidden"),
            theme,
            mode,
            width: number(
                appearance,
                "width",
                if macos { 640.0 } else { 520.0 },
                240.0,
                1200.0,
            ),
            max_results: appearance
                .and_then(|table| table.get("max_results"))
                .and_then(Value::as_integer)
                .unwrap_or(8)
                .clamp(1, 30) as usize,
            show_icons: boolean(appearance, "show_icons", true),
            icon_size: number(
                appearance,
                "icon_size",
                if macos { 24.0 } else { 22.0 },
                12.0,
                64.0,
            ),
            corner_radius: number(
                appearance,
                "corner_radius",
                if macos { 16.0 } else { 0.0 },
                0.0,
                32.0,
            ),
            border_width: number(
                appearance,
                "border_width",
                if macos { 0.5 } else { 2.0 },
                0.0,
                6.0,
            ),
            shadow: boolean(appearance, "shadow", macos),
            blur: boolean(appearance, "blur", false),
            font_family: string(font, "family")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(if macos { "system" } else { "Menlo" })
                .to_owned(),
            font_size: number(font, "size", 14.0, 10.0, 28.0),
            input_size: number(
                font,
                "input_size",
                if macos { 22.0 } else { 14.0 },
                12.0,
                36.0,
            ),
            colors: ColorOverrides {
                background: extra("background"),
                foreground: extra("foreground"),
                selection: extra("selection"),
                selection_text: extra("selection_text"),
                matched: extra("match"),
                border: extra("border"),
            },
        }
    }

    pub fn palette(&self, system_dark: bool) -> Palette {
        let dark = match self.mode {
            Mode::Auto => system_dark,
            Mode::Light => false,
            Mode::Dark => true,
        };
        let mut palette = Palette::preset(self.theme, dark);
        let colors = &self.colors;
        palette.background = colors.background.unwrap_or(palette.background);
        palette.foreground = colors.foreground.unwrap_or(palette.foreground);
        palette.selection = colors.selection.unwrap_or(palette.selection);
        palette.selection_text = colors.selection_text.unwrap_or(palette.selection_text);
        palette.matched = colors.matched.unwrap_or(palette.matched);
        palette.border = colors.border.unwrap_or(palette.border);
        palette
    }
}

fn app_list(table: &Table, key: &str) -> Vec<String> {
    table
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn string<'a>(table: Option<&'a Table>, key: &str) -> Option<&'a str> {
    table?.get(key)?.as_str()
}

fn boolean(table: Option<&Table>, key: &str, default: bool) -> bool {
    table
        .and_then(|table| table.get(key))
        .and_then(Value::as_bool)
        .unwrap_or(default)
}

fn number(table: Option<&Table>, key: &str, default: f64, min: f64, max: f64) -> f64 {
    table
        .and_then(|table| table.get(key))
        .and_then(|value| {
            value
                .as_float()
                .or_else(|| value.as_integer().map(|n| n as f64))
        })
        .filter(|value| value.is_finite())
        .unwrap_or(default)
        .clamp(min, max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applies_theme_defaults_and_overrides() {
        let config = Config::parse(
            r##"
hotkey = "Option+Space"
[appearance]
theme = "omarchy"
mode = "dark"
blur = true
[colors]
match = "#0102ab"
"##,
        )
        .unwrap();
        assert_eq!(config.hotkey, Shortcut::OptionSpace);
        assert_eq!(config.width, 520.0);
        assert_eq!(config.font_family, "Menlo");
        assert!(config.blur);
        assert_eq!(config.palette(false).matched, Color(0x0102ab));
        assert_eq!(config.palette(false).selection, Color(0x7aa2f7));
    }

    #[test]
    fn falls_back_for_invalid_appearance_values_and_limits_geometry() {
        let config = Config::parse(
            r#"
[appearance]
width = nan
max_results = 900
show_icons = "false"
[font]
size = 2
[colors]
selection = "bad"
"#,
        )
        .unwrap();
        assert_eq!(config.hotkey, Shortcut::CommandSpace);
        assert_eq!(config.width, 640.0);
        assert_eq!(config.max_results, 30);
        assert!(config.show_icons);
        assert_eq!(config.font_size, 10.0);
        assert_eq!(config.palette(false).selection, Color(0x0063e1));
        assert!(Config::parse("[appearance").is_err());
    }

    #[test]
    fn rejects_invalid_hotkey_text_and_types() {
        for text in [
            r#"hotkey = "invalid""#,
            r#"hotkey = "Cmd+Enter""#,
            "hotkey = 1",
            "hotkey = { key = 'space' }",
        ] {
            assert!(matches!(Config::parse(text), Err(ConfigError::Hotkey)));
        }
    }

    #[test]
    fn default_and_example_use_command_space() {
        assert_eq!(Config::default().hotkey, Shortcut::CommandSpace);
        let example = Config::parse(include_str!("../config.example.toml")).unwrap();
        assert_eq!(example.hotkey, Shortcut::CommandSpace);
    }

    #[test]
    fn instant_requires_a_top_level_true_value() {
        assert!(!Config::default().instant);
        assert!(Config::parse("instant = true").unwrap().instant);
        for text in [
            "instant = false",
            "instant = 'true'",
            "[appearance]\ninstant = true",
        ] {
            assert!(!Config::parse(text).unwrap().instant);
        }
    }
}
