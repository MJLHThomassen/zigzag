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

/// Your own shapes, the newest first.
fn mine(l: &ShapeLibrary) -> Vec<&Item> {
    l.shelf.shapes().collect()
}

/// An empty folder of the test's own, and the library's file in it.
fn file_for(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("zigzag-shapes-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("shapes.json")
}

/// Wait for the library to be saved, and how that went.
fn settle(l: &mut ShapeLibrary) -> Result<Option<String>, String> {
    let went = l.saved(Duration::from_secs(20));
    assert!(!l.file.as_ref().unwrap().saving(), "it's still saving");
    went
}

/// A square this many mm wide.
fn square(mm: f64) -> BezPath {
    bezier::transform(&bezier::from_svg_d("M0 0H1V1H0Z"), [mm * 10.0, 0.0, 0.0, mm * 10.0, 0.0, 0.0])
}

fn id_of(key: Key) -> u64 {
    let Key::Mine(id) = key else { panic!("{key:?}") };
    id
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

/// How many shapes come with ZigZag, not counting the patterns.
const SHAPES: usize = 250;

#[test]
fn every_starter_can_be_a_shape_and_a_pattern() {
    let shapes: Vec<&Item> = STARTERS.iter().filter(|s| s.id == 0).collect();
    assert_eq!(shapes.len(), SHAPES);
    let l = ShapeLibrary::default();
    let mut d = doc();
    let n = d.shapes.len();
    for (k, &s) in shapes.iter().enumerate() {
        assert!(s.fills(), "{}", s.name);
        assert_eq!(shapes.iter().filter(|t| t.name == s.name).count(), 1, "{}", s.name);
        let p = l.as_pattern(Key::Starter(k)).unwrap_or_else(|| panic!("{}", s.name));
        assert!(p.valid());
        let (_, (w, h)) = zigzag::document::patterns::bounds(&p.lines);
        assert!((w.max(h) - PATTERN_MM).abs() < 0.1, "{} {w}×{h}", s.name);
        // (It can be an object's name.)
        let i = d.add_drawing_path(&s.path, [0; 3], Kind::Fill).unwrap();
        d.rename(i, &s.name).unwrap_or_else(|e| panic!("{}: {e}", s.name));
    }
    assert_eq!(d.shapes.len(), n + shapes.len());
}

/// The Pattern menu's patterns are in the library too, as they are: lines,
/// at their own size.
#[test]
fn the_built_in_patterns_are_in_the_library() {
    let l = ShapeLibrary::default();
    let patterns = &zigzag::document::patterns::STARTERS;
    let mut d = doc();
    for p in patterns.iter() {
        let key = l.list(Some(&p.folder), "").iter().copied().find(|&k| l.pattern_id(k) == Some(p.id));
        let item = l.get(key.unwrap_or_else(|| panic!("{}", p.name))).unwrap();
        let (_, (w, h)) = zigzag::document::patterns::bounds(&p.lines);
        let b = item.drawn().bounds;
        assert!((b.width() - w * 10.0).abs() < 0.1 && (b.height() - h * 10.0).abs() < 0.1, "{}", p.name);
        d.add_drawing_line(&item.path, [0; 3], Kind::Run, 2.0).unwrap();
    }
    assert_eq!(l.list(None, "").len(), SHAPES + patterns.len());
}

/// Two points almost on top of each other are a kink that satin piles up
/// at, most of all where an outline closes.
#[test]
fn no_shape_has_two_points_in_one_place() {
    let mut close = Vec::new();
    for s in STARTERS.iter().filter(|s| s.id == 0) {
        for a in s.path.iter().map(|sp| &sp.anchors) {
            for (k, p) in a.iter().enumerate() {
                let gap = (a[(k + 1) % a.len()].p - p.p).len();
                if gap <= STARTER_SCALE {
                    close.push(format!("{} has a gap of {gap:.2} at {:.1}, {:.1}", s.name, p.p.x, p.p.y));
                }
            }
        }
    }
    assert!(close.is_empty(), "{close:#?}");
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
fn the_library_is_kept_between_windows() {
    let file = file_for("kept");
    let mut a = ShapeLibrary::load_from(file.clone());
    let mut b = ShapeLibrary::load_from(file.clone());
    let path = outline_of(&doc(), &[0]);
    let id = id_of(a.add("Pond", "", path.clone(), None).unwrap());
    settle(&mut a).unwrap();
    // Another window's is kept, and has a name of its own.
    let second = b.add("Pond", "Baby", path, None).unwrap();
    settle(&mut b).unwrap();
    assert_eq!((b.name(second), b.name(Key::Mine(id))), ("Pond 2", "Pond"));
    a.set_outline(true);
    a.rename(id, "  Lake ");
    a.move_to(id, folder_typed("Animals"));
    settle(&mut a).unwrap();
    let c = ShapeLibrary::load_from(file.clone());
    assert!(c.outline());
    assert_eq!(mine(&c).iter().map(|s| (&*s.name, &*s.folder)).collect::<Vec<_>>(), [("Pond 2", "Baby"), ("Lake", "Animals")]);
    assert!((area(&mine(&c)[1].path) - 800.0).abs() < 0.5);
    assert_eq!(c.folders(false)[..2], ["Baby", "Symbols"]);
    a.delete(id);
    assert_eq!(mine(&a).len(), 1);
    // What's still being written when the app closes is finished.
    a.finish();
    assert_eq!(mine(&ShapeLibrary::load_from(file.clone())).len(), 1);
    std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
}

/// Two windows saving at the same moment each keep the other's shapes.
#[test]
fn windows_saving_at_once_lose_nothing() {
    let file = file_for("at-once");
    let save = |who: usize| {
        let mut l = ShapeLibrary::load_from(file.clone());
        for k in 0..20 {
            l.add(&format!("{who} {k}"), "", square(10.0), None).unwrap();
            settle(&mut l).unwrap();
        }
    };
    std::thread::scope(|s| {
        s.spawn(|| save(1));
        s.spawn(|| save(2));
    });
    assert_eq!(mine(&ShapeLibrary::load_from(file.clone())).len(), 40);
    std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
}

/// A later ZigZag's fields, and entries this one can't show, are written
/// back as they were, in their places.
#[test]
fn what_this_version_doesnt_know_stays_in_the_file() {
    let file = file_for("unknown");
    let d = "M0 0H10V10.0001H0Z";
    let lace: String = (0..20_002).map(|k| format!("L{} {}", k % 200, k / 200)).collect();
    let others = [
        serde_json::json!({ "id": "abc", "name": "Text for an id", "d": d }),
        serde_json::json!({ "id": 2, "name": "Parts", "parts": [{ "d": d }] }),
        serde_json::json!({ "id": 3, "name": "Far too many points", "d": format!("M0 0{lace}Z") }),
        serde_json::json!({ "id": 4, "name": "Numbers that aren't sane", "d": "M0 0L1e30 0L5 5Z" }),
        serde_json::json!("not even an object"),
    ];
    let good = serde_json::json!({ "id": 1, "name": "Good", "folder": "", "d": d, "tags": ["a"], "thread": 1005 });
    let mut list = others.to_vec();
    list.insert(2, good);
    let text = serde_json::json!({ "shapes": list, "folders": ["An empty one"] });
    std::fs::write(&file, text.to_string()).unwrap();
    let mut l = ShapeLibrary::load_from(file.clone());
    assert_eq!((l.unread.as_deref(), mine(&l).len()), (None, 1));
    l.rename(1, "Better");
    l.set_outline(true);
    assert_eq!(settle(&mut l), Ok(None));
    let now: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!((&now["version"], &now["folders"]), (&1.into(), &text["folders"]));
    list[2]["name"] = "Better".into();
    assert_eq!(now["shapes"], serde_json::Value::Array(list));

    // Two with one id are two shapes.
    let twins = serde_json::json!({ "shapes": [{ "id": 1, "name": "One", "d": d }, { "id": 1, "name": "Two", "d": d }] });
    std::fs::write(&file, twins.to_string()).unwrap();
    let mut l = ShapeLibrary::load_from(file.clone());
    l.delete(1);
    settle(&mut l).unwrap();
    let l = ShapeLibrary::load_from(file.clone());
    assert_eq!(mine(&l).iter().map(|s| &*s.name).collect::<Vec<_>>(), ["Two"]);
    std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
}

#[test]
fn a_damaged_library_is_kept_under_another_name() {
    let file = file_for("damaged");
    let dir = file.parent().unwrap();
    for (k, bad) in ["{ not json", "", "null", r#"{"shapes":{"1":{}}}"#].into_iter().enumerate() {
        std::fs::write(&file, bad).unwrap();
        let mut l = ShapeLibrary::load_from(file.clone());
        assert!(l.unread.is_some(), "{bad:?}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), bad, "nothing's written till there's something to save");
        // It keeps no one from working.
        l.set_outline(true);
        assert!(l.outline());
        let said = settle(&mut l).unwrap().expect("it says where the old one is");
        let kept = dir.join(if k == 0 { "shapes-unreadable.json".into() } else { format!("shapes-unreadable-{}.json", k + 1) });
        assert!(said.contains(&kept.display().to_string()), "{said}");
        assert_eq!(std::fs::read_to_string(&kept).unwrap(), bad);
        assert!(ShapeLibrary::load_from(file.clone()).outline());
    }
    // Damaged while it's open: what was in it is in the window still.
    let mut l = ShapeLibrary::load_from(file.clone());
    l.add("Pond", "", square(10.0), None).unwrap();
    settle(&mut l).unwrap();
    std::fs::write(&file, "{").unwrap();
    l.add("Lake", "", square(10.0), None).unwrap();
    assert!(settle(&mut l).unwrap().is_some());
    assert_eq!(mine(&ShapeLibrary::load_from(file.clone())).len(), 2);
    std::fs::remove_dir_all(dir).unwrap();
}

/// One this version could spoil, or that can't be written, is left as it
/// is: the window works all the same.
#[test]
fn outline_switches_when_the_library_cant_be_saved() {
    let file = file_for("newer");
    let newer = r#"{"version":2,"items":[1,2,3]}"#;
    std::fs::write(&file, newer).unwrap();
    let mut s = harness(false);
    s.state_mut().shapes = ShapeLibrary::load_from(file.clone());
    s.run_steps(3);
    s.get_by_label("Outline").click();
    s.run_steps(3);
    assert!(s.state().shapes.outline());
    let said = settle(&mut s.state_mut().shapes);
    let status = &s.state().ws.status;
    assert!(said.is_err() || status.contains("Couldn't save the library"), "{said:?} {status}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), newer);
    // Once it can be saved, so is what couldn't be.
    std::fs::remove_file(&file).unwrap();
    let l = &mut s.state_mut().shapes;
    l.add("Pond", "", square(10.0), None).unwrap();
    assert_eq!(settle(l), Ok(None));
    let l = ShapeLibrary::load_from(file.clone());
    assert!(l.outline() && mine(&l).len() == 1);
    std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
}

#[test]
fn names_stay_apart_and_short_enough() {
    let mut l = ShapeLibrary::default();
    let long = "N".repeat(80);
    for _ in 0..3 {
        l.add(&long, "", square(10.0), None).unwrap();
    }
    let names: std::collections::HashSet<_> = mine(&l).iter().map(|s| s.name.clone()).collect();
    assert_eq!(names.len(), 3);
    assert!(names.iter().all(|n| n.chars().count() <= NAME_CHARS), "{names:?}");
    // One renamed to another's name gets a number too, and keeps it.
    l.add("Rose", "", square(10.0), None).unwrap();
    let id = id_of(l.add("Logo", "", square(10.0), None).unwrap());
    l.rename(id, "rose");
    assert_eq!(l.name(Key::Mine(id)), "rose 2");
    l.rename(id, "Rose 2");
    assert_eq!(l.name(Key::Mine(id)), "Rose 2");
}

#[test]
fn search_finds_names_and_folders() {
    let l = ShapeLibrary::default();
    let names = |q| l.list(None, q).iter().map(|&k| l.name(k).to_owned()).collect::<Vec<_>>();
    assert_eq!(names("TREE"), ["Tree", "Pine Tree", "Palm Tree"]);
    assert_eq!(names("puzzle corner").len(), 3);
    assert!(names("zzz").is_empty());
    assert_eq!(l.list(Some("Animals"), "").len(), 15);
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
    assert!(h.state().shapes.outline());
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

/// The search field is put away until the glass in the header is clicked,
/// and what was searched for goes with it. The panel stays as tall.
#[test]
fn the_glass_shows_and_hides_the_search() {
    let mut h = harness(false);
    h.state_mut().dock.hidden[PanelId::Stitch.index()] = false;
    h.run_steps(5);
    let field = |h: &Harness<Studio>| h.query_by_role(egui::accesskit::Role::TextInput).is_some();
    let glass = |h: &mut Harness<Studio>| {
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Search").click();
        h.run_steps(4);
    };
    let under = |h: &Harness<Studio>| h.get_by_label("Stitch panel").rect().top();
    assert!(!field(&h) && h.query_by_label("Heart").is_some());
    let at = under(&h);
    glass(&mut h);
    assert!(field(&h));
    // (It has the keyboard at once.)
    h.event(egui::Event::Text("butterfly".into()));
    h.run_steps(4);
    assert!(h.query_by_label("Butterfly").is_some() && h.query_by_label("Heart").is_none());
    assert_eq!(under(&h), at);
    glass(&mut h);
    assert!(!field(&h) && h.query_by_label("Heart").is_some());
    assert_eq!(under(&h), at);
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
    assert_eq!(mine(&h.state().shapes)[0].name, "Bouncy");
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
    assert_eq!(mine(&h.state().shapes)[0].folder, "Baby");
    h.get_by_label("Bouncy").click_secondary();
    h.run_steps(5);
    h.get_by_label("Delete").click();
    h.run_steps(5);
    assert_eq!(mine(&h.state().shapes).len(), 1, "asked first");
    h.get_by_label("Delete").click();
    h.run_steps(5);
    assert!(mine(&h.state().shapes).is_empty());
    assert_eq!(h.state().ed.doc.shapes.len(), 3, "the design keeps it");
}

#[test]
fn a_library_shape_fills_with_and_is_saved_in_the_design_once() {
    let mut s = Studio::with_file(None, None);
    s.set_document(doc());
    let p = s.shapes.as_pattern(starter("Heart")).unwrap();
    let id = s.ed.doc.save_pattern(p.clone()).unwrap();
    assert_eq!(s.ed.doc.pattern(id).unwrap().folder, "Symbols");
    // A pattern that's made goes in the library, once: from another design
    // it has another id.
    for id in [id, 100] {
        s.keep_pattern(&Pattern { id, ..p.clone() }, Vec::new(), true);
    }
    assert_eq!(mine(&s.shapes).len(), 1);
    // (Its line goes all the way round still.)
    assert!(mine(&s.shapes)[0].path.iter().all(|sp| sp.closed));
}

/// A pattern of one's own is the size it was drawn, however wide, and lines
/// in the library whatever the picker says.
#[test]
fn a_pattern_of_ones_own_comes_back_as_it_was_drawn() {
    let mut s = Studio::with_file(None, None);
    s.set_document(doc());
    for w in [8.0, 14.0, 20.0, 40.0] {
        let lines = vec![vec![(0.0, 0.0), (w / 2.0, 4.0), (w, 0.0)], vec![(0.0, 6.0), (4.0, 6.0), (4.0, 9.0), (0.0, 6.0)]];
        let p = Pattern { id: 100 + w as u64, name: format!("Wave {w}"), folder: String::new(), lines };
        s.keep_pattern(&p, Vec::new(), true);
        let key = Key::Mine(mine(&s.shapes)[0].id);
        let back = s.shapes.as_pattern(key).unwrap();
        let ((_, (a, b)), (_, (c, d))) = (zigzag::document::patterns::bounds(&p.lines), zigzag::document::patterns::bounds(&back.lines));
        assert!((a - c).abs() < 0.01 && (b - d).abs() < 0.01, "{a}×{b} came back {c}×{d}");
        assert!(!s.shapes.get(key).unwrap().fills());
    }
    // A shape is still made pattern-sized.
    let big = s.shapes.add("Big", "", square(40.0), None).unwrap();
    let (_, (w, _)) = zigzag::document::patterns::bounds(&s.shapes.as_pattern(big).unwrap().lines);
    assert!((w - PATTERN_MM).abs() < 0.01, "{w}");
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
    ok(s.run_tool("edit_library", &serde_json::json!({ "shape": "Ball", "name": "Juggling Ball", "folder": "Nature" })));
    assert_eq!((&*mine(&s.shapes)[0].name, &*mine(&s.shapes)[0].folder), ("Juggling Ball", "Nature"));
    assert!(s.run_tool("edit_library", &serde_json::json!({ "shape": "Heart", "name": "x" })).is_error);
}

/// An agent can't take a shape out of the library, nor put another in the
/// way of one by its name.
#[test]
fn an_agent_cant_delete_a_shape_or_take_its_name() {
    let mut s = Studio::with_file(None, None);
    s.set_document(doc());
    let mut run = |tool: &str, args: serde_json::Value| {
        let r = s.run_tool(tool, &args);
        (r.is_error, zigzag::editor::tools::agent::text_of(&r))
    };
    assert!(!run("save_to_library", serde_json::json!({ "objects": ["Ball"], "name": "Rose" })).0);
    assert!(!run("save_to_library", serde_json::json!({ "objects": ["Pond"], "name": "Logo" })).0);
    for (tool, args, says) in [
        ("edit_library", serde_json::json!({ "shape": "Rose", "delete": true }), "delete"),
        ("batch", serde_json::json!({ "steps": [{ "tool": "edit_library", "arguments": { "shape": "Rose", "delete": true } }] }), "delete"),
        ("edit_library", serde_json::json!({ "shape": "Logo", "name": "rose" }), "“Rose”"),
        ("edit_library", serde_json::json!({ "shape": "Logo", "name": "Heart" }), "“Heart”"),
        ("save_to_library", serde_json::json!({ "objects": ["Pond"], "name": "Rose" }), "“Rose”"),
        ("edit_library", serde_json::json!({ "shape": "Logo", "name": " " }), "empty"),
        ("edit_library", serde_json::json!({ "shape": "Logo" }), "name"),
    ] {
        let (failed, text) = run(tool, args.clone());
        assert!(failed && text.contains(says), "{tool} {args}: {text}");
    }
    // (Its own name in other letters is its to take.)
    assert!(!run("edit_library", serde_json::json!({ "shape": "Logo", "name": "LOGO" })).0);
    assert_eq!(mine(&s.shapes).iter().map(|s| &*s.name).collect::<Vec<_>>(), ["LOGO", "Rose"]);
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
    let key = l.add("Face", "", face, None).unwrap();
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

/// While the canvas shows something other than the design, nothing's added
/// to it by hand.
#[test]
fn nothing_is_added_while_the_design_isnt_what_is_shown() {
    let mut h = harness(false);
    let s = h.state_mut();
    s.agent.log.push(crate::agent::Entry::You("make it satin".into()));
    s.begin_turn("make it satin".into(), 0);
    s.run_mcp_call("set_object", &serde_json::json!({ "object": "Ball", "kind": "satin" }));
    s.agent.log.push(crate::agent::Entry::Done(String::new()));
    h.run_steps(3);
    let id = h.state().review.turns[0].id;
    let n = h.state().ed.doc.shapes.len();
    let twice = |h: &mut Harness<'_, Studio>| {
        for _ in 0..2 {
            h.get_by_label("Heart").click();
            h.step();
        }
        h.run_steps(3);
        h.state().ed.doc.shapes.len() - n
    };
    h.state_mut().review.showing = Some(crate::review::Showing::Before(id));
    h.run_steps(3);
    assert_eq!(twice(&mut h), 0);
    h.get_by_label("Heart").click_secondary();
    h.run_steps(5);
    h.get_by_label("Add to Design").click();
    h.run_steps(5);
    assert_eq!(h.state().ed.doc.shapes.len(), n);
    h.key_press(egui::Key::Escape);
    h.state_mut().review.showing = None;
    h.run_steps(30);
    assert_eq!(twice(&mut h), 1);
}

/// One click adds a shape, in the middle of the view; the rest of a double-
/// click, however slow, adds no more. A click later on adds a copy, beside
/// the first and not on top of it.
#[test]
fn one_click_on_a_tile_adds_one_shape() {
    let mut h = harness(false);
    let n = h.state().ed.doc.shapes.len();
    let click = |h: &mut Harness<'_, Studio>, name: &str, then: usize| {
        h.get_by_label(name).click();
        h.run_steps(then);
        h.state().ed.doc.shapes.len() - n
    };
    let middle = |h: &Harness<Studio>| {
        let s = h.state();
        let b = zigzag::editor::objects::shape_bounds(&s.ed.doc.shapes[s.sel_index().unwrap()]);
        s.ws.view.to_screen(s.ws.canvas_rect, b.center()) - s.ws.canvas_rect.center()
    };
    assert_eq!(click(&mut h, "Heart", 25), 1);
    assert!(middle(&h).length() < 3.0, "{:?}", middle(&h));
    assert_eq!(click(&mut h, "Heart", 2), 1);
    assert_eq!(click(&mut h, "Heart", 60), 1);
    // Another shape straight after is its own click, and goes in the middle.
    assert_eq!(click(&mut h, "Heart", 5), 2);
    let copy = middle(&h);
    assert!((copy - Vec2::splat(16.0)).length() < 3.0, "{copy:?}");
    assert_eq!(click(&mut h, "Star", 60), 3);
    assert!(middle(&h).length() < 3.0, "{:?}", middle(&h));
    assert_eq!(click(&mut h, "Heart", 60), 4);
    assert!((middle(&h) - Vec2::splat(32.0)).length() < 3.0, "{:?}", middle(&h));
}

/// A click that puts away a menu, or a name being typed, only does that.
#[test]
fn a_click_that_closes_a_menu_adds_nothing() {
    let mut h = harness(false);
    let n = h.state().ed.doc.shapes.len();
    h.get_by_label("Star").click_secondary();
    h.run_steps(5);
    assert!(h.query_by_label("Add to Design").is_some());
    h.get_by_label("Heart").click();
    h.run_steps(60);
    assert!(h.query_by_label("Add to Design").is_none());
    assert_eq!(h.state().ed.doc.shapes.len(), n);
    let key = h.state_mut().shapes.add("Mine", "", square(10.0), None).unwrap();
    h.state_mut().shapes.ui.renaming = Some((id_of(key), "Mine".into(), true));
    h.run_steps(5);
    h.get_by_label("Heart").click();
    h.run_steps(60);
    assert!(h.state().shapes.ui.renaming.is_none());
    assert_eq!(h.state().ed.doc.shapes.len(), n);
    h.get_by_label("Heart").click();
    h.run_steps(5);
    assert_eq!(h.state().ed.doc.shapes.len(), n + 1);
}

/// Clicking the window to bring it forward adds nothing, whichever is told
/// of first; nor does a drag let go of where it began.
#[test]
fn a_click_that_brings_the_window_forward_adds_nothing() {
    let mut h = harness(false);
    let n = h.state().ed.doc.shapes.len();
    let at = h.get_by_label("Heart").rect().center();
    let front = |h: &mut Harness<'_, Studio>, on: bool| {
        h.input_mut().focused = on;
        h.event(egui::Event::WindowFocused(on));
    };
    let press = |h: &mut Harness<'_, Studio>| {
        h.hover_at(at);
        h.drag_at(at);
        h.step();
    };
    let done = |h: &mut Harness<'_, Studio>| {
        h.drop_at(at);
        h.run_steps(60);
        h.state().ed.doc.shapes.len() - n
    };
    front(&mut h, false);
    h.run_steps(5);
    front(&mut h, true);
    press(&mut h);
    assert_eq!(done(&mut h), 0);
    front(&mut h, false);
    h.run_steps(5);
    press(&mut h);
    front(&mut h, true);
    h.step();
    assert_eq!(done(&mut h), 0);
    press(&mut h);
    h.hover_at(at + Vec2::new(30.0, 0.0));
    h.run_steps(3);
    h.hover_at(at);
    h.run_steps(3);
    assert_eq!(done(&mut h), 0);
    press(&mut h);
    assert_eq!(done(&mut h), 1);
}

#[test]
fn a_tile_is_used_from_the_keyboard() {
    let mut h = harness(false);
    let n = h.state().ed.doc.shapes.len();
    h.get_by_label("Heart").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().ed.doc.shapes.len(), n + 1);
}

/// Six go in a row in a dock as wide as it is to begin with.
#[test]
fn six_tiles_go_across() {
    let h = harness(false);
    let l = &h.state().shapes;
    let top = |k: usize| h.get_by_label(l.name(l.listed().0[k])).rect().top();
    assert!((1..6).all(|k| top(k) == top(0)) && top(6) > top(0));
}

/// Solid lists only what can be filled, Outline the line drawings too (the
/// patterns, and one's own with an open line).
#[test]
fn solid_leaves_out_the_line_drawings() {
    let mut h = harness(false);
    let count = |h: &Harness<Studio>| h.state().shapes.listed().0.len();
    let shows = |h: &mut Harness<'_, Studio>, query: &str| {
        h.state_mut().shapes.ui.query = query.into();
        h.run_steps(3);
        (count(h), h.state().shapes.listed().1)
    };
    let patterns = zigzag::document::patterns::STARTERS.len();
    assert_eq!(shows(&mut h, ""), (SHAPES, true));
    // Found by name or in their own folder, the line drawings are there,
    // which doesn't change what was chosen.
    assert_eq!(shows(&mut h, "scallops"), (1, false));
    assert!(h.query_by_label("Scallops").is_some() && !h.state().shapes.outline());
    assert_eq!(shows(&mut h, "no such shape"), (0, true));
    h.state_mut().shapes.ui.folder = Some("Borders".into());
    let (borders, choice) = shows(&mut h, "");
    assert!(borders > 0 && !choice && !h.state().shapes.outline());
    h.state_mut().shapes.ui.folder = None;
    h.run_steps(3);
    assert_eq!(count(&h), SHAPES);
    h.get_by_label("Outline").click();
    h.run_steps(3);
    assert_eq!(count(&h), SHAPES + patterns);
    h.get_by_label("Solid").click();
    h.run_steps(3);
    assert_eq!(count(&h), SHAPES);

    // A line drawing just kept is shown, to be named.
    let line = bezier::from_svg_d("M0 0L300 100L500 0");
    let l = &mut h.state_mut().shapes;
    let key = l.add("Zigzag", "", line, None).unwrap();
    l.show_new(key, String::new());
    h.run_steps(5);
    assert!(h.state().shapes.outline() && h.query_by_label("Shape name").is_some());
    // A solid one leaves it as it was.
    h.get_by_label("Solid").click();
    h.run_steps(3);
    let l = &mut h.state_mut().shapes;
    let key = l.add("Box", "", square(20.0), None).unwrap();
    l.show_new(key, String::new());
    h.run_steps(5);
    assert!(!h.state().shapes.outline() && h.query_by_label("Shape name").is_some());
    assert_eq!(count(&h), SHAPES + 1);
}

/// Solid and Outline are for shapes: with only patterns listed, they're
/// grayed.
#[test]
fn the_picker_is_grayed_for_patterns() {
    use egui_kittest::kittest::NodeT;
    let mut h = harness(false);
    let grayed = |h: &mut Harness<'_, Studio>, folder: Option<&str>| {
        h.state_mut().shapes.ui.folder = folder.map(str::to_owned);
        h.run_steps(3);
        h.get_by_label("Outline").accesskit_node().is_disabled()
    };
    assert!(!grayed(&mut h, None));
    assert!(!grayed(&mut h, Some("Animals")));
    assert!(grayed(&mut h, Some("Borders")));
}

/// However many there are, only those in view are drawn, each as fine as it
/// can be seen, and they're listed again only when something changes.
#[test]
fn a_library_of_thousands_is_listed_once_and_drawn_in_view() {
    let mut h = harness(false);
    let few = h.output().shapes.len();
    let ring = |points: usize| -> BezPath {
        let at = |k: usize| (k as f64 / points as f64 * std::f64::consts::TAU).sin_cos();
        let anchors = (0..points).map(|k| bezier::Anchor::corner(P::new(at(k).0 * 300.0, at(k).1 * 300.0))).collect();
        vec![bezier::SubPath { anchors, closed: true }]
    };
    let entries = (0..2000)
        .map(|k| Item::new(k + 1, &format!("Ring {k}"), "", ring(12)).unwrap())
        .map(|s| Entry::Shape(Box::new(s)))
        .collect();
    let l = &mut h.state_mut().shapes;
    l.shelf.entries = entries;
    l.changed();
    h.run_steps(5);
    let many = h.output().shapes.len();
    assert!(many < few + 60, "{many} painted, {few} before");
    let l = &h.state().shapes;
    assert!(Rc::ptr_eq(&l.list(None, "ring"), &l.list(None, "ring ")));
    assert_eq!(l.list(None, "ring 1999")[..], [Key::Mine(2000)]);
    let before = l.list(None, "");
    h.state_mut().shapes.delete(1);
    assert_eq!(h.state().shapes.list(None, "").len() + 1, before.len());
    let round = Item::new(1, "Round", "", ring(20_000)).unwrap();
    assert!(round.drawn().lines[0].0.len() < 200, "{}", round.drawn().lines[0].0.len());
    assert!((area(&round.path) - std::f64::consts::PI * 900.0).abs() < 6.0);
}

#[test]
fn release_review_selected_outline_without_its_fill_is_kept() {
    let d = Document::from_svg(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">
        <rect id="Body" x="5" y="5" width="10" height="10"/>
        <circle id="Mark" cx="55" cy="55" r="10" fill="red" stroke="blue"/>
    </svg>"#,
        "drawing",
        None,
    )
    .unwrap();
    assert_eq!(d.shapes.len(), 3);
    let outline = d.shapes.iter().position(|s| s.outline).unwrap();
    assert_eq!(outline_of(&d, &[outline]).len(), 1);
    let both = outline_of(&d, &[0, outline]);
    assert_eq!(both.len(), 2, "unrelated fill plus selected outline");
}

#[test]
fn release_review_implicit_library_name_does_not_hide_starter() {
    let mut s = Studio::with_file(None, None);
    s.set_document(doc());
    let place = s.run_tool("add_from_library", &serde_json::json!({"shape":"Heart","width_mm":11}));
    assert!(!place.is_error);
    let keep = s.run_tool("save_to_library", &serde_json::json!({"objects":[3]}));
    assert!(!keep.is_error);
    let reply = s.run_tool("list_library", &serde_json::json!({"search":"Heart"}));
    let text = zigzag::editor::tools::agent::text_of(&reply);
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    let hearts = v["shapes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["name"] == "Heart")
        .count();
    assert_eq!(hearts, 1, "two keys cannot both be placed by name: {text}");
}

#[test]
fn an_agents_change_says_its_still_being_saved() {
    let file = file_for("locked-save-review");
    let mut s = Studio::with_file(None, None);
    s.set_document(doc());
    s.shapes = ShapeLibrary::load_from(file.clone());
    let lock = std::fs::File::create(file.with_extension("lock")).unwrap();
    lock.lock().unwrap();
    let result = s.run_tool(
        "save_to_library",
        &serde_json::json!({"objects":["Ball"],"name":"Delayed"}),
    );
    let said: serde_json::Value = serde_json::from_str(&zigzag::editor::tools::agent::text_of(&result)).unwrap();
    assert!(!result.is_error, "{said}");
    assert_eq!((&said["save_status"], &said["name"]), (&"pending".into(), &"Delayed".into()));
    let list = |s: &mut Studio| {
        let result = s.run_tool("list_library", &serde_json::json!({"search":"Delayed"}));
        let text = zigzag::editor::tools::agent::text_of(&result);
        serde_json::from_str::<serde_json::Value>(&text).unwrap()
    };
    let during = list(&mut s);
    // While the writer waits, another version writes a file this one must leave intact.
    std::fs::write(&file, r#"{"version":999,"shapes":[]}"#).unwrap();
    drop(lock);
    let actual = settle(&mut s.shapes);
    assert_eq!(during["save_status"], "pending");
    assert_eq!(list(&mut s)["save_status"], "failed");
    assert!(actual.is_err());
    // (Known to have failed, a change isn't said to be made.)
    let again = s.run_tool("edit_library", &serde_json::json!({"shape":"Delayed","folder":"Mine"}));
    assert!(again.is_error || s.shapes.file.as_ref().unwrap().saving());
    s.shapes.finish();
    std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
}

/// A step of a batch that saves to the library, however long its file
/// takes, leaves the steps before it done.
#[test]
fn a_batch_that_saves_to_the_library_isnt_undone_while_its_written() {
    let file = file_for("batch");
    let mut s = Studio::with_file(None, None);
    s.set_document(doc());
    s.shapes = ShapeLibrary::load_from(file.clone());
    let lock = std::fs::File::create(file.with_extension("lock")).unwrap();
    lock.lock().unwrap();
    let batch = serde_json::json!({"steps": [
        {"tool": "set_object", "arguments": {"object": "Ball", "angle": 33}},
        {"tool": "save_to_library", "arguments": {"objects": "Ball", "name": "Kept"}}]});
    let result = s.run_tool("batch", &batch);
    assert!(!result.is_error, "{}", zigzag::editor::tools::agent::text_of(&result));
    let ball = s.ed.doc.shapes.iter().find(|x| x.id.starts_with("Ball")).unwrap();
    assert_eq!(ball.params.angle, Some(33.0));
    drop(lock);
    settle(&mut s.shapes).unwrap();
    s.shapes.finish();
    assert!(std::fs::read_to_string(&file).unwrap().contains("Kept"));
    std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
}

#[test]
fn release_review_reusing_a_pattern_after_a_local_edit_keeps_both() {
    let mut s = Studio::with_file(None, None);
    s.set_document(doc());
    let mut p = Pattern {
        id: 0,
        name: "Tent".into(),
        folder: String::new(),
        lines: vec![vec![(0., 0.), (3., 4.), (6., 0.)]],
    };
    p.id = s.ed.doc.save_pattern(p.clone()).unwrap();
    s.keep_pattern(&p, Vec::new(), true);
    let entry = mine(&s.shapes)[0];
    let saved = s.shapes.as_pattern(Key::Mine(entry.id)).unwrap();
    let mut other = Document::empty();
    let local = add_pattern(&mut other, saved.clone(), entry.pattern).unwrap();
    assert_ne!(local, p.id);
    let mut edited = other.pattern(local).unwrap().clone();
    edited.lines[0][1].1 = 2.;
    other.save_pattern(edited).unwrap();
    let fresh = add_pattern(&mut other, saved.clone(), entry.pattern).unwrap();
    assert_ne!(local, fresh, "reimport aliases the edited pattern");
    assert_eq!(other.pattern(fresh).unwrap().lines, saved.lines);
}

#[test]
fn release_review_failed_lock_does_not_allow_an_unprotected_write() {
    let file = file_for("no-lock-review");
    let mut library = ShapeLibrary::load_from(file.clone());
    // Make only the lock path unavailable, leaving the library itself writable.
    std::fs::create_dir(file.with_extension("lock")).unwrap();
    library.add("Pond", "", square(10.0), None).unwrap();
    let result = settle(&mut library);
    library.finish();
    let wrote = file.exists();
    std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
    assert!(result.is_err() && !wrote, "writer result={result:?}, wrote={wrote}");
}

#[test]
fn library_keys_reach_every_starter_and_survive_a_rename() {
    use serde_json::json;
    let mut s = Studio::with_file(None, None);
    s.set_document(doc());
    let list = s.run_tool("list_library", &json!({}));
    let text = zigzag::editor::tools::agent::text_of(&list);
    let list: serde_json::Value = serde_json::from_str(&text).unwrap();
    let keys: std::collections::HashSet<_> = list["shapes"].as_array().unwrap().iter()
        .map(|item| item["key"].as_str().unwrap()).collect();
    assert_eq!(keys.len(), STARTERS.len());
    let saved = s.run_tool("save_to_library", &json!({"objects":["Ball"],"name":"Library sample"}));
    let text = zigzag::editor::tools::agent::text_of(&saved);
    let shape: serde_json::Value = serde_json::from_str(&text).unwrap();
    let key = &shape["key"];
    assert!(!s.run_tool("edit_library", &json!({"shape":key,"name":"Round test"})).is_error);
    assert!(!s.run_tool("add_from_library", &json!({"shape":key})).is_error);
    assert!(!s.run_tool("add_from_library", &json!({"shape":"shape:Heart"})).is_error);
}
