//! Zoom that counts from the design's real size: 100% (View › Actual
//! Size) shows a millimetre of the design as a millimetre of the screen,
//! as Wilcom's and Hatch's Zoom 1:1 and Illustrator's (and VectorCraft's)
//! Actual Size with Display Print Size on do.
//!
//! The screen's size is what the system says of the display the window
//! is on (VectorCraft's `screen_density.rs` does the same):
//!
//! - macOS: `CGDisplayScreenSize` against the display's size in points.
//! - Windows: the monitor's raw density (`GetDpiForMonitor`).
//! - Linux: the window's Wayland `wl_output` or X11 `xrandr` output,
//!   refined with the monitor's 1-mm EDID dimensions.
//! - Elsewhere, or a display that says nothing believable: 96 of the
//!   system's points to an inch, as Windows counts at 100%.
//!
//! The keys 1, 2 and 3 are zooms to come back to while digitizing: 1 is
//! the real size, 2 and 3 the two zooms set in Settings › General (300%
//! and 600% to start with). A key takes the view there, about the
//! pointer; the same key again goes back to where the view was.

use crate::app::Studio;
use crate::canvas::View;
use eframe::egui::{self, Pos2};
use zigzag::i18n::tr;

/// An inch, in millimetres.
const MM_PER_INCH: f32 = 25.4;

/// What's assumed of a display that doesn't say how large it is: the
/// system's points to a millimetre (96 an inch).
const FALLBACK_POINTS_PER_MM: f32 = 96.0 / MM_PER_INCH;

/// How often the display is looked at again, in seconds (the window may
/// have moved to another one).
const LOOK_EVERY: f64 = 1.0;

/// The zooms the status bar offers, in percent.
pub const STOPS: [f32; 9] = [25.0, 50.0, 100.0, 150.0, 200.0, 300.0, 400.0, 600.0, 800.0];

/// The zooms the keys 2 and 3 start with, in percent.
pub const FIRST_KEYS: [u32; 2] = [300, 600];

/// The zooms a key may be set to, in percent.
pub const KEY_RANGE: std::ops::RangeInclusive<u32> = 25..=2000;

/// Sensible bounds for a monitor's diagonal size, in inches.
pub const DIAGONAL_IN_RANGE: std::ops::RangeInclusive<f32> = 5.0..=150.0;

/// Format a monitor's diagonal size in inches (`"27"`, `"16.2"`).
pub fn fmt_screen_inches(v: f32) -> String {
    let r = (v * 10.0).round() / 10.0;
    if (r - r.round()).abs() < 0.05 {
        format!("{:.0}", r.round())
    } else {
        format!("{r:.1}")
    }
}

/// Parse a typed diagonal screen size in inches (`"27"`, `"27\""`, `"16.2 in"`, `"15,6"`).
pub fn parse_screen_inches(s: &str) -> Option<f32> {
    let t = s
        .trim()
        .trim_end_matches(|c: char| matches!(c, '"' | '″' | '”'))
        .trim();
    let t = t
        .strip_suffix("in.")
        .or_else(|| t.strip_suffix("IN."))
        .or_else(|| t.strip_suffix("in"))
        .or_else(|| t.strip_suffix("IN"))
        .unwrap_or(t)
        .trim()
        .replace(',', ".");
    t.parse::<f32>()
        .ok()
        .filter(|v| v.is_finite() && DIAGONAL_IN_RANGE.contains(v))
}

#[derive(Default)]
pub struct Zoom {
    /// The display's device pixels to a millimetre, as last measured:
    /// `None` when it doesn't say (the fallback is used).
    device_per_mm: Option<f32>,
    /// The display's current backing pixel dimensions `(width, height)`,
    /// used to convert a physical diagonal size in inches into device pixels
    /// per millimetre across display scaling changes.
    monitor_px: Option<(f32, f32)>,
    /// Manual diagonal size override for the current monitor, in inches.
    screen_inches: Option<f32>,
    /// Stable hardware identifier of the monitor the window is currently on.
    monitor_id: String,
    /// Human-readable name of the monitor the window is currently on.
    monitor_name: Option<String>,
    /// The system's device pixels to a point there.
    native: f32,
    /// The window's pixels to a point (with the interface size).
    ppp: f32,
    /// When the display was last looked at.
    looked: Option<f64>,
    /// True when running on a native Wayland surface (monitor tracking comes
    /// from `wl_surface` enter/leave rather than global window coordinates).
    wayland_session: bool,
    /// When the Wayland surface's `wl_output` was last sampled.
    wayland_looked: Option<f64>,
    /// Where the pointer is, as of this frame: what a zoom key zooms
    /// about.
    pointer: Option<Pos2>,
    /// Where the view was before a zoom key took it elsewhere, and the
    /// zoom that key went to: the same key again goes back.
    back: Option<(View, f32)>,
    /// The zoom being typed in the status bar, while it's being typed.
    pub(crate) typed: Option<String>,
}

impl Zoom {
    /// The automatic (uncalibrated) device pixels to a millimetre.
    fn automatic_device_per_mm(&self) -> f32 {
        let native = if self.native > 0.0 { self.native } else { 1.0 };
        self.device_per_mm.unwrap_or(FALLBACK_POINTS_PER_MM * native)
    }

    /// The monitor's reported diagonal size in inches, when both its pixel
    /// dimensions and physical density are known.
    fn reported_diagonal_inches(&self) -> Option<f32> {
        let (w, h) = self.monitor_px?;
        let dpmm = self.device_per_mm?;
        if w <= 0.0 || h <= 0.0 || dpmm <= 0.0 {
            return None;
        }
        let diag_in = w.hypot(h) / (dpmm * MM_PER_INCH);
        (diag_in.is_finite() && DIAGONAL_IN_RANGE.contains(&diag_in)).then_some(diag_in)
    }

    /// Device pixels to a millimetre when a manual diagonal size `inches` is set.
    fn device_per_mm_with(&self, inches: Option<f32>) -> f32 {
        if let (Some(diag_in), Some((w, h))) = (inches, self.monitor_px)
            && diag_in.is_finite()
            && DIAGONAL_IN_RANGE.contains(&diag_in)
            && w > 0.0
            && h > 0.0
        {
            return w.hypot(h) / (diag_in * MM_PER_INCH);
        }
        self.automatic_device_per_mm()
    }

    /// The effective device pixels to a millimetre on the current monitor,
    /// preferring the manual diagonal size when set.
    fn effective_device_per_mm(&self) -> f32 {
        self.device_per_mm_with(self.screen_inches)
    }

    /// The window's points to a millimetre of the screen.
    fn points_per_mm(&self) -> f32 {
        let ppp = if self.ppp > 0.0 { self.ppp } else { 1.0 };
        self.effective_device_per_mm() / ppp
    }
}

impl Studio {
    /// Sample the native window handle when running under eframe. On Wayland,
    /// global window coordinates do not exist (`outer_rect` is `None`), so we
    /// read the `wl_output` currently entered by the window's `wl_surface`
    /// directly from winit's Wayland state.
    #[cfg_attr(not(target_os = "linux"), allow(unused_variables))]
    pub(crate) fn note_window_frame(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        #[cfg(target_os = "linux")]
        {
            if cfg!(test) {
                return;
            }
            use raw_window_handle::{
                HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
            };
            let (Ok(dh), Ok(wh)) = (frame.display_handle(), frame.window_handle()) else {
                return;
            };
            let (RawDisplayHandle::Wayland(d), RawWindowHandle::Wayland(w)) =
                (dh.as_raw(), wh.as_raw())
            else {
                return;
            };
            self.zoom.wayland_session = true;
            let now = ctx.input(|i| i.time);
            // Poll quickly (every 0.25s, or every frame until the compositor
            // sends the initial `wl_surface.enter`) — purely in-memory.
            if self.zoom.wayland_looked.is_some_and(|t| now - t < 0.25) {
                return;
            }
            let native = ctx
                .input(|i| i.viewport().native_pixels_per_point)
                .unwrap_or(1.0);
            self.zoom.native = native;
            if let Some(probe) =
                linux::query_wayland(ctx, d.display.as_ptr(), w.surface.as_ptr(), native)
            {
                self.zoom.wayland_looked = Some(now);
                let changed = self.zoom.monitor_id != probe.id
                    || self.zoom.monitor_name != probe.name
                    || self.zoom.device_per_mm != probe.px_per_mm
                    || self.zoom.monitor_px != probe.px_size;
                self.zoom.monitor_id = probe.id;
                self.zoom.monitor_name = probe.name;
                self.zoom.device_per_mm = probe.px_per_mm;
                self.zoom.monitor_px = probe.px_size;
                self.sync_display_calibration();
                if changed {
                    ctx.request_repaint();
                }
            }
        }
    }

    /// Look at the display the window is on (once a second): how large
    /// it is, so 100% can be the design's real size.
    pub(crate) fn measure_screen(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        self.zoom.ppp = ctx.pixels_per_point();
        self.zoom.pointer = ctx.pointer_hover_pos();
        // (A test is on no display: the one the tests run beside isn't
        // theirs to measure.)
        if cfg!(test) {
            self.sync_display_calibration();
            return;
        }
        if !self.zoom.wayland_session && self.zoom.looked.is_none_or(|t| now - t >= LOOK_EVERY) {
            self.zoom.looked = Some(now);
            let (native, outer, mon_size) = ctx.input(|i| {
                (
                    i.viewport().native_pixels_per_point,
                    i.viewport().outer_rect,
                    i.viewport().monitor_size,
                )
            });
            let native = native.unwrap_or(1.0);
            self.zoom.native = native;
            // (The window's middle in the system's points: egui's are scaled
            // by the interface size.)
            let at = outer.map(|r| r.center().to_vec2() * ctx.zoom_factor());
            let at_pt = at.map(|v| (v.x as f64, v.y as f64));
            let mon_pt = monitor_points(mon_size, ctx.zoom_factor());
            let probe = query_display(ctx, at_pt, native, mon_pt);
            self.zoom.monitor_id = probe.id;
            self.zoom.monitor_name = probe.name;
            self.zoom.device_per_mm = probe.px_per_mm;
            self.zoom.monitor_px = probe.px_size.or_else(|| {
                mon_pt
                    .filter(|&(w, h)| w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0)
                    .map(|(w, h)| (w * native, h * native))
            });
        }
        self.sync_display_calibration();
    }

    /// Stable hardware identifier of the monitor the window is currently on.
    pub(crate) fn monitor_key(&self) -> &str {
        if self.zoom.monitor_id.is_empty() {
            "default"
        } else {
            &self.zoom.monitor_id
        }
    }

    /// Human-readable monitor name (e.g. `"Built-in Retina Display"`,
    /// `"DELL U2723QE"`, `"HDMI-1"`), when known.
    pub(crate) fn monitor_display_name(&self) -> Option<&str> {
        self.zoom.monitor_name.as_deref()
    }

    /// The monitor's automatically reported diagonal size in inches, if known.
    pub(crate) fn reported_screen_inches(&self) -> Option<f32> {
        self.zoom.reported_diagonal_inches()
    }

    /// Whether the display said how large it is or was given a size manually
    /// (100% is a guess when neither holds).
    pub(crate) fn screen_measured(&self) -> bool {
        self.screen_calibrated() || self.zoom.device_per_mm.is_some()
    }

    /// Whether the current monitor has a manual screen size override in effect.
    pub(crate) fn screen_calibrated(&self) -> bool {
        self.zoom.screen_inches.is_some() && self.zoom.monitor_px.is_some()
    }

    /// Refresh cached override after `prefs.display_inches` changes.
    pub(crate) fn sync_display_calibration(&mut self) {
        self.zoom.screen_inches = self
            .prefs
            .display_inches
            .get(self.monitor_key())
            .copied();
    }

    /// The view's zoom in percent: 100 is the design's real size.
    pub(crate) fn zoom_percent(&self) -> f32 {
        self.ws.view.scale / self.zoom.points_per_mm() * 100.0
    }

    /// Zoom to `percent` of the real size, keeping the design point under
    /// `anchor` (the canvas's middle when it's `None`) where it is.
    pub(crate) fn zoom_to_percent(&mut self, percent: f32, anchor: Option<Pos2>) {
        let rect = self.ws.canvas_rect;
        if rect.width() <= 0.0 || !percent.is_finite() || percent <= 0.0 {
            return;
        }
        let want = self.zoom.points_per_mm() * percent / 100.0;
        let at = anchor.filter(|p| rect.contains(*p)).unwrap_or(rect.center());
        self.ws.view.zoom_at(rect, at, want / self.ws.view.scale);
    }

    /// A zoom key (1, 2, 3, or View › Actual Size): to `percent`, about
    /// the pointer; pressed at that zoom, back to where the view was.
    pub(crate) fn zoom_key(&mut self, percent: f32) {
        if let Some((view, went)) = self.zoom.back
            && (went - percent).abs() < 0.01
            && (self.zoom_percent() - percent).abs() < 0.5
        {
            self.ws.view = view;
            self.zoom.back = None;
            return;
        }
        // (Coming back from another key's zoom goes back to the view
        // before either.)
        let from = match self.zoom.back {
            Some((view, went)) if (self.zoom_percent() - went).abs() < 0.5 => view,
            _ => self.ws.view,
        };
        self.zoom_to_percent(percent, self.zoom.pointer);
        self.zoom.back = Some((from, percent));
    }

    /// The zoom of key `n` (1, 2 or 3), in percent.
    pub(crate) fn zoom_key_percent(&self, n: usize) -> f32 {
        match n {
            2 | 3 => self.prefs.zoom_keys[n - 2] as f32,
            _ => 100.0,
        }
    }

    /// A view another tab had: no zoom key's way back applies to it.
    pub(crate) fn forget_zoom_back(&mut self) {
        self.zoom.back = None;
    }

    /// The status bar's zoom: what it is, typed over to set it, and a
    /// menu of the usual ones.
    pub(crate) fn zoom_control(&mut self, ui: &mut egui::Ui) {
        let now = self.zoom_percent();
        let mut open = false;
        let mut chosen: Option<f32> = None;
        let mut fit = false;
        let mut fit_hoop = false;
        let mut calibrate = false;
        let shown = fmt_percent(now);
        let about = if self.screen_calibrated() {
            tr("Zoom: 100% is your design's real size on this screen (calibrated)")
        } else if self.screen_measured() {
            tr("Zoom: 100% is your design's real size on this screen")
        } else {
            tr("Zoom: this display doesn't say how large it is, so 100% is about the real size")
        };
        let r = egui::ComboBox::from_id_salt("zoom")
            .selected_text(egui::RichText::new(&shown).size(11.0))
            .width(48.0)
            .height(420.0)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show_ui(ui, |ui| {
                use crate::flyout::{RowIcon, menu_row, menu_separator};
                open = true;
                ui.set_min_width(200.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                // Typed: a number, with or without its %.
                let text = self.zoom.typed.get_or_insert_with(|| format!("{:.0}", now.round()));
                let r = ui.add(
                    egui::TextEdit::singleline(text)
                        .desired_width(184.0)
                        .hint_text(tr("Zoom %")),
                );
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    if let Some(v) = parse_percent(text) {
                        chosen = Some(v);
                    }
                    ui.close();
                }
                menu_separator(ui);
                for stop in STOPS.iter().rev() {
                    let key = (1..=3)
                        .find(|&n| (self.zoom_key_percent(n) - stop).abs() < 0.01)
                        .map(|n| n.to_string())
                        .unwrap_or_default();
                    let at = (now - stop).abs() < 0.5;
                    if menu_row(ui, RowIcon::None, &fmt_percent(*stop), &key, at, true).clicked() {
                        chosen = Some(*stop);
                        ui.close();
                    }
                }
                // A key's zoom that isn't one of the stops.
                for n in 2..=3 {
                    let k = self.zoom_key_percent(n);
                    if !STOPS.iter().any(|s| (s - k).abs() < 0.01)
                        && menu_row(
                            ui,
                            RowIcon::None,
                            &fmt_percent(k),
                            &n.to_string(),
                            (now - k).abs() < 0.5,
                            true,
                        )
                        .clicked()
                    {
                        chosen = Some(k);
                        ui.close();
                    }
                }
                menu_separator(ui);
                let fit_key = self
                    .shortcut_for_action(
                        crate::commands::Action::ZoomFit,
                        Some(crate::commands::Sc {
                            key: egui::Key::Num0,
                            cmd: true,
                            shift: false,
                            alt: false,
                        }),
                    )
                    .map(|sc| ui.ctx().format_shortcut(&sc.egui()))
                    .unwrap_or_default();
                if menu_row(ui, RowIcon::None, tr("Zoom to Fit"), &fit_key, false, true).clicked() {
                    fit = true;
                    ui.close();
                }
                let hoop_key = self
                    .shortcut_for_action(crate::commands::Action::ZoomHoop, None)
                    .map(|sc| ui.ctx().format_shortcut(&sc.egui()))
                    .unwrap_or_default();
                let on = self.prefs.show_hoop;
                if menu_row(ui, RowIcon::None, tr("Zoom to Hoop"), &hoop_key, false, on).clicked() {
                    fit_hoop = true;
                    ui.close();
                }
                menu_separator(ui);
                if menu_row(ui, RowIcon::None, tr("Screen Size…"), "", false, true).clicked() {
                    calibrate = true;
                    ui.close();
                }
            })
            .response
            .on_hover_text(about);
        // (Named for what it is, not for the zoom it shows.)
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tr("Zoom level")));
        // (Closed: what's typed starts from the zoom next time.)
        if !open || chosen.is_some() || fit || fit_hoop || calibrate {
            self.zoom.typed = None;
        }
        if let Some(v) = chosen {
            self.zoom_to_percent(v, None);
        } else if fit {
            self.request_fit();
        } else if fit_hoop {
            self.request_hoop_fit();
        } else if calibrate {
            self.open_settings(crate::settings::Section::General);
            self.settings_ui.to_screen_size = true;
        }
    }
}

/// A zoom as the status bar shows it: whole percent, or one decimal
/// under 10%.
pub fn fmt_percent(v: f32) -> String {
    if v < 9.95 {
        format!("{v:.1}%")
    } else {
        format!("{:.0}%", v.round())
    }
}

/// A typed zoom: "300", "300%", " 2.5 % " (commas as decimal points too).
pub fn parse_percent(s: &str) -> Option<f32> {
    let t = s.trim().trim_end_matches('%').trim().replace(',', ".");
    t.parse::<f32>().ok().filter(|v| v.is_finite() && *v > 0.0)
}

struct DisplayProbe {
    id: String,
    name: Option<String>,
    px_per_mm: Option<f32>,
    px_size: Option<(f32, f32)>,
}

/// egui-winit divides the physical monitor dimensions by pixels_per_point,
/// which includes both native scaling and the interface zoom.
fn monitor_points(size: Option<egui::Vec2>, zoom: f32) -> Option<(f32, f32)> {
    size.map(|s| (s.x * zoom, s.y * zoom))
}

/// Query a stable hardware monitor identifier, a human-readable display name,
/// and the automatic physical density (device pixels per millimetre) for the
/// monitor containing `at` (in system points).
#[cfg_attr(any(target_os = "macos", target_os = "windows"), allow(unused_variables))]
fn query_display(
    ctx: &egui::Context,
    at: Option<(f64, f64)>,
    native: f32,
    mon_size: Option<(f32, f32)>,
) -> DisplayProbe {
    let fallback_px = mon_size
        .filter(|&(w, h)| w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0)
        .map(|(w, h)| (w * native, h * native));
    #[cfg(target_os = "macos")]
    {
        mac::query(at, native)
    }
    #[cfg(target_os = "windows")]
    {
        let at_px = at.map(|(x, y)| (x * native as f64, y * native as f64));
        win::query(at_px).unwrap_or_else(|| DisplayProbe {
            id: fallback_display_id(native, mon_size),
            name: None,
            px_per_mm: None,
            px_size: fallback_px,
        })
    }
    #[cfg(target_os = "linux")]
    {
        linux::query(ctx, at, native, mon_size).unwrap_or_else(|| DisplayProbe {
            id: fallback_display_id(native, mon_size),
            name: None,
            px_per_mm: None,
            px_size: fallback_px,
        })
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = (ctx, at);
        DisplayProbe {
            id: fallback_display_id(native, mon_size),
            name: None,
            px_per_mm: None,
            px_size: fallback_px,
        }
    }
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
fn fallback_display_id(native: f32, mon_size: Option<(f32, f32)>) -> String {
    match mon_size {
        Some((w, h)) if w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 => {
            let scale = if native.is_finite() && native > 0.0 {
                (native * 100.0).round() as u32
            } else {
                100
            };
            format!(
                "{}x{}@{}x",
                (w * native).round() as u32,
                (h * native).round() as u32,
                scale
            )
        }
        _ => "default".to_string(),
    }
}

/// Whether a display's two densities (to a millimetre) are believable:
/// square pixels, and within what screens are made at.
#[cfg_attr(
    not(any(target_os = "macos", target_os = "windows", target_os = "linux")),
    allow(dead_code)
)]
fn believable(x: f64, y: f64, low: f64, high: f64) -> Option<f64> {
    let (a, b) = (x.max(y), x.min(y));
    (x.is_finite() && y.is_finite() && b > low && a < high && (a - b) / a < 0.1)
        .then_some((x + y) / 2.0)
}

/// Parsed hardware identity and physical dimensions from a 128-byte VESA EDID block.
#[cfg_attr(
    not(any(target_os = "linux", target_os = "windows", test)),
    allow(dead_code)
)]
#[derive(Clone, Debug, PartialEq)]
struct EdidInfo {
    hardware_id: String,
    model_name: Option<String>,
    cm_w_mm: f64,
    cm_h_mm: f64,
    exact_w_mm: Option<f64>,
    exact_h_mm: Option<f64>,
}

#[cfg_attr(
    not(any(target_os = "linux", target_os = "windows", test)),
    allow(dead_code)
)]
fn parse_edid(edid: &[u8]) -> Option<EdidInfo> {
    if edid.len() < 128 || edid[0..8] != [0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00] {
        return None;
    }
    let mfg_raw = ((edid[8] as u16) << 8) | (edid[9] as u16);
    let mut mfg = String::with_capacity(3);
    for shift in [10, 5, 0] {
        let code = ((mfg_raw >> shift) & 0x1f) as u8;
        if (1..=26).contains(&code) {
            mfg.push((b'A' + code - 1) as char);
        }
    }
    if mfg.len() != 3 {
        mfg = format!("{mfg_raw:04X}");
    }
    let product = u16::from_le_bytes([edid[10], edid[11]]);
    let serial_num = u32::from_le_bytes([edid[12], edid[13], edid[14], edid[15]]);

    let mut model_name = None;
    let mut serial_str = None;
    for offset in [54_usize, 72, 90, 108] {
        let blk = &edid[offset..offset + 18];
        if blk[0..3] == [0, 0, 0] && blk[4] == 0 {
            let text = parse_edid_text(&blk[5..18]);
            match blk[3] {
                0xfc if !text.is_empty() => model_name = Some(text),
                0xff if !text.is_empty() => serial_str = Some(text),
                _ => {}
            }
        }
    }

    let hardware_id = if let Some(s) = serial_str {
        format!("edid:{mfg}-{product:04x}-{s}")
    } else if serial_num != 0 && serial_num != 0x0101_0101 {
        format!("edid:{mfg}-{product:04x}-{serial_num:08x}")
    } else {
        format!("edid:{mfg}-{product:04x}")
    };

    let cm_w_mm = edid[21] as f64 * 10.0;
    let cm_h_mm = edid[22] as f64 * 10.0;

    // First Detailed Timing Descriptor (bytes 54..72) carries 1-mm dimensions
    // whereas Wayland compositors often expose bytes 21..22 rounded to whole cm.
    let dtd = &edid[54..72];
    let (exact_w_mm, exact_h_mm) = if dtd[0] != 0 || dtd[1] != 0 {
        let w = (dtd[12] as u16 | (((dtd[14] as u16) & 0xF0) << 4)) as f64;
        let h = (dtd[13] as u16 | (((dtd[14] as u16) & 0x0F) << 8)) as f64;
        let valid = w > 0.0
            && h > 0.0
            && (cm_w_mm == 0.0 || (w - cm_w_mm).abs() <= 15.0)
            && (cm_h_mm == 0.0 || (h - cm_h_mm).abs() <= 15.0);
        if valid {
            (Some(w), Some(h))
        } else {
            (None, None)
        }
    } else {
        (None, None)
    };

    Some(EdidInfo {
        hardware_id,
        model_name,
        cm_w_mm,
        cm_h_mm,
        exact_w_mm,
        exact_h_mm,
    })
}

#[cfg_attr(
    not(any(target_os = "linux", target_os = "windows", test)),
    allow(dead_code)
)]
fn parse_edid_text(bytes: &[u8]) -> String {
    let end = bytes
        .iter()
        .position(|&b| b == b'\n' || b == b'\r' || b == 0)
        .unwrap_or(bytes.len());
    bytes[..end]
        .iter()
        .copied()
        .filter(|b| b.is_ascii_graphic() || *b == b' ')
        .map(char::from)
        .collect::<String>()
        .trim()
        .to_string()
}

#[cfg(target_os = "linux")]
mod linux {
    use super::{DisplayProbe, EdidInfo, parse_edid};
    use eframe::egui;
    use std::ffi::c_void;
    use std::process::{Command, Stdio};
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};

    #[derive(Clone, Debug, PartialEq)]
    pub(super) struct DrmEdid {
        pub connector: String,
        pub info: EdidInfo,
    }

    #[derive(Clone, Debug, PartialEq)]
    pub(super) struct Output {
        pub name: String,
        pub hardware_id: String,
        pub display_name: String,
        pub primary: bool,
        pub x: i32,
        pub y: i32,
        pub w_px: u32,
        pub h_px: u32,
        pub px_per_mm: Option<f32>,
    }

    fn norm_connector(s: &str) -> String {
        let lower = s.to_ascii_lowercase();
        if lower == "edp" {
            return "edp-1".to_string();
        }
        let lower = if let Some(rest) = lower.strip_prefix("displayport-") {
            format!("dp-{rest}")
        } else if let Some(rest) = lower
            .strip_prefix("hdmi-a-")
            .or_else(|| lower.strip_prefix("hdmi-b-"))
        {
            format!("hdmi-{rest}")
        } else if let Some(rest) = lower
            .strip_prefix("dvi-i-")
            .or_else(|| lower.strip_prefix("dvi-d-"))
            .or_else(|| lower.strip_prefix("dvi-a-"))
        {
            format!("dvi-{rest}")
        } else {
            lower
        };
        lower
    }

    fn split_connector(norm: &str) -> (&str, Option<u32>) {
        if let Some((fam, num)) = norm.rsplit_once('-')
            && let Ok(n) = num.parse::<u32>()
        {
            return (fam, Some(n));
        }
        (norm, None)
    }

    fn edid_dimensions_compatible(info: &EdidInfo, w_mm: f64, h_mm: f64) -> bool {
        if w_mm <= 0.0 || h_mm <= 0.0 || info.cm_w_mm <= 0.0 || info.cm_h_mm <= 0.0 {
            return true;
        }
        let normal = (info.cm_w_mm - w_mm).abs() <= 15.0 && (info.cm_h_mm - h_mm).abs() <= 15.0;
        let rotated = (info.cm_w_mm - h_mm).abs() <= 15.0 && (info.cm_h_mm - w_mm).abs() <= 15.0;
        normal || rotated
    }

    /// Match a connector (`"HDMI-1"`, `"HDMI-A-0"`, `"DisplayPort-0"`, `"eDP-1"`)
    /// to its DRM EDID record, returning `(hardware_id, model_name, refined_w_mm, refined_h_mm)`.
    /// When `zero_based` is true (e.g. X11 `xf86-video-amdgpu` numbering ports from 0
    /// while `/sys/class/drm` numbers them from 1), shifts the connector index by +1
    /// before matching. Always verifies reported physical dimensions against EDID cm
    /// dimensions so a port-numbering mismatch cannot attach the wrong monitor's EDID.
    pub(super) fn match_edid(
        edids: &[DrmEdid],
        connector_name: &str,
        w_mm: f64,
        h_mm: f64,
        zero_based: bool,
    ) -> (Option<String>, Option<String>, f64, f64) {
        if edids.is_empty() {
            return (None, None, w_mm, h_mm);
        }
        let raw_norm = norm_connector(connector_name);
        let (fam, idx) = split_connector(&raw_norm);
        let shifted = if zero_based {
            idx.map(|n| format!("{fam}-{}", n + 1))
                .unwrap_or_else(|| raw_norm.clone())
        } else {
            raw_norm.clone()
        };
        let found = edids
            .iter()
            .find(|e| {
                norm_connector(&e.connector) == shifted
                    && edid_dimensions_compatible(&e.info, w_mm, h_mm)
            })
            .or_else(|| {
                (w_mm > 0.0 && h_mm > 0.0).then(|| {
                    let mut matches = edids.iter().filter(|e| {
                        split_connector(&norm_connector(&e.connector)).0 == fam
                            && edid_dimensions_compatible(&e.info, w_mm, h_mm)
                    });
                    let first = matches.next()?;
                    // Only accept a family+size fallback when unambiguous.
                    if matches.next().is_some() {
                        None
                    } else {
                        Some(first)
                    }
                })?
            });
        let Some(e) = found else {
            return (None, None, w_mm, h_mm);
        };
        let duplicates = edids
            .iter()
            .filter(|other| other.info.hardware_id == e.info.hardware_id)
            .count();
        let hw_id = if duplicates > 1 {
            format!("{}@{}", e.info.hardware_id, norm_connector(&e.connector))
        } else {
            e.info.hardware_id.clone()
        };
        let (rw, rh) = refine_mm_with_edid(&e.info, w_mm, h_mm);
        (Some(hw_id), e.info.model_name.clone(), rw, rh)
    }

    fn refine_mm_with_edid(info: &EdidInfo, w_mm: f64, h_mm: f64) -> (f64, f64) {
        match (info.exact_w_mm, info.exact_h_mm) {
            (Some(ew), Some(eh)) if edid_dimensions_compatible(info, w_mm, h_mm) => (ew, eh),
            _ if w_mm > 0.0 && h_mm > 0.0 => (w_mm, h_mm),
            _ if info.cm_w_mm > 0.0 && info.cm_h_mm > 0.0 => (info.cm_w_mm, info.cm_h_mm),
            _ => (w_mm, h_mm),
        }
    }

    fn parse_hex_bytes(hex: &str, out: &mut Vec<u8>) -> bool {
        let s = hex.trim();
        if s.is_empty() || s.len() % 2 != 0 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
            return false;
        }
        for pair in s.as_bytes().chunks_exact(2) {
            let Ok(txt) = std::str::from_utf8(pair) else {
                return false;
            };
            let Ok(b) = u8::from_str_radix(txt, 16) else {
                return false;
            };
            out.push(b);
        }
        true
    }

    fn read_drm_edids_blocking() -> Vec<DrmEdid> {
        let mut list = Vec::new();
        let Ok(entries) = std::fs::read_dir("/sys/class/drm") else {
            return list;
        };
        for entry in entries.flatten() {
            let fname = entry.file_name();
            let Some(fname) = fname.to_str() else {
                continue;
            };
            let Some((_, connector)) = fname.split_once('-') else {
                continue;
            };
            let dir = entry.path();
            let Ok(status) = std::fs::read_to_string(dir.join("status")) else {
                continue;
            };
            if status.trim() != "connected" {
                continue;
            }
            if let Ok(bytes) = std::fs::read(dir.join("edid"))
                && let Some(info) = parse_edid(&bytes)
            {
                list.push(DrmEdid {
                    connector: connector.to_string(),
                    info,
                });
            }
        }
        list.sort_by(|a, b| a.connector.cmp(&b.connector));
        list
    }

    /// Background cache so neither `xrandr` nor `/sys/class/drm` reads ever run
    /// on the UI thread.
    #[derive(Default)]
    struct ProbeCache {
        edids: Vec<DrmEdid>,
        outputs: Vec<Output>,
        edids_at: Option<Instant>,
        outputs_at: Option<Instant>,
        in_flight: bool,
    }

    fn probe_snapshot(ctx: &egui::Context, need_xrandr: bool) -> (Vec<DrmEdid>, Vec<Output>) {
        static CACHE: OnceLock<Mutex<ProbeCache>> = OnceLock::new();
        let lock = CACHE.get_or_init(|| Mutex::new(ProbeCache::default()));
        let mut spawn_xrandr = false;
        let mut spawn_edids = false;
        let snap = if let Ok(mut g) = lock.lock() {
            let stale_edids = g
                .edids_at
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(10));
            let stale_outputs = need_xrandr
                && g.outputs_at
                    .is_none_or(|t| t.elapsed() >= Duration::from_secs(5));
            if !g.in_flight && (stale_edids || stale_outputs) {
                g.in_flight = true;
                spawn_edids = stale_edids;
                spawn_xrandr = stale_outputs;
            }
            (g.edids.clone(), g.outputs.clone())
        } else {
            return (Vec::new(), Vec::new());
        };

        if spawn_edids || spawn_xrandr {
            let ctx = ctx.clone();
            let _ = std::thread::Builder::new()
                .name("zigzag-display-probe".into())
                .spawn(move || {
                    let new_edids = if spawn_edids {
                        Some(read_drm_edids_blocking())
                    } else {
                        None
                    };
                    let edids_for_xrandr = match &new_edids {
                        Some(e) => e.clone(),
                        None => lock
                            .lock()
                            .map(|g| g.edids.clone())
                            .unwrap_or_default(),
                    };
                    let new_outputs = if spawn_xrandr {
                        Some(
                            // (As the server knows them: asked for afresh, the
                            // screens can stutter.)
                            Command::new("xrandr")
                                .args(["--current", "--props"])
                                .stdin(Stdio::null())
                                .stderr(Stdio::null())
                                .output()
                                .ok()
                                .filter(|o| o.status.success())
                                .map(|o| {
                                    parse_xrandr_with_edids(
                                        &String::from_utf8_lossy(&o.stdout),
                                        &edids_for_xrandr,
                                    )
                                })
                                .unwrap_or_default(),
                        )
                    } else {
                        None
                    };
                    let mut changed = false;
                    if let Ok(mut g) = lock.lock() {
                        let now = Instant::now();
                        if let Some(e) = new_edids {
                            if g.edids != e {
                                g.edids = e;
                                changed = true;
                            }
                            g.edids_at = Some(now);
                        }
                        if let Some(o) = new_outputs {
                            if g.outputs != o {
                                g.outputs = o;
                                changed = true;
                            }
                            g.outputs_at = Some(now);
                        }
                        g.in_flight = false;
                    }
                    if changed {
                        ctx.request_repaint();
                    }
                });
        }
        snap
    }

    /// Native Wayland query: reads the `WlOutput` currently entered by `surface_ptr`
    /// from winit's `SurfaceData` / `OutputData` without blocking the UI thread.
    pub(super) fn query_wayland(
        ctx: &egui::Context,
        display_ptr: *mut c_void,
        surface_ptr: *mut c_void,
        native: f32,
    ) -> Option<DisplayProbe> {
        use sctk::compositor::SurfaceData;
        use sctk::output::OutputData;
        use wayland_backend::client::{Backend, ObjectId};
        use wayland_client::protocol::wl_output::Transform;
        use wayland_client::protocol::wl_surface::WlSurface;
        use wayland_client::{Connection, Proxy};

        if display_ptr.is_null() || surface_ptr.is_null() {
            return None;
        }
        // SAFETY: `display_ptr` and `surface_ptr` come from `eframe::Frame`'s live
        // Wayland handles during `App::logic`; `Connection` is dropped before returning.
        let backend = unsafe { Backend::from_foreign_display(display_ptr.cast()) };
        let conn = Connection::from_backend(backend);
        let surface_id =
            unsafe { ObjectId::from_ptr(WlSurface::interface(), surface_ptr.cast()) }.ok()?;
        let surface = WlSurface::from_id(&conn, surface_id).ok()?;
        let surface_data = surface.data::<SurfaceData>()?;
        let output = surface_data.outputs().last()?;
        let output_data = output.data::<OutputData>()?;
        let (edids, _) = probe_snapshot(ctx, false);

        Some(output_data.with_output_info(|info| {
            let connector = info
                .name
                .clone()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("wl-{}", info.id));
            let rotated = matches!(
                info.transform,
                Transform::_90 | Transform::_270 | Transform::Flipped90 | Transform::Flipped270
            );
            let (raw_w, raw_h) = (info.physical_size.0 as f64, info.physical_size.1 as f64);
            let (edid_id, edid_model, edid_w, edid_h) =
                match_edid(&edids, &connector, raw_w, raw_h, false);
            let id = edid_id.unwrap_or_else(|| {
                if !info.make.is_empty() || !info.model.is_empty() {
                    format!(
                        "wl:{}:{}:{}",
                        info.make.trim(),
                        info.model.trim(),
                        connector
                    )
                } else {
                    format!("linux:{connector}")
                }
            });
            let wl_model = (!info.model.trim().is_empty()
                && !info.model.trim().starts_with("0x")
                && !info.model.trim().starts_with("0X"))
            .then(|| info.model.trim().to_string());
            let name = edid_model.or(wl_model).or_else(|| Some(connector));
            let (mw, mh) = if rotated {
                (edid_h, edid_w)
            } else {
                (edid_w, edid_h)
            };
            let px_size = if let Some((lw, lh)) = info.logical_size.filter(|&(w, h)| w > 0 && h > 0)
            {
                let scale = if native.is_finite() && native > 0.0 {
                    native
                } else {
                    1.0
                };
                Some((lw as f32 * scale, lh as f32 * scale))
            } else if let Some(mode) = info
                .modes
                .iter()
                .find(|m| m.current)
                .or_else(|| info.modes.iter().find(|m| m.preferred))
            {
                let (pw, ph) = if rotated {
                    (mode.dimensions.1, mode.dimensions.0)
                } else {
                    (mode.dimensions.0, mode.dimensions.1)
                };
                (pw > 0 && ph > 0).then_some((pw as f32, ph as f32))
            } else {
                None
            };
            let px_per_mm = if mw > 0.0 && mh > 0.0 {
                px_size.and_then(|(pw, ph)| {
                    super::believable(
                        pw as f64 / mw,
                        ph as f64 / mh,
                        40.0 / 25.4,
                        1000.0 / 25.4,
                    )
                    .map(|v| v as f32)
                })
            } else {
                None
            };
            DisplayProbe {
                id,
                name,
                px_per_mm,
                px_size,
            }
        }))
    }

    #[cfg(test)]
    pub(super) fn parse_xrandr(text: &str) -> Vec<Output> {
        parse_xrandr_with_edids(text, &[])
    }

    pub(super) fn parse_xrandr_with_edids(text: &str, edids: &[DrmEdid]) -> Vec<Output> {
        struct RawOutput {
            name: String,
            primary: bool,
            x: i32,
            y: i32,
            w_px: u32,
            h_px: u32,
            rotated: bool,
            raw_mm: (f64, f64),
            inline_edid: Option<EdidInfo>,
        }

        let mut raw = Vec::new();
        let mut zero_based_families: std::collections::HashSet<String> =
            std::collections::HashSet::new();
        let mut reading_edid = false;
        let mut edid_bytes: Vec<u8> = Vec::new();

        let finish_edid = |raw: &mut Vec<RawOutput>, reading: &mut bool, bytes: &mut Vec<u8>| {
            if *reading {
                if let Some(last) = raw.last_mut()
                    && let Some(info) = parse_edid(bytes)
                {
                    last.inline_edid = Some(info);
                }
                bytes.clear();
                *reading = false;
            }
        };

        for line in text.lines() {
            if reading_edid {
                if line.starts_with("\t\t") && parse_hex_bytes(line, &mut edid_bytes) {
                    continue;
                }
                finish_edid(&mut raw, &mut reading_edid, &mut edid_bytes);
            }
            if line.starts_with('\t') {
                if line.trim() == "EDID:" && !raw.is_empty() {
                    reading_edid = true;
                    edid_bytes.clear();
                }
                continue;
            }
            if line.starts_with(' ') {
                continue;
            }
            let Some((before_paren, after_paren)) = line.split_once('(') else {
                continue;
            };
            let tokens: Vec<&str> = before_paren.split_whitespace().collect();
            if tokens.len() < 2 {
                continue;
            }
            // Record 0-based families across all listed connectors (even disconnected
            // ones like `HDMI-A-0 disconnected` when only `HDMI-A-1` is plugged in).
            let norm = norm_connector(tokens[0]);
            if let (fam, Some(0)) = split_connector(&norm) {
                zero_based_families.insert(fam.to_string());
            }
            if tokens.len() < 3 || tokens[1] != "connected" {
                continue;
            }
            let name = tokens[0].to_string();
            let primary = tokens.get(2) == Some(&"primary");
            let geom_idx = if primary { 3 } else { 2 };
            let Some(&geom) = tokens.get(geom_idx) else {
                continue;
            };
            let Some((wh, xy)) = geom.split_once('+') else {
                continue;
            };
            let Some((w_str, h_str)) = wh.split_once('x') else {
                continue;
            };
            let Some((x_str, y_str)) = xy.split_once('+') else {
                continue;
            };
            let (Ok(w_px), Ok(h_px), Ok(x), Ok(y)) = (
                w_str.parse::<u32>(),
                h_str.parse::<u32>(),
                x_str.parse::<i32>(),
                y_str.parse::<i32>(),
            ) else {
                continue;
            };
            if w_px == 0 || h_px == 0 {
                continue;
            }
            let rotated = tokens[geom_idx + 1..]
                .iter()
                .any(|&t| t == "left" || t == "right");
            let raw_mm = after_paren
                .split_once(')')
                .and_then(|(_, tail)| parse_mm_pair(tail))
                .unwrap_or((0.0, 0.0));
            raw.push(RawOutput {
                name,
                primary,
                x,
                y,
                w_px,
                h_px,
                rotated,
                raw_mm,
                inline_edid: None,
            });
        }
        finish_edid(&mut raw, &mut reading_edid, &mut edid_bytes);

        let mut inline_counts: std::collections::HashMap<String, usize> =
            std::collections::HashMap::new();
        for r in &raw {
            if let Some(info) = &r.inline_edid {
                *inline_counts.entry(info.hardware_id.clone()).or_insert(0) += 1;
            }
        }

        let mut out = Vec::with_capacity(raw.len());
        for r in raw {
            let (edid_id, edid_model, edid_w, edid_h) = if let Some(info) = &r.inline_edid {
                let hw_id = if inline_counts.get(&info.hardware_id).copied().unwrap_or(0) > 1 {
                    format!("{}@{}", info.hardware_id, norm_connector(&r.name))
                } else {
                    info.hardware_id.clone()
                };
                let (rw, rh) = refine_mm_with_edid(info, r.raw_mm.0, r.raw_mm.1);
                (Some(hw_id), info.model_name.clone(), rw, rh)
            } else {
                let norm = norm_connector(&r.name);
                let (fam, _) = split_connector(&norm);
                let zero_based = zero_based_families.contains(fam);
                match_edid(edids, &r.name, r.raw_mm.0, r.raw_mm.1, zero_based)
            };
            let hardware_id = edid_id.unwrap_or_else(|| format!("linux:{}", r.name));
            let display_name = edid_model.unwrap_or_else(|| r.name.clone());
            let (mw, mh) = if r.rotated {
                (edid_h, edid_w)
            } else {
                (edid_w, edid_h)
            };
            let px_per_mm = if mw > 0.0 && mh > 0.0 {
                super::believable(
                    r.w_px as f64 / mw,
                    r.h_px as f64 / mh,
                    40.0 / 25.4,
                    1000.0 / 25.4,
                )
                .map(|v| v as f32)
            } else {
                None
            };
            out.push(Output {
                name: r.name,
                hardware_id,
                display_name,
                primary: r.primary,
                x: r.x,
                y: r.y,
                w_px: r.w_px,
                h_px: r.h_px,
                px_per_mm,
            });
        }
        out
    }

    fn parse_mm_pair(tail: &str) -> Option<(f64, f64)> {
        let parts: Vec<&str> = tail.split_whitespace().collect();
        for win in parts.windows(3) {
            if win[1] == "x"
                && let (Some(w), Some(h)) = (win[0].strip_suffix("mm"), win[2].strip_suffix("mm"))
                && let (Ok(w), Ok(h)) = (w.parse::<f64>(), h.parse::<f64>())
            {
                return Some((w, h));
            }
        }
        None
    }

    pub(super) fn pick<'a>(
        outputs: &'a [Output],
        at: Option<(f64, f64)>,
        native: f32,
        mon_size: Option<(f32, f32)>,
    ) -> Option<(&'a Output, Option<f32>, f32)> {
        if outputs.is_empty() {
            return None;
        }
        let chosen = if let Some((ax, ay)) = at {
            let px = ax * native as f64;
            let py = ay * native as f64;
            outputs
                .iter()
                .find(|o| {
                    px >= o.x as f64
                        && px < (o.x + o.w_px as i32) as f64
                        && py >= o.y as f64
                        && py < (o.y + o.h_px as i32) as f64
                })
                .or_else(|| {
                    outputs.iter().min_by(|a, b| {
                        let dist = |o: &Output| {
                            let cx = px.clamp(o.x as f64, (o.x + o.w_px as i32) as f64);
                            let cy = py.clamp(o.y as f64, (o.y + o.h_px as i32) as f64);
                            (px - cx).powi(2) + (py - cy).powi(2)
                        };
                        dist(a).total_cmp(&dist(b))
                    })
                })
        } else if let Some((mw, mh)) = mon_size {
            let dev_w = mw * native;
            let dev_h = mh * native;
            outputs
                .iter()
                .filter(|o| {
                    ((o.w_px as f32 - dev_w).abs() <= 4.0 && (o.h_px as f32 - dev_h).abs() <= 4.0)
                        || ((o.w_px as f32 - mw).abs() <= 4.0 && (o.h_px as f32 - mh).abs() <= 4.0)
                })
                .max_by_key(|o| o.primary)
                .or_else(|| outputs.iter().find(|o| o.primary))
                .or_else(|| outputs.first())
        } else {
            outputs
                .iter()
                .find(|o| o.primary)
                .or_else(|| outputs.first())
        }?;

        // Under XWayland with HiDPI scaling, xrandr may report logical points
        // matching `mon_size` rather than `mon_size * native`.
        let scale_fix = if let Some((mw, mh)) = mon_size
            && native > 1.05
            && (chosen.w_px as f32 - mw * native).abs() > 4.0
            && (chosen.w_px as f32 - mw).abs() <= 4.0
            && (chosen.h_px as f32 - mh).abs() <= 4.0
        {
            native
        } else {
            1.0
        };
        let density = chosen.px_per_mm.map(|d| d * scale_fix);
        Some((chosen, density, scale_fix))
    }

    pub(super) fn query(
        ctx: &egui::Context,
        at: Option<(f64, f64)>,
        native: f32,
        mon_size: Option<(f32, f32)>,
    ) -> Option<DisplayProbe> {
        let (_, outputs) = probe_snapshot(ctx, true);
        let (o, px_per_mm, scale_fix) = pick(&outputs, at, native, mon_size)?;
        Some(DisplayProbe {
            id: o.hardware_id.clone(),
            name: Some(o.display_name.clone()),
            px_per_mm,
            px_size: Some((o.w_px as f32 * scale_fix, o.h_px as f32 * scale_fix)),
        })
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use super::DisplayProbe;
    use std::ffi::c_void;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGPoint {
        x: f64,
        y: f64,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGSize {
        width: f64,
        height: f64,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGRect {
        origin: CGPoint,
        size: CGSize,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CFUUIDBytes {
        b: [u8; 16],
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGGetDisplaysWithPoint(
            point: CGPoint,
            max: u32,
            displays: *mut u32,
            count: *mut u32,
        ) -> i32;
        fn CGMainDisplayID() -> u32;
        fn CGDisplayScreenSize(display: u32) -> CGSize;
        fn CGDisplayBounds(display: u32) -> CGRect;
        fn CGDisplayVendorNumber(display: u32) -> u32;
        fn CGDisplayModelNumber(display: u32) -> u32;
        fn CGDisplaySerialNumber(display: u32) -> u32;
    }

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn CGDisplayCreateUUIDFromDisplayID(display: u32) -> *const c_void;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFUUIDGetUUIDBytes(uuid: *const c_void) -> CFUUIDBytes;
        fn CFRelease(cf: *const c_void);
    }

    fn display_id(at: Option<(f64, f64)>) -> u32 {
        // SAFETY: plain CoreGraphics query with a buffer of one display.
        unsafe {
            let mut id = 0u32;
            let mut n = 0u32;
            let found = at.is_some_and(|(x, y)| {
                CGGetDisplaysWithPoint(CGPoint { x, y }, 1, &mut id, &mut n) == 0 && n > 0
            });
            if found { id } else { CGMainDisplayID() }
        }
    }

    /// Stable hardware identifier for `id`: the display's ColorSync UUID
    /// (persisting across ports, hubs and reboots), falling back to its
    /// vendor/model/serial triplet.
    fn hardware_id(id: u32) -> String {
        unsafe {
            let uuid = CGDisplayCreateUUIDFromDisplayID(id);
            if !uuid.is_null() {
                let b = CFUUIDGetUUIDBytes(uuid).b;
                CFRelease(uuid);
                return format!(
                    "mac:{:02X}{:02X}{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}",
                    b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
                    b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15],
                );
            }
            format!(
                "mac:{:04x}-{:04x}-{:08x}",
                CGDisplayVendorNumber(id),
                CGDisplayModelNumber(id),
                CGDisplaySerialNumber(id),
            )
        }
    }

    /// Localized display name from `NSScreen.localizedName` (e.g.
    /// `"Built-in Retina Display"` or `"Studio Display"`).
    fn localized_name(display_id: u32) -> Option<String> {
        use objc2::msg_send;
        use objc2::rc::{Retained, autoreleasepool};
        use objc2::runtime::{AnyClass, AnyObject};
        use objc2_foundation::NSString;

        autoreleasepool(|_| unsafe {
            let cls = AnyClass::get(c"NSScreen")?;
            let screens: Option<Retained<AnyObject>> = msg_send![cls, screens];
            let screens = screens?;
            let count: usize = msg_send![&*screens, count];
            let key = NSString::from_str("NSScreenNumber");
            for i in 0..count {
                let screen: *mut AnyObject = msg_send![&*screens, objectAtIndex: i];
                if screen.is_null() {
                    continue;
                }
                let desc: *mut AnyObject = msg_send![screen, deviceDescription];
                if desc.is_null() {
                    continue;
                }
                let num: *mut AnyObject = msg_send![desc, objectForKey: &*key];
                if num.is_null() {
                    continue;
                }
                let sid: u32 = msg_send![num, unsignedIntValue];
                if sid == display_id {
                    let name: Option<Retained<NSString>> = msg_send![screen, localizedName];
                    if let Some(s) = name.map(|n| n.to_string()).filter(|s| !s.is_empty()) {
                        return Some(s);
                    }
                }
            }
            None
        })
    }

    /// The system's points to a millimetre on `id`.
    fn points_per_mm(id: u32) -> Option<f32> {
        // SAFETY: plain CoreGraphics queries.
        unsafe {
            let mm = CGDisplayScreenSize(id);
            let pt = CGDisplayBounds(id).size;
            if mm.width <= 0.0 || mm.height <= 0.0 {
                return None;
            }
            // (A display between 1.5 and 20 points a millimetre: 38 to
            // 500 an inch.)
            super::believable(pt.width / mm.width, pt.height / mm.height, 1.5, 20.0)
                .map(|v| v as f32)
        }
    }

    pub(super) fn query(at: Option<(f64, f64)>, native: f32) -> DisplayProbe {
        let id = display_id(at);
        let pt = unsafe { CGDisplayBounds(id).size };
        let px_size = (pt.width > 0.0 && pt.height > 0.0 && native.is_finite() && native > 0.0)
            .then_some((pt.width as f32 * native, pt.height as f32 * native));
        DisplayProbe {
            id: hardware_id(id),
            name: localized_name(id),
            px_per_mm: points_per_mm(id).map(|p| p * native),
            px_size,
        }
    }
}

#[cfg(target_os = "windows")]
mod win {
    use super::{DisplayProbe, parse_edid};

    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }
    #[repr(C)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    #[repr(C)]
    struct MonitorInfoExW {
        cb_size: u32,
        rc_monitor: Rect,
        rc_work: Rect,
        dw_flags: u32,
        sz_device: [u16; 32],
    }
    #[repr(C)]
    struct DisplayDeviceW {
        cb: u32,
        device_name: [u16; 32],
        device_string: [u16; 128],
        state_flags: u32,
        device_id: [u16; 128],
        device_key: [u16; 128],
    }

    const MONITOR_DEFAULTTONEAREST: u32 = 2;
    const MDT_RAW_DPI: i32 = 2;
    const EDD_GET_DEVICE_INTERFACE_NAME: u32 = 1;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn MonitorFromPoint(pt: Point, flags: u32) -> isize;
        fn GetMonitorInfoW(monitor: isize, info: *mut MonitorInfoExW) -> i32;
        fn EnumDisplayDevicesW(
            device: *const u16,
            dev_num: u32,
            display_device: *mut DisplayDeviceW,
            flags: u32,
        ) -> i32;
    }
    #[link(name = "shcore")]
    unsafe extern "system" {
        fn GetDpiForMonitor(monitor: isize, kind: i32, x: *mut u32, y: *mut u32) -> i32;
    }

    fn decode_wstr(buf: &[u16]) -> String {
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..len]).trim().to_string()
    }

    /// Look up the monitor's EDID in `HKLM\SYSTEM\CurrentControlSet\Enum\DISPLAY`
    /// from its `EnumDisplayDevicesW(..., EDD_GET_DEVICE_INTERFACE_NAME)` path
    /// (`\\?\DISPLAY#<HW_ID>#<INSTANCE>#{guid}`).
    fn read_registry_edid(interface_id: &str) -> Option<super::EdidInfo> {
        use std::os::windows::ffi::OsStrExt;
        use std::ptr::null_mut;
        use windows_sys::Win32::System::Registry::{
            HKEY_LOCAL_MACHINE, RRF_RT_REG_BINARY, RegGetValueW,
        };

        let mut parts = interface_id.split('#');
        let prefix = parts.next()?;
        if !prefix.to_ascii_uppercase().ends_with("DISPLAY") {
            return None;
        }
        let hw_id = parts.next()?.trim();
        let instance = parts.next()?.trim();
        if hw_id.is_empty() || instance.is_empty() {
            return None;
        }
        let subkey: Vec<u16> = std::ffi::OsStr::new(&format!(
            r"SYSTEM\CurrentControlSet\Enum\DISPLAY\{hw_id}\{instance}\Device Parameters"
        ))
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
        let mut edid = [0u8; 256];
        let mut size = edid.len() as u32;
        let status = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                subkey.as_ptr(),
                windows_sys::w!("EDID"),
                RRF_RT_REG_BINARY,
                null_mut(),
                edid.as_mut_ptr().cast(),
                &mut size,
            )
        };
        if status != 0 || (size as usize) < 128 {
            return None;
        }
        parse_edid(&edid[..size as usize])
    }

    fn monitor_identity(sz_device: &[u16; 32]) -> (Option<String>, Option<String>) {
        unsafe {
            let mut dd: DisplayDeviceW = std::mem::zeroed();
            dd.cb = std::mem::size_of::<DisplayDeviceW>() as u32;
            if EnumDisplayDevicesW(sz_device.as_ptr(), 0, &mut dd, EDD_GET_DEVICE_INTERFACE_NAME)
                == 0
            {
                return (None, None);
            }
            let iface = decode_wstr(&dd.device_id);
            let friendly = decode_wstr(&dd.device_string);
            let friendly = (!friendly.is_empty()
                && !friendly.eq_ignore_ascii_case("Generic PnP Monitor"))
            .then_some(friendly);

            if let Some(edid) = read_registry_edid(&iface) {
                return (Some(edid.hardware_id), edid.model_name.or(friendly));
            }
            let hw_id = iface
                .split('#')
                .nth(1)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| format!("win:{s}"));
            (hw_id, friendly)
        }
    }

    pub(super) fn query(at: Option<(f64, f64)>) -> Option<DisplayProbe> {
        let (x, y) = at.unwrap_or((0.0, 0.0));
        // SAFETY: plain Win32 queries; the monitor handle isn't kept.
        unsafe {
            let m = MonitorFromPoint(
                Point {
                    x: x as i32,
                    y: y as i32,
                },
                MONITOR_DEFAULTTONEAREST,
            );
            if m == 0 {
                return None;
            }
            let mut info = MonitorInfoExW {
                cb_size: std::mem::size_of::<MonitorInfoExW>() as u32,
                rc_monitor: Rect {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                },
                rc_work: Rect {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                },
                dw_flags: 0,
                sz_device: [0; 32],
            };
            let (id, name, px_size) = if GetMonitorInfoW(m, &mut info) != 0 {
                let port = decode_wstr(&info.sz_device);
                let (hw_id, friendly) = monitor_identity(&info.sz_device);
                let id = hw_id.unwrap_or_else(|| format!("win:{port}"));
                let w = (info.rc_monitor.right - info.rc_monitor.left) as f32;
                let h = (info.rc_monitor.bottom - info.rc_monitor.top) as f32;
                let px_size = (w > 0.0 && h > 0.0).then_some((w, h));
                (id, friendly, px_size)
            } else {
                ("default".to_string(), None, None)
            };
            let (mut dx, mut dy) = (0u32, 0u32);
            let px_per_mm = if GetDpiForMonitor(m, MDT_RAW_DPI, &mut dx, &mut dy) == 0 {
                super::believable(
                    dx as f64 / 25.4,
                    dy as f64 / 25.4,
                    40.0 / 25.4,
                    1000.0 / 25.4,
                )
                .map(|v| v as f32)
            } else {
                None
            };
            Some(DisplayProbe {
                id,
                name,
                px_per_mm,
                px_size,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Key, Rect, Vec2};
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use serde_json::json;
    use zigzag::geom::P;

    fn studio() -> Harness<'static, Studio> {
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 900.0))
            .with_step_dt(1.0 / 60.0)
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        h.run_steps(2);
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40mm" height="20mm" viewBox="0 0 40 20">
            <rect id="a" x="0" y="0" width="40" height="20" fill="#aa0000"/></svg>"##;
        assert!(
            !h.state_mut()
                .run_tool("add_svg", &json!({ "svg": svg, "replace": true }))
                .is_error
        );
        h.state_mut().request_fit();
        h.run_steps(4);
        h
    }

    #[test]
    fn a_hundred_percent_is_a_millimetre_of_the_screen_for_each_of_the_design() {
        let mut h = studio();
        h.state_mut().zoom_to_percent(100.0, None);
        h.run_steps(1);
        let s = h.state();
        // (No display in a test: 96 of the system's points to an inch.)
        assert!(!s.screen_measured());
        assert!(
            (s.ws.view.scale - 96.0 / 25.4).abs() < 0.01,
            "{}",
            s.ws.view.scale
        );
        assert!((s.zoom_percent() - 100.0).abs() < 0.01);
    }

    #[test]
    fn a_zoom_key_goes_about_the_pointer_and_the_same_key_again_goes_back() {
        let mut h = studio();
        let before = h.state().ws.view;
        let rect = h.state().ws.canvas_rect;
        let at = rect.center() + Vec2::new(120.0, -60.0);
        h.hover_at(at);
        h.run_steps(2);
        let under = before.to_design(rect, at);
        h.key_press(Key::Num3);
        h.run_steps(2);
        assert!(
            (h.state().zoom_percent() - 600.0).abs() < 0.5,
            "{}",
            h.state().zoom_percent()
        );
        let v = h.state().ws.view;
        assert!(
            v.to_design(rect, at).dist(under) < 0.01,
            "the point under the pointer stays"
        );
        // 1 from there, then 1 again: back to the view before either.
        h.key_press(Key::Num1);
        h.run_steps(2);
        assert!((h.state().zoom_percent() - 100.0).abs() < 0.5);
        h.key_press(Key::Num1);
        h.run_steps(2);
        let after = h.state().ws.view;
        assert!(
            (after.scale - before.scale).abs() < 1e-4 && after.center.dist(before.center) < 1e-6
        );
        // 2 is the zoom Settings gives it.
        h.state_mut().prefs.zoom_keys[0] = 250;
        h.key_press(Key::Num2);
        h.run_steps(2);
        assert!((h.state().zoom_percent() - 250.0).abs() < 0.5);
    }

    #[test]
    fn view_actual_size_goes_to_a_hundred_percent() {
        let mut h = studio();
        h.state_mut().run_action(crate::commands::Action::ActualSize);
        h.run_steps(2);
        assert!((h.state().zoom_percent() - 100.0).abs() < 0.5);
    }

    #[test]
    fn zoom_to_hoop_shows_all_of_the_hoop_and_a_design_that_leaves_it() {
        let mut h = studio();
        // In to the design, so the hoop's edges are out of view.
        let hoop = |h: &Harness<'static, Studio>| {
            let (s, (w, t)) = (h.state(), h.state().hoop_dims());
            Rect::from_two_pos(
                s.ws.view.to_screen(s.ws.canvas_rect, P::new(-w * 5.0, -t * 5.0)),
                s.ws.view.to_screen(s.ws.canvas_rect, P::new(w * 5.0, t * 5.0)),
            )
        };
        assert!(!h.state().ws.canvas_rect.contains_rect(hoop(&h)));
        h.state_mut().run_action(crate::commands::Action::ZoomHoop);
        h.run_steps(2);
        let (canvas, r) = (h.state().ws.canvas_rect, hoop(&h));
        assert!(canvas.contains_rect(r), "{r:?} in {canvas:?}");
        assert!(r.height() > canvas.height() * 0.8 || r.width() > canvas.width() * 0.8, "and it fills it");
        // Moved half out of the hoop, the design is in view with it.
        assert!(!h.state_mut().run_tool("transform_objects", &json!({ "objects": ["a"], "move_by_mm": [40, 0] })).is_error);
        h.run_steps(3);
        h.state_mut().run_action(crate::commands::Action::ZoomHoop);
        h.run_steps(2);
        let s = h.state();
        let b = s.design_bounds();
        assert!(b.max.x > s.hoop_dims().0 * 5.0, "out of the hoop: {b:?}");
        assert!(s.ws.canvas_rect.contains_rect(hoop(&h)));
        assert!(s.ws.canvas_rect.contains(s.ws.view.to_screen(s.ws.canvas_rect, b.max)));
        // Zoom to Fit is still the design's own size.
        h.state_mut().run_action(crate::commands::Action::ZoomFit);
        h.run_steps(2);
        assert!(!h.state().ws.canvas_rect.contains_rect(hoop(&h)));
    }

    #[test]
    fn the_status_bars_zoom_menu_sets_a_zoom_and_one_can_be_typed() {
        let mut h = studio();
        h.get_by_label("Zoom level").click();
        h.run_steps(2);
        h.get_by_role_and_label(egui::accesskit::Role::MenuItem, "400%")
            .click();
        h.run_steps(2);
        assert!((h.state().zoom_percent() - 400.0).abs() < 0.5);
        h.get_by_label("Zoom level").click();
        h.run_steps(2);
        let field = h.get_by_role(egui::accesskit::Role::TextInput);
        field.focus();
        h.run_steps(1);
        for _ in 0..4 {
            h.key_press(Key::Backspace);
        }
        h.run_steps(1);
        h.get_by_role(egui::accesskit::Role::TextInput)
            .type_text("150");
        h.run_steps(1);
        h.key_press(Key::Enter);
        h.run_steps(2);
        assert!(
            (h.state().zoom_percent() - 150.0).abs() < 0.5,
            "{}",
            h.state().zoom_percent()
        );
    }

    #[test]
    fn typed_zooms_are_read_with_or_without_their_percent_sign() {
        assert_eq!(parse_percent("300"), Some(300.0));
        assert_eq!(parse_percent(" 300 % "), Some(300.0));
        assert_eq!(parse_percent("2,5%"), Some(2.5));
        assert_eq!(parse_percent("-4"), None);
        assert_eq!(parse_percent("lots"), None);
        assert_eq!(fmt_percent(299.6), "300%");
        assert_eq!(fmt_percent(4.04), "4.0%");
    }

    #[test]
    fn a_display_measured_wrongly_isnt_believed() {
        assert!(believable(5.0, 5.1, 1.5, 20.0).is_some());
        assert!(
            believable(5.0, 7.0, 1.5, 20.0).is_none(),
            "pixels that aren't square"
        );
        assert!(
            believable(0.5, 0.5, 1.5, 20.0).is_none(),
            "a size no display has"
        );
    }

    #[test]
    fn fallback_monitor_size_and_key_ignore_interface_zoom() {
        let px = egui::vec2(2880., 1800.);
        for native in [1., 2.] {
            let expected = monitor_points(Some(px / native), 1.);
            for zoom in [0.75, 1., 1.25, 1.5] {
                let size = monitor_points(Some(px / (native * zoom)), zoom);
                assert_eq!(size, expected);
                assert_eq!(fallback_display_id(native, size), fallback_display_id(native, expected));
            }
        }
    }

    #[test]
    fn screen_size_inches_overrides_actual_size_and_survives_display_scaling() {
        let mut h = studio();
        let key = "mac:37D8832A-2D66-02CA-B9F7-8F30A301B230".to_string();
        // Simulate a 16.2" MacBook display at 3456x2234 backing pixels (2x Retina).
        {
            let s = h.state_mut();
            s.zoom.monitor_id = key.clone();
            s.zoom.monitor_px = Some((3456.0, 2234.0));
            s.zoom.device_per_mm = Some(3456.0 / 344.7);
            s.zoom.ppp = 2.0;
        }
        assert!(
            (h.state().reported_screen_inches().unwrap() - 16.16).abs() < 0.05,
            "reported diagonal matches physical panel size"
        );

        // User enters 16.2" manually.
        h.state_mut().prefs.display_inches.insert(key.clone(), 16.2);
        h.state_mut().sync_display_calibration();
        assert!(h.state().screen_measured() && h.state().screen_calibrated());
        let expected_3456 = (3456.0_f32.hypot(2234.0) / (16.2 * MM_PER_INCH)) / 2.0;
        assert!((h.state().zoom.points_per_mm() - expected_3456).abs() < 1e-3);

        // Change macOS display scaling from 3456x2234 to 2992x1934 backing pixels:
        // 16.2" physical diagonal must scale effective points/mm proportionally.
        {
            let s = h.state_mut();
            s.zoom.monitor_px = Some((2992.0, 1934.0));
            s.zoom.device_per_mm = Some(2992.0 / 344.7);
        }
        let expected_2992 = (2992.0_f32.hypot(1934.0) / (16.2 * MM_PER_INCH)) / 2.0;
        assert!((h.state().zoom.points_per_mm() - expected_2992).abs() < 1e-3);

        // Removing the manual override restores automatic density.
        h.state_mut().prefs.display_inches.remove(&key);
        h.state_mut().sync_display_calibration();
        assert!(!h.state().screen_calibrated());
        assert!((h.state().zoom.points_per_mm() - (2992.0 / 344.7) / 2.0).abs() < 1e-3);
    }

    #[test]
    fn parse_and_format_screen_inches() {
        assert_eq!(parse_screen_inches("27"), Some(27.0));
        assert_eq!(parse_screen_inches("27\""), Some(27.0));
        assert_eq!(parse_screen_inches("16.2 in"), Some(16.2));
        assert_eq!(parse_screen_inches("15,6″"), Some(15.6));
        assert_eq!(parse_screen_inches("2"), None);
        assert_eq!(parse_screen_inches("abc"), None);
        assert_eq!(fmt_screen_inches(27.0), "27");
        assert_eq!(fmt_screen_inches(27.02), "27");
        assert_eq!(fmt_screen_inches(16.16), "16.2");
    }

    #[test]
    fn edid_extracts_hardware_id_model_name_and_exact_millimetres() {
        let mut edid = [0u8; 128];
        edid[0..8].copy_from_slice(&[0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00]);
        // PnP ID "DEL" = (4 << 10) | (5 << 5) | 12 = 0x10AC
        edid[8..10].copy_from_slice(&0x10ACu16.to_be_bytes());
        edid[10..12].copy_from_slice(&0x41D2u16.to_le_bytes());
        edid[21] = 60; // 600 mm
        edid[22] = 34; // 340 mm
        // DTD 0 (54..72): 598 x 336 mm
        edid[54] = 0x02;
        edid[55] = 0x3a;
        edid[54 + 12] = (598 & 0xff) as u8;
        edid[54 + 13] = (336 & 0xff) as u8;
        edid[54 + 14] = (((598 >> 8) as u8) << 4) | ((336 >> 8) as u8);
        // Descriptor 1 (72..90): monitor name (0xFC) "DELL U2723QE\n"
        edid[72..77].copy_from_slice(&[0, 0, 0, 0xfc, 0]);
        edid[77..90].copy_from_slice(b"DELL U2723QE\n");
        // Descriptor 2 (90..108): serial string (0xFF) "ABC1234\n     "
        edid[90..95].copy_from_slice(&[0, 0, 0, 0xff, 0]);
        edid[95..108].copy_from_slice(b"ABC1234\n     ");

        let info = parse_edid(&edid).expect("valid EDID");
        assert_eq!(info.hardware_id, "edid:DEL-41d2-ABC1234");
        assert_eq!(info.model_name.as_deref(), Some("DELL U2723QE"));
        assert_eq!(
            (info.exact_w_mm, info.exact_h_mm),
            (Some(598.0), Some(336.0))
        );
    }

    #[cfg(target_os = "linux")]
    fn make_test_edid(
        mfg_be: u16,
        prod_le: u16,
        serial: u32,
        w_mm: u16,
        h_mm: u16,
        name: &[u8],
    ) -> [u8; 128] {
        let mut edid = [0u8; 128];
        edid[0..8].copy_from_slice(&[0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00]);
        edid[8..10].copy_from_slice(&mfg_be.to_be_bytes());
        edid[10..12].copy_from_slice(&prod_le.to_le_bytes());
        edid[12..16].copy_from_slice(&serial.to_le_bytes());
        edid[21] = ((w_mm + 5) / 10) as u8;
        edid[22] = ((h_mm + 5) / 10) as u8;
        edid[54] = 0x02;
        edid[55] = 0x3a;
        edid[54 + 12] = (w_mm & 0xff) as u8;
        edid[54 + 13] = (h_mm & 0xff) as u8;
        edid[54 + 14] = (((w_mm >> 8) as u8) << 4) | ((h_mm >> 8) as u8);
        edid[72..77].copy_from_slice(&[0, 0, 0, 0xfc, 0]);
        let n = name.len().min(13);
        edid[77..77 + n].copy_from_slice(&name[..n]);
        if n < 13 {
            edid[77 + n] = b'\n';
        }
        edid
    }

    #[cfg(target_os = "linux")]
    fn edid_to_xrandr_hex(edid: &[u8]) -> String {
        let mut s = String::new();
        for chunk in edid.chunks(16) {
            s.push_str("\t\t");
            for b in chunk {
                s.push_str(&format!("{b:02x}"));
            }
            s.push('\n');
        }
        s
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_xrandr_parses_dual_monitors_and_physical_density() {
        let sample = "\
Screen 0: minimum 320 x 200, current 3840 x 1080, maximum 16384 x 16384
eDP connected primary 1920x1080+1920+0 (normal left inverted right x axis y axis) 344mm x 194mm
HDMI-A-0 connected 1920x1080+0+0 (normal left inverted right x axis y axis) 598mm x 336mm
DP-1 disconnected (normal left inverted right x axis y axis)
";
        let outs = linux::parse_xrandr(sample);
        assert_eq!(outs.len(), 2);
        let (left, d_left, _) =
            linux::pick(&outs, Some((500.0, 500.0)), 1.0, Some((1920.0, 1080.0))).unwrap();
        assert_eq!(left.name, "HDMI-A-0");
        assert!((d_left.unwrap() - 3.2125).abs() < 0.02);

        let (right, d_right, _) =
            linux::pick(&outs, Some((2500.0, 500.0)), 1.0, Some((1920.0, 1080.0))).unwrap();
        assert_eq!(right.name, "eDP");
        assert!((d_right.unwrap() - 5.574).abs() < 0.02);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_xrandr_props_reads_inline_edid_for_amd_zero_based_ports() {
        // AMD X11 (`xf86-video-amdgpu`) numbers ports from 0 (`HDMI-A-0`, `HDMI-A-1`)
        // while `/sys/class/drm` numbers them from 1 (`HDMI-A-1`, `HDMI-A-2`).
        let edid_24 = make_test_edid(0x10AC, 0x2400, 0x1111_1111, 527, 296, b"DELL U2422H");
        let edid_27 = make_test_edid(0x1E6D, 0x2700, 0x2222_2222, 598, 336, b"LG 27UP850");
        let props = format!(
            "Screen 0: minimum 320 x 200, current 4480 x 1440, maximum 16384 x 16384\n\
             HDMI-A-0 connected primary 1920x1080+0+0 (normal left inverted right x axis y axis) 530mm x 300mm\n\
             \tEDID: \n\
             {}\
             \tscaling mode: None\n\
             HDMI-A-1 connected 2560x1440+1920+0 (normal left inverted right x axis y axis) 600mm x 340mm\n\
             \tEDID: \n\
             {}\
             \tscaling mode: None\n",
            edid_to_xrandr_hex(&edid_24),
            edid_to_xrandr_hex(&edid_27),
        );
        let outs = linux::parse_xrandr_with_edids(&props, &[]);
        assert_eq!(outs.len(), 2);
        assert_eq!(outs[0].name, "HDMI-A-0");
        assert_eq!(outs[0].hardware_id, "edid:DEL-2400-11111111");
        assert_eq!(outs[0].display_name, "DELL U2422H");
        assert_eq!(outs[1].name, "HDMI-A-1");
        assert_eq!(outs[1].hardware_id, "edid:GSM-2700-22222222");
        assert_eq!(outs[1].display_name, "LG 27UP850");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_drm_fallback_handles_amd_zero_based_ports_without_mismatch() {
        // Even without inline EDID in xrandr output, 0-based `HDMI-A-0` / `HDMI-A-1`
        // must map to 1-based DRM `HDMI-A-1` / `HDMI-A-2` instead of attaching
        // DRM's `HDMI-A-1` (24" Dell) to xrandr's `HDMI-A-1` (27" LG).
        let edid_24 = make_test_edid(0x10AC, 0x2400, 0x1111_1111, 527, 296, b"DELL U2422H");
        let edid_27 = make_test_edid(0x1E6D, 0x2700, 0x2222_2222, 598, 336, b"LG 27UP850");
        let drm = [
            linux::DrmEdid {
                connector: "HDMI-A-1".into(),
                info: parse_edid(&edid_24).unwrap(),
            },
            linux::DrmEdid {
                connector: "HDMI-A-2".into(),
                info: parse_edid(&edid_27).unwrap(),
            },
        ];
        let sample = "\
Screen 0: minimum 320 x 200, current 4480 x 1440, maximum 16384 x 16384
HDMI-A-0 connected primary 1920x1080+0+0 (normal left inverted right x axis y axis) 530mm x 300mm
HDMI-A-1 connected 2560x1440+1920+0 (normal left inverted right x axis y axis) 600mm x 340mm
";
        let outs = linux::parse_xrandr_with_edids(sample, &drm);
        assert_eq!(outs.len(), 2);
        assert_eq!(outs[0].hardware_id, "edid:DEL-2400-11111111");
        assert_eq!(outs[0].display_name, "DELL U2422H");
        assert_eq!(outs[1].hardware_id, "edid:GSM-2700-22222222");
        assert_eq!(outs[1].display_name, "LG 27UP850");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_edid_matches_monitor_across_ports_and_refines_cm_dimensions() {
        let edid = make_test_edid(0x10AC, 0x41D2, 0x1234_5678, 598, 336, b"DELL U2723QE");
        let info = parse_edid(&edid).unwrap();
        let drm = [linux::DrmEdid {
            connector: "HDMI-A-1".into(),
            info,
        }];
        let (hw1, _, w, h) = linux::match_edid(&drm, "HDMI-1", 600.0, 340.0, false);
        assert_eq!(hw1.as_deref(), Some("edid:DEL-41d2-12345678"));
        assert_eq!((w, h), (598.0, 336.0));

        // Same monitor plugged into DP-2 keeps the exact same hardware ID.
        let drm_dp = [linux::DrmEdid {
            connector: "DP-2".into(),
            info: parse_edid(&edid).unwrap(),
        }];
        let (hw2, _, _, _) = linux::match_edid(&drm_dp, "DP-2", 600.0, 340.0, false);
        assert_eq!(hw1, hw2);
    }
}
