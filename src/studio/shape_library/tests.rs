use super::*;
use zigzag::svg::Geometry;
use crate::commands::Action;
use crate::dock::PanelId;
use eframe::egui::{self, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

fn doc() -> Document {
    Document::from_svg(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">
        <path id="Pond" fill="#2060a0" fill-rule="evenodd" d="M10 10H40V40H10Z M20 20H30V30H20Z"/>
        <path id="Curl" fill="none" stroke="#a02020" d="M50 50C60 40 70 60 80 50"/>
        <circle id="Ball" cx="70" cy="20" r="10" fill="#a02020"/></svg>"##,
        "Shapes",
        None,
    )
    .unwrap()
}

/// The app with the Library panel alone in its dock.
fn harness(compact: bool) -> Harness<'static, Studio> {
    let mut s = Studio::with_file(None, None);
    s.prefs.compact = compact;
    for p in crate::dock::ALL {
        s.dock.hidden[p.index()] = p != PanelId::Library;
        s.dock.tab_of[p.index()] = None;
    }
    let mut h = Harness::builder()
        .with_size(Vec2::new(1000.0, 800.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
    h.state_mut().set_document(doc());
    h.run_steps(10);
    h
}

fn starter(name: &str) -> Key {
    Key::Starter(STARTERS.iter().position(|s| s.name == name).unwrap())
}

/// The area a path fills, by the nonzero rule, in square mm.
fn area(path: &BezPath) -> f64 {
    let item = Item::new(1, "x", "", path.clone()).unwrap();
    item.drawn()
        .triangles
        .chunks(3)
        .map(|t| ((t[1].x - t[0].x) * (t[2].y - t[0].y) - (t[2].x - t[0].x) * (t[1].y - t[0].y)).abs())
        .sum::<f64>()
        / 200.0
}

#[test]
fn every_starter_is_one_shape_that_can_be_a_pattern() {
    let shapes: Vec<&Item> = STARTERS.iter().filter(|s| s.id == 0).collect();
    assert_eq!(shapes.len(), 69);
    let l = ShapeLibrary::default();
    let mut d = doc();
    let n = d.shapes.len();
    for (k, &s) in shapes.iter().enumerate() {
        assert!(s.fills() && s.path.len() == 1, "{}", s.name);
        assert_eq!(shapes.iter().filter(|t| t.name == s.name).count(), 1, "{}", s.name);
        let p = l.as_pattern(Key::Starter(k)).unwrap_or_else(|| panic!("{}", s.name));
        assert!(p.valid());
        let (_, (w, h)) = zigzag::document::patterns::bounds(&p.lines);
        assert!((w.max(h) - PATTERN_MM).abs() < 0.1, "{} {w}×{h}", s.name);
        // (It can be an object's name; "cross" is a stitch setting's.)
        if s.name == "Cross" {
            continue;
        }
        let i = d.add_drawing_path(&s.path, [0; 3], Kind::Fill).unwrap();
        d.rename(i, &s.name).unwrap_or_else(|e| panic!("{}: {e}", s.name));
    }
    assert_eq!(d.shapes.len(), n + shapes.len() - 1);
}

/// The Pattern menu's patterns are in the library too, as they are: lines,
/// at their own size.
#[test]
fn the_built_in_patterns_are_in_the_library() {
    let l = ShapeLibrary::default();
    let patterns = &zigzag::document::patterns::STARTERS;
    let mut d = doc();
    for p in patterns.iter() {
        let key = l.list(Some(&p.folder), "").into_iter().find(|&k| l.pattern_id(k) == Some(p.id));
        let item = l.get(key.unwrap_or_else(|| panic!("{}", p.name))).unwrap();
        let (_, (w, h)) = zigzag::document::patterns::bounds(&p.lines);
        let b = item.drawn().bounds;
        assert!((b.width() - w * 10.0).abs() < 0.1 && (b.height() - h * 10.0).abs() < 0.1, "{}", p.name);
        d.add_drawing_line(&item.path, [0; 3], Kind::Run, 2.0).unwrap();
    }
    assert_eq!(l.list(None, "").len(), 69 + patterns.len());
}

/// Two points almost on top of each other are a kink that satin piles up
/// at, most of all where an outline closes.
#[test]
fn no_shape_has_two_points_in_one_place() {
    for s in STARTERS.iter().filter(|s| s.id == 0) {
        let a = &s.path[0].anchors;
        for (k, p) in a.iter().enumerate() {
            let gap = (a[(k + 1) % a.len()].p - p.p).len();
            assert!(gap > STARTER_SCALE, "{} has a gap of {gap} at {:?}", s.name, p.p);
        }
    }
}

/// All at one scale, a piece's body (a square between its tabs) is the
/// same size in each.
#[test]
fn puzzle_pieces_are_all_at_one_scale() {
    let side = 160.0 * STARTER_SCALE;
    let tab = STARTERS.iter().find(|s| s.name == "Corner 1").unwrap();
    let reach = bezier::bounds(&tab.path).width().max(bezier::bounds(&tab.path).height()) - side;
    assert!(reach > 0.0);
    let pieces: Vec<_> = STARTERS.iter().filter(|s| s.folder == "Puzzle").collect();
    assert_eq!(pieces.len(), 15);
    for s in pieces {
        let b = bezier::bounds(&s.path);
        for v in [b.width(), b.height()] {
            let tabs = (v - side) / reach;
            assert!((tabs - tabs.round()).abs() < 0.02 && tabs < 2.1, "{} {v}", s.name);
        }
    }
}

#[test]
fn a_drawing_keeps_its_curves_and_holes_and_nothing_else() {
    let d = doc();
    let pond = outline_of(&d, &[0]);
    assert_eq!(pond.len(), 2);
    assert!((area(&pond) - 800.0).abs() < 0.5, "its hole stays: {}", area(&pond));
    let ball = outline_of(&d, &[2]);
    assert!(ball[0].anchors.len() <= 8, "curves, not points: {}", ball[0].anchors.len());
    // Together, neither cuts into the other; an open line makes it lines.
    let both = area(&outline_of(&d, &[0, 2]));
    assert!((both - 800.0 - area(&ball)).abs() < 0.5, "{both}");
    let all = Item::new(1, "x", "", outline_of(&d, &[0, 1, 2])).unwrap();
    assert!(!all.fills() && !all.path[0].closed);
}

#[test]
fn the_library_is_kept_and_a_file_that_cant_be_read_isnt_written_over() {
    let dir = std::env::temp_dir().join(format!("zigzag-shapes-{}", std::process::id()));
    let file = dir.join("shapes.json");
    let _ = std::fs::remove_dir_all(&dir);
    let mut a = ShapeLibrary::load_from(Some(file.clone()));
    let mut b = ShapeLibrary::load_from(Some(file.clone()));
    let path = outline_of(&doc(), &[0]);
    let Key::Mine(id) = a.add("Pond", "", path.clone()).unwrap() else { panic!() };
    // Another window's is kept, and has a name of its own.
    let second = b.add("Pond", "Baby", path.clone()).unwrap();
    assert_eq!(b.name(second), "Pond 2");
    a.set_outline(true).unwrap();
    a.rename(id, "  Lake ").unwrap();
    a.move_to(id, folder_typed("Animals")).unwrap();
    let c = ShapeLibrary::load_from(Some(file.clone()));
    assert!(c.outline);
    assert_eq!(c.mine.iter().map(|s| (&*s.name, &*s.folder)).collect::<Vec<_>>(), [("Pond 2", "Baby"), ("Lake", "Animals")]);
    assert!((area(&c.mine[1].path) - 800.0).abs() < 0.5);
    assert_eq!(c.folders()[..2], ["Baby", "Symbols"]);
    a.delete(id).unwrap();
    assert_eq!(a.mine.len(), 1);

    std::fs::write(&file, "{ not json").unwrap();
    let mut broken = ShapeLibrary::load_from(Some(file.clone()));
    assert!(broken.unread.is_some());
    assert!(broken.add("Pond", "", path).is_err());
    assert!(broken.mine.is_empty());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ not json");
    // Numbers that aren't sane don't come in.
    std::fs::write(&file, r#"{"shapes":[{"id":1,"name":"x","folder":"","d":"M0 0L1e30 0L5 5Z"},{"id":2,"name":"y","folder":"","d":""}]}"#).unwrap();
    assert!(ShapeLibrary::load_from(Some(file)).mine.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn search_finds_names_and_folders() {
    let l = ShapeLibrary::default();
    let names = |q| l.list(None, q).into_iter().map(|k| l.name(k).to_owned()).collect::<Vec<_>>();
    assert_eq!(names("TREE"), ["Tree", "Pine Tree", "Palm Tree"]);
    assert_eq!(names("puzzle corner").len(), 3);
    assert!(names("zzz").is_empty());
    assert_eq!(l.list(Some("Animals"), "").len(), 6);
}

#[test]
fn a_shape_dragged_onto_the_canvas_lands_at_the_pointer() {
    let mut h = harness(false);
    let n = h.state().ed.doc.shapes.len();
    let from = h.get_by_label("Heart").rect().center();
    let to = h.state().ws.canvas_rect.center() + Vec2::new(60.0, 40.0);
    let drag = |h: &mut Harness<'_, Studio>, to: egui::Pos2| {
        h.drag_at(from);
        h.run_steps(2);
        for k in 1..=5 {
            h.hover_at(from + (to - from) * (k as f32 / 5.0));
            h.run_steps(1);
        }
        h.drop_at(to);
        h.run_steps(3);
    };
    drag(&mut h, to);
    let s = h.state();
    assert_eq!(s.ed.doc.shapes.len(), n + 1);
    let i = s.sel_index().expect("it's selected");
    let shape = &s.ed.doc.shapes[i];
    assert_eq!(s.ed.names[i], "Heart");
    assert_eq!(shape.params.kind.unwrap_or(Kind::Fill), Kind::Fill);
    let b = bezier::bounds(&s.ed.doc.edit_path(i).unwrap());
    let want = s.ws.view.to_design(s.ws.canvas_rect, to);
    assert!((b.center() - want).len() < 2.0, "{:?} {want:?}", b.center());
    assert!((b.width() - 350.0).abs() < 1.0, "{}", b.width());
    // One undo step.
    h.state_mut().run_action(Action::Undo);
    h.run_steps(3);
    assert_eq!(h.state().ed.doc.shapes.len(), n);
    // Let go over the panel, nothing's added.
    drag(&mut h, from + Vec2::new(0.0, 150.0));
    assert_eq!(h.state().ed.doc.shapes.len(), n);
}

#[test]
fn outline_places_a_line_that_satin_follows() {
    let mut h = harness(true);
    h.get_by_label("Outline").click();
    h.run_steps(3);
    assert!(h.state().shapes.outline);
    let at = P::new(0.0, 0.0);
    let i = h.state_mut().place_from_library(starter("Star"), at, 1.0, true).unwrap();
    let d = &h.state().ed.doc;
    assert_eq!(d.shapes[i].params.kind, Some(Kind::Run));
    assert!(matches!(d.shapes[i].geometry, Geometry::Stroke { .. }));
    let run = d.plan().stitch_count();
    h.state_mut().set_kind_selected(Kind::Satin);
    let d = &h.state().ed.doc;
    assert_eq!(d.shapes[i].params.kind, Some(Kind::Satin));
    assert!(matches!(d.shapes[i].geometry, Geometry::Stroke { .. }));
    assert!(d.plan().stitch_count() > run);
    // Kept in the library again, it's the same shape: still closed.
    let again = outline_of(d, &[i]);
    assert!(!again.is_empty() && again.iter().all(|sp| sp.closed));
    // One with more than one ring is all lines too.
    let mut path = again.clone();
    path.push(zigzag::bezier::transform(&again, [0.5, 0.0, 0.0, 0.5, 0.0, 0.0]).remove(0));
    let mut d = d.clone();
    let j = d.add_drawing_line(&path, [0; 3], Kind::Satin, 2.0).unwrap();
    let Geometry::Stroke { lines, .. } = &d.shapes[j].geometry else { panic!("a line") };
    assert!(lines.len() == 2 && lines.iter().all(|(_, closed)| *closed));
}

#[test]
fn add_to_library_opens_the_panel_to_name_it() {
    let mut h = harness(false);
    h.state_mut().dock.toggle(PanelId::Library);
    h.state_mut().set_selection(&[2]);
    h.run_steps(3);
    h.state_mut().run_action(Action::AddToLibrary);
    h.run_steps(5);
    assert!(h.state().dock.showing(PanelId::Library));
    assert!(h.query_by_label("Shape name").is_some());
    h.event(egui::Event::Text("Bouncy".into()));
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().shapes.mine[0].name, "Bouncy");
    assert!(h.query_by_label("Bouncy").is_some());

    // Its menu: a folder of its own, and out again.
    h.get_by_label("Bouncy").click_secondary();
    h.run_steps(5);
    h.get_by_label_contains("Move to Folder").click();
    h.run_steps(5);
    h.get_by_label("New Folder…").click();
    h.run_steps(5);
    h.event(egui::Event::Text("Baby".into()));
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().shapes.mine[0].folder, "Baby");
    h.get_by_label("Bouncy").click_secondary();
    h.run_steps(5);
    h.get_by_label("Delete").click();
    h.run_steps(5);
    assert_eq!(h.state().shapes.mine.len(), 1, "asked first");
    h.get_by_label("Delete").click();
    h.run_steps(5);
    assert!(h.state().shapes.mine.is_empty());
    assert_eq!(h.state().ed.doc.shapes.len(), 3, "the design keeps it");
}

#[test]
fn a_library_shape_fills_with_and_is_saved_in_the_design_once() {
    let mut s = Studio::with_file(None, None);
    s.set_document(doc());
    let p = s.shapes.as_pattern(starter("Heart")).unwrap();
    let id = s.ed.doc.save_pattern(p.clone()).unwrap();
    assert_eq!(s.ed.doc.pattern(id).unwrap().folder, "Symbols");
    // A pattern that's made goes in the library, once.
    s.keep_pattern(&p, Vec::new());
    s.keep_pattern(&p, Vec::new());
    assert_eq!(s.shapes.mine.len(), 1);
    assert!(s.shapes.mine[0].fills());
}

#[test]
fn an_agent_places_keeps_and_changes_shapes() {
    let mut s = Studio::with_file(None, None);
    s.set_document(doc());
    let ok = |r: crate::mcp::ToolResult| {
        assert!(!r.is_error, "{:?}", r.content);
    };
    ok(s.run_tool("list_library", &serde_json::json!({ "search": "tree" })));
    ok(s.run_tool("add_from_library", &serde_json::json!({ "shape": "heart", "x_mm": 10, "width_mm": 20 })));
    let b = bezier::bounds(&s.ed.doc.edit_path(3).unwrap());
    assert!((b.width() - 200.0).abs() < 1.0 && (b.center().x - 100.0).abs() < 1.0, "{b:?}");
    for bad in [
        serde_json::json!({ "shape": "nothing" }),
        serde_json::json!({ "shape": "Heart", "width_mm": 1e20 }),
        serde_json::json!({ "shape": "Heart", "width_mm": 0 }),
        serde_json::json!({ "shape": "Heart", "width_mm": -5 }),
    ] {
        assert!(s.run_tool("add_from_library", &bad).is_error, "{bad}");
    }
    ok(s.run_tool("save_to_library", &serde_json::json!({ "objects": ["Ball"], "folder": "Toys" })));
    ok(s.run_tool("edit_library", &serde_json::json!({ "shape": "Ball", "name": "Globe", "folder": "Nature" })));
    assert_eq!((&*s.shapes.mine[0].name, &*s.shapes.mine[0].folder), ("Globe", "Nature"));
    assert!(s.run_tool("edit_library", &serde_json::json!({ "shape": "Heart", "name": "x" })).is_error);
    ok(s.run_tool("edit_library", &serde_json::json!({ "shape": "Globe", "delete": true })));
    assert!(s.shapes.mine.is_empty());
}

/// A fill is filled whether its outline is closed in the file or not.
#[test]
fn a_fill_whose_outline_isnt_closed_is_kept_closed() {
    for (d, points) in [("M10 10H40V40H10V10", 4), ("M10 10H40V40H10", 4), ("M10 40C10 10 40 10 40 40", 2), ("M10 10H40V40H10Z", 4)] {
        let svg = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100"><path id="Leaf" fill="#060" d="{d}"/></svg>"##);
        let mut s = Studio::with_file(None, None);
        s.set_document(Document::from_svg(&svg, "Leaf", None).unwrap());
        let key = s.keep_in_library(&[0], None, "").unwrap();
        let item = s.shapes.get(key).unwrap();
        assert!(item.fills() && item.path[0].anchors.len() == points, "{d}: {:?}", item.path);
        let i = s.place_from_library(key, P::new(0.0, 0.0), 1.0, false).unwrap();
        assert!(matches!(s.ed.doc.shapes[i].geometry, Geometry::Fill { .. }), "{d}");
    }
}

fn parts(body: &str) -> (Document, BezPath) {
    let svg = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">{body}</svg>"##);
    let d = Document::from_svg(&svg, "Parts", None).unwrap();
    let all: Vec<usize> = (0..d.shapes.len()).collect();
    let path = outline_of(&d, &all);
    (d, path)
}

/// Several objects kept as one: what's on top of another shows in it.
#[test]
fn a_face_keeps_its_eyes() {
    let head = r##"<path id="head" fill="#fc8" d="M10 10H40V40H10Z"/>"##;
    let eyes = r##"<path id="l" fill="#000" d="M15 15H20V20H15Z"/><path id="r" fill="#000" d="M30 15H35V20H30Z"/>"##;
    let (_, face) = parts(&format!("{head}{eyes}"));
    assert!((area(&face) - 850.0).abs() < 0.5, "{}", area(&face));
    // A pupil in an eye is solid again.
    let (_, face) = parts(&format!(r##"{head}{eyes}<path id="p" fill="#fff" d="M16 16H18V18H16Z"/>"##));
    assert!((area(&face) - 854.0).abs() < 0.5, "{}", area(&face));
    // As a pattern it's all of its lines.
    let mut l = ShapeLibrary::default();
    let key = l.add("Face", "", face).unwrap();
    assert_eq!(l.as_pattern(key).unwrap().lines.len(), 4);
    // Two that overlap are one still, as are two that overlap on a third.
    let (_, two) = parts(r##"<path id="a" fill="#f00" d="M10 10H40V40H10Z"/><path id="b" fill="#00f" d="M30 30H60V60H30Z"/>"##);
    assert!((area(&two) - 1700.0).abs() < 0.5, "{}", area(&two));
    let (_, petals) = parts(&format!(r##"{head}<path id="a" fill="#f00" d="M15 15H25V25H15Z"/><path id="b" fill="#f00" d="M20 20H30V30H20Z"/>"##));
    assert!((area(&petals) - 900.0).abs() < 0.5, "{}", area(&petals));
    // What's wholly under another isn't seen: it's left out.
    let (_, over) = parts(&format!(r##"{eyes}<path id="hat" fill="#00f" d="M10 10H40V40H10Z"/>"##));
    assert!(over.len() == 1 && (area(&over) - 900.0).abs() < 0.5);
}
