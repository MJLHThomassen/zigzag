//! File › Export › Export Test Area. Take a snapshot when the dialog opens so
//! neither a delayed file picker nor a tab switch can change the sample.
use crate::{
    app::Studio,
    crop_box::{CropDrag, follow_crop, handles},
    dialog, file_dialog,
    personalise::formats,
    theme,
};
use eframe::egui::{self, Color32, Rect, Stroke, Vec2};
use zigzag::{
    design::Design,
    formats::{self, ExportOptions, Op, StreamOptions},
    geom::{Bounds, P},
    i18n::tr,
    tr, trn,
};

pub(crate) struct TestRegion {
    source: Design,
    extent: Bounds,
    area: Bounds,
    sample: Design,
    stats: Option<SampleStats>,
    drag: Option<CropDrag>,
    cloth: [u8; 3],
    format: &'static str,
    options: ExportOptions,
    hoop: (f64, f64),
    choosing: bool,
}

impl Studio {
    pub fn open_test_region(&mut self) {
        if let Err(e) = self.require_plan() {
            self.ws.status = e.to_string();
            return;
        }
        let source = self.ed.design.clone();
        let b = source.bounds();
        if b.is_empty() {
            return;
        }
        // Leave room to grab a sample of a single straight line or a
        // narrow satin. Padding has no effect on the exported stitches.
        let grip = (b.width().max(b.height()) * 0.06).max(5.);
        let span = P::new(
            (b.width() * 0.5 + 5.).max(grip),
            (b.height() * 0.5 + 5.).max(grip),
        );
        let extent = Bounds {
            min: b.center() - span,
            max: b.center() + span,
        };
        let half = P::new((b.width() * 0.25).max(grip), (b.height() * 0.25).max(grip));
        let area = Bounds {
            min: b.center() - half,
            max: b.center() + half,
        };
        let sample = source.test_region(area);
        let format = self
            .machine()
            .and_then(|p| p.format)
            .and_then(|f| formats().find(|e| *e == f))
            .unwrap_or("pes");
        self.test_region = Some(TestRegion {
            source,
            extent,
            area,
            sample,
            stats: None,
            drag: None,
            cloth: self.ed.doc.settings.cloth,
            format,
            choosing: false,
            options: self.ed.doc.settings.export_options(),
            hoop: self.ed.doc.settings.hoop,
        });
    }

    pub fn test_region_window(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.test_region.take() else {
            return;
        };
        if w.choosing {
            self.test_region = Some(w);
            return;
        }
        let (mut cancel, mut export) = (false, false);
        let modal = dialog::show_with(
            ctx,
            egui::Id::unique("test-region"),
            dialog::Place::Center,
            20,
            |ui| {
                ui.set_width((ctx.content_rect().width() - 64.).clamp(250., 520.));
                dialog::heading(ui, tr("Export Test Area"));
                dialog::body(
                    ui,
                    tr(
                        "Drag a rectangle to test part of the design. The original stays unchanged.",
                    ),
                );
                ui.add_space(10.);
                w.preview(ui);
                ui.add_space(6.);
                ui.horizontal_wrapped(|ui| {
                    let old_format = w.format;
                    let label = ui.label(tr("Format"));
                    egui::ComboBox::from_id_salt("test-format")
                        .selected_text(w.format.to_uppercase())
                        .show_ui(ui, |ui| {
                            for ext in formats() {
                                ui.selectable_value(&mut w.format, ext, ext.to_uppercase());
                            }
                        })
                        .response
                        .labelled_by(label.id);
                    if old_format != w.format {
                        w.stats = None;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(tr("Select All")).clicked() {
                            w.select(w.extent);
                            ui.ctx().request_repaint();
                        }
                    });
                });
                ui.add_space(6.);
                let stats = w.output_stats();
                let count = stats.stitches;
                let fits = stats.fits(w.hoop);
                ui.horizontal_wrapped(|ui| {
                    ui.strong(crate::units::fmt_size(
                        stats.bounds.width(),
                        stats.bounds.height(),
                    ));
                    ui.label(trn!("{n} stitch", "{n} stitches", n = count));
                    ui.label(trn!("{n} trim", "{n} trims", n = stats.trims));
                });
                ui.add_space(6.);
                if count < 2 {
                    ui.colored_label(theme::pal_ui(ui).error, tr("Select an area with stitches."));
                } else if !fits {
                    ui.colored_label(
                        theme::pal_ui(ui).error,
                        tr("Choose a smaller area to fit the hoop."),
                    );
                } else {
                    theme::caption(
                        ui,
                        tr("Centered in the hoop. Cutting across rows can add trims."),
                    );
                }
                dialog::buttons(ui, |ui| {
                    export = dialog::primary(ui, tr("Export…"), count >= 2 && fits).clicked();
                    cancel = dialog::secondary(ui, tr("Cancel")).clicked();
                });
            },
        );
        if cancel || modal.should_close() {
            return;
        }
        if export {
            let ext = w.format;
            let req = file_dialog::Request::save()
                .filter(ext.to_uppercase(), &[ext])
                .file_name(format!("{}-test.{ext}", self.ed.doc.name))
                .directory(self.export_dir());
            w.choosing = true;
            self.test_region = Some(w);
            self.file_dialog(req, file_dialog::Then::TestRegion);
        } else {
            self.test_region = Some(w);
        }
    }

    pub(crate) fn save_test_region(&mut self, path: Option<std::path::PathBuf>) {
        let Some(mut w) = self.test_region.take() else {
            return;
        };
        w.choosing = false;
        let Some(path) = path else {
            self.test_region = Some(w);
            return;
        };
        match formats::write_file_with(&w.centered_sample(), w.format, &w.options, &path) {
            Ok(_) => {
                self.remember_export_folder(&path);
                self.ws.status = tr!("Exported {file}", file = path.display());
            }
            Err(e) => {
                self.ws.status = tr!(
                    "Couldn't export {file}: {error}",
                    file = path.display(),
                    error = e
                );
                self.test_region = Some(w);
            }
        }
    }
}

#[derive(Clone, Copy)]
struct SampleStats {
    bounds: Bounds,
    stitches: usize,
    trims: usize,
}

impl SampleStats {
    fn fits(self, hoop_mm: (f64, f64)) -> bool {
        // Locks can extend a little farther on one side than the other.
        let b = self.bounds;
        b.min.x.abs().max(b.max.x.abs()) <= hoop_mm.0 * 5. + 1e-6
            && b.min.y.abs().max(b.max.y.abs()) <= hoop_mm.1 * 5. + 1e-6
    }
}

impl TestRegion {
    fn select(&mut self, area: Bounds) {
        self.area = area;
        // Select All also preserves standalone or repeated needle points.
        self.sample = if area.min == self.extent.min && area.max == self.extent.max {
            self.source.clone()
        } else {
            self.source.test_region(area)
        };
        self.stats = None;
    }

    fn centered_sample(&self) -> Design {
        let mut design = self.sample.clone();
        design.center();
        design
    }

    // Count the actual commands after rounding, split stitches and locks.
    // Rebuild only when the rectangle or the machine format changes.
    fn output_stats(&mut self) -> SampleStats {
        if let Some(stats) = self.stats {
            return stats;
        }
        let step = formats::longest_stitch_mm(self.format).expect("a machine file format") * 10.;
        let cmds = formats::commands(
            &self.centered_sample(),
            &StreamOptions::new(&self.options, step),
        );
        let stats = SampleStats {
            bounds: formats::stream_bounds(&cmds),
            stitches: cmds.iter().filter(|c| c.op == Op::Stitch).count(),
            // Match the Layers panel. The stream also cuts at color
            // changes and at the end, even for a single unbroken line.
            trims: self.sample.trim_count(),
        };
        self.stats = Some(stats);
        stats
    }

    fn preview(&mut self, ui: &mut egui::Ui) {
        let h = (ui.ctx().content_rect().height() - 340.).clamp(110., 290.);
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), h), egui::Sense::drag());
        let painter = ui.painter_at(rect);
        let b = self.extent;
        let inner = rect.shrink(12.);
        let zoom = (inner.width() as f64 / b.width()).min(inner.height() as f64 / b.height());
        let center = b.center();
        let at = |q: P| {
            inner.center()
                + Vec2::new(
                    ((q.x - center.x) * zoom) as f32,
                    ((q.y - center.y) * zoom) as f32,
                )
        };
        // Use the same corner, edge and move gestures as Trace. Keep the
        // plan in design units and only round-trip through the preview on edit.
        let image = Rect::from_min_max(at(b.min), at(b.max));
        let mut crop = [
            ((self.area.min.x - b.min.x) / b.width()) as f32,
            ((self.area.min.y - b.min.y) / b.height()) as f32,
            ((self.area.max.x - b.min.x) / b.width()) as f32,
            ((self.area.max.y - b.min.y) / b.height()) as f32,
        ];
        let was = crop;
        follow_crop(&mut crop, &mut self.drag, ui, image, &response);
        if crop != was {
            let point = |x: f32, y: f32| {
                P::new(
                    b.min.x + f64::from(x) * b.width(),
                    b.min.y + f64::from(y) * b.height(),
                )
            };
            self.select(Bounds {
                min: point(crop[0], crop[1]),
                max: point(crop[2], crop[3]),
            });
        }
        let cloth = crate::canvas::color32(self.cloth);
        painter.rect_filled(rect, 6., cloth);
        let draw = |design: &Design, faded: bool| {
            for block in &design.blocks {
                let col = crate::canvas::contrasting(block.color, self.cloth);
                let ink = if faded {
                    col.lerp_to_gamma(cloth, 0.76)
                } else {
                    col
                };
                for run in &block.runs {
                    if run.pts.len() > 1 {
                        painter.add(egui::Shape::line(
                            run.pts.iter().copied().map(at).collect(),
                            Stroke::new((zoom as f32 * 0.45).clamp(0.65, 1.6), ink),
                        ));
                    }
                }
            }
        };
        draw(&self.source, true);
        draw(&self.sample, false);
        let frame = Rect::from_two_pos(at(self.area.min), at(self.area.max));
        let accent = theme::pal_ui(ui).accent;
        painter.rect_stroke(
            frame,
            0.,
            Stroke::new(1.7, accent),
            egui::StrokeKind::Middle,
        );
        for (i, p) in handles(frame).into_iter().enumerate() {
            if (i % 4 == 1 && frame.width() < 32.) || (i % 4 == 3 && frame.height() < 32.) {
                continue;
            }
            let handle = Rect::from_center_size(p, Vec2::splat(7.));
            painter.rect_filled(handle, 1.5, Color32::WHITE);
            painter.rect_stroke(
                handle,
                1.5,
                Stroke::new(1.4, accent),
                egui::StrokeKind::Inside,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_region_drag_moves_resizes_and_redraws_the_sample() {
        use egui_kittest::{Harness, kittest::Queryable};
        let xml = r##"<svg xmlns="http://www.w3.org/2000/svg" width="70mm" height="70mm" viewBox="0 0 70 70">
          <rect id="badge_fill_stroke.satin" x="5" y="5" width="60" height="60" fill="#008080" stroke="#99003e" stroke-width="3"/>
        </svg>"##;
        let doc = zigzag::document::Document::from_svg(xml, "badge", None).unwrap();
        let before = doc.to_svg().unwrap();
        let mut studio = Studio::with_file(None, None);
        studio.set_document(doc);
        studio.plan_now();
        studio.open_test_region();
        let mut h = Harness::builder()
            .with_size(Vec2::new(1100., 820.))
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), studio);
        h.run_steps(5);
        let frame = |h: &Harness<'_, Studio>| -> Rect {
            h.output()
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Rect(r)
                        if r.stroke.width == 1.7 && r.fill == Color32::TRANSPARENT =>
                    {
                        Some(r.rect)
                    }
                    _ => None,
                })
                .expect("selection frame")
        };
        let drag = |h: &mut Harness<'_, Studio>, from, to| {
            h.hover_at(from);
            h.run_steps(1);
            h.drag_at(from);
            h.run_steps(1);
            h.hover_at(to);
            h.run_steps(2);
            h.drop_at(to);
            h.run_steps(2);
        };
        let initial = frame(&h);
        let delta = Vec2::new(19., 24.);
        drag(&mut h, initial.center(), initial.center() + delta);
        let moved = frame(&h);
        assert!(moved.min.distance(initial.min + delta) < 0.5);
        assert!(moved.max.distance(initial.max + delta) < 0.5);
        drag(
            &mut h,
            moved.right_bottom(),
            moved.right_bottom() + Vec2::splat(80.),
        );
        let wider = frame(&h);
        assert!(moved.min.distance(wider.min) < 0.5);
        assert!(wider.width() > moved.width());
        assert_eq!(
            h.state().test_region.as_ref().unwrap().sample.blocks.len(),
            2
        );
        drag(
            &mut h,
            wider.left_center(),
            wider.left_center() + Vec2::new(15., 8.),
        );
        let narrower = frame(&h);
        assert!((wider.width() - narrower.width() - 15.).abs() < 0.5);
        assert!(wider.max.distance(narrower.max) < 0.5);
        let corner = initial.min - Vec2::splat(30.);
        drag(&mut h, corner, initial.center());
        assert!(frame(&h).min.distance(corner) < 0.5);
        assert!(frame(&h).max.distance(initial.center()) < 0.5);
        h.get_by_label("Select All").click();
        h.run_steps(5);
        assert!(frame(&h).width() > wider.width());
        let panel = h.state_mut().test_region.as_mut().unwrap();
        assert_eq!(panel.output_stats().trims, panel.source.trim_count());
        drag(&mut h, initial.max, initial.min);
        assert!(frame(&h).min.distance(initial.min) < 0.5);
        assert!(frame(&h).max.distance(initial.max) < 0.5);
        h.get_by_label("Cancel").click();
        h.run_steps(4);
        assert!(h.state().test_region.is_none());
        assert_eq!(h.state().ed.doc.to_svg().unwrap(), before);
    }

    #[test]
    fn test_region_counts_the_export_and_keeps_the_document_after_cancel() {
        let xml = r##"<svg xmlns="http://www.w3.org/2000/svg" width="80mm" height="40mm" viewBox="0 0 80 40">
          <path id="border_satin_w=4" d="M5 10 L75 30" stroke="#007799" stroke-width="4" fill="none"/>
        </svg>"##;
        let doc = zigzag::document::Document::from_svg(xml, "test", None).unwrap();
        let mut studio = Studio::with_file(None, None);
        studio.set_document(doc);
        studio.plan_now();
        assert!(studio.action_enabled(crate::commands::Action::ExportTestRegion));
        let before = studio.ed.doc.to_svg().unwrap();
        studio.run_action(crate::commands::Action::ExportTestRegion);
        let panel = studio.test_region.as_mut().unwrap();
        let stats = panel.output_stats();
        assert!(stats.stitches > 2 && stats.fits(panel.hoop));
        assert!(!stats.fits((10., 10.)));
        let sample = panel.centered_sample();
        assert!(sample.bounds().width() < panel.source.bounds().width());
        for ext in formats() {
            panel.format = ext;
            panel.stats = None;
            let stats = panel.output_stats();
            let bytes = formats::write_format_checked(&sample, ext, &panel.options, |cmds| {
                assert_eq!(
                    cmds.iter().filter(|c| c.op == Op::Stitch).count(),
                    stats.stitches
                );
                assert_eq!(
                    cmds.windows(2)
                        .filter(|pair| {
                            pair[0].op == Op::Trim
                                && !matches!(pair[1].op, Op::ColorChange | Op::End)
                        })
                        .count(),
                    stats.trims
                );
                let bounds = formats::stream_bounds(cmds);
                assert_eq!(bounds.min, stats.bounds.min);
                assert_eq!(bounds.max, stats.bounds.max);
                Ok(())
            })
            .unwrap();
            let reopened = formats::read::read_stitch_file(&bytes, ext).unwrap();
            assert!(!reopened.incomplete && !reopened.blocks.is_empty(), "{ext}");
        }
        panel.choosing = true;
        studio.save_test_region(None);
        let panel = studio.test_region.as_mut().unwrap();
        assert!(!panel.choosing);
        panel.select(panel.extent);
        let whole = panel.output_stats();
        assert!(whole.stitches > stats.stitches);
        assert_eq!(whole.trims, 0, "the final cut is not a trim between runs");
        assert_eq!(before, studio.ed.doc.to_svg().unwrap());
    }
}
