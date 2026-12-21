//! Closed paths always offer a fill and an outline. Opening a picker
//! leaves the design alone, including paths with no outline yet.
use crate::{app::Studio, canvas::color32, theme};
use eframe::egui::{self, Color32, Rect, Sense, Stroke, StrokeKind, Vec2};
use zigzag::{
    i18n::tr,
    params::{Kind, defaults::OUTLINE_SATIN_WIDTH},
};

/// Match the single thread swatch in the toolbar.
pub(crate) const SWATCH_SIDE: f32 = 24.;
const OFFSET: f32 = 9.;

impl Studio {
    /// The selected shape and its optional, independently sewn edge.
    pub(crate) fn thread_pair(&self) -> Option<(usize, Option<usize>)> {
        let [fill] = self.subjects()[..] else {
            return None;
        };
        self.takes_outline(fill)
            .then(|| (fill, self.outline_index(fill)))
    }

    /// The shape still owns the path. Its stitch settings follow the
    /// outline when that is the only part being sewn.
    pub(crate) fn outline_only(&self, subjects: &[usize]) -> Option<usize> {
        let &[i] = subjects else { return None };
        if self.ed.doc.shapes[i].params.kind != Some(Kind::Skip) {
            return None;
        }
        self.outline_index(i).filter(|&o| self.part_on(o))
    }

    pub(crate) fn stitch_subjects(&self) -> Vec<usize> {
        let subjects = self.subjects();
        self.outline_only(&subjects).map_or(subjects, |i| vec![i])
    }

    /// A new outline uses a running stitch until a stitch type is chosen.
    /// Clearing a fresh shape's only thread keeps it on the perimeter.
    pub(crate) fn start_outline(&mut self, fill: usize, color: [u8; 3], keep_fill: bool) {
        let shape = &self.ed.doc.shapes[fill];
        if shape.params.locked() {
            return;
        }
        let uid = shape.uid;
        if let Err(e) = self.structural(|d| {
            if !keep_fill {
                let p = &mut d.shapes[fill].params;
                p.resume_fill = Some(p.stitch_style());
                p.kind = Some(Kind::Skip);
            }
            d.add_outline(&[fill], Kind::Run, OUTLINE_SATIN_WIDTH, Some(color))?;
            Ok(())
        }) {
            self.ws.status =
                zigzag::tr!("Couldn't add an outline: {error}", error = format!("{e:#}"));
            return;
        }
        let index = self.ed.doc.shapes.iter().position(|s| s.uid == uid);
        self.select_index(index);
    }

    pub(crate) fn part_on(&self, i: usize) -> bool {
        let p = &self.ed.doc.shapes[i].params;
        p.kind != Some(Kind::Skip) && !p.hidden()
    }

    /// No color leaves the original thread and stitch settings intact.
    /// Picking a replacement thread and resuming stitching is one undo step.
    pub(crate) fn set_part_thread(&mut self, i: usize, color: Option<[u8; 3]>) {
        let s = &self.ed.doc.shapes[i];
        if s.params.locked() || (!self.part_on(i) && color.is_none()) {
            return;
        }
        if color.is_none() && self.takes_outline(i) && self.outline_index(i).is_none() {
            self.start_outline(i, s.color, false);
            return;
        }
        if let Err(err) = self.structural(|d| {
            let s = &mut d.shapes[i];
            if let Some(c) = color {
                s.color = c;
                s.params.hide = None;
                if s.params.kind == Some(Kind::Skip) {
                    s.params.kind = Some(s.params.resume_fill.take().unwrap_or(Kind::Fill));
                }
            } else if s.outline {
                // A hidden outline keeps its type and remains attached.
                s.params.hide = Some(true);
            } else {
                s.params.resume_fill = Some(s.params.stitch_style());
                s.params.kind = Some(Kind::Skip);
            }
            Ok(())
        }) {
            self.ws.status = err.to_string();
        }
    }

    pub(crate) fn paired_swatches(
        &mut self,
        ui: &mut egui::Ui,
        (fill, edge): (usize, Option<usize>),
    ) -> Rect {
        let pal = theme::pal_ui(ui);
        let size = Vec2::splat(SWATCH_SIDE);
        let (area, _) = ui.allocate_exact_size(Vec2::splat(SWATCH_SIDE + OFFSET), Sense::hover());
        // Let the exposed edges use the adjacent toolbar padding. Keep
        // the center of each hit target on its own visible swatch.
        let outer = area.expand(5.);
        let edge_hit = Rect::from_min_max(area.min + Vec2::splat(OFFSET + 3.), outer.max);
        // Paint back to front so the overlapping corner is part of the
        // solid swatch, even when it is turned off.
        for (index, rect, outline) in [
            (edge, Rect::from_min_size(area.max - size, size), true),
            (Some(fill), Rect::from_min_size(area.min, size), false),
        ] {
            let c = self.ed.doc.shapes[index.unwrap_or(fill)].color;
            let on = index.is_some_and(|i| self.part_on(i));
            let thread = if on {
                self.thread_title(c)
            } else {
                tr("None").to_owned()
            };
            let label = if outline {
                zigzag::tr!("Outline thread: {name}", name = thread.clone())
            } else {
                tr("Thread Color").to_owned()
            };
            let target = outline.then_some(self.ed.doc.shapes[fill].uid);
            let active = self.picker.is_some() && self.picker_for == target;
            let r = ui.interact(
                if outline { edge_hit } else { rect },
                ui.scope_id().with(("thread-part", outline)),
                Sense::click(),
            );
            r.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Button, true, active, label.as_str())
            });
            let painter = ui.painter();
            painter.rect_filled(rect.expand(1.5), 4., pal.dock);
            paint_part(ui, rect, c, outline, on);
            if !outline && on && let Some((stops, own)) = self.selection_gradient(ui.ctx()) {
                let cloth = self.ed.doc.settings.cloth;
                crate::color_stops::paint(painter, rect.shrink(1.0), &stops, own, cloth);
            }
            // The empty outline is a passive target, never an accent.
            // Keyboard navigation still needs a visible focus indication.
            let empty_outline = outline && !on;
            if r.has_focus() || r.hovered() || (active && !empty_outline) {
                let ink = if empty_outline {
                    pal.tertiary
                } else if active || r.has_focus() {
                    pal.accent
                } else {
                    pal.text
                };
                painter.rect_stroke(
                    rect.expand(1.),
                    4.,
                    Stroke::new(1.4, ink),
                    StrokeKind::Inside,
                );
            }
            let part = if outline { tr("Outline") } else { tr("Fill") };
            let tip = format!("{part} · {thread}");
            if r.on_hover_text(tip).clicked() {
                if active {
                    self.close_picker();
                } else {
                    self.open_picker(area.right_top() + Vec2::new(12., -8.), target);
                    self.keep_picker_clear(ui.ctx());
                }
            }
        }
        outer
    }
}

/// A slash means no stitching. Keep it conspicuous even against a red
/// thread or a dark panel, without assigning any RGB value to "None".
pub(crate) fn paint_slash(ui: &egui::Ui, rect: Rect, selected: bool) {
    let p = theme::pal_ui(ui);
    let painter = ui.painter();
    painter.rect_filled(rect, 3., Color32::WHITE);
    let inset = rect.shrink(2.5);
    painter.line_segment(
        [inset.left_bottom(), inset.right_top()],
        Stroke::new(
            (rect.width() * 0.115).clamp(2., 3.5),
            Color32::from_rgb(229, 37, 53),
        ),
    );
    let border = if selected {
        Stroke::new(2., p.accent)
    } else {
        Stroke::new(1., Color32::from_black_alpha(70))
    };
    painter.rect_stroke(rect, 3., border, StrokeKind::Inside);
}

/// Leave the center the color of its surface. Only the hairline remains
/// until a thread is assigned. Hover and keyboard focus are separate.
pub(crate) fn paint_empty_outline(ui: &egui::Ui, rect: Rect) {
    let dark = theme::pal_ui(ui).dark;
    let ink = Color32::from_black_alpha(if dark { 100 } else { 24 });
    ui.painter()
        .rect_stroke(rect, 3., Stroke::new(1., ink), StrokeKind::Inside);
}

fn paint_part(ui: &egui::Ui, rect: Rect, c: [u8; 3], outline: bool, on: bool) {
    let p = theme::pal_ui(ui);
    let painter = ui.painter();
    if !on {
        if outline {
            paint_empty_outline(ui, rect);
        } else {
            paint_slash(ui, rect, false);
        }
        return;
    }
    painter.rect_filled(rect, 3., color32(c));
    painter.rect_stroke(
        rect,
        3.,
        Stroke::new(1., Color32::from_white_alpha(90)),
        StrokeKind::Inside,
    );
    if outline {
        painter.rect_filled(rect.shrink(4.), 1., p.dock);
    }
}

#[test]
fn turning_off_a_fill_preserves_manual_points_through_reopen() {
    use zigzag::{document::Document, edited::Stitches, geom::P};
    for outline in ["", r##"stroke="#060" stroke-width="0.4""##] {
        let xml = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="60mm" viewBox="0 0 60 60">
            <rect x="5" y="5" width="20" height="20" fill="#900" {outline}/></svg>"##
        );
        let mut doc = Document::from_svg(&xml, "manual", None).unwrap();
        let edits = Stitches::new(&[vec![P::new(0., 0.), P::new(7., 0.), P::new(7., 9.)]]).unwrap();
        doc.set_stitches(0, Some(edits.clone()));
        let mut studio = Studio::with_file(None, None);
        studio.set_document(doc);
        let color = studio.ed.doc.shapes[0].color;
        studio.set_part_thread(0, None);
        assert!(studio.ed.doc.edited_by_hand(0));
        let saved = studio.ed.doc.to_svg().unwrap();
        studio.set_document(Document::from_svg(&saved, "disabled", None).unwrap());
        let p = &studio.ed.doc.shapes[0].params;
        assert_eq!(p.kind, Some(Kind::Skip));
        assert_eq!(p.resume_fill, Some(Kind::Fill));
        studio.set_part_thread(0, Some(color));
        assert_eq!(studio.ed.doc.shapes[0].params.kind, Some(Kind::Fill));
        assert_eq!(
            studio.ed.doc.shapes[0].stitches.as_deref(),
            Some(edits.as_ref())
        );
    }
}
