//! Built-in and user-imported color themes for ZigZag Studio.
//!
//! Each theme maps to [`crate::theme::Pal`]. Imported JSON themes live in
//! `<config_dir>/themes/*.json`, are validated strictly on load/import, and
//! fall back to the default Light or Dark palette for any missing/invalid
//! fields or unreadable files so a broken theme can never break the UI.

use crate::theme::{DARK, LIGHT, Pal, contrast_ratio};
use eframe::egui::Color32;
use serde_json::Value;
use std::path::{Path, PathBuf};
use zigzag::i18n::tr;

/// Default built-in light theme id.
pub const DEFAULT_LIGHT: &str = "light";
/// Default built-in dark theme id.
pub const DEFAULT_DARK: &str = "dark";
/// Maximum size of an imported theme JSON file (256 KiB).
const MAX_THEME_FILE_BYTES: u64 = 256 * 1024;
/// Minimum WCAG contrast ratio between primary text and dock background for
/// imported themes, preventing unreadable broken themes.
const MIN_TEXT_CONTRAST: f64 = 2.5;

/// One selectable theme (built-in or imported).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeDef {
    pub id: String,
    pub name: String,
    pub dark: bool,
    pub high_contrast: bool,
    pub builtin: bool,
    pub pal: Pal,
    /// The file an imported theme is kept in (one put in the folder by hand
    /// has whatever name it was given).
    pub file: Option<PathBuf>,
}

impl ThemeDef {
    /// Localized display name for built-in themes; custom themes keep their
    /// author-chosen name.
    pub fn display_name(&self) -> String {
        if !self.builtin {
            return self.name.clone();
        }
        match self.id.as_str() {
            "light" => tr("Light").to_string(),
            "dark" => tr("Dark").to_string(),
            _ => self.name.clone(),
        }
    }
}

/// Built-in + user-imported themes available in this session.
#[derive(Clone, Debug)]
pub struct ThemeCatalog {
    pub builtin: Vec<ThemeDef>,
    pub imported: Vec<ThemeDef>,
    dir: Option<PathBuf>,
}

impl Default for ThemeCatalog {
    fn default() -> Self {
        Self::in_memory()
    }
}

impl ThemeCatalog {
    /// Built-in themes only (for tests and headless mode).
    pub fn in_memory() -> Self {
        Self {
            builtin: builtin_themes(),
            imported: Vec::new(),
            dir: None,
        }
    }

    /// Load built-in themes plus any valid JSON themes from `<config_dir>/themes/`.
    pub fn load() -> Self {
        let dir = crate::dock::config_dir().map(|d| d.join("themes"));
        Self::load_from_dir(dir)
    }

    /// Load built-in themes plus valid JSON themes from `dir`.
    pub fn load_from_dir(dir: Option<PathBuf>) -> Self {
        let builtin = builtin_themes();
        let mut imported = Vec::new();
        if let Some(ref dir) = dir
            && let Ok(entries) = std::fs::read_dir(dir)
        {
            let mut paths: Vec<PathBuf> = entries
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
                .collect();
            paths.sort();
            for path in paths {
                if let Ok(meta) = std::fs::metadata(&path)
                    && meta.len() > MAX_THEME_FILE_BYTES
                {
                    continue;
                }
                let Ok(text) = std::fs::read_to_string(&path) else {
                    continue;
                };
                let stem = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("custom");
                if let Ok(mut def) = parse_theme_json(&text, stem) {
                    def.file = Some(path.clone());
                    // Never let an imported file shadow a built-in id or duplicate another imported id.
                    if is_builtin_id(&def.id) || imported.iter().any(|t: &ThemeDef| t.id == def.id)
                    {
                        def.id = unique_imported_id(&def.id, &imported);
                    }
                    imported.push(def);
                }
            }
        }
        Self {
            builtin,
            imported,
            dir,
        }
    }

    /// All themes: built-in first, then imported.
    pub fn all(&self) -> impl Iterator<Item = &ThemeDef> {
        self.builtin.iter().chain(self.imported.iter())
    }

    /// Look up a theme by id.
    pub fn find(&self, id: &str) -> Option<&ThemeDef> {
        self.all().find(|t| t.id == id)
    }

    /// Resolve `id` safely, falling back to the default Light or Dark theme if
    /// the id is unknown or was removed.
    pub fn resolve(&self, id: &str, fallback_dark: bool) -> &ThemeDef {
        if let Some(t) = self.find(id) {
            return t;
        }
        let fallback_id = if fallback_dark {
            DEFAULT_DARK
        } else {
            DEFAULT_LIGHT
        };
        self.find(fallback_id)
            .or_else(|| self.builtin.first())
            .expect("built-in themes are non-empty")
    }

    /// Import a JSON theme file from `path`, validating it and copying a clean
    /// normalized JSON into `<config_dir>/themes/`.
    pub fn import_from_path(&mut self, path: &Path) -> Result<ThemeDef, String> {
        let meta = std::fs::metadata(path)
            .map_err(|_| tr("Could not read the selected theme file.").to_string())?;
        if meta.len() > MAX_THEME_FILE_BYTES {
            return Err(tr("Theme file is too large (max 256 KB).").to_string());
        }
        let text = std::fs::read_to_string(path)
            .map_err(|_| tr("Could not read the selected theme file.").to_string())?;
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("custom");
        self.import_json(&text, stem)
    }

    /// Import a JSON theme string, validating and persisting it when a config
    /// directory is available.
    pub fn import_json(&mut self, text: &str, fallback_id: &str) -> Result<ThemeDef, String> {
        let mut def = parse_theme_json(text, fallback_id)?;
        if is_builtin_id(&def.id) {
            def.id = format!("custom-{}", def.id);
        }
        // The same theme again takes the place of the one there; another
        // that only comes to the same id (names in other scripts all do)
        // gets one of its own.
        let same = self
            .imported
            .iter()
            .find(|t| t.name == def.name && (t.id == def.id || is_numbered(&t.id, &def.id)));
        match same {
            Some(t) => {
                def.id = t.id.clone();
                def.file = t.file.clone();
            }
            None => def.id = unique_imported_id(&def.id, &self.imported),
        }
        if let Some(dir) = &self.dir {
            let failed = |_| tr("Could not save the imported theme.").to_string();
            std::fs::create_dir_all(dir).map_err(failed)?;
            let dest = def
                .file
                .get_or_insert_with(|| dir.join(format!("{}.json", def.id)))
                .clone();
            zigzag::safe_write::write(&dest, export_theme_json(&def).as_bytes()).map_err(failed)?;
        }
        if let Some(slot) = self.imported.iter_mut().find(|t| t.id == def.id) {
            *slot = def.clone();
        } else {
            self.imported.push(def.clone());
            self.imported.sort_by_key(|t| t.name.to_lowercase());
        }
        Ok(def)
    }

    /// Remove an imported theme by id. Built-in themes cannot be removed.
    pub fn remove_imported(&mut self, id: &str) -> bool {
        let Some(at) = self.imported.iter().position(|t| t.id == id) else {
            return false;
        };
        if let Some(file) = self.imported.remove(at).file {
            let _ = std::fs::remove_file(file);
        }
        true
    }
}

fn is_builtin_id(id: &str) -> bool {
    matches!(
        id,
        "light"
            | "dark"
            | "catppuccin-light"
            | "catppuccin-dark"
            | "github-light"
            | "github-dark"
            | "gruvbox-light"
            | "gruvbox-dark"
            | "solarized-light"
            | "solarized-dark"
            | "tokyo-night-light"
            | "tokyo-night-dark"
    )
}

fn unique_imported_id(base: &str, existing: &[ThemeDef]) -> String {
    let mut candidate = base.to_string();
    let mut n = 2u32;
    while is_builtin_id(&candidate) || existing.iter().any(|t| t.id == candidate) {
        candidate = format!("{base}-{n}");
        n += 1;
    }
    candidate
}

/// Whether `id` is `base` with the number [`unique_imported_id`] puts after it.
fn is_numbered(id: &str, base: &str) -> bool {
    id.strip_prefix(base)
        .and_then(|n| n.strip_prefix('-'))
        .is_some_and(|n| n.parse::<u32>().is_ok())
}

/// Sanitize a theme identifier to lowercase ASCII `[a-z0-9-_]`.
fn sanitize_id(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if (ch == '-' || ch == '_' || ch == ' ') && !out.is_empty() && !prev_dash {
            out.push('-');
            prev_dash = true;
        }
        if out.len() >= 48 {
            break;
        }
    }
    let out = out.trim_end_matches('-').to_string();
    if out.is_empty() {
        "custom-theme".into()
    } else {
        out
    }
}

/// Parse `#RRGGBB` or `#RRGGBBAA` into an egui `Color32`.
fn parse_hex_color(s: &str) -> Option<Color32> {
    // (Cut up by the byte below: a letter of several bytes would be cut in two.)
    let hex = s.trim().strip_prefix('#').filter(|h| h.is_ascii())?;
    match hex.len() {
        6 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            Some(Color32::from_rgb(r, g, b))
        }
        8 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
            Some(Color32::from_rgba_unmultiplied(r, g, b, a))
        }
        _ => None,
    }
}

fn format_hex_color(c: Color32) -> String {
    if c.a() == 255 {
        format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
    } else {
        let [r, g, b, a] = c.to_srgba_unmultiplied();
        format!("#{:02x}{:02x}{:02x}{:02x}", r, g, b, a)
    }
}

/// Parse and validate a custom theme JSON string.
///
/// Any missing or malformed individual color key safely falls back to the
/// chosen base palette (`LIGHT` or `DARK`). Completely invalid JSON, missing
/// `colors`, or unreadable text/background contrast are rejected with an error.
pub fn parse_theme_json(json: &str, fallback_id: &str) -> Result<ThemeDef, String> {
    let v: Value = serde_json::from_str(json)
        .map_err(|_| tr("Invalid theme file: not valid JSON.").to_string())?;
    let obj = v
        .as_object()
        .ok_or_else(|| tr("Invalid theme file: expected a JSON object.").to_string())?;

    let dark = match obj.get("base").and_then(Value::as_str) {
        Some("light") => false,
        Some("dark") | None => true,
        Some(_) => {
            return Err(
                tr("Invalid theme file: \"base\" must be \"light\" or \"dark\".").to_string(),
            );
        }
    };
    let mut pal = if dark { DARK } else { LIGHT };

    let colors = obj
        .get("colors")
        .and_then(Value::as_object)
        .ok_or_else(|| tr("Invalid theme file: missing \"colors\" object.").to_string())?;

    let mut applied_any = false;
    let mut pick = |key: &str, dst: &mut Color32| {
        if let Some(c) = colors
            .get(key)
            .and_then(Value::as_str)
            .and_then(parse_hex_color)
        {
            *dst = c;
            applied_any = true;
        }
    };

    pick("toolbar", &mut pal.toolbar);
    pick("dock", &mut pal.dock);
    pick("header", &mut pal.header);
    pick("desk", &mut pal.desk);
    pick("separator", &mut pal.separator);
    pick("text", &mut pal.text);
    pick("secondary", &mut pal.secondary);
    pick("tertiary", &mut pal.tertiary);
    pick("accent", &mut pal.accent);
    pick("hover", &mut pal.hover);
    pick("pressed", &mut pal.pressed);
    pick("control", &mut pal.control);
    pick("control_border", &mut pal.control_border);
    pick("warning", &mut pal.warning);
    pick("error", &mut pal.error);
    pick("hud", &mut pal.hud);

    if !applied_any {
        return Err(tr("Invalid theme file: no valid hex colors found.").to_string());
    }

    // Protect against broken/unreadable themes where text blends into the background.
    if contrast_ratio(pal.text, pal.dock) < MIN_TEXT_CONTRAST
        || contrast_ratio(pal.text, pal.control) < MIN_TEXT_CONTRAST
    {
        return Err(
            tr("Theme rejected: text contrast against panels or controls is too low.").to_string(),
        );
    }

    let name = obj
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback_id)
        .chars()
        .take(64)
        .collect::<String>();
    let id = obj
        .get("id")
        .and_then(Value::as_str)
        .map(sanitize_id)
        .unwrap_or_else(|| sanitize_id(&name));
    let high_contrast = obj
        .get("high_contrast")
        .and_then(Value::as_bool)
        .unwrap_or_else(|| contrast_ratio(pal.text, pal.dock) >= 14.0);

    Ok(ThemeDef {
        id,
        name,
        dark,
        high_contrast,
        builtin: false,
        pal,
        file: None,
    })
}

/// Serialize a theme as a clean, shareable JSON file.
pub fn export_theme_json(theme: &ThemeDef) -> String {
    let p = theme.pal;
    let obj = serde_json::json!({
        "id": theme.id,
        "name": theme.name,
        "base": if theme.dark { "dark" } else { "light" },
        "high_contrast": theme.high_contrast,
        "colors": {
            "toolbar": format_hex_color(p.toolbar),
            "dock": format_hex_color(p.dock),
            "header": format_hex_color(p.header),
            "desk": format_hex_color(p.desk),
            "separator": format_hex_color(p.separator),
            "text": format_hex_color(p.text),
            "secondary": format_hex_color(p.secondary),
            "tertiary": format_hex_color(p.tertiary),
            "accent": format_hex_color(p.accent),
            "hover": format_hex_color(p.hover),
            "pressed": format_hex_color(p.pressed),
            "control": format_hex_color(p.control),
            "control_border": format_hex_color(p.control_border),
            "warning": format_hex_color(p.warning),
            "error": format_hex_color(p.error),
            "hud": format_hex_color(p.hud),
        }
    });
    serde_json::to_string_pretty(&obj).unwrap_or_default()
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// The curated set of 12 paired built-in themes (6 Light + 6 Dark families).
pub fn builtin_themes() -> Vec<ThemeDef> {
    vec![
        // 1. ZigZag Default (Light / Dark)
        ThemeDef {
            id: DEFAULT_LIGHT.into(),
            name: "Light".into(),
            dark: false,
            high_contrast: false,
            builtin: true,
            file: None,
            pal: LIGHT,
        },
        ThemeDef {
            id: DEFAULT_DARK.into(),
            name: "Dark".into(),
            dark: true,
            high_contrast: false,
            builtin: true,
            file: None,
            pal: DARK,
        },
        // 2. Catppuccin (Light / Dark)
        ThemeDef {
            id: "catppuccin-light".into(),
            name: "Catppuccin Light".into(),
            dark: false,
            high_contrast: false,
            builtin: true,
            file: None,
            pal: Pal {
                dark: false,
                toolbar: rgb(239, 241, 245),
                dock: rgb(230, 233, 239),
                header: rgb(220, 224, 232),
                desk: rgb(204, 208, 218),
                separator: rgb(188, 192, 204),
                text: rgb(76, 79, 105),
                secondary: rgb(108, 111, 133),
                tertiary: rgb(140, 143, 161),
                accent: rgb(136, 57, 239),
                hover: Color32::from_rgba_premultiplied(0, 0, 0, 12),
                pressed: Color32::from_rgba_premultiplied(0, 0, 0, 24),
                control: rgb(239, 241, 245),
                control_border: rgb(172, 176, 190),
                warning: rgb(223, 142, 29),
                error: rgb(210, 15, 57),
                hud: Color32::from_rgba_premultiplied(48, 52, 70, 225),
            },
        },
        ThemeDef {
            id: "catppuccin-dark".into(),
            name: "Catppuccin Dark".into(),
            dark: true,
            high_contrast: false,
            builtin: true,
            file: None,
            pal: Pal {
                dark: true,
                toolbar: rgb(24, 24, 37),
                dock: rgb(30, 30, 46),
                header: rgb(49, 50, 68),
                desk: rgb(17, 17, 27),
                separator: rgb(69, 71, 90),
                text: rgb(205, 214, 244),
                secondary: rgb(166, 173, 200),
                tertiary: rgb(127, 132, 156),
                accent: rgb(203, 166, 247),
                hover: Color32::from_rgba_premultiplied(24, 24, 38, 22),
                pressed: Color32::from_rgba_premultiplied(36, 36, 56, 34),
                control: rgb(49, 50, 68),
                control_border: rgb(88, 91, 112),
                warning: rgb(249, 226, 175),
                error: rgb(243, 139, 168),
                hud: Color32::from_rgba_premultiplied(17, 17, 27, 230),
            },
        },
        // 3. GitHub (Light / Dark)
        ThemeDef {
            id: "github-light".into(),
            name: "GitHub Light".into(),
            dark: false,
            high_contrast: false,
            builtin: true,
            file: None,
            pal: Pal {
                dark: false,
                toolbar: rgb(246, 248, 250),
                dock: rgb(246, 248, 250),
                header: rgb(234, 238, 242),
                desk: rgb(216, 222, 228),
                separator: rgb(208, 215, 222),
                text: rgb(31, 35, 40),
                secondary: rgb(89, 99, 110),
                tertiary: rgb(129, 139, 152),
                accent: rgb(9, 105, 218),
                hover: Color32::from_rgba_premultiplied(0, 0, 0, 12),
                pressed: Color32::from_rgba_premultiplied(0, 0, 0, 24),
                control: rgb(255, 255, 255),
                control_border: rgb(208, 215, 222),
                warning: rgb(154, 103, 0),
                error: rgb(209, 36, 47),
                hud: Color32::from_rgba_premultiplied(31, 35, 40, 228),
            },
        },
        ThemeDef {
            id: "github-dark".into(),
            name: "GitHub Dark".into(),
            dark: true,
            high_contrast: false,
            builtin: true,
            file: None,
            pal: Pal {
                dark: true,
                toolbar: rgb(1, 4, 9),
                dock: rgb(13, 17, 23),
                header: rgb(22, 27, 34),
                desk: rgb(1, 4, 9),
                separator: rgb(48, 54, 61),
                text: rgb(230, 237, 243),
                secondary: rgb(145, 152, 161),
                tertiary: rgb(101, 108, 118),
                accent: rgb(47, 129, 247),
                hover: Color32::from_rgba_premultiplied(22, 28, 36, 22),
                pressed: Color32::from_rgba_premultiplied(34, 42, 54, 34),
                control: rgb(33, 38, 45),
                control_border: rgb(61, 68, 77),
                warning: rgb(210, 153, 34),
                error: rgb(248, 81, 73),
                hud: Color32::from_rgba_premultiplied(1, 4, 9, 232),
            },
        },
        // 4. Gruvbox (Light / Dark)
        ThemeDef {
            id: "gruvbox-light".into(),
            name: "Gruvbox Light".into(),
            dark: false,
            high_contrast: false,
            builtin: true,
            file: None,
            pal: Pal {
                dark: false,
                toolbar: rgb(249, 245, 215),
                dock: rgb(242, 229, 188),
                header: rgb(235, 219, 178),
                desk: rgb(213, 196, 161),
                separator: rgb(189, 174, 147),
                text: rgb(60, 56, 54),
                secondary: rgb(102, 92, 84),
                tertiary: rgb(146, 131, 116),
                accent: rgb(7, 102, 120),
                hover: Color32::from_rgba_premultiplied(0, 0, 0, 12),
                pressed: Color32::from_rgba_premultiplied(0, 0, 0, 24),
                control: rgb(240, 227, 184),
                control_border: rgb(189, 174, 147),
                warning: rgb(181, 118, 20),
                error: rgb(157, 0, 6),
                hud: Color32::from_rgba_premultiplied(40, 40, 40, 225),
            },
        },
        ThemeDef {
            id: "gruvbox-dark".into(),
            name: "Gruvbox Dark".into(),
            dark: true,
            high_contrast: false,
            builtin: true,
            file: None,
            pal: Pal {
                dark: true,
                toolbar: rgb(50, 48, 47),
                dock: rgb(40, 40, 40),
                header: rgb(60, 56, 54),
                desk: rgb(29, 32, 33),
                separator: rgb(80, 73, 69),
                text: rgb(235, 219, 178),
                secondary: rgb(189, 174, 147),
                tertiary: rgb(146, 131, 116),
                accent: rgb(215, 153, 33),
                hover: Color32::from_rgba_premultiplied(24, 22, 20, 20),
                pressed: Color32::from_rgba_premultiplied(36, 33, 30, 32),
                control: rgb(60, 56, 54),
                control_border: rgb(102, 92, 84),
                warning: rgb(250, 189, 47),
                error: rgb(251, 73, 52),
                hud: Color32::from_rgba_premultiplied(29, 32, 33, 230),
            },
        },
        // 5. Solarized (Light / Dark)
        ThemeDef {
            id: "solarized-light".into(),
            name: "Solarized Light".into(),
            dark: false,
            high_contrast: false,
            builtin: true,
            file: None,
            pal: Pal {
                dark: false,
                toolbar: rgb(245, 239, 222),
                dock: rgb(238, 232, 213),
                header: rgb(230, 223, 202),
                desk: rgb(221, 214, 193),
                separator: rgb(206, 199, 177),
                text: rgb(7, 54, 66),
                secondary: rgb(88, 110, 117),
                tertiary: rgb(131, 148, 150),
                accent: rgb(38, 139, 210),
                hover: Color32::from_rgba_premultiplied(0, 0, 0, 12),
                pressed: Color32::from_rgba_premultiplied(0, 0, 0, 24),
                control: rgb(244, 237, 217),
                control_border: rgb(196, 189, 168),
                warning: rgb(181, 137, 0),
                error: rgb(220, 50, 47),
                hud: Color32::from_rgba_premultiplied(7, 54, 66, 225),
            },
        },
        ThemeDef {
            id: "solarized-dark".into(),
            name: "Solarized Dark".into(),
            dark: true,
            high_contrast: false,
            builtin: true,
            file: None,
            pal: Pal {
                dark: true,
                toolbar: rgb(7, 54, 66),
                dock: rgb(0, 43, 54),
                header: rgb(7, 54, 66),
                desk: rgb(0, 33, 43),
                separator: rgb(24, 72, 86),
                text: rgb(238, 232, 213),
                secondary: rgb(147, 161, 161),
                tertiary: rgb(101, 123, 131),
                accent: rgb(38, 139, 210),
                hover: Color32::from_rgba_premultiplied(16, 28, 32, 20),
                pressed: Color32::from_rgba_premultiplied(24, 40, 46, 32),
                control: rgb(13, 64, 78),
                control_border: rgb(36, 92, 108),
                warning: rgb(181, 137, 0),
                error: rgb(220, 50, 47),
                hud: Color32::from_rgba_premultiplied(0, 33, 43, 230),
            },
        },
        // 6. Tokyo Night (Light / Dark)
        ThemeDef {
            id: "tokyo-night-light".into(),
            name: "Tokyo Night Light".into(),
            dark: false,
            high_contrast: false,
            builtin: true,
            file: None,
            pal: Pal {
                dark: false,
                toolbar: rgb(225, 226, 231),
                dock: rgb(213, 214, 219),
                header: rgb(201, 203, 211),
                desk: rgb(188, 191, 201),
                separator: rgb(176, 180, 194),
                text: rgb(52, 59, 88),
                secondary: rgb(86, 95, 137),
                tertiary: rgb(132, 140, 173),
                accent: rgb(46, 125, 233),
                hover: Color32::from_rgba_premultiplied(0, 0, 0, 12),
                pressed: Color32::from_rgba_premultiplied(0, 0, 0, 24),
                control: rgb(230, 231, 237),
                control_border: rgb(170, 175, 192),
                warning: rgb(140, 108, 62),
                error: rgb(198, 67, 67),
                hud: Color32::from_rgba_premultiplied(52, 59, 88, 225),
            },
        },
        ThemeDef {
            id: "tokyo-night-dark".into(),
            name: "Tokyo Night Dark".into(),
            dark: true,
            high_contrast: false,
            builtin: true,
            file: None,
            pal: Pal {
                dark: true,
                toolbar: rgb(22, 22, 30),
                dock: rgb(26, 27, 38),
                header: rgb(36, 40, 59),
                desk: rgb(19, 20, 28),
                separator: rgb(59, 66, 97),
                text: rgb(192, 202, 245),
                secondary: rgb(169, 177, 214),
                tertiary: rgb(115, 122, 162),
                accent: rgb(122, 162, 247),
                hover: Color32::from_rgba_premultiplied(20, 24, 38, 22),
                pressed: Color32::from_rgba_premultiplied(32, 36, 56, 34),
                control: rgb(41, 46, 66),
                control_border: rgb(65, 72, 104),
                warning: rgb(224, 175, 104),
                error: rgb(247, 118, 142),
                hud: Color32::from_rgba_premultiplied(19, 20, 28, 230),
            },
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_catalog_has_12_paired_readable_themes() {
        let cat = ThemeCatalog::in_memory();
        assert_eq!(cat.builtin.len(), 12);
        let light_count = cat.builtin.iter().filter(|t| !t.dark).count();
        let dark_count = cat.builtin.iter().filter(|t| t.dark).count();
        assert_eq!(light_count, 6);
        assert_eq!(dark_count, 6);
        let mut ids = std::collections::HashSet::new();
        for t in &cat.builtin {
            assert!(ids.insert(t.id.clone()), "duplicate theme id {}", t.id);
            assert!(
                contrast_ratio(t.pal.text, t.pal.dock) >= 4.5,
                "low text/dock contrast in {}",
                t.id
            );
            // Words on a selected row, a button, a menu's row: on the accent,
            // and on the fainter one of a layer selected with others.
            for (ink, strength) in [(t.pal.on_accent(), 1.0), (t.pal.on_faded_accent(0.55), 0.55)] {
                let ground = t.pal.dock.blend(t.pal.accent.gamma_multiply(strength));
                let stock = t.id == DEFAULT_LIGHT || t.id == DEFAULT_DARK;
                let ratio = contrast_ratio(ink, ground);
                assert!(stock || ratio >= 3.0, "{ratio:.2} on the accent at {strength} in {}", t.id);
            }
            assert!(
                contrast_ratio(t.pal.text, t.pal.control) >= 4.5,
                "low text/control contrast in {}",
                t.id
            );
        }
    }

    #[test]
    fn resolve_falls_back_safely_when_theme_missing() {
        let cat = ThemeCatalog::in_memory();
        assert_eq!(cat.resolve("does-not-exist", false).id, DEFAULT_LIGHT);
        assert_eq!(cat.resolve("does-not-exist", true).id, DEFAULT_DARK);
        assert_eq!(cat.resolve("github-dark", false).id, "github-dark");
    }

    #[test]
    fn partial_and_malformed_colors_fall_back_to_base_palette() {
        let json = r##"{
            "name": "My Warm Light",
            "base": "light",
            "colors": {
                "accent": "#d95f02",
                "desk": "not-a-color"
            }
        }"##;
        let def = parse_theme_json(json, "warm").expect("should parse");
        assert_eq!(def.id, "my-warm-light");
        assert_eq!(def.name, "My Warm Light");
        assert!(!def.dark);
        assert_eq!(def.pal.accent, Color32::from_rgb(0xd9, 0x5f, 0x02));
        // Invalid hex falls back to LIGHT.desk
        assert_eq!(def.pal.desk, LIGHT.desk);
        assert_eq!(def.pal.dock, LIGHT.dock);
    }

    #[test]
    fn low_contrast_and_broken_json_are_rejected() {
        let broken = "{ not json";
        assert!(parse_theme_json(broken, "x").is_err());

        let no_colors = r#"{"name": "Empty", "base": "dark"}"#;
        assert!(parse_theme_json(no_colors, "x").is_err());

        let unreadable = r##"{
            "name": "Invisible",
            "base": "dark",
            "colors": {
                "dock": "#222222",
                "text": "#262626"
            }
        }"##;
        assert!(parse_theme_json(unreadable, "x").is_err());
    }

    fn theme(name: &str, accent: &str) -> String {
        format!(r##"{{"name": "{name}", "base": "dark", "colors": {{"accent": "{accent}"}}}}"##)
    }

    #[test]
    fn a_color_with_an_accented_letter_is_no_color() {
        let json = r##"{"base": "dark", "colors": {"accent": "#aébcd", "desk": "#101010"}}"##;
        let def = parse_theme_json(json, "x").expect("the other color counts");
        assert_eq!(def.pal.accent, DARK.accent);
        assert!(parse_theme_json(&theme("x", "#aébcdef"), "x").is_err());
    }

    #[test]
    fn an_imported_theme_named_like_a_built_in_family_is_the_one_shown() {
        let mut cat = ThemeCatalog::in_memory();
        for name in ["Tokyo Night", "Catppuccin Mocha", "Catppuccin Latte"] {
            let def = cat.import_json(&theme(name, "#ff0000"), "x").unwrap();
            let shown = cat.resolve(&def.id, true);
            assert!(!shown.builtin, "{name} shows {}", shown.id);
            assert_eq!(shown.pal.accent, Color32::RED);
        }
    }

    #[test]
    fn themes_that_come_to_the_same_id_are_all_kept() {
        let dir = std::env::temp_dir().join(format!("zigzag-themes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut cat = ThemeCatalog::load_from_dir(Some(dir.clone()));
        let night = cat.import_json(&theme("夜", "#ff0000"), "x").unwrap();
        let forest = cat.import_json(&theme("森", "#00ff00"), "x").unwrap();
        assert_ne!(night.id, forest.id);
        // The same one again, changed, takes its own place.
        let again = cat.import_json(&theme("森", "#0000ff"), "x").unwrap();
        assert_eq!(again.id, forest.id);
        assert_eq!(cat.imported.len(), 2);
        // Both are there next time; one put there by hand goes with its file.
        std::fs::write(dir.join("by hand.json"), theme("Mine", "#ffff00")).unwrap();
        let mut cat = ThemeCatalog::load_from_dir(Some(dir.clone()));
        assert_eq!(cat.imported.len(), 3);
        assert_eq!(cat.resolve(&forest.id, true).pal.accent, Color32::BLUE);
        assert!(cat.remove_imported("mine"));
        assert_eq!(ThemeCatalog::load_from_dir(Some(dir.clone())).imported.len(), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn export_and_reimport_round_trip_without_shadowing_builtin() {
        let mut cat = ThemeCatalog::in_memory();
        let mocha = cat.resolve("catppuccin-dark", true).clone();
        let json = export_theme_json(&mocha);
        let imported = cat.import_json(&json, "mocha").expect("reimport succeeds");
        assert_ne!(imported.id, "catppuccin-dark");
        assert!(!imported.builtin);
        assert_eq!(imported.pal.toolbar, mocha.pal.toolbar);
        assert_eq!(imported.pal.dock, mocha.pal.dock);
        assert_eq!(imported.pal.desk, mocha.pal.desk);
        assert_eq!(imported.pal.text, mocha.pal.text);
        assert_eq!(imported.pal.accent, mocha.pal.accent);
        assert_eq!(imported.pal.control, mocha.pal.control);
        assert!(cat.remove_imported(&imported.id));
        assert!(!cat.remove_imported("catppuccin-dark"));
    }
}
