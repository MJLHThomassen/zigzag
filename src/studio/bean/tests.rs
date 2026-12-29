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

/// Open the bars, folded away beside the pattern's numbers.
fn unfold(h: &mut Harness<'_, Studio>) {
    assert!(h.query_by_label("Stitch 1").is_none(), "folded to begin with");
    h.get_by_role_and_label(Role::Button, "Options").click();
    h.run_steps(6);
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
fn the_row_chooses_how_every_stitch_is_sewn() {
    let mut h = window(&["a_run", "b_run_bean=5"], false);
    for (label, now) in [("3×", vec![3]), ("Pattern", vec![1, 1, 3, 1, 1, 5]), ("Off", vec![1])] {
        h.get_by_role_and_label(Role::Tab, label).click();
        h.run_steps(6);
        // (Both of them, whichever was different.)
        assert_eq!([bean(&h, 0), bean(&h, 1)], [now.clone(), now], "{label}");
    }
    assert!(h.query_by_label("Stitch 1").is_none(), "no bars while it's off");
    h.get_by_role_and_label(Role::Tab, "Pattern").click();
    h.run_steps(6);
    unfold(&mut h);
    assert!(h.query_by_label("Stitch 1").is_some());
    h.get_by_label("Reset to Defaults").click();
    h.run_steps(6);
    assert_eq!(bean(&h, 0), [1]);
    assert!(h.query_by_label("Stitch 1").is_none(), "nor once it's reset");
}

#[test]
fn bars_are_clicked_dragged_added_inserted_and_removed() {
    for compact in [false, true] {
        let mut h = window(&["a_run_bean=1+1+3"], compact);
        unfold(&mut h);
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

#[test]
fn a_pattern_is_typed() {
    let field = |h: &Harness<'_, Studio>| h.get_by_role_and_label(Role::TextInput, "Pattern").rect();
    for compact in [false, true] {
        let mut h = window(&["a_run_bean=1+5", "b_run_bean=1+5"], compact);
        let type_it = |h: &mut Harness<'_, Studio>, text: &str| {
            click(h, field(h).center());
            h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
            h.run_steps(2);
            h.event(egui::Event::Text(text.into()));
            h.run_steps(4);
        };
        type_it(&mut h, "1 1 3 5 1");
        assert_eq!([bean(&h, 0), bean(&h, 1)], [vec![1, 1, 3, 5, 1], vec![1, 1, 3, 5, 1]], "compact={compact}");
        assert!(h.query_by_label_contains("for each stitch, up to").is_none());
        // Not one: it says so, and the last one stands.
        type_it(&mut h, "1 2");
        assert_eq!(bean(&h, 0), [1, 1, 3, 5, 1]);
        assert!(h.query_by_label_contains("for each stitch, up to").is_some());
        h.key_press(egui::Key::Enter);
        h.run_steps(4);
        assert!(h.query_by_label_contains("for each stitch, up to").is_none());
        // One that has a button of its own is still typed on.
        type_it(&mut h, "3");
        assert_eq!(bean(&h, 0), [3]);
        assert!(h.query_by_role_and_label(Role::TextInput, "Pattern").is_some());
    }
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
fn the_bars_and_what_is_beside_them_fit_any_pattern() {
    for width in [160.0, 220.0, 300.0, 500.0] {
        for n in 1..=4 * MAX_BEAN {
            let area = Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::new(width, 100.0));
            let (bars, add, _) = places(area, n);
            assert_eq!(bars.len(), n);
            assert!(bars[0].left() >= area.left());
            assert!(bars.windows(2).all(|b| b[0].right() < b[1].left()));
            if n <= MAX_BEAN {
                assert!(add.right() <= area.right() + 0.1, "{n} in {width}");
            }
        }
    }
}
