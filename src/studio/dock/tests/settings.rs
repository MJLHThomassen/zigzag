use super::*;
use zigzag::document::Document;

/// Opening More moves nothing: a changed setting that's above it stays
/// there, the others are below, and one that's changed there stays
/// there till it's shut. Another object's are placed afresh.
#[test]
fn more_leaves_changed_rows_where_they_are() {
    use egui_kittest::kittest::NodeT;
    struct Form {
        open: bool,
        of: usize,
        early: bool,
        values: [bool; 3],
    }
    let mut h = Harness::builder()
        .with_size(Vec2::new(400.0, 400.0))
        .build_ui_state(
            |ui, s: &mut Form| {
                let how = Advanced::Folded { open: s.open };
                let (early, values) = (s.early, s.values);
                let mut rows = |fm: &mut theme::Form| {
                    if fm.basic() {
                        fm.row("Always", |_, _| {});
                    }
                    // (One that comes and goes before the others.)
                    if early && fm.advanced(false) {
                        fm.row("Early", |_, _| {});
                    }
                    if fm.advanced(values[0]) {
                        fm.row("One", |_, _| {});
                    }
                    if fm.advanced(values[1]) {
                        fm.row("Two", |_, _| {});
                    }
                    if fm.advanced(values[2]) {
                        fm.row("Three", |_, _| {});
                    }
                };
                let left_out = theme::basic_form(ui, "t", s.of, how, &mut rows);
                ui.label("between");
                if s.open && left_out > 0 {
                    theme::advanced_form(ui, "t", &mut rows);
                }
            },
            Form { open: false, of: 1, early: false, values: [false, true, false] },
        );
    // Those above the line between them, and those below.
    let placed = |h: &mut Harness<'_, Form>| {
        h.run_steps(3);
        let y = |name: &str| {
            let all: Vec<f32> = h
                .query_all_by_role(egui::accesskit::Role::Label)
                .filter(|n| n.accesskit_node().value().as_deref() == Some(name))
                .map(|n| n.rect().center().y)
                .collect();
            assert!(all.len() <= 1, "{name} is there twice");
            all.first().copied()
        };
        let line = y("between").unwrap();
        let side = |above: bool| {
            ["One", "Two", "Three"]
                .into_iter()
                .filter(|n| y(n).is_some_and(|at| (at < line) == above))
                .collect::<Vec<_>>()
        };
        (side(true), side(false))
    };
    assert_eq!(placed(&mut h), (vec!["Two"], vec![]));
    h.state_mut().open = true;
    let opened = (vec!["Two"], vec!["One", "Three"]);
    assert_eq!(placed(&mut h), opened, "it stays above");
    // Changed, put back, and with another row come before them all.
    h.state_mut().values = [true, false, false];
    assert_eq!(placed(&mut h), opened);
    h.state_mut().early = true;
    assert_eq!(placed(&mut h), opened);
    h.state_mut().open = false;
    assert_eq!(placed(&mut h), (vec!["One"], vec![]), "shut, what's changed");
    h.state_mut().open = true;
    assert_eq!(placed(&mut h), (vec!["One"], vec!["Two", "Three"]));
    // Another object, with More open still: its own.
    h.state_mut().of = 2;
    h.state_mut().values = [false, true, true];
    assert_eq!(placed(&mut h), (vec!["Two", "Three"], vec!["One"]));
    h.state_mut().values = [true, true, true];
    assert_eq!(placed(&mut h), (vec!["Two", "Three"], vec!["One"]));
}

/// As above, in the Lettering panel: the tracking that's been changed
/// stays where it is as More's clicked.
#[test]
fn changed_tracking_stays_put_as_more_opens() {
    use egui_kittest::kittest::NodeT;
    let mut h = compact_harness(PanelId::Lettering, zigzag::document::Document::empty());
    let spec = zigzag::document::TextSpec {
        text: "HI".into(),
        spacing_mm: 0.6,
        ..Default::default()
    };
    let i = h.state_mut().add_lettering(&spec, (0.0, 0.0)).unwrap();
    h.state_mut().set_selection(&[i]);
    h.run_steps(10);
    let y = |h: &Harness<'_, Studio>, name: &str| {
        h.query_all_by_role(egui::accesskit::Role::Label)
            .filter(|n| n.accesskit_node().value().as_deref() == Some(name))
            .map(|n| n.rect().center().y)
            .collect::<Vec<_>>()
    };
    let was = y(&h, "Tracking");
    assert_eq!((was.len(), y(&h, "Kern").len()), (1, 0));
    h.get_by_label("More").click();
    h.run_steps(8);
    assert_eq!(y(&h, "Tracking"), was);
    assert!(y(&h, "Kern")[0] > was[0] && y(&h, "Align")[0] > was[0]);
    let kern = y(&h, "Kern");
    let field = h.query_all_by_role(egui::accesskit::Role::SpinButton)
        .find(|n| (n.rect().center().y - kern[0]).abs() < 3.)
        .expect("Kern field").rect().center();
    h.hover_at(field);
    h.run_steps(60);
    let tips: Vec<_> = h.query_all_by_role(egui::accesskit::Role::Label)
        .filter_map(|n| n.accesskit_node().value()).collect();
    assert!(tips.iter().any(|v| v.contains("click between two letters")), "{field:?} {tips:?}");
    h.hover_at(h.state().ws.canvas_rect.center());
    h.run_steps(2);
    // Kern stays put too, as its pair's there to set and not.
    h.state_mut().edit_text_at(i, zigzag::geom::P::default());
    h.run_steps(6);
    assert_eq!((y(&h, "Tracking"), y(&h, "Kern")), (was.clone(), kern));
    h.state_mut().finish_typing();
    h.run_steps(6);
    h.get_by_label("Less").click();
    h.run_steps(8);
    assert_eq!((y(&h, "Tracking"), y(&h, "Kern").len()), (was, 0));
}

#[test]
fn a_changed_row_stays_while_its_dragged_back_to_what_it_was() {
    // Basic, a setting that's been changed: its row shows. Dragged to
    // the value it had (a lean back to 0), the row stays under the
    // pointer until it's let go, and then goes.
    let mut h = Harness::builder()
        .with_size(Vec2::new(400.0, 200.0))
        .build_ui_state(
            |ui, v: &mut f64| {
                theme::form_for(ui, "t", false, |fm| {
                    if fm.advanced(*v != 0.0) {
                        fm.row("Lean", |ui, lid| {
                            ui.add(egui::DragValue::new(v)).labelled_by(lid);
                        });
                    }
                });
            },
            4.0,
        );
    h.run_steps(2);
    assert!(h.query_by_label("Lean").is_some());
    let at = h
        .query_all_by_role(egui::accesskit::Role::SpinButton)
        .next()
        .expect("its value")
        .rect()
        .center();
    h.hover_at(at);
    h.run_steps(1);
    h.drag_at(at);
    h.run_steps(2);
    *h.state_mut() = 0.0;
    h.run_steps(3);
    assert!(h.query_by_label("Lean").is_some(), "still in hand");
    h.drop_at(at);
    h.run_steps(3);
    assert!(h.query_by_label("Lean").is_none(), "let go: back to Basic");
}

#[test]
fn an_appliques_cover_position_is_an_advanced_row() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">
              <rect id="patch_applique" x="20" y="30" width="40" height="40" fill="#123456"/>
            </svg>"##;
    let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
    let mut h = Harness::builder()
        .with_size(Vec2::new(1400.0, 1000.0))
        .build_ui_state(|ui, s: &mut Studio| s.frame(ui), Studio::with_file(None, None));
    h.state_mut().set_document(doc);
    h.state_mut().set_selection(&[0]);
    h.run_steps(3);
    // (Other panels have a Position of their own: counted apart.)
    let rows = |h: &Harness<'_, Studio>| h.query_all_by_label("Position").count();
    let every = rows(&h);
    h.state_mut().prefs.advanced = false;
    h.run_steps(3);
    let basic = rows(&h);
    assert_eq!(every, basic + 1, "every setting: the cover's position; basic: not until it's set");
    h.state_mut().ed.doc.shapes[0].params.satin_position = Some(40.0);
    h.run_steps(3);
    assert_eq!(rows(&h), basic + 1, "basic, once set");
}

#[test]
fn basic_shows_what_most_designs_need_and_whatever_was_changed() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">
              <path id="H_satin" fill="#123456" d="M10 10 L13 10 L13 19 L27 19 L27 10 L30 10 L30 30 L27 30 L27 21 L13 21 L13 30 L10 30 Z"/>
            </svg>"##;
    let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
    let mut h = Harness::builder()
        .with_size(Vec2::new(1400.0, 1000.0))
        .build_ui_state(
            |ui, s: &mut Studio| s.frame(ui),
            Studio::with_file(None, None),
        );
    assert!(h.state().prefs.advanced, "every setting to begin with");
    h.state_mut().prefs.advanced = false;
    h.state_mut().set_document(doc);
    h.run_steps(3);
    h.state_mut().set_selection(&[0]);
    h.run_steps(3);
    let advanced = [
        "Pull comp.",
        "Lean",
        "Corners",
        "Short stitches",
        "Auto split",
        "Remove overlaps",
    ];
    // (The Sewing row's two menus, Start and End, are named by it.)
    let sewing = |h: &Harness<'_, Studio>| h.query_all_by_label("Sewing").count();
    assert!(h.query_by_label("Density").is_some());
    for name in advanced {
        assert!(h.query_by_label(name).is_none(), "{name} is advanced");
    }
    assert_eq!(sewing(&h), 0, "Sewing is advanced");
    // A change marks the group, without forcing its details open.
    h.state_mut().ed.doc.shapes[0].params.lean = Some(4.0);
    h.run_steps(3);
    assert!(h.query_by_label("Lean").is_none());
    toggle_satin_details(&mut h, "Stitch");
    assert!(h.query_by_label("Lean").is_some());
    assert!(h.query_by_label("Pull comp.").is_none());
    // Each panel's More has its own: the Stitch and the Document
    // panels', here.
    assert_eq!(h.query_all_by_label("More").count(), 2);
    h.state_mut().prefs.set_fold("more-stitch", true);
    h.run_steps(3);
    assert!(h.query_by_label("Pull comp.").is_some() && h.query_all_by_label("Sewing").next().is_some());
    assert_eq!(h.query_all_by_label("Lean").count(), 1, "once, with the rest");
    assert!(h.query_by_label("Remove overlaps").is_none(), "the Document panel's own");
    assert!(h.query_by_label("Less").is_some() && h.query_by_label("More").is_some());
    h.state_mut().prefs.set_fold("more-stitch", false);
    // Advanced: everything, with nothing more to show.
    h.state_mut().prefs.advanced = true;
    h.run_steps(3);
    assert!(h.query_by_label("More").is_none());
    toggle_satin_details(&mut h, "Shape");
    for name in advanced {
        assert!(h.query_by_label(name).is_some(), "{name} shows in Advanced");
    }
    assert_eq!(sewing(&h), 2, "Sewing shows in Advanced");
}

/// Reset to Defaults starts where the settings above it do, however
/// wide the panel is, and all of it's in the panel.
#[test]
fn reset_is_in_line_with_the_settings() {
    use egui_kittest::kittest::{NodeT, Queryable};
    for (compact, narrower) in
        [(true, 0.0), (false, 0.0), (false, 35.0), (false, 90.0), (false, 150.0)]
    {
        let mut h = compact_harness(PanelId::Stitch, three_squares());
        h.state_mut().prefs.compact = compact;
        h.state_mut().set_selection(&[0]);
        h.run_steps(10);
        if narrower > 0.0 {
            let edge = Pos2::new(h.state().ws.canvas_rect.max.x + 1.0, 400.0);
            drag(&mut h, edge, edge + Vec2::new(narrower, 0.0));
            h.run_steps(10);
        }
        let dock = h.state().ws.canvas_rect.max.x;
        let spacing = h
            .query_all_by_label("Spacing")
            .filter(|n| n.accesskit_node().role() == egui::accesskit::Role::Slider)
            .map(|n| n.rect())
            .find(|r| r.left() > dock)
            .unwrap();
        let reset = h.get_by_label("Reset to Defaults").rect();
        let what = format!("compact {compact}, {} wide", 968.0 - dock);
        assert!((reset.left() - spacing.left()).abs() < 1.5, "{what}: {reset:?} {spacing:?}");
        assert!(reset.right() <= 956.0 && reset.top() > spacing.bottom(), "{what}: {reset:?}");
        assert!(reset.width() > 35.0, "{what}: {reset:?}");
    }
}

#[test]
fn a_changed_settings_dot_says_what_it_is() {
    use egui_kittest::kittest::{NodeT, Queryable};
    const TIP: &str = "An advanced setting, shown because it's been changed. Reset to Defaults puts it back.";
    for (w, group) in [(170.0, false), (170.0, true), (320.0, false), (320.0, true)] {
        let mut h = Harness::builder()
            .with_size(Vec2::new(w, 300.0))
            .build_ui(move |ui| {
                theme::form_for(ui, "t", false, |fm| {
                    // (With two, a narrow panel's group has its heading.)
                    for label in ["One", "Two"] {
                        fm.advanced(true);
                        if group {
                            fm.group("Both", |fm| {
                                for _ in 0..2 {
                                    fm.item(label, |ui| ui.label("value"));
                                }
                            });
                        } else {
                            fm.row(label, |ui, _| ui.label("value"));
                        }
                    }
                });
            });
        h.run_steps(4);
        // (The dots, as drawn.)
        let dots: Vec<Pos2> = h
            .output()
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Circle(c) if (c.radius - 2.5).abs() < 0.01 => Some(c.center),
                _ => None,
            })
            .collect();
        assert_eq!(dots.len(), 2, "{w} {group}");
        for dot in dots {
            for at in [dot, dot + Vec2::new(0.0, 8.0)] {
                h.hover_at(Pos2::new(w - 2.0, 290.0));
                h.run_steps(4);
                let tips = |h: &Harness<'_>| {
                    h.query_all_by_role(egui::accesskit::Role::Label)
                        .filter(|n| n.accesskit_node().value().as_deref() == Some(TIP))
                        .count()
                };
                assert_eq!(tips(&h), 0);
                h.hover_at(at);
                h.run_steps(8);
                assert_eq!(tips(&h), 1, "{w} {group}: at {at:?}");
            }
        }
    }
}

/// Objects of several stitch types: a tile after the others says so,
/// in place of settings they don't share. Any type one of them can
/// take can be picked, for all that can.
#[test]
fn several_stitch_types_say_so_until_one_is_picked() {
    use egui_kittest::kittest::{NodeT, Queryable};
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="60mm" viewBox="0 0 100 60">
            <path id="line_run" d="M5 50 L60 50" fill="none" stroke="#00c000" stroke-width="0.5"/>
            <rect id="one_fill" x="5" y="5" width="15" height="15" fill="#c00000"/>
            <rect id="two_contour" x="25" y="5" width="15" height="15" fill="#00a000"/>
        </svg>"##;
    for compact in [true, false] {
        let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
        let mut h = compact_harness(PanelId::Stitch, doc);
        h.state_mut().prefs.compact = compact;
        h.run_steps(60);
        let at = |h: &Harness<'_, Studio>, name: &str| {
            h.state().ed.names.iter().position(|n| n.starts_with(name)).unwrap()
        };
        let (line, one, two) = (at(&h, "line"), at(&h, "one"), at(&h, "two"));
        let kind = |h: &Harness<'_, Studio>, i: usize| h.state().ed.doc.shapes[i].params.kind;
        // The panel's tiles: (name, whether it's lit, whether it can be
        // picked).
        let tile = |h: &Harness<'_, Studio>, name: &str| {
            let dock = h.state().ws.canvas_rect.max.x;
            h.query_all_by_label(name)
                .filter(|n| n.rect().left() > dock && n.rect().height() > 50.0)
                .map(|n| {
                    let lit = n.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True);
                    (n.rect(), lit)
                })
                .next()
        };
        let click = |h: &mut Harness<'_, Studio>, name: &str| {
            let c = tile(h, name).unwrap_or_else(|| panic!("no {name}")).0.center();
            h.hover_at(c);
            h.run_steps(2);
            h.drag_at(c);
            h.run_steps(1);
            h.drop_at(c);
            h.run_steps(8);
        };
        let text = |h: &Harness<'_, Studio>, what: &str| {
            h.query_all_by_role(egui::accesskit::Role::Label)
                .any(|n| n.accesskit_node().value().is_some_and(|v| v.contains(what)))
        };
        h.state_mut().set_selection(&[one, two]);
        h.run_steps(8);
        let (last, lit) = tile(&h, "Multiple").expect("it says so");
        assert!(lit && !tile(&h, "Fill").unwrap().1 && !tile(&h, "Contour").unwrap().1);
        for k in ["Fill", "Satin", "Run", "Contour", "Blanket"] {
            let r = tile(&h, k).unwrap().0;
            assert!(r.top() < last.top() - 1.0 || r.right() <= last.left(), "{k} is before it");
            assert_eq!(r.size(), last.size());
        }
        assert!(!text(&h, "Spacing") && !text(&h, "Showing"));
        assert!(h.query_by_label("Reset to Defaults").is_none());
        assert_eq!(h.query_by_label("More").is_some(), compact);
        // It isn't a type to pick.
        let undo = h.state().ed.undo.len();
        click(&mut h, "Multiple");
        assert_eq!(h.state().ed.undo.len(), undo);
        // One is, for both, in one step: then their settings show.
        click(&mut h, "Fill");
        assert_eq!((kind(&h, one), kind(&h, two)), (Some(Kind::Fill), Some(Kind::Fill)));
        assert_eq!(h.state().ed.undo.len(), undo + 1);
        assert!(tile(&h, "Multiple").is_none() && tile(&h, "Fill").unwrap().1);
        assert!(text(&h, "Spacing") && !text(&h, "Showing"));
        assert!(h.query_by_label("Reset to Defaults").is_some());
        // With a line, which can't be a fill, first or not: a fill can
        // still be picked, for the shape.
        h.state_mut().ed.doc.shapes[one].params.kind = Some(Kind::Contour);
        for sel in [[line, one], [one, line]] {
            h.state_mut().ed.doc.shapes[one].params.kind = Some(Kind::Contour);
            h.state_mut().set_selection(&sel);
            h.run_steps(8);
            assert!(tile(&h, "Multiple").is_some());
            click(&mut h, "Fill");
            assert_eq!((kind(&h, one), kind(&h, line)), (Some(Kind::Fill), Some(Kind::Run)));
            assert!(tile(&h, "Multiple").is_some(), "they're two types still");
        }
        click(&mut h, "Run");
        assert_eq!((kind(&h, one), kind(&h, line)), (Some(Kind::Run), Some(Kind::Run)));
        assert!(tile(&h, "Multiple").is_none());
    }
}

/// Objects of one stitch type: a setting they share shows its value,
/// and one they don't, a question mark, whatever's under More. Setting
/// that sets all of them, to what the first one has too. Their Sewing
/// shows once one of them has any set, or under More.
#[test]
fn settings_that_differ_are_question_marks_until_theyre_set() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="60mm" viewBox="0 0 100 60">
            <rect id="a_fill_angle=10" x="5" y="5" width="15" height="15" fill="#c00000"/>
            <rect id="b_fill_angle=20_pull=0.5" x="25" y="5" width="15" height="15" fill="#c00000"/>
            <rect id="c_contour" x="45" y="5" width="15" height="15" fill="#0000c0"/>
            <rect id="d_contour" x="65" y="5" width="15" height="15" fill="#0000c0"/>
            <rect id="e_satin" x="5" y="30" width="30" height="3" fill="#00a000"/>
            <rect id="f_satin" x="5" y="40" width="30" height="3" fill="#00a000"/>
        </svg>"##;
    for (compact, narrower) in [(true, false), (false, false), (false, true)] {
        let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
        let mut h = compact_harness(PanelId::Stitch, doc);
        h.state_mut().prefs.compact = compact;
        h.run_steps(60);
        if narrower {
            let edge = Pos2::new(h.state().ws.canvas_rect.max.x, 400.0);
            h.hover_at(edge);
            h.run_steps(2);
            h.drag_at(edge);
            h.run_steps(2);
            h.hover_at(edge + Vec2::new(150.0, 0.0));
            h.run_steps(4);
            h.drop_at(edge + Vec2::new(150.0, 0.0));
            h.run_steps(20);
        }
        let wide = 968.0 - h.state().ws.canvas_rect.max.x;
        let what = format!("compact {compact}, {wide} wide");
        let at = |h: &Harness<'_, Studio>, name: &str| {
            h.state().ed.names.iter().position(|n| n == name).unwrap_or_else(|| {
                panic!("no {name} in {:?}", h.state().ed.names)
            })
        };
        let param = |h: &Harness<'_, Studio>, i: usize| h.state().ed.doc.shapes[i].params.clone();
        // How many question marks the panel has (as text).
        let marks = |h: &Harness<'_, Studio>| {
            let dock = h.state().ws.canvas_rect.max.x;
            h.query_all(egui_kittest::kittest::By::new())
                .filter(|n| n.accesskit_node().value().is_some_and(|v| v == theme::MIXED))
                .filter(|n| n.rect().left() > dock)
                .count()
        };
        let shown = |h: &Harness<'_, Studio>, label: &str| {
            let dock = h.state().ws.canvas_rect.max.x;
            h.query_all_by_role(Role::Label)
                .filter(|n| n.rect().left() > dock)
                .any(|n| n.accesskit_node().value().is_some_and(|v| v == label))
        };
        let press = |h: &mut Harness<'_, Studio>, c: Pos2| {
            h.hover_at(c);
            h.run_steps(2);
            h.drag_at(c);
            h.run_steps(1);
            h.drop_at(c);
            h.run_steps(6);
        };
        let (a, b) = (at(&h, "a"), at(&h, "b"));
        h.state_mut().set_selection(&[a, b]);
        h.run_steps(10);
        let undo = h.state().ed.undo.len();
        // The angle, and the pull that's under More.
        assert!(marks(&h) >= 2, "{what}: {} marks", marks(&h));
        assert!(shown(&h, "Pull comp."), "{what}");
        // (Nothing of their Sewing's set: under More, where there is one.)
        assert_eq!(shown(&h, "Sewing"), !compact, "{what}");
        assert_eq!(h.state().ed.undo.len(), undo, "showing them changes nothing");

        // Contours: the option that's the first one's already.
        let (c, d) = (at(&h, "c"), at(&h, "d"));
        h.state_mut().ed.doc.shapes[d].params.spiral = Some(true);
        let doc = h.state().ed.doc.clone();
        h.state_mut().ed.stable = doc;
        h.state_mut().set_selection(&[c, d]);
        h.run_steps(10);
        let undo = h.state().ed.undo.len();
        let dock = h.state().ws.canvas_rect.max.x;
        let rings = h
            .query_all_by_label("Rings")
            .map(|n| n.rect())
            .find(|r| r.left() > dock)
            .unwrap_or_else(|| panic!("{what}: no Rings"));
        press(&mut h, rings.center());
        assert_eq!(param(&h, d).spiral, None, "{what}: rings, as the first is");
        assert_eq!(h.state().ed.undo.len(), undo + 1, "{what}");

        // Satins: a checkbox, checked for all whichever had it.
        let (e, f) = (at(&h, "e"), at(&h, "f"));
        for first_on in [true, false] {
            h.state_mut().ed.doc.shapes[e].params.short_stitches = Some(first_on);
            h.state_mut().ed.doc.shapes[f].params.short_stitches = Some(!first_on);
            let doc = h.state().ed.doc.clone();
        h.state_mut().ed.stable = doc;
            h.state_mut().set_selection(&[e, f]);
            h.run_steps(10);
            let undo = h.state().ed.undo.len();
            if h.query_by_role_and_label(Role::CheckBox, "Short stitches").is_none() {
                toggle_satin_details(&mut h, "Stitch");
            }
            let node = h.get_by_role_and_label(Role::CheckBox, "Short stitches");
            node.scroll_to_me();
            h.run_steps(10);
            let r = h.get_by_role_and_label(Role::CheckBox, "Short stitches").rect();
            press(&mut h, r.center());
            for i in [e, f] {
                assert!(param(&h, i).short_stitches_on(), "{what}: {first_on}");
            }
            assert_eq!(h.state().ed.undo.len(), undo + 1, "{what}");
        }

        // One object: its Sewing rows are there.
        h.state_mut().ed.doc.shapes[a].params.trim = Some(true);
        h.state_mut().set_selection(&[a]);
        h.run_steps(10);
        assert!(shown(&h, "Sewing"), "{what}");
        assert_eq!(marks(&h), 0, "{what}: one is never mixed");
        h.state_mut().set_selection(&[a, b]);
        h.run_steps(10);
        assert!(shown(&h, "Sewing"), "{what}: for several too");
    }
}

/// A Spacing row (0.1 to 1 mm, 0.4 by default), and where on its bar a
/// value is.
fn spacing_row(value: Option<f64>) -> egui_kittest::Harness<'static, Option<f64>> {
    let mut h = egui_kittest::Harness::builder()
        .with_size(Vec2::new(320.0, 100.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(
            |ui, v: &mut Option<f64>| {
                theme::form(ui, "default-test", |f| {
                    value_row(f, "Spacing", v, 0.4, 0.1..=1.0, " mm", 0.01, "");
                });
            },
            value,
        );
    h.run_steps(3);
    h
}

/// What's empty of a slider's bar has an edge in a light theme, from its
/// handle on, and none in a dark one.
#[test]
fn an_empty_bar_has_an_edge_in_a_light_theme() {
    // (Where the edge shows, along the bar.)
    let edge = |mode: egui::Theme, value: f64, mixed: bool| {
        let mut bar = egui::Rect::NOTHING;
        let mut h = egui_kittest::Harness::new_ui(|ui| {
            theme::apply_palettes(ui.ctx(), theme::LIGHT, theme::DARK);
            ui.ctx().set_theme(mode);
            let r = theme::slider_of(ui, &mut { value }, mixed, 0.0..=10.0, 1.0);
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, "Bar"));
            bar = r.rect;
        });
        h.run_steps(3);
        let color = theme::rail_edge_color(if mode == egui::Theme::Dark { &theme::DARK } else { &theme::LIGHT });
        let seen: Vec<_> = h.output().shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.stroke.color == color && r.fill == egui::Color32::TRANSPARENT => {
                Some(r.rect.intersect(s.clip_rect).x_range())
            }
            _ => None,
        }).collect();
        drop(h);
        assert!(seen.len() <= 1, "{seen:?}");
        seen.first().map(|x| ((x.min - bar.left()) / bar.width(), (x.max - bar.left()) / bar.width()))
    };
    let (from, to) = edge(egui::Theme::Light, 5.0, false).expect("an edge");
    assert!((0.5..0.6).contains(&from) && (to - 1.0).abs() < 0.01, "{from} to {to}");
    let (from, _) = edge(egui::Theme::Light, 0.0, false).expect("an edge");
    assert!((0.0..0.2).contains(&from), "{from}");
    assert_eq!(edge(egui::Theme::Light, 5.0, true).map(|(from, _)| from), Some(0.0), "all of it, with no handle");
    assert_eq!(edge(egui::Theme::Light, 10.0, false), None, "nothing's empty");
    assert_eq!(edge(egui::Theme::Dark, 5.0, false), None);
}

/// A slider dragged to its default is caught there, and unset once it's
/// let go, not while it's dragged past; a little further off it isn't.
#[test]
fn a_slider_is_caught_at_its_default_and_unset() {
    let mut h = spacing_row(Some(0.7));
    let home = on_bar(&h, "Spacing", 1.0 / 3.0);
    let from = on_bar(&h, "Spacing", 2.0 / 3.0);
    h.hover_at(from);
    h.run_steps(1);
    h.drag_at(from);
    h.run_steps(1);
    for off in [2.0, 0.0, -2.0] {
        h.hover_at(home + Vec2::new(off, 0.0));
        h.run_steps(1);
        assert_eq!(*h.state(), Some(0.4), "caught {off} off, and still its own while held");
    }
    h.hover_at(home - Vec2::new(8.0, 0.0));
    h.run_steps(1);
    assert!(h.state().unwrap() < 0.36, "past it: {:?}", h.state());
    h.hover_at(home + Vec2::new(5.0, 0.0));
    h.run_steps(1);
    assert!(h.state().unwrap() > 0.42, "near it isn't on it: {:?}", h.state());
    h.hover_at(home + Vec2::new(1.0, 0.0));
    h.run_steps(1);
    h.drop_at(home + Vec2::new(1.0, 0.0));
    h.run_steps(2);
    assert_eq!(*h.state(), None, "let go there");
}

/// Beside the default is still to be had: typed, or with the arrow
/// keys; and a value there stays when the mouse is down elsewhere.
#[test]
fn a_value_beside_the_default_isnt_caught_unless_its_dragged() {
    let mut h = spacing_row(Some(0.41));
    h.hover_at(Pos2::new(300.0, 90.0));
    h.drag_at(Pos2::new(300.0, 90.0));
    h.run_steps(2);
    h.drop_at(Pos2::new(300.0, 90.0));
    h.run_steps(2);
    assert_eq!(*h.state(), Some(0.41));
    use egui_kittest::kittest::Queryable;
    h.get_by_role(egui::accesskit::Role::Slider).focus();
    h.run_steps(2);
    h.key_press(egui::Key::ArrowRight);
    h.run_steps(2);
    assert!((h.state().unwrap() - 0.42).abs() < 1e-9, "{:?}", h.state());
}

#[test]
fn a_default_reads_as_its_field_does() {
    assert_eq!(theme::length_said(0.25, 0.01), "0.25 mm");
    assert_eq!(theme::length_said(0.4, 0.1), "0.4 mm");
}

#[test]
fn a_double_click_puts_a_slider_back_to_its_default() {
    let mut h = spacing_row(Some(0.7));
    let at = on_bar(&h, "Spacing", 0.8);
    h.hover_at(at);
    h.run_steps(1);
    for pressed in [true, false, true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        });
    }
    h.run_steps(3);
    assert_eq!(*h.state(), None);
    // One click only sets it.
    let mut h = spacing_row(Some(0.7));
    h.hover_at(at);
    h.run_steps(1);
    h.drag_at(at);
    h.run_steps(1);
    h.drop_at(at);
    h.run_steps(3);
    assert!((h.state().unwrap() - 0.82).abs() < 0.02, "{:?}", h.state());
}

/// In the panel: all that's selected goes back, a fill's line turns
/// with its angle, and it's undone.
#[test]
fn letting_go_at_the_default_resets_all_thats_selected() {
    let mut h = compact_harness(PanelId::Stitch, three_squares());
    h.state_mut().prefs.compact = false;
    for (i, s) in [0.6, 0.7, 0.7].into_iter().enumerate() {
        h.state_mut().ed.doc.shapes[i].params.spacing = Some(s);
        h.state_mut().ed.doc.shapes[i].params.angle = Some(50.0);
    }
    h.state_mut().set_selection(&[0, 1]);
    h.run_steps(10);
    let undo = h.state().ed.undo.len();
    let usual = h.state().ed.doc.settings.fabric().fill_spacing;
    for (name, t) in [("Spacing", (usual - 0.15) / (0.8 - 0.15)), ("Angle", 0.5)] {
        let home = on_bar(&h, name, t);
        drag(&mut h, home + Vec2::new(30.0, 0.0), home);
        h.run_steps(10);
    }
    let s = h.state();
    let is = |i: usize| (s.ed.doc.shapes[i].params.spacing, s.ed.doc.shapes[i].params.angle);
    assert_eq!((is(0), is(1)), ((None, None), (None, None)));
    assert_eq!(is(2), (Some(0.7), Some(50.0)), "not selected");
    assert_eq!(s.ed.undo.len(), undo + 2, "a step each");
}

/// A number typed for a mixed setting is for all of them, the first
/// one's own number too; left as it was, it's for none.
#[test]
fn a_mixed_number_is_typed_for_all() {
    for width in [320.0, 200.0] {
        let set = std::rc::Rc::new(std::cell::Cell::new(false));
        let seen = set.clone();
        let mut h = egui_kittest::Harness::builder()
            .with_size(Vec2::new(width, 100.0))
            .build_ui_state(
                move |ui, v: &mut f64| {
                    let label = ui.label("Number").id;
                    let (r, it) = theme::number_of(ui, v, true, " mm", |d| d.range(0.0..=9.0));
                    r.labelled_by(label);
                    seen.set(seen.get() || it);
                },
                4.0,
            );
        use egui_kittest::kittest::Queryable;
        for (typed, want) in [(None, None), (Some("4"), Some(4.0)), (Some("2.5"), Some(2.5))] {
            set.set(false);
            let c = h.get_by_role(egui::accesskit::Role::SpinButton).rect().center();
            h.hover_at(c);
            h.run_steps(2);
            h.drag_at(c);
            h.run_steps(1);
            h.drop_at(c);
            h.run_steps(3);
            if let Some(t) = typed {
                h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
                h.event(egui::Event::Text(t.into()));
                h.run_steps(2);
            }
            h.key_press(egui::Key::Enter);
            h.run_steps(4);
            assert_eq!(set.get().then_some(*h.state()), want, "{typed:?}");
        }
    }
}

/// A slider let go at its default unsets the value. In a group that
/// has settings the default is said outright instead: unset, the
/// object would take the group's value when the file is opened again.
#[test]
fn a_slider_reset_in_a_group_stays_reset_on_reopening() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <g id="L01-ground_fill_a=-45_s=0.6">
                <rect id="one_fill_a=-45_s=0.6" x="5" y="5" width="15" height="15" fill="#c00000"/>
            </g>
            <rect id="two" x="25" y="5" width="15" height="15" fill="#00a000"/>
        </svg>"##;
    let read = |xml: &str| zigzag::document::Document::from_svg(xml, "t", None).unwrap();
    let mut h = compact_harness(PanelId::Stitch, read(svg));
    h.state_mut().prefs.compact = false;
    h.state_mut().set_selection(&[0]);
    h.run_steps(10);
    let f = h.state().ed.doc.settings.fabric();
    let usual = f.fill_spacing;
    for (name, t) in [("Spacing", (usual - 0.15) / (0.8 - 0.15)), ("Angle", 0.5)] {
        let home = on_bar(&h, name, t);
        drag(&mut h, home + Vec2::new(30.0, 0.0), home);
        h.run_steps(10);
    }
    let p = h.state().ed.doc.shapes[0].params.clone();
    let shown = (p.fill_angle(), p.fill_spacing(&f));
    assert_eq!(shown, (0.0, usual), "both back at their defaults");
    let xml = h.state().ed.doc.to_svg().unwrap();
    let again = read(&xml);
    let q = &again.shapes[0].params;
    assert_eq!((q.fill_angle(), q.fill_spacing(&f)), shown, "reopened as it was saved");
}

/// Two squares of `kind` on `fabric`, in a group that has a stitch setting
/// of its own or not, with every row of the Stitch panel there.
fn two_on(fabric: &str, kind: Kind, grouped: bool) -> Harness<'static, Studio> {
    let group = if grouped { "petals_fill_angle_x3D_30" } else { "petals" };
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <g id="{group}">
                <rect id="one" x="5" y="5" width="15" height="15" fill="#c00000"/>
                <rect id="two" x="25" y="5" width="15" height="15" fill="#c00000"/>
            </g>
        </svg>"##
    );
    let mut doc = zigzag::document::Document::from_svg(&svg, "t", None).unwrap();
    doc.settings.fabric = fabric.into();
    for s in &mut doc.shapes {
        s.params.kind = Some(kind);
    }
    let mut h = compact_harness(PanelId::Stitch, doc);
    h.state_mut().prefs.compact = false;
    h.state_mut().prefs.set_fold("more-stitch", true);
    h.run_steps(5);
    h
}

/// How both are sewn, and how many steps there are to undo.
fn both_sewn(h: &Harness<'_, Studio>) -> ([zigzag::params::Params; 2], usize) {
    let of = [0, 1].map(|i| h.state().ed.doc.shapes[i].params.clone());
    (of, h.state().ed.undo.len())
}

/// Only selecting objects of a group that has settings sets nothing, on any
/// fabric: a slider on its default can come back from its steps a hair off
/// it (0.35 as 0.35000000000000003), which nobody set. Nor does it take the
/// value one of them has of its own.
#[test]
fn selecting_an_object_in_a_group_with_settings_changes_nothing() {
    for fabric in &zigzag::params::FABRICS {
        for kind in [Kind::Fill, Kind::Satin, Kind::Contour, Kind::Run, Kind::Applique, Kind::Meander, Kind::Tartan] {
            let mut h = two_on(fabric.id, kind, true);
            for own in [[None, None], [None, Some(0.6)]] {
                for (i, spacing) in own.into_iter().enumerate() {
                    h.state_mut().ed.doc.shapes[i].params.spacing = spacing;
                    // (As the design was opened: not an edit to undo.)
                    h.state_mut().ed.stable.shapes[i].params.spacing = spacing;
                }
                let was = both_sewn(&h);
                for picked in [&[0][..], &[1], &[0, 1], &[1, 0]] {
                    h.state_mut().set_selection(picked);
                    h.run_steps(10);
                    let sliders = h.query_all_by_role(egui::accesskit::Role::Slider).count();
                    assert!(sliders > 0, "{kind:?}: its rows are there");
                    assert_eq!(both_sewn(&h), was, "{} {kind:?} {own:?} {picked:?}", fabric.id);
                }
                h.state_mut().set_selection(&[]);
                h.run_steps(5);
            }
        }
    }
}

/// Put back to its default, by a double-click or dragged there, a setting is
/// unset, or in a group that has settings the default is said outright: of
/// one, or of several that differ, the first with a value of its own or not.
#[test]
fn a_setting_put_back_says_its_default_only_in_a_group_with_settings() {
    for (fabric, kind) in [("thin-cap", Kind::Fill), ("leather", Kind::Fill), ("leather", Kind::Contour)] {
        let f = zigzag::params::Fabric::by_id(fabric).unwrap();
        let (usual, t) = if kind == Kind::Contour {
            // (Its small spacings are spread out along the bar.)
            (0.45, (0.45_f64 / 0.25).ln() / (20.0_f64 / 0.25).ln())
        } else {
            (f.fill_spacing, (f.fill_spacing - 0.15) / (0.8 - 0.15))
        };
        for grouped in [true, false] {
            for (picked, own) in [
                (&[0][..], [Some(0.7), Some(0.75)]),
                (&[0, 1], [Some(0.7), Some(0.75)]),
                (&[0, 1], [None, Some(0.75)]),
                (&[0, 1], [Some(0.7), None]),
            ] {
                for dragged in [false, true] {
                    let what = format!("{fabric} {kind:?} grouped={grouped} {picked:?} {own:?} dragged={dragged}");
                    let mut h = two_on(fabric, kind, grouped);
                    for (i, spacing) in own.into_iter().enumerate() {
                        h.state_mut().ed.doc.shapes[i].params.spacing = spacing;
                        h.state_mut().ed.stable.shapes[i].params.spacing = spacing;
                    }
                    h.state_mut().set_selection(picked);
                    h.run_steps(10);
                    let was = both_sewn(&h);
                    let home = on_bar(&h, "Spacing", t);
                    if dragged {
                        drag(&mut h, home + Vec2::new(30.0, 0.0), home);
                    } else {
                        crate::app::tests::double_click(&mut h, home + Vec2::new(30.0, 0.0));
                    }
                    h.run_steps(10);
                    let (now, undo) = both_sewn(&h);
                    for i in [0, 1] {
                        let spacing = now[i].spacing;
                        if !picked.contains(&i) {
                            assert_eq!(spacing, own[i], "{what}: not selected");
                        } else if grouped {
                            assert!(spacing.is_some_and(|s| (s - usual).abs() < 1e-9), "{what}: {spacing:?}");
                        } else {
                            assert_eq!(spacing, None, "{what}");
                        }
                    }
                    // (A double-click on several that differ can be two: their
                    // slider's handle is narrower till its first click, and
                    // the second comes out a hair off that.)
                    let most = if picked.len() > 1 && !dragged { 2 } else { 1 };
                    let steps = undo - was.1;
                    assert!((1..=most).contains(&steps), "{what}: {steps} steps");
                    for _ in 0..steps {
                        h.state_mut().run_action(crate::commands::Action::Undo);
                        h.run_steps(10);
                    }
                    assert_eq!(both_sewn(&h), was, "{what}: undone, and still selected");
                }
            }
        }
    }
}

/// A double-click on a slider is one change to undo, back to what it was.
#[test]
fn a_double_click_reset_is_one_undo_step() {
    let mut h = compact_harness(PanelId::Stitch, three_squares());
    h.state_mut().prefs.compact = false;
    h.state_mut().ed.doc.shapes[0].params.angle = Some(50.0);
    // (As the design was opened: not an edit to undo.)
    h.state_mut().ed.stable.shapes[0].params.angle = Some(50.0);
    h.state_mut().set_selection(&[0]);
    h.run_steps(10);
    let undo = h.state().ed.undo.len();
    // (Away from the handle, as a person aiming at the bar would.)
    let at = on_bar(&h, "Angle", 0.2);
    h.hover_at(at);
    h.run_steps(2);
    for pressed in [true, false, true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        });
        h.run_steps(1);
    }
    h.run_steps(10);
    assert_eq!(h.state().ed.doc.shapes[0].params.angle, None);
    let steps = h.state().ed.undo.len() - undo;
    h.state_mut().run_action(crate::commands::Action::Undo);
    h.run_steps(5);
    let back = h.state().ed.doc.shapes[0].params.angle;
    assert_eq!((steps, back), (1, Some(50.0)));
}

/// A slider that can't be set isn't reset by a double-click either.
#[test]
fn a_disabled_slider_isnt_reset_by_a_double_click() {
    let mut h = egui_kittest::Harness::builder()
        .with_size(Vec2::new(320.0, 100.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(
            |ui, v: &mut Option<f64>| {
                ui.add_enabled_ui(false, |ui| {
                    theme::form(ui, "default-test", |f| {
                        value_row(f, "Spacing", v, 0.4, 0.1..=1.0, " mm", 0.01, "");
                    });
                });
            },
            Some(0.7),
        );
    h.run_steps(3);
    let at = on_bar(&h, "Spacing", 0.8);
    h.hover_at(at);
    h.run_steps(1);
    for pressed in [true, false, true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        });
    }
    h.run_steps(3);
    assert_eq!(*h.state(), Some(0.7));
}

/// The Stitch or Transform panel, everything under its "…"s shown.
fn opened(panel: PanelId, doc: Document, sel: &[usize]) -> Harness<'static, Studio> {
    use egui::accesskit::Role;
    use egui_kittest::kittest::NodeT;
    let mut h = compact_harness(panel, doc);
    h.state_mut().prefs.compact = false;
    h.state_mut().prefs.set_fold("more-stitch", true);
    h.state_mut().set_selection(sel);
    h.run_steps(8);
    for _ in 0..12 {
        let closed = h.query_all_by_role(Role::Button).find(|n| {
            let a = n.accesskit_node();
            a.supports_expand_collapse() && a.data().is_expanded() == Some(false) && n.rect().left() > 640.0
        });
        let Some(at) = closed.map(|n| n.rect().center()) else { break };
        press_at(&mut h, at);
    }
    h
}

fn two_squares() -> Document {
    Document::from_svg(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="60mm" viewBox="0 0 100 60">
            <rect id="one" x="5" y="5" width="15" height="15" fill="#c00000"/>
            <rect id="two" x="35" y="5" width="15" height="15" fill="#c00000"/>
        </svg>"##,
        "t",
        None,
    )
    .unwrap()
}

/// A number field clicked and left, nothing typed in it, changes nothing:
/// what it says is rounded, in inches most of all.
#[test]
fn a_field_left_as_it_was_changes_nothing() {
    use crate::units::Unit;
    use egui::accesskit::Role;
    for (panel, around, unit) in [
        (PanelId::Stitch, false, Unit::In),
        (PanelId::Stitch, true, Unit::Mm),
        (PanelId::Transform, false, Unit::In),
    ] {
        let mut doc = two_squares();
        let i = if around { doc.add_shape_around(&[0, 1], 22.6, None, None).unwrap() } else { 0 };
        let mut h = opened(panel, doc, &[i]);
        h.state_mut().set_units(unit);
        h.run_steps(20);
        let all = |h: &Harness<'_, Studio>| {
            let ed = &h.state().ed;
            format!("{} {} {:?}", ed.undo.len(), ed.doc.xml, ed.doc.shapes.iter().map(|s| &s.params).collect::<Vec<_>>())
        };
        let was = all(&h);
        let mut left = 0;
        for k in 0..h.query_all_by_role(Role::SpinButton).count() {
            let Some(at) = h.query_all_by_role(Role::SpinButton).nth(k).map(|n| n.rect().center()) else { continue };
            if at.y > 880.0 || at.x < 640.0 {
                continue;
            }
            press_at(&mut h, at);
            h.key_press(egui::Key::Tab);
            h.run_steps(12);
            left += 1;
            assert_eq!(all(&h), was, "{panel:?} in {unit:?}, field {k}");
        }
        assert!(left > 2, "{panel:?}: only {left} fields");
        crate::units::set_current(Unit::Mm);
    }
}

/// Corners set for two contour fills is set for both.
#[test]
fn corners_go_to_every_contour_selected() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::NodeT;
    let mut doc = two_squares();
    for s in &mut doc.shapes {
        s.params.kind = Some(Kind::Contour);
    }
    let mut h = opened(PanelId::Stitch, doc, &[0, 1]);
    let round = |n: &egui_kittest::Node<'_>| n.accesskit_node().label().is_some_and(|l| l == "Round");
    let at = h.query_all_by_role(Role::Tab).find(round).unwrap().rect().center();
    press_at(&mut h, at);
    let bends: Vec<_> = h.state().ed.doc.shapes.iter().map(|s| s.params.bends).collect();
    assert_eq!(bends, [Some(zigzag::stitch::contour::Bends::Round); 2]);
}

/// A satin outline taken off a shape with a hole is two lines, and stays
/// two when it's reset; which way it's been flipped stays too.
#[test]
fn reset_keeps_what_an_outlines_lines_are() {
    let mut doc = Document::from_svg(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="60mm" viewBox="0 0 60 60">
            <path id="ring" fill-rule="evenodd" d="M10 10H50V50H10ZM16 16V44H44V16Z" fill="#c00000" stroke="#0000c0" stroke-width="2"/>
        </svg>"##,
        "t",
        None,
    )
    .unwrap();
    let line = doc.shapes.iter().position(|s| s.outline).unwrap();
    doc.shapes[line].params.kind = Some(Kind::Satin);
    let i = doc.detach_outlines(&[line]).unwrap()[0];
    let shape = &mut doc.shapes[i];
    assert!(shape.params.centerlines == Some(true) && !shape.can_pair_rails());
    shape.params.prong_mirror = Some(true);
    shape.params.spacing = Some(0.7);
    crate::app::reset_settings(shape);
    assert_eq!((shape.params.centerlines, shape.params.prong_mirror, shape.params.spacing), (Some(true), Some(true), None));
    assert!(!shape.can_pair_rails(), "still two lines, not a column between them");
}
