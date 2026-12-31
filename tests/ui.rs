//! Uses the real program off-screen: with the mouse, the keys and the fields.
//! Pictures are left in target/tmp/shots.

use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use hexacad::expr::Num;
use hexacad::geom::DVec3;
use hexacad::model::*;
use hexacad::ui::{Gui, app::App, dialogs::Dialog};
use std::f64::consts::PI;
use std::path::Path;

type H = Harness<'static, Gui>;

fn start() -> H {
    let mut h = Harness::builder().with_step_dt(0.05).with_size(vec2(1280.0, 800.0)).wgpu().build_eframe(|cc| {
        let mut app = App::new(None);
        app.settings.motion = Some(false);
        Gui::new(cc, app)
    });
    h.run_steps(4);
    h
}
#[test]
fn phone() {
    let mut h = start();
    h.set_size(vec2(390.0, 800.0));
    h.run_steps(6);
    assert!(app(&mut h).narrow);
    assert!(view(&h).height() > 480.0);
    shot(&mut h, "phone");
    // "Box" is on the start card and among the tools.
    h.get_all_by_label("Box").next().unwrap().click();
    h.run_steps(8);
    // The sizes of something new are shown at once, and the model stays in sight.
    assert_eq!(app(&mut h).page, hexacad::ui::app::Page::Properties);
    assert!(view(&h).height() > 180.0);
    shot(&mut h, "phone-box");
    press(&mut h, "Features");
    shot(&mut h, "phone-features");
    key(&mut h, Modifiers::NONE, Key::Escape);
    assert_eq!(app(&mut h).page, hexacad::ui::app::Page::Model);
    for n in ["Model", "Features", "Properties", "Undo", "Redo"] {
        let r = h.get_by_label(n).rect();
        assert!(r.left() >= 0.0 && r.right() <= 390.0, "{n} sticks out: {r}");
    }
    key(&mut h, Modifiers::NONE, Key::F1);
    shot(&mut h, "phone-help");
}

fn shot(h: &mut H, name: &str) {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join("shots");
    std::fs::create_dir_all(&d).unwrap();
    h.render().unwrap().save(d.join(format!("{name}.png"))).unwrap();
}
fn app(h: &mut H) -> &mut App {
    &mut h.state_mut().app
}
fn press(h: &mut H, name: &str) {
    h.get_by_label(name).click();
    h.run_steps(3);
}
fn key(h: &mut H, m: Modifiers, k: Key) {
    h.key_press_modifiers(m, k);
    h.run_steps(3);
}
fn volume(h: &mut H) -> f64 {
    let a = app(h);
    assert_eq!(a.builder.errors(), &[]);
    a.shown.iter().map(|s| s.body.solid.volume()).sum()
}
fn near(a: f64, b: f64) {
    assert!((a - b).abs() <= 0.01 * b.abs(), "{a} is not {b}");
}
/// The area of the 3D view.
fn view(h: &H) -> Rect {
    h.ctx.read_response(eframe::egui::Id::unique("view")).unwrap().rect
}
/// Where a point of the model is on the screen.
fn at(h: &mut H, p: [f64; 3]) -> Pos2 {
    let r = view(h);
    app(h).cam.project(DVec3::from_array(p), r).unwrap()
}
fn button(h: &mut H, p: Pos2, down: bool, m: Modifiers) {
    h.event_modifiers(Event::PointerButton { pos: p, button: PointerButton::Primary, pressed: down, modifiers: m }, m);
    h.run_steps(1);
}
fn click(h: &mut H, p: Pos2, m: Modifiers) {
    h.event(Event::PointerMoved(p));
    h.run_steps(1);
    button(h, p, true, m);
    button(h, p, false, m);
    // Two clicks in a row must not count as a double click.
    h.run_steps(12);
}
fn drag(h: &mut H, a: Pos2, b: Pos2) {
    h.event(Event::PointerMoved(a));
    h.run_steps(1);
    button(h, a, true, Modifiers::NONE);
    for i in 1..=5 {
        h.event(Event::PointerMoved(a + (b - a) * i as f32 / 5.0));
        h.run_steps(1);
    }
    button(h, b, false, Modifiers::NONE);
    h.run_steps(12);
}
fn write(h: &mut H, field: &str, text: &str) {
    h.get_by_label(field).click();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(Event::Text(text.into()));
    h.run_steps(3);
}

#[test]
fn a_block_with_a_hole_and_a_fillet() {
    let mut h = start();
    shot(&mut h, "start");
    h.get_all_by_label("Box").next().unwrap().click();
    h.run_steps(4);
    near(volume(&mut h), 8000.0);
    write(&mut h, "Width (X)", "40");
    near(volume(&mut h), 16000.0);
    assert!(app(&mut h).dirty());

    // Click the top, then make a hole there.
    app(&mut h).fit = true;
    h.run_steps(3);
    let p = at(&mut h, [10.0, 3.0, 20.0]);
    click(&mut h, p, Modifiers::NONE);
    assert_eq!(app(&mut h).faces.len(), 1);
    shot(&mut h, "face");
    press(&mut h, "Hole");
    near(volume(&mut h), 16000.0 - PI * 6.25 * 20.0);
    let hole = app(&mut h).doc.features[1].kind.clone();
    assert!(matches!(hole, Kind::Hole { x, y, .. } if x == 10.0.into() && y == 3.0.into()));
    // Pull it along X.
    let a = at(&mut h, [10.0, 3.0, 20.0]);
    let dir = (at(&mut h, [11.0, 3.0, 20.0]) - a).normalized();
    let to = at(&mut h, [15.0, 3.0, 20.0]) - a;
    drag(&mut h, a + dir * 40.0, a + dir * 40.0 + to);
    let hole = app(&mut h).doc.features[1].kind.clone();
    assert!(matches!(&hole, Kind::Hole { x, .. } if *x == 15.0.into()), "{hole:?}");
    shot(&mut h, "hole");

    // Two edges, with Shift.
    let before = volume(&mut h);
    let (p, q) = (at(&mut h, [-5.0, -10.0, 20.0]), at(&mut h, [20.0, 2.0, 20.0]));
    click(&mut h, p, Modifiers::NONE);
    click(&mut h, q, Modifiers::SHIFT);
    assert_eq!(app(&mut h).edges.len(), 2);
    h.get_by_label("90°");
    h.get_by_label("0 mm");
    key(&mut h, Modifiers::NONE, Key::R);
    let cut = (before - volume(&mut h)) / ((1.0 - PI / 4.0) * 4.0 * 59.0);
    assert!((0.97..1.03).contains(&cut), "{cut}");
    shot(&mut h, "fillet");

    // One step back for each thing done, and forward again.
    let end = volume(&mut h);
    key(&mut h, Modifiers::COMMAND, Key::Z);
    near(volume(&mut h), before);
    for _ in 0..4 {
        key(&mut h, Modifiers::COMMAND, Key::Z);
    }
    assert!(app(&mut h).doc.features.is_empty() && !app(&mut h).can_undo() && !app(&mut h).dirty());
    for _ in 0..5 {
        key(&mut h, Modifiers::COMMAND, Key::Y);
    }
    near(volume(&mut h), end);
}

#[test]
fn a_sketch_is_drawn_and_extruded() {
    let mut h = start();
    press(&mut h, "Sketch from above");
    let (a, b) = (at(&mut h, [-20.0, -10.0, 0.0]), at(&mut h, [20.0, 10.0, 0.0]));
    drag(&mut h, a, b);
    h.get_all_by_label("Circle").next().unwrap().click();
    h.run_steps(2);
    let (a, b) = (at(&mut h, [10.0, 0.0, 0.0]), at(&mut h, [14.0, 0.0, 0.0]));
    drag(&mut h, a, b);
    // A triangle with lines.
    press(&mut h, "Lines");
    for p in [[-15.0, -5.0, 0.0], [-5.0, -5.0, 0.0], [-10.0, 5.0, 0.0], [-15.0, -5.0, 0.0]] {
        let p = at(&mut h, p);
        click(&mut h, p, Modifiers::NONE);
    }
    shot(&mut h, "sketch");
    let shapes = app(&mut h).doc.features[0].kind.sketch().unwrap().1.clone();
    assert_eq!(shapes.iter().map(|s| s.hole).collect::<Vec<_>>(), [false, true, true]);
    assert_eq!(shapes[0].form, Form::Rect { x: 0.0.into(), y: 0.0.into(), w: 40.0.into(), h: 20.0.into(), round: 0.0.into() });
    // Move the circle, then change it by its grip.
    press(&mut h, "Select");
    let (a, b) = (at(&mut h, [10.0, 1.0, 0.0]), at(&mut h, [12.0, 1.0, 0.0]));
    drag(&mut h, a, b);
    let (a, b) = (at(&mut h, [16.0, 0.0, 0.0]), at(&mut h, [15.0, 0.0, 0.0]));
    drag(&mut h, a, b);
    let c = app(&mut h).doc.features[0].kind.sketch().unwrap().1[1].form.clone();
    assert_eq!(c, Form::Circle { x: 12.0.into(), y: 0.0.into(), d: 6.0.into() });
    press(&mut h, "Finish sketch");
    let area = 800.0 - PI * 9.0 - 50.0;
    near(volume(&mut h), area * 10.0);
    shot(&mut h, "extrude");
    // Pull the depth.
    let p = at(&mut h, [0.0, 0.0, 10.0]);
    let q = at(&mut h, [0.0, 0.0, 25.0]);
    let grab = (q - p).normalized() * 40.0;
    drag(&mut h, p + grab, q + grab);
    near(volume(&mut h), area * 25.0);
    // An empty sketch leaves nothing behind.
    app(&mut h).deselect();
    app(&mut h).add_sketch(Plane::Front(0.0.into()), true);
    h.run_steps(3);
    press(&mut h, "Finish sketch");
    assert_eq!(app(&mut h).doc.features.len(), 1);
}

#[test]
fn parameters_drive_the_model() {
    let mut h = start();
    press(&mut h, "Add parameter");
    write(&mut h, "Name 1", "wide");
    write(&mut h, "Value 1", "30");
    h.get_all_by_label("Box").next().unwrap().click();
    h.run_steps(3);
    write(&mut h, "Width (X)", "wide * 2");
    near(volume(&mut h), 60.0 * 400.0);
    write(&mut h, "Value 1", "10");
    near(volume(&mut h), 20.0 * 400.0);
    // A mistake keeps the program usable and is shown.
    write(&mut h, "Width (X)", "wide *");
    assert_eq!(app(&mut h).builder.errors().len(), 1);
    shot(&mut h, "error");
    // The cursor is still in the field.
    h.event(Event::Text(" 3".into()));
    h.run_steps(3);
    near(volume(&mut h), 30.0 * 400.0);
    write(&mut h, "Width (X)", "wide * 3");
    near(volume(&mut h), 30.0 * 400.0);
    // All typing in one field is one step.
    key(&mut h, Modifiers::NONE, Key::Tab);
    app(&mut h).undo(true);
    h.run_steps(2);
    near(volume(&mut h), 20.0 * 400.0);
}

#[test]
fn files_are_saved_opened_and_guarded() {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join("files");
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let file = d.join("part.hexacad");
    let mut h = start();
    h.get_all_by_label("Cylinder").next().unwrap().click();
    h.run_steps(3);
    let v = volume(&mut h);
    assert!(app(&mut h).save_to(&file) && !app(&mut h).dirty());
    write(&mut h, "Height", "50");
    app(&mut h).guard(hexacad::ui::app::Next::New);
    h.run_steps(3);
    shot(&mut h, "unsaved");
    press(&mut h, "Don't save");
    assert!(app(&mut h).doc.features.is_empty());
    app(&mut h).open(&file);
    h.run_steps(3);
    near(volume(&mut h), v);
    // A mesh from another program joins as a body of its own.
    let stl = d.join("other.stl");
    let bodies: Vec<Body> = app(&mut h).shown.iter().map(|s| s.body.clone()).collect();
    std::fs::write(&stl, hexacad::io::export("stl", &bodies).unwrap()).unwrap();
    app(&mut h).arrive(&stl, true);
    h.run_steps(3);
    assert_eq!(app(&mut h).shown.len(), 2);
    app(&mut h).arrive(Path::new("missing.hexacad"), false);
    assert!(matches!(app(&mut h).dialog, Dialog::Message(_)));
}

#[test]
fn a_whole_part_in_both_themes() {
    let mut h = start();
    let a = app(&mut h);
    let base = a.doc.add(Kind::Box { size: [80.0.into(), 60.0.into(), 8.0.into()], round: 8.0.into() });
    let top = hexacad::geom::face_id(base, 0, 1);
    let hole = a.doc.add(Kind::Hole { face: top, x: 32.0.into(), y: 22.0.into(), d: 5.0.into(), depth: 8.0.into(), through: true, head: Head::Bore, head_d: 9.0.into(), head_depth: 4.0.into() });
    a.doc.get_mut(hole).unwrap().op = Op::Cut;
    let zero = || Num::from(0.0);
    let m = a.doc.add(Kind::Mirror { of: hole, axis: Axis::X, at: zero() });
    a.doc.add(Kind::Mirror { of: hole, axis: Axis::Y, at: zero() });
    a.doc.add(Kind::Mirror { of: m, axis: Axis::Y, at: zero() });
    let c = a.doc.add(Kind::Cylinder { d: 34.0.into(), top: Num::default(), h: 30.0.into() });
    a.doc.get_mut(c).unwrap().at[2] = 8.0.into();
    let bore = a.doc.add(Kind::Cylinder { d: 22.0.into(), top: Num::default(), h: 60.0.into() });
    let f = a.doc.get_mut(bore).unwrap();
    (f.op, f.at[2]) = (Op::Cut, Num::from(-5.0));
    a.build();
    let edge = |a: &App, z: f64, d: f64| {
        let s = &a.shown[0];
        s.edges.iter().find(|e| e.circle(&s.body.solid).is_some_and(|x| (x - d).abs() < 0.1) && (s.body.solid.pos[e.pts[0] as usize].z - z).abs() < 0.01).map(|e| hexacad::ui::app::edge_ref(e, &s.body.solid)).unwrap()
    };
    let (foot, rim) = (edge(a, 8.0, 34.0), edge(a, 38.0, 34.0));
    a.doc.add(Kind::Round { edges: vec![foot], r: 4.0.into() });
    a.doc.add(Kind::Chamfer { edges: vec![rim], d: 1.5.into() });
    a.fit = true;
    h.run_steps(4);
    assert!(volume(&mut h) > 0.0);
    shot(&mut h, "part");
    app(&mut h).settings.dark = Some(false);
    app(&mut h).settings.perspective = true;
    app(&mut h).select(base);
    h.run_steps(4);
    shot(&mut h, "part-light");
    key(&mut h, Modifiers::NONE, Key::F1);
    shot(&mut h, "help");
    // The smallest window.
    h.set_size(vec2(760.0, 480.0));
    app(&mut h).dialog = Dialog::None;
    h.run_steps(4);
    shot(&mut h, "small");
}

#[test]
fn looks_inside() {
    let mut h = start();
    h.get_all_by_label("Box").next().unwrap().click();
    h.run_steps(8);
    // The flat colour of the inside.
    let count = |h: &mut H| h.render().unwrap().pixels().filter(|p| p[0] as i32 - p[2] as i32 > 60).count();
    let whole = count(&mut h);
    app(&mut h).cut_open();
    h.run_steps(4);
    shot(&mut h, "section");
    let cut = count(&mut h);
    assert!(cut > whole + 2000, "{cut} {whole}");
    // The properties have a Z too.
    h.get_all_by_label("Z").find(|n| n.rect().bottom() < 130.0).unwrap().click();
    h.run_steps(3);
    assert_eq!(app(&mut h).section.unwrap().0, 2);
    press(&mut h, "Flip");
    shot(&mut h, "section-z");
    press(&mut h, "Close");
    assert_eq!(app(&mut h).section, None);
}

#[test]
fn commands_are_found_by_name() {
    let mut h = start();
    let type_in = |h: &mut H, t: &str| {
        key(h, Modifiers::COMMAND, Key::K);
        h.event(Event::Text(t.into()));
        h.run_steps(3);
    };
    // "ball" is not its name, but stands in what it does.
    type_in(&mut h, "ball");
    shot(&mut h, "search");
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(app(&mut h).dialog, Dialog::None);
    assert!(matches!(app(&mut h).doc.features[0].kind, Kind::Sphere { .. }));
    // Digits and letters go into the field, not to the view or the tools.
    type_in(&mut h, "view: top");
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert!(app(&mut h).cam_goal.is_some() || app(&mut h).cam.pitch > 1.5);
    type_in(&mut h, "extrude");
    key(&mut h, Modifiers::NONE, Key::ArrowDown);
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert!(app(&mut h).sketch.is_some());
    // In a sketch there are other tools.
    type_in(&mut h, "rect");
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert!(app(&mut h).sketch.as_ref().unwrap().tool == hexacad::ui::app::Tool::Rect);
    type_in(&mut h, "zzzz");
    h.get_by_label("Nothing has this name.");
    key(&mut h, Modifiers::NONE, Key::Escape);
    assert_eq!(app(&mut h).dialog, Dialog::None);
    h.set_size(vec2(390.0, 800.0));
    h.run_steps(6);
    app(&mut h).end_sketch();
    app(&mut h).dialog = Dialog::Search;
    h.run_steps(3);
    assert!(h.query_all_by_label("Box").count() > 0);
    shot(&mut h, "phone-search");
}

#[test]
fn a_drawing_becomes_a_body() {
    let mut h = start();
    let d = std::env::temp_dir().join(format!("hexacad-svg-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let file = d.join("gear.svg");
    // A gear with a round hole, and a word that cannot be taken over.
    let teeth: String = (0..48).map(|i| {
        let (a, r) = ((i as f64 + 0.5) / 48.0 * std::f64::consts::TAU, if i / 2 % 2 == 0 { 40.0 } else { 32.0 });
        format!("{:.3},{:.3} ", 50.0 + r * a.cos(), 50.0 + r * a.sin())
    }).collect();
    let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100"><polygon points="{teeth}"/><circle cx="50" cy="50" r="10" fill="white"/><text>Gear</text></svg>"#);
    std::fs::write(&file, svg).unwrap();
    app(&mut h).arrive(&file, true);
    h.run_steps(4);
    shot(&mut h, "drawing");
    let one = volume(&mut h);
    assert!((14_000.0..23_000.0).contains(&one), "{one}");
    assert_eq!(app(&mut h).doc.features[0].name, "gear");
    // Into an open sketch it goes as more shapes.
    let id = app(&mut h).doc.features[0].id;
    app(&mut h).start_sketch(id);
    app(&mut h).arrive(&file, true);
    h.run_steps(3);
    shot(&mut h, "drawing_sketch");
    assert_eq!(app(&mut h).doc.features.len(), 1);
    assert_eq!(app(&mut h).doc.features[0].kind.sketch().unwrap().1.len(), 4);
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn text_on_a_face() {
    let mut h = start();
    h.get_all_by_label("Box").next().unwrap().click();
    h.run_steps(4);
    write(&mut h, "Width (X)", "60");
    app(&mut h).fit = true;
    h.run_steps(3);
    let block = volume(&mut h);
    let p = at(&mut h, [10.0, 3.0, 20.0]);
    click(&mut h, p, Modifiers::NONE);
    press(&mut h, "Text here");
    // Nothing written: it says so and stays open.
    press(&mut h, "Add text");
    h.get_by_label_contains("Write something first");
    write(&mut h, "Writing", "Bob 8");
    write(&mut h, "Capitals (mm)", "12");
    shot(&mut h, "text-dialog");
    press(&mut h, "Add text");
    let up = volume(&mut h) - block;
    assert!((150.0..700.0).contains(&up), "{up}");
    let names: Vec<String> = app(&mut h).doc.features.iter().map(|f| f.name.clone()).collect();
    assert_eq!(names[1], "Text Bob");
    // All of it is on the block, so nothing hangs over.
    let (a, b) = app(&mut h).bounds().unwrap();
    assert!((b.z - 22.0).abs() < 1e-6 && (b.x - a.x - 60.0).abs() < 1e-6, "{a} {b}");
    shot(&mut h, "text");
    // The same letters cut in take away as much.
    app(&mut h).undo(true);
    h.run_steps(4);
    near(volume(&mut h), block);
    let p = at(&mut h, [10.0, 3.0, 20.0]);
    click(&mut h, p, Modifiers::NONE);
    let w = hexacad::ui::dialogs::Writing { text: "Bob 8".into(), high: 12.0.into(), cut: true, ..Default::default() };
    app(&mut h).letter(&w).unwrap();
    h.run_steps(4);
    let down = block - volume(&mut h);
    assert!((down - up).abs() < 1e-3, "{down} {up}");
    shot(&mut h, "text-cut");
    // Alone it is a body, and in a sketch with a plate the letters are holes.
    app(&mut h).deselect();
    app(&mut h).faces.clear();
    app(&mut h).letter(&w).unwrap();
    h.run_steps(4);
    assert_eq!(app(&mut h).builder.bodies().len(), 2);
    app(&mut h).add_sketch(Plane::Top(100.0.into()), false);
    h.run_steps(3);
    let id = app(&mut h).sketch.as_ref().unwrap().feature;
    let plate = hexacad::model::Shape { hole: false, form: Form::Rect { x: 0.0.into(), y: 0.0.into(), w: 80.0.into(), h: 30.0.into(), round: 0.0.into() } };
    app(&mut h).doc.get_mut(id).unwrap().kind.shapes_mut().unwrap().push(plate);
    app(&mut h).letter(&w).unwrap();
    press(&mut h, "Finish sketch");
    assert!(app(&mut h).builder.errors().is_empty());
    let holes = app(&mut h).doc.get(id).unwrap().kind.sketch().unwrap().1.iter().filter(|s| s.hole).count();
    assert_eq!(holes, 4);
}

#[test]
fn a_screw_and_its_hole() {
    let mut h = start();
    h.get_all_by_label("Box").next().unwrap().click();
    h.run_steps(4);
    let block = volume(&mut h);
    app(&mut h).fit = true;
    h.run_steps(3);
    let p = at(&mut h, [5.0, 3.0, 20.0]);
    click(&mut h, p, Modifiers::NONE);
    press(&mut h, "Thread");
    press(&mut h, "Hole with a thread");
    h.run_steps(4);
    let gone = block - volume(&mut h);
    // Between the rods with the smallest and the largest diameter, 15 mm deep.
    assert!(gone > PI * 4.3 * 4.3 * 15.0 && gone < PI * 5.2 * 5.2 * 15.0, "{gone}");
    assert!(app(&mut h).builder.errors().is_empty());
    shot(&mut h, "thread_hole");
    app(&mut h).deselect();
    app(&mut h).faces.clear();
    app(&mut h).add_thread(false);
    let id = app(&mut h).feature.unwrap();
    let f = app(&mut h).doc.get_mut(id).unwrap();
    (f.op, f.at[0]) = (hexacad::model::Op::New, 30.0.into());
    app(&mut h).fit = true;
    h.run_steps(5);
    shot(&mut h, "thread_rod");
    assert_eq!(app(&mut h).builder.bodies().len(), 2);
}
