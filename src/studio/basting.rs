//! Stitch › Add Basting Box (see `Document::add_basting_box`).

use crate::app::Studio;
use zigzag::i18n::tr;
use zigzag::tr;

impl Studio {
    /// Stitch › Add Basting Box: one undo step; the box is selected.
    pub fn add_basting_box(&mut self) {
        if self.ed.doc.too_big_to_baste() {
            self.ws.status =
                tr("No room in the hoop for a basting box: use a bigger hoop or a smaller design.").to_string();
            return;
        }
        let edge = self.ed.limits.hoop_room;
        let mut made = None;
        match self.structural(|d| {
            made = Some(d.add_basting_box(edge)?);
            Ok(())
        }) {
            Ok(()) => {
                let Some(made) = made else { return };
                self.set_selection(&[made.index]);
                self.ws.status = if made.refitted {
                    tr("Basting box fitted to the design.")
                } else {
                    tr("Basting box added.")
                }
                .to_string();
            }
            Err(e) => {
                self.ws.status = tr!("Couldn't add the basting box: {error}", error = format!("{e:#}"))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::app::Studio;
    use crate::commands::Action;
    use eframe::egui::{Key, Modifiers, Vec2};
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use serde_json::json;
    use zigzag::params::Kind;

    /// A tile `side` mm square, nothing selected.
    fn studio(side: u32) -> Harness<'static, Studio> {
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1000.0))
            .with_step_dt(1.0 / 60.0)
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), Studio::with_file(None, None));
        h.run_steps(2);
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="{side}mm" height="{side}mm" viewBox="0 0 {side} {side}">
            <rect id="tile_fill" x="0" y="0" width="{side}" height="{side}" fill="#336699"/></svg>"##
        );
        let s = h.state_mut();
        assert!(!s.run_tool("add_svg", &json!({ "svg": svg, "replace": true, "width_mm": side })).is_error);
        assert!(!s.run_tool("set_document", &json!({ "hoop": "100x100" })).is_error);
        s.set_selection(&[]);
        planned(&mut h);
        h
    }

    fn planned(h: &mut Harness<'_, Studio>) {
        for _ in 0..300 {
            h.run_steps(1);
            if h.state().plan_is_current() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        h.run_steps(3);
        assert!(h.state().plan_is_current());
    }

    #[test]
    fn one_click_puts_a_basting_box_round_the_design() {
        let mut h = studio(40);
        assert!(h.state().action_enabled(Action::AddBastingBox), "with nothing selected");
        let undo = h.state().ed.undo.len();
        h.state_mut().run_action(Action::AddBastingBox);
        planned(&mut h);
        let s = h.state();
        assert_eq!(s.ed.names, ["basting box", "tile"]);
        assert_eq!((s.sel_indices(), s.ed.undo.len()), (vec![0], undo + 1));
        assert_eq!(s.ed.design.sew_order[0], 0);
        // Its length is there to change, as far as basting goes.
        assert!(h.query_all_by_label("Length").count() > 0, "in the Stitch panel");
        // Again: the same one.
        h.state_mut().run_action(Action::AddBastingBox);
        planned(&mut h);
        assert_eq!(h.state().ed.doc.shapes.len(), 2);
        assert_eq!(h.state().ws.status, "Basting box fitted to the design.");
        for _ in 0..2 {
            h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
            h.run_steps(3);
        }
        assert_eq!(h.state().ed.names, ["tile"]);
    }

    #[test]
    fn with_no_room_in_the_hoop_it_says_so_and_changes_nothing() {
        let mut h = studio(99);
        let (undo, was) = (h.state().ed.undo.len(), h.state().ed.doc.to_svg().unwrap());
        h.state_mut().run_action(Action::AddBastingBox);
        h.run_steps(2);
        let s = h.state_mut();
        assert!(s.ws.status.starts_with("No room in the hoop"), "{}", s.ws.status);
        let r = s.run_tool("add_basting_box", &json!({}));
        assert!(r.is_error && format!("{r:?}").contains("no room"), "{r:?}");
        assert_eq!((s.ed.undo.len(), s.ed.doc.to_svg().unwrap()), (undo, was));
        // An empty design has nothing to go round.
        s.new_tab();
        assert!(!s.action_enabled(Action::AddBastingBox));
        assert!(s.run_tool("add_basting_box", &json!({})).is_error);
    }

    #[test]
    fn an_agent_adds_a_basting_box_and_sets_it_up() {
        let mut h = studio(40);
        let s = h.state_mut();
        let r = s.run_tool("add_basting_box", &json!({}));
        assert!(!r.is_error, "{r:?}");
        let said = format!("{r:?}");
        assert!(said.contains("basting box") && said.contains("gap_mm") && said.contains("refitted"), "{said}");
        let r = s.run_tool("set_object", &json!({ "object": "basting box", "length_mm": 7, "stop": false }));
        assert!(!r.is_error, "{r:?}");
        assert!(!s.run_tool("add_basting_box", &json!({})).is_error);
        let p = &s.ed.doc.shapes[0].params;
        assert_eq!((p.kind, p.len, p.stop.unwrap_or(false)), (Some(Kind::Run), Some(7.0), false));
        assert_eq!(s.ed.doc.shapes.len(), 2);
        // The person's own room at the hoop's edge is kept clear.
        s.ed.limits.hoop_room = 27.0;
        let r = s.run_tool("add_basting_box", &json!({}));
        assert!(format!("{r:?}").contains(r#"\"gap_mm\": 3.0"#) || format!("{r:?}").contains(r#"\"gap_mm\":3.0"#), "{r:?}");
    }
}
