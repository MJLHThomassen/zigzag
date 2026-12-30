//! Line drawing controls adapted from MJLHThomassen's PR #115.
use super::*;
use zigzag::trace::LineMethod;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Settings {
    pub method: Option<LineMethod>,
    blur: Option<f64>,
    ratio: Option<f64>,
    threshold: Option<f64>,
    sharpness: Option<f64>,
    low: Option<f64>,
}

impl Settings {
    pub fn finder(&self, detail: f64) -> Option<LineFinder> {
        let auto = LineFinder::new(self.method?, detail);
        Some(LineFinder {
            blur: self.blur.unwrap_or(auto.blur),
            ratio: self.ratio.unwrap_or(auto.ratio),
            threshold: self.threshold.unwrap_or(auto.threshold),
            sharpness: self.sharpness.unwrap_or(auto.sharpness),
            low: self.low.unwrap_or(auto.low),
            ..auto
        })
    }

    pub fn method_row(&mut self, f: &mut theme::Form) {
        f.row(tr("Method"), |ui, l| {
            let mut method = self.method;
            egui::ComboBox::from_id_salt("line-method")
                .width(ui.available_width())
                .truncate()
                .selected_text(
                    method
                        .map(line_method)
                        .unwrap_or_else(|| tr("Threshold").into()),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut method, None, tr("Threshold"));
                    for m in LineMethod::ALL {
                        ui.selectable_value(&mut method, Some(m), line_method(m))
                            .on_hover_text(line_method_about(m));
                    }
                })
                .response
                .labelled_by(l);
            if method != self.method {
                *self = Self {
                    method,
                    ..Default::default()
                };
            }
        });
    }

    pub fn advanced(&mut self, ui: &mut egui::Ui, detail: f64) {
        let Some(method) = self.method else { return };
        let auto = LineFinder::new(method, detail);
        ui.add_space(space::S);
        egui::CollapsingHeader::new(tr("Advanced")).id_salt("trace-line-advanced").default_open(false).show(ui, |ui| {
            theme::form_for(ui, "lines-advanced-form", true, |f| {
                f.row(tr("Blur"), |ui, l| {
                    auto_bar(ui, l, &mut self.blur, auto.blur, 0.3..=8.0, PX, 1)
                        .on_hover_text(tr("How much the picture is blurred first: less finds finer lines. (Pixels in a picture 600 pixels across.)"));
                });
                if method != LineMethod::Canny {
                    f.row(tr("Blur ratio"), |ui, l| {
                        auto_bar(ui, l, &mut self.ratio, auto.ratio, 1.1..=5.0, "×", 1)
                            .on_hover_text(tr("How many times as much the second blur is: more makes wider lines."));
                    });
                }
                f.row(tr("Threshold"), |ui, l| {
                    let (range, about) = match method {
                        LineMethod::Dog => (0.5..=30.0, tr("How much darker an edge's side must be to be drawn: less draws fainter edges.")),
                        LineMethod::Xdog => (5.0..=95.0, tr("How dark a part must come out to be drawn: less fills in more.")),
                        LineMethod::Canny => (5.0..=150.0, tr("How strong an edge must be to start a line: less draws fainter edges.")),
                    };
                    auto_bar(ui, l, &mut self.threshold, auto.threshold, range, "", 1).on_hover_text(about);
                });
                if method == LineMethod::Xdog {
                    f.row(tr("Sharpness"), |ui, l| {
                        auto_bar(ui, l, &mut self.sharpness, auto.sharpness, 0.0..=100.0, "", 0)
                            .on_hover_text(tr("How much the edges are sharpened: more makes bolder lines."));
                    });
                }
                if method == LineMethod::Canny {
                    f.row(tr("Weak edges"), |ui, l| {
                        auto_bar(ui, l, &mut self.low, auto.low, 0.0..=100.0, "%", 0)
                            .on_hover_text(tr("How strong, as a share of Threshold, an edge must be to carry on a line: less joins up more."));
                    });
                }
            });
        });
    }
}
/// A line method's name, its look first.
fn line_method(m: LineMethod) -> String {
    match m {
        LineMethod::Dog => tr("Sketch - (DoG)"),
        LineMethod::Xdog => tr("Ink - (XDoG)"),
        LineMethod::Canny => tr("Outlines - (Canny)"),
    }
    .to_string()
}

/// What a line method draws, for its tooltip.
fn line_method_about(m: LineMethod) -> String {
    match m {
        LineMethod::Dog => tr("Soft lines along light and dark, like a pencil sketch."),
        LineMethod::Xdog => {
            tr("Bold lines, with the darkest parts filled in, like an ink drawing.")
        }
        LineMethod::Canny => {
            tr("One clean line along each edge, with few specks. Suits a running stitch.")
        }
    }
    .to_string()
}
/// Room for the value and unit without moving the slider.
const VALUE_W: f32 = 48.0;

/// Keep the numeric field on the same row even after a long label.
fn bar_width(ui: &mut egui::Ui) {
    let room = ui.available_width() - VALUE_W - ui.spacing().item_spacing.x;
    ui.spacing_mut().slider_width = room.clamp(40.0, 100.0);
}

/// A bar's value, to read or type: [`VALUE_W`] wide.
fn value(ui: &mut egui::Ui, field: egui::DragValue) -> egui::Response {
    ui.add_sized(Vec2::new(VALUE_W, ui.spacing().interact_size.y), field)
}
/// Pixels' unit, after a value (not translated, as in every field).
const PX: &str = " px";

/// A setting follows Detail until edited, or again once it's put back where
/// that has it (see [`theme::slider_home`]) or after Reset to Defaults.
/// (Only by a person: shown, the slider leaves the value where it is, on
/// its steps or not, and it's what the field reads, so that clicked or
/// gone through with Tab and left, that has changed nothing either.)
fn auto_bar(
    ui: &mut egui::Ui,
    l: egui::Id,
    v: &mut Option<f64>,
    auto: f64,
    range: std::ops::RangeInclusive<f64>,
    suffix: &str,
    decimals: usize,
) -> egui::Response {
    let read = |x: f64| egui::emath::round_to_decimals(x, decimals);
    let usual = read(auto);
    let mut x = v.map_or(usual, read);
    bar_width(ui);
    let step = if decimals == 0 { 1.0 } else { 0.1 };
    let (r, back) = theme::slider_home_past(ui, &mut x, range.clone(), step, usual);
    let r = r.labelled_by(l) | value(
        ui,
        crate::units::drag(&mut x)
            .range(range)
            .speed(step)
            .fixed_decimals(decimals)
            .suffix(suffix),
    )
    .labelled_by(l);
    if back {
        *v = None;
    } else if r.changed() {
        *v = Some(read(x));
    }
    r
}

#[cfg(test)]
mod home_tests {
    use super::*;

    /// An advanced setting put back where Detail has it follows Detail
    /// again, not stays at what that was.
    #[test]
    fn a_double_click_has_a_line_setting_follow_detail_again() {
        use egui_kittest::kittest::Queryable;
        let mut h = egui_kittest::Harness::builder()
            .with_size(Vec2::new(320., 80.))
            .with_step_dt(1.0 / 60.0)
            .build_ui_state(
            |ui, v: &mut Option<f64>| {
                let l = ui.label("Blur").id;
                auto_bar(ui, l, v, 2.0, 0.3..=8.0, PX, 1);
            },
            Some(5.0),
        );
        h.run_steps(3);
        let at = h.get_by_role(egui::accesskit::Role::Slider).rect().center();
        h.hover_at(at);
        h.run_steps(1);
        for pressed in [true, false, true, false] {
            h.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            });
            h.run_steps(1);
        }
        h.run_steps(2);
        assert_eq!(*h.state(), None);
    }

    /// The Advanced settings of `method`, opened, and the Detail they're at.
    fn opened(method: LineMethod) -> egui_kittest::Harness<'static, (Settings, f64)> {
        use egui_kittest::kittest::Queryable;
        let settings = Settings { method: Some(method), ..Default::default() };
        let mut h = egui_kittest::Harness::builder()
            .with_size(Vec2::new(320., 300.))
            .with_step_dt(1.0 / 60.0)
            .build_ui_state(|ui, (s, detail): &mut (Settings, f64)| s.advanced(ui, *detail), (settings, 60.0));
        h.run_steps(3);
        h.get_by_label("Advanced").click();
        h.run_steps(30);
        assert!(h.query_all_by_role(egui::accesskit::Role::Slider).count() >= 3, "{method:?}: they're there");
        h
    }

    fn set(s: &Settings) -> [Option<f64>; 5] {
        [s.blur, s.ratio, s.threshold, s.sharpness, s.low]
    }

    /// Only shown, or gone through with Tab, the settings follow Detail,
    /// wherever it is: what it has them at is seldom on a slider's steps
    /// or what the field reads (1.68 at 60, shown as 1.7).
    #[test]
    fn showing_the_advanced_settings_sets_none_of_them() {
        for method in LineMethod::ALL {
            let mut h = opened(method);
            for detail in 0..=100 {
                h.state_mut().1 = f64::from(detail);
                h.run_steps(3);
                assert_eq!(set(&h.state().0), [None; 5], "{method:?} at {detail}");
            }
            for detail in [0, 37, 60, 61, 100] {
                h.state_mut().1 = f64::from(detail);
                for _ in 0..12 {
                    h.key_press(egui::Key::Tab);
                    h.run_steps(2);
                    assert_eq!(set(&h.state().0), [None; 5], "{method:?} at {detail}, by Tab");
                }
            }
        }
    }

    /// A setting's row on its own, following Detail's 1.68, and the middles
    /// of its slider and its field.
    fn blur_row() -> (egui_kittest::Harness<'static, Option<f64>>, egui::Rect, egui::Pos2) {
        use egui::accesskit::Role;
        use egui_kittest::kittest::Queryable;
        let mut h = egui_kittest::Harness::builder()
            .with_size(Vec2::new(320., 80.))
            .with_step_dt(1.0 / 60.0)
            .build_ui_state(
            |ui, v: &mut Option<f64>| {
                ui.horizontal(|ui| {
                    let l = ui.label("Blur").id;
                    auto_bar(ui, l, v, 1.68, 0.3..=8.0, PX, 1);
                });
            },
            None,
        );
        h.run_steps(3);
        let bar = h.get_by_role(Role::Slider).rect();
        let field = h.get_by_role(Role::SpinButton).rect().center();
        (h, bar, field)
    }

    fn button(h: &mut egui_kittest::Harness<'static, Option<f64>>, pos: egui::Pos2, pressed: bool) {
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        });
    }

    /// Dragged or clicked, moved with the arrow keys or by a screen reader,
    /// or typed or dragged in its field, a setting is set, to what's shown.
    #[test]
    fn a_line_setting_is_set_by_hand() {
        use egui::accesskit::Role;
        use egui_kittest::kittest::Queryable;

        // The slider, dragged: its last move can come with the letting go.
        let (mut h, bar, _) = blur_row();
        h.hover_at(bar.center());
        h.run_steps(1);
        button(&mut h, bar.center(), true);
        h.run_steps(2);
        let half = h.state().expect("set by a press on the bar");
        assert!((half - 4.15).abs() < 0.3, "{half}");
        h.hover_at(bar.right_center());
        button(&mut h, bar.right_center(), false);
        h.run_steps(3);
        assert_eq!(*h.state(), Some(8.0), "let go at the end");

        // Its keys, a step at a time from what's shown.
        for (key, to) in [(egui::Key::ArrowRight, 1.8), (egui::Key::ArrowLeft, 1.6)] {
            let (mut h, ..) = blur_row();
            h.get_by_role(Role::Slider).focus();
            h.run_steps(2);
            assert_eq!(*h.state(), None, "only focused");
            h.key_press(key);
            h.run_steps(3);
            assert_eq!(*h.state(), Some(to), "{key:?}");
        }

        // A screen reader, without the keyboard's focus.
        for (ask, to) in [("more", 1.8), ("less", 1.6), ("3", 3.0)] {
            let (mut h, ..) = blur_row();
            let slider = h.get_by_role(Role::Slider);
            match ask {
                "more" => slider.increment_accesskit(),
                "less" => slider.decrement_accesskit(),
                _ => slider.set_value_accesskit(3.0),
            }
            h.run_steps(3);
            assert_eq!(*h.state(), Some(to), "{ask}");
        }

        // The field: clicked and left it sets nothing, typed in it does.
        for typed in [None, Some("2.5"), Some("2,5")] {
            let (mut h, _, field) = blur_row();
            h.hover_at(field);
            h.run_steps(1);
            for pressed in [true, false] {
                button(&mut h, field, pressed);
                h.run_steps(1);
            }
            h.run_steps(2);
            if let Some(text) = typed {
                h.event(egui::Event::Text(text.into()));
                h.run_steps(2);
            }
            h.key_press(egui::Key::Enter);
            h.run_steps(3);
            assert_eq!(*h.state(), typed.map(|_| 2.5), "typed {typed:?}");
        }

        // Dragged, too.
        let (mut h, _, field) = blur_row();
        h.hover_at(field);
        h.run_steps(1);
        button(&mut h, field, true);
        h.run_steps(1);
        h.hover_at(field + Vec2::new(20.0, 0.0));
        h.run_steps(2);
        button(&mut h, field + Vec2::new(20.0, 0.0), false);
        h.run_steps(3);
        assert!(h.state().is_some_and(|v| v > 2.0), "{:?}", h.state());
    }

    /// Dragged back to where Detail has it, a setting follows Detail again.
    #[test]
    fn a_line_setting_dragged_back_follows_detail_again() {
        let (mut h, bar, _) = blur_row();
        *h.state_mut() = Some(5.0);
        h.run_steps(2);
        // (The handle's middle stops half its width short of each end.)
        let inset = bar.height() / 2.5;
        let home = bar.left() + inset + (1.7 - 0.3) / (8.0 - 0.3) * (bar.width() - 2.0 * inset);
        let (from, to) = (bar.center(), egui::pos2(home, bar.center().y));
        h.hover_at(from);
        h.run_steps(1);
        button(&mut h, from, true);
        h.run_steps(1);
        h.hover_at(to);
        h.run_steps(2);
        assert!(h.state().is_some(), "not till it's let go");
        button(&mut h, to, false);
        h.run_steps(3);
        assert_eq!(*h.state(), None);
    }
}
