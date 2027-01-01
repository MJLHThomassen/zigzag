use super::*;
use crate::app::Studio;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use zigzag::document::Document;

/// The window with lines selected, their ids saying how they're sewn.
fn window(ids: &[&str], compact: bool) -> Harness<'static, Studio> {
    let paths: String = ids
        .iter()
        .enumerate()
        .map(|(k, id)| format!(r##"<path id="{id}" fill="none" stroke="#198874" d="M5 {0}H55"/>"##, 5 + 5 * k))
        .collect();
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="40mm" viewBox="0 0 60 40">{paths}</svg>"#
    );
    use crate::dock::{ALL, PanelId};
    let mut s = Studio::with_file(None, None);
    s.prefs.compact = compact;
    for p in ALL {
        s.dock.hidden[p.index()] = p != PanelId::Stitch;
        s.dock.tab_of[p.index()] = None;
    }
    let mut h = Harness::builder()
        .with_size(Vec2::new(968.0, 900.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
    h.state_mut().set_document(Document::from_svg(&svg, "lines", None).unwrap());
    h.state_mut().dock.heights[PanelId::Stitch.index()] = Some(700.0);
    let all: Vec<usize> = (0..ids.len()).collect();
    h.state_mut().set_selection(&all);
    h.run_steps(10);
    h
}

fn bean(h: &Harness<'_, Studio>, i: usize) -> Vec<u32> {
    h.state().ed.doc.shapes[i].params.run_bean().to_vec()
}

fn bar(h: &Harness<'_, Studio>, n: usize) -> Rect {
    h.get_by_role_and_label(Role::Slider, &format!("Stitch {n}")).rect()
}

/// Choose `style` in the Style menu.
pub(crate) fn choose(h: &mut Harness<'_, Studio>, style: &str) {
    h.get_by_role_and_label(Role::ComboBox, "Style").click();
    h.run_steps(6);
    h.get_by_role_and_label(Role::Button, style).click();
    h.run_steps(8);
}

fn shown(h: &Harness<'_, Studio>) -> String {
    h.get_by_role_and_label(Role::ComboBox, "Style").value().unwrap_or_default()
}

fn click(h: &mut Harness<'_, Studio>, at: Pos2) {
    h.hover_at(at);
    h.run_steps(2);
    h.drag_at(at);
    h.run_steps(1);
    h.drop_at(at);
    h.run_steps(4);
}

#[test]
fn the_menu_chooses_how_the_line_is_sewn() {
    for compact in [false, true] {
        let mut h = window(&["a_run_r=2", "b_run_bean=5"], compact);
        assert_eq!(shown(&h), theme::MIXED);
        for style in RunStyle::NAMED {
            choose(&mut h, style_name(style));
            // (Both of them, whichever was different.)
            for i in 0..2 {
                assert_eq!(h.state().ed.doc.shapes[i].params.run_style(), style, "{i} compact={compact}");
            }
            assert_eq!(shown(&h), style_name(style));
            assert!(h.query_by_label("Stitch 1").is_none(), "no pattern to set for {style:?}");
        }
    }
}

#[test]
fn custom_starts_from_the_style_it_was() {
    let mut h = window(&["a_run"], false);
    choose(&mut h, "Custom");
    assert_eq!(bean(&h, 0), [1, 1, 3, 1, 1, 5]);
    assert!(h.query_by_label("Stitch 1").is_some(), "its bars are there right away");
    h.get_by_role_and_label(Role::Button, "Options").click();
    h.run_steps(6);
    assert!(h.query_by_label("Stitch 1").is_none(), "and fold away");
    choose(&mut h, "Beads");
    choose(&mut h, "Custom");
    // The same stitches, and Custom all the same.
    assert_eq!(bean(&h, 0), [1, 1, 5]);
    assert_eq!(shown(&h), "Custom");
    choose(&mut h, "Triple");
    choose(&mut h, "Custom");
    assert_eq!((bean(&h, 0), h.state().ed.doc.shapes[0].params.run_repeats()), (vec![1, 1, 5], 1));
    h.get_by_label("Reset to Defaults").click();
    h.run_steps(6);
    assert_eq!((bean(&h, 0), shown(&h).as_str()), (vec![1], "Single"));
    assert!(h.query_by_role_and_label(Role::TextInput, "Pattern").is_none());
}

#[test]
fn a_pattern_sewn_over_again_keeps_its_passes() {
    let mut h = window(&["a_run_r=2_bean=1+3"], false);
    assert_eq!(shown(&h), "Custom");
    h.get_by_label("Add a stitch").click();
    h.run_steps(4);
    let p = &h.state().ed.doc.shapes[0].params;
    assert_eq!((p.run_bean(), p.run_repeats()), (&[1, 3, 1][..], 2));
    // Once is as Custom is by itself: nothing left to say.
    assert!(h.query_by_label("Passes").is_some());
    h.get_by_role_and_label(Role::Tab, "Single").click();
    h.run_steps(6);
    assert_eq!(h.state().ed.doc.shapes[0].params.run_repeats(), 1);
    assert!(h.query_by_label("Passes").is_none());
}

#[test]
fn bars_are_clicked_dragged_added_inserted_and_removed() {
    for compact in [false, true] {
        let mut h = window(&["a_run_bean=1+1+3"], compact);
        // The third block up is 5 times.
        let b = bar(&h, 1);
        click(&mut h, Pos2::new(b.center().x, b.bottom() - 2.0 * (BLOCK + BLOCK_GAP) - 5.0));
        assert_eq!(bean(&h, 0), [5, 1, 3], "compact={compact}");
        // Across the others in one go.
        let (from, to) = (bar(&h, 1), bar(&h, 3));
        h.hover_at(from.center_top() + Vec2::new(0.0, 4.0));
        h.run_steps(2);
        h.drag_at(from.center_top() + Vec2::new(0.0, 4.0));
        h.run_steps(2);
        for x in [bar(&h, 2).center().x, to.center().x] {
            h.hover_at(Pos2::new(x, from.top() + 4.0));
            h.run_steps(2);
        }
        h.drop_at(to.center_top() + Vec2::new(0.0, 4.0));
        h.run_steps(4);
        assert_eq!(bean(&h, 0), [9, 9, 9]);

        h.get_by_label("Add a stitch").click();
        h.run_steps(4);
        assert_eq!(bean(&h, 0), [9, 9, 9, 1]);
        let (a, b) = (bar(&h, 1), bar(&h, 2));
        click(&mut h, Pos2::new((a.right() + b.left()) / 2.0, a.top() - 8.0));
        assert_eq!(bean(&h, 0), [9, 1, 9, 9, 1]);
        for left in (1..5).rev() {
            h.get_by_label("Remove stitch 1").click();
            h.run_steps(4);
            assert_eq!(bean(&h, 0).len(), left);
        }
        // One's left, sewn once: still a pattern to go on with.
        assert_eq!(bean(&h, 0), [1]);
        assert!(h.query_by_label("Remove stitch 1").is_none());
        for _ in 0..20 {
            if let Some(add) = h.query_by_label("Add a stitch") {
                add.click();
            }
            h.run_steps(3);
        }
        assert_eq!(bean(&h, 0).len(), MAX_BEAN);
        assert!(bar(&h, 1).width() >= 4.0, "{:?}", bar(&h, 1));
    }
}

fn field(h: &Harness<'_, Studio>) -> Rect {
    h.get_by_role_and_label(Role::TextInput, "Pattern").rect()
}

/// Type `text` in the pattern's field, in place of what's there, a letter
/// at a time. It isn't left.
fn type_it(h: &mut Harness<'_, Studio>, text: &str) {
    let at = field(h).center();
    click(h, at);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    for c in text.chars() {
        h.event(egui::Event::Text(c.into()));
        h.run_steps(2);
    }
    h.run_steps(4);
}

#[test]
fn a_pattern_is_typed() {
    let wrong = "for each stitch, up to";
    for compact in [false, true] {
        let mut h = window(&["a_run_bean=1+5", "b_run_bean=1+5"], compact);
        let both = |h: &Harness<'_, Studio>| [bean(h, 0), bean(h, 1)];
        let steps = h.state().ed.undo.len();
        let replans = h.state().ed.replans;
        type_it(&mut h, "1 1 3 5 1");
        // Its bars show it already. The lines have it once it's all typed,
        // for one plan and one step to undo.
        assert!(h.query_by_role_and_label(Role::Slider, "Stitch 5").is_some());
        assert_eq!((both(&h), h.state().ed.undo.len()), ([vec![1, 5], vec![1, 5]], steps), "compact={compact}");
        h.key_press(egui::Key::Enter);
        h.run_steps(6);
        assert_eq!(both(&h), [vec![1, 1, 3, 5, 1], vec![1, 1, 3, 5, 1]], "compact={compact}");
        assert_eq!((h.state().ed.undo.len(), h.state().ed.replans), (steps + 1, replans + 1));
        assert!(h.query_by_label_contains(wrong).is_none());
        // Not one: it says so, and the last one stands.
        type_it(&mut h, "1 2");
        assert!(h.query_by_label_contains(wrong).is_some());
        h.key_press(egui::Key::Enter);
        h.run_steps(4);
        assert_eq!(bean(&h, 0), [1, 1, 3, 5, 1]);
        assert!(h.query_by_label_contains(wrong).is_none());
        // Escape leaves it as it was (and the lines, as from any field).
        type_it(&mut h, "9");
        h.key_press(egui::Key::Escape);
        h.run_steps(4);
        h.state_mut().set_selection(&[0, 1]);
        h.run_steps(4);
        assert_eq!((bean(&h, 0), h.state().ed.undo.len()), (vec![1, 1, 3, 5, 1], steps + 1));
        // One that's a style with a name is still typed on.
        type_it(&mut h, "3");
        h.key_press(egui::Key::Enter);
        h.run_steps(4);
        assert_eq!(bean(&h, 0), [3]);
        type_it(&mut h, "3 1");
        assert!(h.query_by_role_and_label(Role::TextInput, "Pattern").is_some());
        // A click on a bar is in what's typed, not the pattern before.
        let b = bar(&h, 2);
        click(&mut h, Pos2::new(b.center().x, b.bottom() - (BLOCK + BLOCK_GAP) - 5.0));
        assert_eq!(bean(&h, 0), [3, 3]);
    }
}

#[test]
fn a_pattern_typed_is_kept_on_going_to_another_object() {
    use crate::commands::Action;
    let middle = |h: &Harness<'_, Studio>| zigzag::svg::shapes_bounds(&h.state().ed.doc.shapes[..1]).center();
    for dragged in [false, true] {
        let mut h = window(&["a_run_bean=1+5", "b_run_bean=1+5"], false);
        h.state_mut().set_selection(&[1]);
        h.run_steps(6);
        let (steps, was) = (h.state().ed.undo.len(), middle(&h));
        type_it(&mut h, "1 3");
        // The line over it, on the canvas: a click, or a drag of it at once.
        let s = h.state();
        let at = s.ws.view.to_screen(s.ws.canvas_rect, was) + Vec2::new(60.0, 0.0);
        if dragged {
            h.hover_at(at);
            h.run_steps(2);
            h.drag_at(at);
            h.run_steps(1);
            for k in 1..=4 {
                h.hover_at(at - Vec2::new(0.0, 12.0 * k as f32));
                h.run_steps(1);
            }
            h.drop_at(at - Vec2::new(0.0, 48.0));
            h.run_steps(6);
        } else {
            click(&mut h, at);
        }
        assert_eq!(h.state().ed.subjects(), [0], "dragged {dragged}");
        assert_eq!([bean(&h, 0), bean(&h, 1)], [vec![1, 5], vec![1, 3]], "dragged {dragged}");
        assert_eq!(h.state().ed.undo.len(), steps + 1 + usize::from(dragged));
        assert_eq!(middle(&h).dist(was) > 10.0, dragged);
        if dragged {
            // The move is undone by itself, and then the pattern.
            h.state_mut().run_action(Action::Undo);
            h.run_steps(4);
            assert!(middle(&h).dist(was) < 0.1 && bean(&h, 1) == [1, 3]);
        }
        h.state_mut().run_action(Action::Undo);
        h.run_steps(4);
        assert_eq!(bean(&h, 1), [1, 5]);
    }
}

#[test]
fn a_pattern_that_isnt_one_has_one_thing_said_about_it() {
    let mut h = window(&["a_run_bean=1+5"], false);
    let says = |h: &Harness<'_, Studio>| {
        ["How many times each stitch is sewn", "for each stitch, up to"].map(|s| h.query_by_label_contains(s).is_some())
    };
    let at = field(&h).center();
    h.hover_at(at);
    h.run_steps(60);
    assert_eq!(says(&h), [true, false], "what it is");
    type_it(&mut h, "1 2");
    h.hover_at(at + Vec2::new(1.0, 0.0));
    h.run_steps(60);
    assert_eq!(says(&h), [false, true], "what's wrong, by itself");
}

#[test]
fn how_long_a_pattern_is_goes_by_its_stitches() {
    let mut h = window(&["a_run_bean=1+1+3+1+1+5"], false);
    let at = h.get_by_label("15 mm repeat").rect();
    assert_eq!(at.left(), bar(&h, 1).left());
    h.hover_at(at.center());
    h.run_steps(60);
    assert!(h.query_by_label("The pattern repeats every 15 mm").is_some());
    h.get_by_label("Remove stitch 1").click();
    h.run_steps(6);
    assert_eq!(h.get_by_label("12.5 mm repeat").rect().min, at.min, "it stays where it was");
}

#[test]
fn a_line_sewn_over_five_times_is_shown_as_it_is() {
    // From an Embrilliance file, say, that 0.1.29 opened.
    let mut h = window(&["a_run_r=5"], false);
    let says = |h: &Harness<'_, Studio>| h.get_by_role_and_label(Role::TextInput, "Pattern").value().unwrap_or_default();
    assert_eq!((shown(&h).as_str(), says(&h).as_str()), ("Custom", "5"));
    assert!(h.query_by_label("Passes").is_none(), "nothing more to say");
    let p = &h.state().ed.doc.shapes[0].params;
    assert_eq!((p.run_bean(), p.run_repeats()), (&[1][..], 5), "it's sewn as it was");
    // Changed, it's the pattern there is to see, not that five times over.
    type_it(&mut h, "5 1");
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    let p = &h.state().ed.doc.shapes[0].params;
    assert_eq!((p.run_bean(), p.run_repeats()), (&[5, 1][..], 1));

    // An even number isn't a pattern's: it says how many.
    let h = window(&["a_run_r=4"], false);
    assert_eq!((shown(&h).as_str(), says(&h).as_str()), ("Custom", "1"));
    assert!(h.query_by_role_and_label(Role::Tab, "4").is_some());
}

#[test]
fn a_pattern_is_read_as_it_is_written() {
    for text in ["1 1 3", " 1,1, 3", "1+1+3", "1-1-3"] {
        assert_eq!(read(text), Some(vec![1, 1, 3]), "{text}");
    }
    let most = vec![1; MAX_BEAN];
    assert_eq!(read(&written(&most)), Some(most));
    for text in ["", "2", "1 0 1", "11", "one", "1 1 1 1 1 1 1 1 1 1 1 1 1 1 1 1 1"] {
        assert_eq!(read(text), None, "{text}");
    }
}

#[test]
fn a_thread_in_the_menu_runs_from_hole_to_hole() {
    assert_eq!((bow(0.0), bow(0.5)), (0.0, 1.0));
    assert!((0.0..1e-3).contains(&bow(1.0)), "{}", bow(1.0));
}

#[test]
fn the_bars_and_what_is_beside_them_fit_any_pattern() {
    for width in [160.0, 220.0, 300.0, 500.0] {
        for n in 1..=4 * MAX_BEAN {
            let area = Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::new(width, 100.0));
            let (bars, add, _) = places(area, n);
            assert_eq!(bars.len(), n);
            assert_eq!(bars[0].left(), area.left(), "it doesn't move over");
            assert!(bars.windows(2).all(|b| b[0].right() < b[1].left()));
            if n <= MAX_BEAN {
                assert!(add.right() <= area.right() + 0.1, "{n} in {width}");
            }
        }
    }
}
