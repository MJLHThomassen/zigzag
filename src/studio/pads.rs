//! 3D satin: the window Stitch › 3D Layers… opens, with how many smaller
//! satins are sewn under the ones selected to raise them, how big each is
//! against the one above, and what they look like from the side.

use crate::app::{Mixed, Setting, Studio};
use crate::dialog;
use crate::dock::set_row;
use crate::theme::{self, Form, pal_ui};
use crate::units;
use eframe::egui::{self, Key, Pos2, Rect, Sense, Shape, Vec2};
use zigzag::document::Document;
use zigzag::params::{PAD_ANGLE, PAD_STEP, Params, defaults};
use zigzag::stitch::satin::PAD_LEAST;
use zigzag::{i18n::tr, tr};

/// The picture's height, and how much each layer lifts the satin in it:
/// more than it does, to show the order.
const PICTURE: f32 = 64.0;
const LIFT: f32 = 13.0;

/// The open window, previewing in the design.
#[derive(Clone)]
pub struct LayersDialog {
    /// The design as it was.
    base: Document,
    /// The entire selection, including objects that can't be raised.
    selection: Vec<usize>,
    /// The satins it's for.
    of: Vec<usize>,
    /// How many layers there's room for, as last worked out: the picture
    /// doesn't come and go while the step is dragged.
    fit: Option<u8>,
    /// Beside the satins, chosen as it opens.
    place: Option<dialog::Place>,
}

impl Studio {
    /// Stitch › 3D Layers…, for the satins selected: as they are, with two
    /// layers under each that has none.
    pub(crate) fn open_layers_dialog(&mut self) {
        let of = self.raisable();
        if of.is_empty() || self.previewing() {
            return;
        }
        let selection = self.sel_indices().iter().map(|&i| self.ed.doc.shapes[i].uid).collect();
        let base = self.ed.doc.clone();
        for &i in &of {
            let p = &mut self.ed.doc.shapes[i].params;
            if p.satin_pads() == 0 {
                p.pads = Some(2);
            }
        }
        self.ed.dirty = true;
        self.ws.view_tools.pad_rows = true;
        self.layout.layers_dialog = Some(LayersDialog { base, selection, of, fit: None, place: None });
    }

    /// Cancel the window (Escape), putting the design back.
    pub(crate) fn cancel_layers_dialog(&mut self) {
        if let Some(d) = self.layout.layers_dialog.take() {
            self.ws.view_tools.pad_rows = false;
            self.ed.doc = d.base;
            self.restore_selection(&d.selection);
            self.ed.dirty = true;
        }
    }

    /// The 3D Layers window. Modal, like the others that preview in the
    /// design: nothing else may edit it until OK or Cancel.
    pub(crate) fn layers_window(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.layout.layers_dialog.take() else {
            return;
        };
        let first = d.of[0];
        let shapes = &self.ed.doc.shapes;
        let rest: Vec<_> = d.of[1..].iter().map(|&i| &shapes[i]).collect();
        let mixed = Mixed::of(&shapes[first], &rest, &self.ed.doc.settings.fabric());
        let was = shapes[first].params.clone();
        let mut now = was.clone();
        if d.of.len() == 1
            && was.satin_pads() > 0
            && let Some(info) = self.satin_info_shown(first)
            && !info.rails.is_empty()
        {
            d.fit = Some(info.pads_fit);
        }
        let place = *d.place.get_or_insert_with(|| {
            let mut b = zigzag::geom::Bounds::empty();
            for &i in &d.of {
                let of = crate::app::shape_bounds(&self.ed.doc.shapes[i]);
                b.add(of.min);
                b.add(of.max);
            }
            let at = |p| self.ws.view.to_screen(self.ws.canvas_rect, p);
            dialog::beside(ctx, Rect::from_two_pos(at(b.min), at(b.max)))
        });
        let mut outlines = self.ws.view_tools.pad_outlines;
        let (mut ok, mut cancel) = (false, false);
        dialog::show(ctx, egui::Id::unique("3d-layers"), place, |ui| {
            ui.set_max_width(dialog::MIN_W);
            dialog::heading(ui, tr("3D Layers"));
            controls(ui, &mut now, &mixed, d.fit, &mut outlines);
            dialog::buttons(ui, |ui| {
                ok = dialog::primary(ui, tr("OK"), true).clicked() || dialog::enter(ui);
                cancel = dialog::secondary(ui, tr("Cancel")).clicked()
                    || ui.input(|i| i.key_pressed(Key::Escape));
            });
        });
        self.ws.view_tools.pad_outlines = outlines;
        if now != was || mixed.was_set().is_some() {
            for &i in &d.of[1..] {
                crate::app::share_changes_with(&mut self.ed.doc.shapes[i], &was, &now, mixed.was_set(), None);
            }
            self.ed.doc.shapes[first].params = now;
            self.ed.dirty = true;
        }
        if !(ok || cancel) {
            self.layout.layers_dialog = Some(d);
            return;
        }
        self.ws.view_tools.pad_rows = false;
        let after = std::mem::replace(&mut self.ed.doc, d.base).shapes;
        // (As it opened: no undo step.)
        if ok && d.of.iter().any(|&i| after[i].params != self.ed.doc.shapes[i].params) {
            let done = self.structural(|doc| {
                for &i in &d.of {
                    doc.shapes[i].params = after[i].params.clone();
                }
                Ok(())
            });
            if let Err(e) = done {
                self.ws.status = format!("{e:#}");
            }
        }
        self.restore_selection(&d.selection);
        self.ed.dirty = true;
    }
}

/// The window's rows. `fit`: how many layers there's room for, when that's
/// known; `outlines`: whether they're outlined on the canvas.
fn controls(ui: &mut egui::Ui, pr: &mut Params, mixed: &Mixed, fit: Option<u8>, outlines: &mut bool) {
    let many = mixed.has(Setting::Pads);
    let mut pads = pr.satin_pads();
    theme::form(ui, "layers-form", |fm| {
        fm.row(tr("Layers"), |ui, _| {
            let options = [(0, tr("Off")), (1, "1"), (2, "2"), (3, "3")];
            let chosen = theme::segmented_of(ui, "satin-pads", &mut pads, &options, many);
            mixed.set(Setting::Pads, chosen);
            if chosen {
                pr.pads = (pads > 0).then_some(pads);
            }
        });
    });
    let sewn = fit.map_or(pads, |n| n.min(pads));
    let step = pr.pad_step_pct() / 100.0;
    ui.add_enabled_ui(pads > 0, |ui| {
        // (Off, they stay, dimmed: the window keeps its size.)
        let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), PICTURE), Sense::hover());
        side_view(ui, rect, sewn, step);
        let r = r.on_hover_text(tr("The satin and its padding from the side, drawn thicker than they are"));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, sizes(sewn, step)));
        theme::form(ui, "layers-more-form", |fm| step_and_angle(fm, pr, mixed));
        ui.checkbox(outlines, tr("Show layer outlines"))
            .on_hover_text(tr("Outlines the layers under the satin on the canvas while it's selected"));
    });
    if sewn < pads {
        let least = format!("{} {}", units::field_text(PAD_LEAST / 10.0), units::current().suffix().trim());
        let said = tr!("{n} of {all} layers fit: the next would be under {width} wide", n = sewn, all = pads, width = least);
        ui.label(egui::RichText::new(said).size(11.0).color(pal_ui(ui).warning));
    } else {
        theme::caption(
            ui,
            match pads {
                0 => tr("The satin is sewn flat"),
                1 => tr("A smaller satin is sewn under it, to raise it"),
                2 => tr("Two smaller satins are sewn under it, to raise it more"),
                _ => tr("Three smaller satins are sewn under it: a lot of thread, for a wide satin"),
            },
        );
    }
}

fn step_and_angle(fm: &mut Form, pr: &mut Params, mixed: &Mixed) {
    set_row(
        fm,
        mixed,
        Setting::PadStep,
        tr("Step"),
        &mut pr.pad_step,
        defaults::PAD_STEP_PCT,
        PAD_STEP,
        " %",
        1.0,
        tr("How big each layer is, against the one above it"),
    );
    set_row(
        fm,
        mixed,
        Setting::PadAngle,
        tr("Angle"),
        &mut pr.pad_angle,
        defaults::PAD_ANGLE_DEG,
        PAD_ANGLE,
        "°",
        1.0,
        tr("How far the layers slant from the satin's stitches, to one side and the other in turn"),
    );
}

/// How big the layers are against the satin, from the top one down.
fn sizes(layers: u8, step: f64) -> String {
    let all: Vec<String> =
        (1..=i32::from(layers)).map(|k| format!("{:.0} %", 100.0 * step.powi(k))).collect();
    tr!("Layers: {sizes} of its size", sizes = all.join(", "))
}

/// The satin over `layers` smaller ones, cut across: a dome of dots on the
/// fabric's line, closer together with each layer further in.
fn side_view(ui: &egui::Ui, rect: Rect, layers: u8, step: f64) {
    // Which of sixteen dots in a square come first (ordered dithering), and
    // how many of them the satin and each layer under it have.
    const ORDER: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
    const DOTS: [u8; 4] = [3, 7, 11, 16];
    let p = pal_ui(ui);
    let painter = ui.painter().with_clip_rect(ui.clip_rect().intersect(rect));
    // (On whole pixels, or the dots blur.)
    let scale = ui.ctx().pixels_per_point();
    let whole = |v: f32| (v * scale).round() / scale;
    let dot = whole(2.0);
    let (middle, base) = (whole(rect.center().x), whole(rect.bottom() - 6.0));
    let half = (rect.width() * 0.36).min(120.0);
    // Each one's half width and height, the satin's first.
    let domes: Vec<(f32, f32)> =
        (0..=layers).map(|k| (half * step.powi(k.into()) as f32, LIFT * f32::from(layers - k + 1))).collect();
    let ink = theme::mix_rgb(p.toolbar, p.text, 0.72);
    let mut dots = egui::Mesh::default();
    let across = (half / dot) as i32 + 1;
    for row in 0..(domes[0].1 / dot) as i32 + 1 {
        for col in -across..across {
            let (x, up) = ((col as f32 + 0.5) * dot, (row as f32 + 0.5) * dot);
            let Some(k) = domes.iter().rposition(|(w, h)| (x / w).powi(2) + (up / h).powi(2) < 1.0) else {
                continue;
            };
            if ORDER[(row & 3) as usize][(col & 3) as usize] < DOTS[k.min(3)] {
                let at = Pos2::new(middle + x, base - up);
                dots.add_colored_rect(Rect::from_center_size(at, Vec2::splat(dot)), ink);
            }
        }
    }
    painter.add(Shape::mesh(dots));
    let line = Rect::from_min_max(Pos2::new(rect.left(), base), Pos2::new(rect.right(), base + 1.0));
    painter.rect_filled(line, 0.0, p.tertiary);
}

#[cfg(test)]
mod tests;
