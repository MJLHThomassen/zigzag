use super::*;
use zigzag::i18n::trc;
use crate::icons::Icon;
use crate::crop_box::{GRAB, crop_on_screen, follow_crop, handles};
pub(super) use crate::crop_box::{CropDrag, WHOLE};

pub(super) use crate::preview_zoom::PreviewZoom;
use crate::preview_zoom::{square, tool, INSET};

const SLIDER_WIDTH: f32 = 100.;

/// How a photo is sewn.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Style {
    Rows,
    Cross,
    Lines,
}

/// How far in what isn't in the form's columns starts: where "Ignore
/// specks" does. (The English, in every language: they all start alike.)
fn option_inset(ui: &egui::Ui) -> f32 {
    theme::label_start(ui, "Ignore specks").round()
}

/// Every trace mode uses the current display unit for both dimensions.
/// Keep the physical width in mm and derive the height from the current crop.
pub(super) fn dimensions(f: &mut theme::Form, width_mm: &mut f64, aspect: f64) {
    f.row(tr("Width"), |ui, label| {
        ui.add(crate::units::drag_mm(width_mm, 5.0..=400.0, 0.5))
            .labelled_by(label);
        theme::caption(ui, format!("× {}", crate::units::fmt_mm(*width_mm * aspect)));
    });
}

/// The threads the picture's colors become: its own, a chart or a palette.
pub(super) fn threads_row(
    f: &mut theme::Form,
    threads: &mut Option<crate::palettes::Source>,
    o: &mut TraceOptions,
    thread_choices: &[(Option<crate::palettes::Source>, String)],
) {
    f.row(tr("Threads"), |ui, l| {
        let name = |s: Option<crate::palettes::Source>| {
            thread_choices
                .iter()
                .find(|(c, _)| *c == s)
                .map(|(_, n)| n.clone())
                .unwrap_or_default()
        };
        egui::ComboBox::from_id_salt("trace-threads")
            .width(ui.available_width())
            .height(360.0)
            .selected_text(name(*threads))
            .truncate()
            .show_ui(ui, |ui| {
                for (k, (c, n)) in thread_choices.iter().enumerate() {
                    // (The picture's own, the charts, your palettes.)
                    if k == 1 || matches!(c, Some(crate::palettes::Source::Mine(0))) {
                        ui.separator();
                    }
                    if ui.selectable_value(threads, *c, n).clicked() {
                        // Drop any embedded palette when choosing new threads.
                        o.threads.clear();
                    }
                }
            })
            .response
            .labelled_by(l);
    });
}

/// A slider for `value` and its number, with a line at its `default`: see
/// [`theme::slider_home`].
pub(super) fn slider(
    f: &mut theme::Form,
    label: &str,
    value: &mut f64,
    default: f64,
    range: std::ops::RangeInclusive<f64>,
    suffix: &str,
) -> egui::Response {
    f.row(label, |ui, l| {
        ui.spacing_mut().slider_width = SLIDER_WIDTH;
        ui.spacing_mut().item_spacing.x = space::XS;
        let (r, _) = theme::slider_home(ui, value, false, range.clone(), 1., default);
        let r = r.labelled_by(l);
        let number = crate::units::drag(value).speed(1.).range(range).fixed_decimals(0).suffix(suffix);
        r | ui.add(number).labelled_by(l)
    })
}

/// The fabric's color, or the slash of the threads' None while there isn't
/// one. It opens to None and the colors, which start at `last`.
fn fabric_swatch(ui: &mut egui::Ui, fabric: &mut Option<[u8; 3]>, last: &mut [u8; 3]) {
    let (r, button) = ui.allocate_exact_size(ui.spacing().interact_size, egui::Sense::click());
    let now = match fabric {
        Some([r, g, b]) => format!("#{r:02x}{g:02x}{b:02x}"),
        None => tr("None").to_string(),
    };
    button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}: {now}", tr("Fabric"))));
    match *fabric {
        Some(c) => {
            let painter = ui.painter();
            painter.rect_filled(r, 3., Color32::from_rgb(c[0], c[1], c[2]));
            painter.rect_stroke(r, 3., egui::Stroke::new(1., Color32::from_black_alpha(45)), egui::StrokeKind::Inside);
        }
        None => crate::thread_parts::paint_slash(ui, r, false),
    }
    if button.hovered() || button.has_focus() {
        let line = egui::Stroke::new(1.5, theme::pal_ui(ui).text);
        ui.painter().rect_stroke(r.expand(1.), 4., line, egui::StrokeKind::Outside);
    }
    egui::Popup::menu(&button).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.spacing_mut().item_spacing.y = space::S;
        ui.horizontal(|ui| {
            let (r, none) = ui.allocate_exact_size(Vec2::splat(22.), egui::Sense::click());
            none.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, fabric.is_none(), tr("None")));
            crate::thread_parts::paint_slash(ui, r, fabric.is_none());
            // (Its name is part of it.)
            if none.clicked() | ui.add(egui::Label::new(tr("None")).selectable(false).sense(egui::Sense::click())).clicked() {
                *fabric = None;
                ui.close();
            }
        });
        ui.spacing_mut().slider_width = 275.;
        let mut color = Color32::from_rgb(last[0], last[1], last[2]);
        let colors = ui.scope(|ui| {
            egui::color_picker::color_picker_color32(ui, &mut color, egui::color_picker::Alpha::Opaque);
        });
        // (Not by its word for whether it changed, which rounding can set
        // off as it opens. A click on the color it opened at chooses that.)
        let color = [color.r(), color.g(), color.b()];
        let pressed = colors.response.contains_pointer() && ui.input(|i| i.pointer.primary_pressed());
        if color != *last || pressed {
            *last = color;
            *fabric = Some(color);
        }
    });
    button.on_hover_text(tr("Areas in this color are left unsewn"));
}

fn disclosure(ui: &mut egui::Ui, label: &str, open: &mut bool, changed: bool) -> bool {
    let tip = if *open { tr("Collapse") } else { tr("Expand") };
    let name = format!("{tip} · {label}");
    theme::disclosure_button(ui, &name, tip, open, changed)
}

impl TraceUi {
    /// What the picture is made into: shapes, or a photo in one of its
    /// styles.
    pub(super) fn mode_selector(&mut self, ui: &mut egui::Ui) {
        let mut style = self.style();
        let styles = [
            (None, tr("Shapes")),
            (Some(Style::Rows), trc("photo style", "Rows")),
            (Some(Style::Cross), trc("photo style", "Cross")),
            (Some(Style::Lines), trc("photo style", "Line")),
        ];
        // Center on the whole column, even when a scrollbar appears below.
        ui.vertical_centered(|ui| {
            theme::fitted(ui, OPTIONS_WIDTH, |ui| theme::segmented(ui, "trace-mode", &mut style, &styles))
        });
        if style != self.style() {
            self.set_style(style);
        }
    }

    fn set_style(&mut self, style: Option<Style>) {
        self.drawing = style == Some(Style::Lines);
        self.picking = None;
        self.mode = match style {
            None | Some(Style::Lines) => Mode::Shapes,
            Some(Style::Rows) => Mode::Photo,
            Some(Style::Cross) => Mode::Cross,
        };
        if !self.cropping() {
            self.view = View::Result;
        }
    }

    /// How it's sewn as a photo; none as shapes.
    fn style(&self) -> Option<Style> {
        match self.mode {
            Mode::Shapes => self.drawing.then_some(Style::Lines),
            Mode::Photo => Some(Style::Rows),
            Mode::Cross => Some(Style::Cross),
        }
    }

    pub(super) fn controls(
        &mut self,
        ui: &mut egui::Ui,
        thread_choices: &[(Option<crate::palettes::Source>, String)],
    ) {
        ui.set_width(OPTIONS_WIDTH - 14.);
        ui.spacing_mut().item_spacing.y = space::S;
        if self.mode == Mode::Photo {
            let by_color = !self.finds_subject() || matches!(self.mask.raw.get(), Some(Err(_)));
            photo_options(
                ui,
                &mut self.opts.width_mm,
                &mut self.flash,
                self.aspect,
                by_color,
                self.editing.is_some(),
            );
        } else if self.mode == Mode::Cross {
            self.cross_form(ui, thread_choices);
        } else {
            self.shape_options(ui, thread_choices);
        }
        self.image_adjustments(ui);
        if self.mode == Mode::Shapes && self.drawing {
            self.line_settings.advanced(ui, self.opts.detail);
        }
        // Align the checkboxes with the start of “Ignore specks”.
        ui.add_space(space::S);
        let left = option_inset(ui) as i8;
        let expanded = egui::Frame::new()
            .inner_margin(egui::Margin { left, ..Default::default() })
            .show(ui, |ui| {
                if self.mode == Mode::Shapes {
                    let o = &mut self.opts;
                    if !self.drawing {
                        ui.checkbox(&mut o.lines, tr("Sew thin lines as lines"));
                    }
                    ui.checkbox(&mut o.sewing_order, tr("Order for sewing")).on_hover_text(tr(
                        "Areas first, then outlines, then the border, each thread in one go and its pieces one object: fewer thread changes and trims. Off: every traced piece its own object, in the order traced: the most detail, and more changes and trims.",
                    ));
                }
                ui.horizontal(|ui| self.background_checkbox(ui)).inner
            })
            .inner;
        self.model_controls(ui, expanded);
        if self.remove_background() && self.source().is_some_and(|s| s.cut == Some(Cut::Nothing)) {
            theme::caption(
                ui,
                tr("No separate background found. The whole picture is kept."),
            );
        }
        if self.mode == Mode::Photo {
            ui.add_space(space::S);
            theme::caption(
                ui,
                tr(
                    "One thread in rows across the photo: wide where it's dark, a single line where it's light. Resize it or change these in the Stitch panel, and it's sewn again.",
                ),
            );
        }
    }

    /// One choice, however it's done: a plain background goes by its
    /// color, and from any other the subject is cut out.
    fn background_checkbox(&mut self, ui: &mut egui::Ui) -> bool {
        let mut on = self.remove_background();
        let label = tr("Remove background");
        ui.spacing_mut().item_spacing.x = space::XS;
        if ui.checkbox(&mut on, label).changed() {
            self.opts.remove_background = on;
            self.flash.remove_background = on;
            if !self.cropping() {
                self.view = View::Result;
            }
        }
        // A plain background on a Mac has neither a model menu nor a mask.
        if models::AVAILABLE.is_empty() && !self.needs_mask() {
            return false;
        }
        let mut open = self.background_open.unwrap_or(on);
        if disclosure(ui, label, &mut open, false) {
            self.background_open = Some(open);
        }
        open
    }

    /// The fabric the design is for, whose color is left unsewn wherever it
    /// is in the picture: none until it's chosen, from its swatch or with
    /// the eyedropper. How near a color counts as it is only asked then.
    fn fabric_rows(&mut self, f: &mut theme::Form) {
        let was = self.opts.fabric;
        let mut pick = false;
        f.row(tr("Fabric"), |ui, _| {
            fabric_swatch(ui, &mut self.opts.fabric, &mut self.fabric_color);
            pick = theme::icon_button(ui, Icon::Eyedropper, tr("Pick from picture"), self.picking.is_some(), 22.).clicked();
        });
        if self.opts.fabric.is_some() {
            let o = &mut self.opts.fabric_tolerance;
            slider(f, tr("Tolerance"), o, TraceOptions::default().fabric_tolerance, FABRIC_TOLERANCE, "%");
        }
        if self.opts.fabric != was {
            self.cancel_pick();
            if !self.cropping() {
                self.view = View::Result;
            }
        }
        if pick && !self.cancel_pick() {
            self.cancel_crop();
            // (The picture as it's traced: cropped, its colors adjusted.)
            self.picking = Some(std::mem::replace(&mut self.view, View::Edited));
        }
    }

    /// Put the eyedropper away, back to the view it was taken out in.
    fn cancel_pick(&mut self) -> bool {
        let Some(view) = self.picking.take() else { return false };
        self.view = view;
        true
    }

    /// The color at `at` (parts of the picture's width and height) as it's
    /// traced: the mean of the nine pixels there, so one odd pixel doesn't
    /// decide it. None where the picture's see-through or not ready.
    fn color_at(&self, at: Vec2) -> Option<[u8; 3]> {
        let image = &self.source()?.image;
        let (w, h) = image.size();
        let pixel = |x: i64, y: i64| {
            let inside = (0..i64::from(w)).contains(&x) && (0..i64::from(h)).contains(&y);
            let i = inside.then_some((y * i64::from(w) + x) as usize * 4)?;
            image.rgba().get(i..i + 4).filter(|p| p[3] >= 128)
        };
        let (x, y) = ((at.x * w as f32).floor() as i64, (at.y * h as f32).floor() as i64);
        pixel(x, y)?;
        let near: Vec<&[u8]> = (y - 1..=y + 1).flat_map(|y| (x - 1..=x + 1).filter_map(move |x| pixel(x, y))).collect();
        let n = near.len() as u32;
        Some(std::array::from_fn(|c| ((near.iter().map(|p| u32::from(p[c])).sum::<u32>() + n / 2) / n) as u8))
    }

    /// The eyedropper over the picture, drawn at `img` (`visible` of it in
    /// sight): the color under the pointer beside it, and a click takes it
    /// and leaves it out, ticked before or not.
    pub(super) fn pick_fabric(&mut self, ui: &mut egui::Ui, img: egui::Rect, visible: egui::Rect) {
        let r = ui
            .interact(visible, ui.scope_id().with("trace-pick"), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::Crosshair);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Click the fabric color in the picture.")));
        let Some(p) = r.interact_pointer_pos().or(r.hover_pos()) else { return };
        let Some(color) = self.color_at((p - img.min) / img.size()) else { return };
        if r.clicked() {
            self.opts.fabric = Some(color);
            self.fabric_color = color;
            self.picking = None;
            self.view = View::Result;
            return;
        }
        let at = p + egui::vec2(20., -20.);
        ui.painter().circle(at, 13., Color32::from_rgb(color[0], color[1], color[2]), egui::Stroke::new(2., Color32::WHITE));
        ui.painter().circle_stroke(at, 14.5, egui::Stroke::new(1., Color32::from_gray(34)));
    }

    pub(super) fn mask_controls(&mut self, ui: &mut egui::Ui) {
        // Preserve the soft mask on the automatic path until cleanup is requested.
        // (One form with the model above it: the labels in its column, the
        // checkboxes in its controls'.)
        theme::form_for(ui, "trace-mask", true, |f| {
            let mut enabled = self.cleanup.is_some();
            f.row(tr("Mask"), |ui, _| {
                if ui.checkbox(&mut enabled, tr("Clean up")).changed() {
                    self.cleanup = enabled.then(MaskOptions::default);
                }
            });
            let Some(a) = &mut self.cleanup else { return };
            slider(f, tr("Strength"), &mut a.strength, MaskOptions::default().strength, 0.0..=254.0, "");
            slider(f, tr("Fill gaps"), &mut a.fill_gaps, MaskOptions::default().fill_gaps, 0.0..=40.0, " px");
            f.row("", |ui, _| {
                ui.checkbox(&mut a.keep_all, tr("Keep detached parts"));
            });
            if a.keep_all {
                // (Short: a longer label would move every control over.)
                f.row(tr("Smallest"), |ui, l| {
                    ui.add(
                        crate::units::drag(&mut a.min_area)
                            .range(0.0..=10_000_000.0)
                            .speed(10.)
                            .fixed_decimals(0)
                            .suffix(" px"),
                    )
                    .labelled_by(l);
                });
            }
        });
    }

    fn shape_options(
        &mut self,
        ui: &mut egui::Ui,
        thread_choices: &[(Option<crate::palettes::Source>, String)],
    ) {
        theme::form(ui, "trace-form", |f| {
            let o = &mut self.opts;
            if self.drawing {
                f.row(tr("Stitch"), |ui, _| {
                    theme::segmented(
                        ui,
                        "line-stitch",
                        &mut self.satin,
                        &[(false, tr("Run")), (true, tr("Satin"))],
                    );
                });
                if self.satin {
                    f.row(tr("Satin width"), |ui, l| {
                        ui.add(crate::units::drag_mm(&mut self.satin_mm, 0.5..=5.0, 0.1))
                            .labelled_by(l);
                    });
                }
                self.line_settings.method_row(f);
                if self.line_settings.method.is_none() {
                    slider(f, tr("Threshold"), &mut self.threshold, super::THRESHOLD, 1.0..=255.0, "");
                }
            } else {
                f.row(tr("Colors"), |ui, l| {
                    let label = |n: u32| {
                        if n == 0 {
                            tr("Auto").to_string()
                        } else {
                            n.to_string()
                        }
                    };
                    egui::ComboBox::from_id_salt("trace-colors")
                        .width(80.0)
                        .selected_text(label(o.colors))
                        .show_ui(ui, |ui| {
                            for n in [0, 2, 3, 4, 5, 6, 7, 8, 10] {
                                ui.selectable_value(&mut o.colors, n, label(n));
                            }
                        })
                        .response
                        .labelled_by(l);
                });
            }
            threads_row(f, &mut self.threads, o, thread_choices);
            if !self.drawing {
                self.fabric_rows(f);
            }
            let o = &mut self.opts;
            // Apply retains the existing frame. Resize it on the canvas.
            if self.editing.is_none() {
                dimensions(f, &mut o.width_mm, self.aspect);
            }
            slider(f, tr("Detail"), &mut o.detail, TraceOptions::default().detail, 0.0..=100.0, "%")
                .on_hover_text(tr("Left for fewer points, right to keep closer to the original"));
            if o.lines || self.drawing {
                f.row(tr("Up to"), |ui, l| {
                    ui.add(crate::units::drag_mm(&mut o.line_width_mm, 0.3..=5.0, 0.05))
                        .labelled_by(l);
                });
            }
            f.row(tr("Ignore specks"), |ui, l| {
                ui.add(crate::units::drag_mm(&mut o.speckle_mm, 0.0..=10.0, 0.05))
                    .labelled_by(l);
            });
        });
    }

    pub(super) fn reset(&mut self) {
        // (A placed trace's width is its crop's: `set_crop` sees to it.)
        let width = if self.editing.is_some() { self.opts.width_mm } else { self.initial_width };
        (self.opts, self.flash) = initial_options(&self.image, width, is_dark(self.initial_cloth));
        self.fabric_color = self.initial_cloth;
        self.picking = None;
        self.threads = self.initial_threads;
        self.edits = ImageEdits { crop: self.edits.crop, ..Default::default() };
        self.drawing = false;
        self.cross = Default::default();
        self.hand = Default::default();
        self.line_settings = Default::default();
        self.background_open = None;
        self.adjustments_open = false;
        self.choose_model(None);
        self.satin = false;
        self.threshold = 128.;
        self.satin_mm = 1.5;
        self.set_crop(None);
    }

    pub(super) fn set_crop(&mut self, crop: Option<[u32; 4]>) {
        let (w, h) = self.image.size();
        // A placed trace keeps its scale: less of the picture is a
        // smaller trace, not the same width of it drawn bigger.
        if self.editing.is_some() {
            let across = |c: Option<[u32; 4]>| c.map_or(w, |[x, _, r, _]| r - x);
            self.opts.width_mm *= f64::from(across(crop)) / f64::from(across(self.edits.crop));
        }
        self.edits.crop = crop;
        self.before_crop = None;
        self.crop_drag = None;
        self.view = View::Result;
        self.zoom = PreviewZoom::default();
        let [x, y, r, b] = crop.unwrap_or([0, 0, w, h]);
        self.aspect = f64::from(b - y) / f64::from(r - x);
    }

    fn image_adjustments(&mut self, ui: &mut egui::Ui) {
        let before = self.edits;
        let open = self.adjustments_open;
        ui.horizontal(|ui| {
            ui.add_space(option_inset(ui));
            ui.spacing_mut().item_spacing.x = space::XS;
            let label = tr("Adjust image");
            if ui.add(egui::Label::new(label).sense(egui::Sense::click())).clicked() {
                self.adjustments_open = !open;
            }
            let changed = [before.hue, before.saturation, before.brightness] != [0.; 3];
            disclosure(ui, label, &mut self.adjustments_open, changed && !open);
        });
        if !self.adjustments_open {
            return;
        }
        theme::form(ui, "trace-adjustments", |f| {
            for (label, value, most, suffix) in [
                (tr("Hue"), &mut self.edits.hue, 180., "°"),
                (tr("Saturation"), &mut self.edits.saturation, 100., "%"),
                (tr("Brightness"), &mut self.edits.brightness, 100., "%"),
            ] {
                slider(f, label, value, 0.0, -most..=most, suffix);
            }
        });
        if self.view == View::Original && !self.cropping() && (!open || self.edits != before) {
            self.view = View::Edited;
        }
    }

    /// Crop at the top right, preview magnification at the bottom right.
    pub(super) fn picture_tools(&mut self, ui: &mut egui::Ui, preview: egui::Rect) {
        // Paint over the preview without consuming any of its layout space.
        let inset = INSET;
        let crop_center = preview.right_top() + egui::vec2(-inset, inset);
        let gap = egui::vec2(36., 0.);
        if self.cropping() {
            let cancel = tool(ui, square(crop_center - gap), tr("Cancel crop"), false, true);
            let apply = tool(ui, square(crop_center), tr("Apply crop"), true, true);
            crate::icons::paint(ui.painter(), cancel.rect.shrink(5.), Icon::Close, Color32::WHITE);
            crate::icons::paint(ui.painter(), apply.rect.shrink(5.), Icon::Check, theme::pal_ui(ui).on_accent());
            self.handles_over(ui, cancel.rect.union(apply.rect));
            if apply.clicked() {
                self.finish_crop();
            } else if cancel.clicked() {
                self.cancel_crop();
            }
            return;
        }
        self.hand_tools(ui, preview);
        let dot = |rect: egui::Rect| {
            let at = rect.right_top() + egui::vec2(-4., 4.);
            ui.painter().circle(at, 4., theme::pal_ui(ui).accent, egui::Stroke::new(1., Color32::WHITE));
        };
        self.zoom.buttons(ui, preview);

        let crop = tool(ui, square(crop_center), tr("Crop"), false, true);
        for sign in [1., -1.] {
            let corner = crop_center + egui::vec2(-5., 5.) * sign;
            for offset in [egui::vec2(13., 0.), egui::vec2(0., -13.)] {
                ui.painter().line_segment(
                    [corner, corner + offset * sign],
                    egui::Stroke::new(1.8, Color32::WHITE),
                );
            }
        }
        if self.edits.crop.is_some() {
            dot(crop.rect);
        }
        if crop.clicked() {
            self.start_crop();
        }
    }

    pub(super) fn cropping(&self) -> bool {
        self.before_crop.is_some()
    }

    /// Fit the whole picture for a fresh box. Keep the applied crop until
    /// the new box is confirmed.
    fn start_crop(&mut self) {
        self.cancel_pick();
        self.crop_box = WHOLE;
        self.crop_drag = None;
        self.before_crop = Some((self.view, std::mem::take(&mut self.zoom)));
        self.view = View::Original;
    }

    /// Escape: put the eyedropper, the pencil or the eraser away, or cancel
    /// the pending crop, leaving the trace window open. False when there's
    /// none of them.
    pub(crate) fn step_back(&mut self) -> bool {
        self.cancel_pick() || self.cancel_crop() || self.put_away()
    }

    /// Cancel only the pending crop, leaving the trace window open.
    pub(super) fn cancel_crop(&mut self) -> bool {
        let Some((view, zoom)) = self.before_crop.take() else { return false };
        self.view = view;
        self.zoom = zoom;
        self.crop_drag = None;
        true
    }

    /// Apply the box, clearing the crop if the entire image is selected.
    pub(super) fn finish_crop(&mut self) {
        let (w, h) = self.image.size();
        let [l, t, r, b] = self.crop_box;
        // (To the nearest pixel, and one at least.)
        let px = |v: f32, of: u32| ((v * of as f32).round() as u32).min(of);
        let (l, t) = (px(l, w).min(w - 1), px(t, h).min(h - 1));
        let crop = [l, t, px(r, w).max(l + 1), px(b, h).max(t + 1)];
        let crop = (crop != [0, 0, w, h]).then_some(crop);
        self.set_crop(crop);
    }

    /// The crop box over the whole picture, drawn at `img`: what's outside
    /// it dimmed, a handle at each corner and side. A handle or side drags
    /// that, inside the box moves it, outside draws a new one.
    pub(super) fn drag_crop(&mut self, ui: &mut egui::Ui, img: egui::Rect) {
        let r = ui.interact(img.expand(GRAB), ui.scope_id().with("trace-crop"), egui::Sense::drag());
        follow_crop(&mut self.crop_box, &mut self.crop_drag, ui, img, &r);
        let keep = crop_on_screen(img, self.crop_box);
        let painter = ui.painter();
        let pos = egui::pos2;
        for part in [
            egui::Rect::from_min_max(img.min, pos(img.max.x, keep.min.y)),
            egui::Rect::from_min_max(pos(img.min.x, keep.max.y), img.max),
            egui::Rect::from_min_max(pos(img.min.x, keep.min.y), pos(keep.min.x, keep.max.y)),
            egui::Rect::from_min_max(pos(keep.max.x, keep.min.y), pos(img.max.x, keep.max.y)),
        ] {
            painter.rect_filled(part, 0., Color32::from_black_alpha(150));
        }
        painter.rect_stroke(keep, 0., egui::Stroke::new(1.5, CROP_COLOR), egui::StrokeKind::Middle);
        self.crop_img = img;
        for p in handles(keep) {
            paint_handle(painter, p);
        }
    }

    /// Keep handles over the crop buttons visible and draggable.
    fn handles_over(&mut self, ui: &mut egui::Ui, buttons: egui::Rect) {
        let img = self.crop_img;
        for (k, p) in handles(crop_on_screen(img, self.crop_box)).into_iter().enumerate() {
            let at = egui::Rect::from_center_size(p, Vec2::splat(HANDLE + 4.));
            // (And the one in hand, wherever it's gone since.)
            let id = ui.scope_id().with(("trace-crop-handle", k));
            if buttons.intersects(at) || ui.ctx().is_being_dragged(id) {
                let r = ui.interact(at, id, egui::Sense::drag());
                follow_crop(&mut self.crop_box, &mut self.crop_drag, ui, img, &r);
                paint_handle(ui.painter(), p);
            }
        }
    }
}

/// The crop box and its handles, yellow to show on any picture.
const CROP_COLOR: Color32 = Color32::from_rgb(0xff, 0xd4, 0x00);
const HANDLE: f32 = 9.;

fn paint_handle(painter: &egui::Painter, p: egui::Pos2) {
    let r = egui::Rect::from_center_size(p, Vec2::splat(HANDLE));
    painter.rect_filled(r, 0., CROP_COLOR);
    painter.rect_stroke(r, 0., egui::Stroke::new(1., Color32::from_gray(34)), egui::StrokeKind::Inside);
}
