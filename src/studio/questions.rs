//! What happens behind a question or a dialog, and what Enter does in one:
//! keys that would change the design (or the tab it's in) are held back,
//! and Enter is the button's that has the keyboard.

use crate::app::Studio;
use crate::commands::Action;
use eframe::egui::{Event, Key, Modifiers, Vec2};
use egui_kittest::{Harness, kittest::Queryable};
use std::path::PathBuf;

const TWO: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40mm" height="40mm" viewBox="0 0 40 40"><rect id="a" x="2" y="2" width="16" height="16" fill="#c0392b"/><circle id="b" cx="30" cy="30" r="6" fill="#2c3e50"/></svg>"##;

fn window(s: Studio) -> Harness<'static, Studio> {
    Harness::builder()
        .with_size(Vec2::new(1400.0, 900.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s)
}

fn file(test: &str, name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("zigzag-questions-{}-{test}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join(name);
    std::fs::write(&f, TWO).unwrap();
    f
}

/// Two files open, the first in front with a change that isn't saved.
fn two_files(test: &str) -> (Harness<'static, Studio>, PathBuf) {
    let (a, b) = (file(test, "a.svg"), file(test, "b.svg"));
    let mut h = window(Studio::with_file(Some(a.clone()), None));
    h.state_mut().load(&b);
    h.run_steps(5);
    h.state_mut().switch_tab(0);
    h.state_mut().structural(|d| d.delete(0)).unwrap();
    h.run_steps(5);
    (h, a)
}

fn one_design() -> Harness<'static, Studio> {
    let mut h = window(Studio::with_file(None, None));
    h.state_mut().set_document(zigzag::document::Document::from_svg(TWO, "t", None).unwrap());
    h.run_steps(15);
    h
}

fn ask_to_close(h: &mut Harness<'_, Studio>) {
    h.state_mut().close_tab(0);
    h.run_steps(3);
    assert!(h.state().tabs.asking);
}

#[test]
fn keys_behind_save_changes_do_nothing() {
    let (mut h, _) = two_files("keys");
    h.state_mut().set_selection(&[0]);
    ask_to_close(&mut h);
    let (shapes, tabs) = (h.state().ed.doc.shapes.len(), h.state().tab_count());
    for (m, k) in [
        (Modifiers::CTRL, Key::Tab),
        (Modifiers::NONE, Key::Delete),
        (Modifiers::COMMAND, Key::Z),
        (Modifiers::COMMAND, Key::N),
        (Modifiers::NONE, Key::B),
    ] {
        h.key_press_modifiers(m, k);
        h.run_steps(3);
        assert!(h.state().tabs.asking, "{k:?}");
        assert_eq!(h.state().active_tab(), 0, "{k:?}");
        assert_eq!(h.state().tab_count(), tabs, "{k:?}");
        assert_eq!(h.state().ed.doc.shapes.len(), shapes, "{k:?}");
    }
    // What's closed is what was asked about.
    h.get_by_label("Don't Save").click();
    h.run_steps(3);
    assert_eq!(h.state().tab_count(), tabs - 1);
    assert!(h.state().ed.doc.path.as_ref().unwrap().ends_with("b.svg"));
}

#[test]
fn enter_is_the_buttons_that_has_the_keyboard() {
    // Cancel: nothing's written, the document stays.
    let (mut h, a) = two_files("cancel");
    ask_to_close(&mut h);
    h.get_by_label("Cancel").focus();
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(!h.state().tabs.asking);
    assert_eq!(h.state().tab_count(), 2);
    assert_eq!(std::fs::read_to_string(&a).unwrap(), TWO);
    // Don't Save: closed, nothing written.
    ask_to_close(&mut h);
    h.get_by_label("Don't Save").focus();
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().tab_count(), 1);
    assert_eq!(std::fs::read_to_string(&a).unwrap(), TWO);
    // None of them: the default, Save.
    let (mut h, a) = two_files("save");
    ask_to_close(&mut h);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().tab_count(), 1);
    assert_ne!(std::fs::read_to_string(&a).unwrap(), TWO);
}

#[test]
fn a_file_saved_over_from_another_tab_is_asked_about() {
    let (mut h, a) = two_files("over");
    // The other tab's design goes over the first one's file.
    h.state_mut().switch_tab(1);
    assert!(h.state_mut().save(Some(&a)));
    let theirs = std::fs::read_to_string(&a).unwrap();
    h.state_mut().switch_tab(0);
    assert!(h.state().ed.modified);
    assert!(!h.state_mut().save(None));
    assert!(h.state().tabs.outside.is_some());
    assert_eq!(std::fs::read_to_string(&a).unwrap(), theirs);
}

#[test]
fn enter_in_a_panels_field_is_not_a_dialogs_ok() {
    let mut h = one_design();
    h.state_mut().set_selection(&[0]);
    let n = h.state().ed.doc.shapes.len();
    h.state_mut().run_action(Action::OffsetPath);
    h.run_steps(5);
    // Cancel with the keyboard: Enter makes no shape.
    h.get_by_label("Cancel").focus();
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(h.state().layout.offset_dialog.is_none());
    assert_eq!(h.state().ed.doc.shapes.len(), n);
    // A click on the panels behind it goes nowhere.
    h.state_mut().run_action(Action::OffsetPath);
    h.run_steps(5);
    let field = h
        .get_all_by_role(eframe::egui::accesskit::Role::SpinButton)
        .map(|n| n.rect().center())
        .find(|p| p.x > 1050.0)
        .expect("a field in the right dock");
    h.hover_at(field);
    h.step();
    h.drag_at(field);
    h.step();
    h.drop_at(field);
    h.run_steps(3);
    assert!(!h.ctx.text_edit_focused());
    // Enter with nothing else: OK.
    h.key_press(Key::Enter);
    h.run_steps(5);
    assert_eq!(h.state().ed.doc.shapes.len(), n + 1);
}

#[test]
fn an_angle_takes_a_decimal_comma() {
    let mut h = one_design();
    h.state_mut().set_selection(&[0]);
    h.state_mut().run_action(Action::RotateDialog);
    h.run_steps(5);
    h.event(Event::Text("22,5".into()));
    h.run_steps(3);
    h.key_press(Key::Tab);
    h.run_steps(3);
    let angle = h.state().ws.view_tools.rotate.dialog.as_ref().map(|d| d.angle);
    assert_eq!(angle, Some(22.5));
}

#[test]
fn the_tool_strip_fits_the_shortest_window() {
    for height in [620.0, 640.0, 700.0, 900.0] {
        let mut h = Harness::builder()
            .with_size(Vec2::new(1000.0, height))
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), Studio::with_file(None, None));
        h.state_mut().set_document(zigzag::document::Document::from_svg(TWO, "t", None).unwrap());
        h.state_mut().set_selection(&[0]);
        h.run_steps(6);
        let strip = |label: &str| {
            h.get_all_by_label_contains(label).map(|n| n.rect()).find(|r| r.max.x < 60.0)
        };
        let agent = strip("Agent").expect("the agent's button");
        let fit = strip("Zoom to Fit").expect("Zoom to Fit");
        // (The thread is between them.)
        let thread = crate::thread_parts::SWATCH_SIDE;
        assert!(agent.min.y - fit.max.y >= 10.0 + thread, "{height}: {fit:?} {agent:?}");
        assert!(agent.max.y <= height, "{height}: {agent:?}");
    }
}

#[test]
fn a_distort_dialog_opens_clear_of_what_it_distorts() {
    use zigzag::distort::Kind;
    for kind in [Kind::Transform, Kind::FreeDistort] {
        let mut h = Harness::builder()
            .with_size(Vec2::new(1000.0, 620.0))
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), Studio::with_file(None, None));
        h.state_mut().set_document(zigzag::document::Document::from_svg(TWO, "t", None).unwrap());
        h.state_mut().set_selection(&[0]);
        h.run_steps(6);
        h.state_mut().run_action(Action::Distort(kind));
        h.run_steps(4);
        let s = h.state();
        let b = crate::app::shape_bounds(&s.ed.doc.shapes[0]);
        let at = |p| s.ws.view.to_screen(s.ws.canvas_rect, p);
        let object = eframe::egui::Rect::from_two_pos(at(b.min), at(b.max));
        let ok = h.get_by_label("OK").rect();
        let cancel = h.get_by_label("Cancel").rect();
        let dialog = ok.union(cancel).expand(22.0);
        assert!(!dialog.x_range().intersects(object.x_range()), "{kind:?}: {dialog:?} {object:?}");
    }
}

/// A file dropped on the window, as the system hands it over.
#[derive(Debug)]
struct Dropped(PathBuf);
impl eframe::egui::DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

#[test]
fn a_file_dropped_behind_save_changes_opens_once_its_answered() {
    let (mut h, a) = two_files("dropped");
    // Both have changes that aren't saved.
    let b = a.with_file_name("b.svg");
    let s = h.state_mut();
    s.switch_tab(1);
    s.structural(|d| d.delete(0)).unwrap();
    s.switch_tab(0);
    h.run_steps(2);
    ask_to_close(&mut h);
    let c = file("dropped", "c.svg");
    for f in [&b, &c] {
        h.input_mut().dropped_files.push(std::sync::Arc::new(Dropped(f.clone())));
        h.run_steps(3);
        assert_eq!(h.state().ed.doc.path.as_ref(), Some(&a), "still what's asked about");
    }
    h.get_by_label("Don't Save").click();
    h.run_steps(5);
    let s = h.state();
    assert!(s.tab_with_path(&a).is_none());
    assert!(s.tab_with_path(&c).is_some(), "opened now");
    let b = s.tab_with_path(&b).expect("not the one closed");
    assert!(s.unsaved_tabs().contains(&b), "with its changes");
}

#[test]
fn a_question_is_answered_about_the_document_it_asks_about() {
    // (However another came in front of it.)
    let (mut h, a) = two_files("answered");
    std::fs::write(&a, "changed outside").unwrap();
    assert!(!h.state_mut().save(None));
    h.state_mut().tabs.outside = Some(crate::tabs::AfterSave::Close);
    h.state_mut().switch_tab(1);
    h.run_steps(3);
    assert_eq!(h.state().ed.doc.path.as_ref(), Some(&a));
    h.state_mut().switch_tab(1);
    h.state_mut().replace_outside(crate::tabs::AfterSave::Close);
    let b = a.with_file_name("b.svg");
    assert!(h.state().tab_with_path(&a).is_none() && h.state().tab_with_path(&b).is_some());
    assert_eq!(std::fs::read_to_string(&b).unwrap(), TWO, "not written");
    assert!(std::fs::read_to_string(&a).unwrap().contains("<svg"));
}
