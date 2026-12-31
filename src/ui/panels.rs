//! Menus, the toolbar, the lists on the left, the properties on the right and the status line.

use super::app::{App, Next, Tool};
use super::dialogs::Dialog;
use super::theme::{self, keys};
use crate::expr::{Num, Values, short};
use crate::geom::DVec3;
use crate::model::{self, Axis, Feature, Form, Head, Kind, Op, Param, Plane, Shape};
use crate::view::{ISO, grid_step};
use eframe::egui::{self, Align, Button, Color32, FontId, Key, Layout, Popup, Pos2, Rect, Response, RichText, ScrollArea, Sense, TextEdit, Ui, Role, WidgetInfo, vec2};
use hexa_ui::{CAD, primary};
use std::f64::consts::FRAC_PI_2;

/// Drawings can have hundreds of corners, too many to list.
const MANY: usize = 40;

pub const VIEWS: [(&str, f64, f64); 4] = [("Slanted", ISO.0, ISO.1), ("Front", 0.0, 0.0), ("Right", FRAC_PI_2, 0.0), ("Top", 0.0, FRAC_PI_2)];

fn item(ui: &mut Ui, on: bool, name: &str, key: &str) -> bool {
    ui.add_enabled(on, Button::new(name).shortcut_text(keys(key))).clicked()
}

pub fn menu(app: &mut App, ui: &mut Ui) {
    egui::MenuBar::new().ui(ui, |ui| {
        ui.menu_button("File", |ui| {
            if item(ui, true, "New", "Ctrl+N") {
                app.guard(Next::New);
            }
            if item(ui, true, "Open…", "Ctrl+O") {
                app.guard(Next::Open(None));
            }
            if item(ui, true, "Save", "Ctrl+S") {
                app.save(false);
            }
            if item(ui, true, "Save as…", "Ctrl+Shift+S") {
                app.save(true);
            }
            ui.separator();
            if item(ui, true, "Import STL, OBJ or SVG…", "") {
                app.ask_open(true);
            }
            ui.menu_button("Export", |ui| {
                for (name, ext, key) in [("STL, for 3D printing…", "stl", "Ctrl+E"), ("3MF, with colours…", "3mf", ""), ("OBJ…", "obj", "")] {
                    if item(ui, true, name, key) {
                        app.export(ext);
                    }
                }
            });
            if cfg!(not(target_arch = "wasm32")) {
                ui.separator();
                if item(ui, true, "Quit", "") {
                    app.guard(Next::Quit);
                }
            }
        });
        ui.menu_button("Edit", |ui| {
            if item(ui, app.can_undo(), "Undo", "Ctrl+Z") {
                app.undo(true);
            }
            if item(ui, app.can_redo(), "Redo", "Ctrl+Y") {
                app.undo(false);
            }
            ui.separator();
            let some = app.feature.is_some();
            if item(ui, some, "Duplicate", "Ctrl+D") {
                app.duplicate();
            }
            if item(ui, some, "Delete", "Delete") {
                app.delete();
            }
        });
        ui.menu_button("View", |ui| {
            for (i, (name, yaw, pitch)) in VIEWS.into_iter().enumerate() {
                if item(ui, true, name, &i.to_string()) {
                    app.look(yaw, pitch);
                }
            }
            if item(ui, true, "Show everything", "F") {
                app.fit = true;
            }
            ui.separator();
            ui.checkbox(&mut app.settings.perspective, "Perspective");
            ui.checkbox(&mut app.settings.grid, "Grid");
            ui.checkbox(&mut app.settings.snap, "Snap to the grid");
            ui.checkbox(&mut app.settings.edges, "Edges");
            let mut open = app.section.is_some();
            if ui.add_enabled(open || app.bounds().is_some(), egui::Checkbox::new(&mut open, "Section")).on_hover_text("Looks inside").changed() {
                app.cut_open();
            }
            ui.separator();
            ui.menu_button("Theme", |ui| {
                for (name, v) in [("Dark", Some(true)), ("Light", Some(false)), ("Like the system", None)] {
                    ui.radio_value(&mut app.settings.dark, v, name);
                }
            });
            let mut on = app.animated();
            if ui.checkbox(&mut on, "Animations").changed() {
                app.settings.motion = Some(on);
            }
        });
        ui.menu_button("Help", |ui| {
            if item(ui, true, "Search all commands", "Ctrl+K") {
                app.dialog = Dialog::Search;
            }
            if item(ui, true, "Mouse and keys", "F1") {
                app.dialog = Dialog::Help;
            }
        });
        if app.narrow {
            ui.separator();
            if ui.add_enabled(app.can_undo(), Button::new("Undo")).clicked() {
                app.undo(true);
            }
            if ui.add_enabled(app.can_redo(), Button::new("Redo")).clicked() {
                app.undo(false);
            }
            if ui.add_enabled(app.feature.is_some(), Button::new("Delete")).clicked() {
                app.delete();
            }
            return;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.add(Button::new("Fit").frame(false)).on_hover_text("Show everything (F)").clicked() {
                app.fit = true;
            }
            for (i, (name, yaw, pitch)) in VIEWS.into_iter().enumerate().rev() {
                if ui.add(Button::new(name).frame(false)).on_hover_text(format!("View: {name} ({i})")).clicked() {
                    app.look(yaw, pitch);
                }
            }
        });
    });
}

/// A button with a picture above its name.
fn tile(ui: &mut Ui, sign: &str, name: &str, tip: &str, on: bool) -> Response {
    let font = FontId::proportional(11.5);
    let g = ui.painter().layout_no_wrap(name.into(), font, Color32::PLACEHOLDER);
    let (r, resp) = ui.allocate_exact_size(vec2((g.size().x + 14.0).max(46.0), 42.0), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, name));
    let v = ui.style().interact(&resp);
    let c = v.text_color();
    let fill = if on { Some(ui.visuals().selection.bg_fill) } else { (resp.hovered() || resp.has_focus()).then_some(v.weak_bg_fill) };
    if let Some(f) = fill {
        ui.painter().rect_filled(r, 6.0, f);
    }
    theme::sign(ui.painter(), Rect::from_center_size(Pos2::new(r.center().x, r.top() + 14.0), vec2(18.0, 18.0)), sign, c);
    ui.painter().galley_with_override_text_color(Pos2::new(r.center().x - g.size().x / 2.0, r.top() + 25.0), g, c);
    resp.on_hover_text(keys(tip))
}

pub fn toolbar(app: &mut App, ui: &mut Ui) {
    // On a phone the tools are in one line that can be swiped.
    let line = Layout::left_to_right(Align::Center).with_main_wrap(!app.narrow);
    ui.with_layout(line, |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        if let Some(s) = &mut app.sketch {
            for (t, name, tip) in [
                (Tool::Select, "Select", "Choose and move shapes"),
                (Tool::Rect, "Rectangle", "Drag from corner to corner"),
                (Tool::Circle, "Circle", "Drag from the middle"),
                (Tool::Polygon, "Polygon", "Drag from the middle to a corner"),
                (Tool::Slot, "Slot", "Drag from one round end to the other"),
                (Tool::Path, "Lines", "Click each corner, then the first one again"),
            ] {
                if tile(ui, name, name, tip, s.tool == t).clicked() {
                    s.tool = t;
                    s.pts.clear();
                }
            }
            if tile(ui, "Text", "Text", "Letters. In another shape they become holes.", false).clicked() {
                app.dialog = Dialog::Text(Default::default());
            }
            ui.separator();
            if hexa_ui::primary_sized(ui, &CAD, "Finish sketch", vec2(110.0, 32.0)).clicked() {
                app.end_sketch();
            }
            return;
        }
        for (name, tip, kind) in [
            ("Box", "A box. Its edges can be rounded.", Kind::cube()),
            ("Cylinder", "A cylinder", Kind::cylinder()),
            ("Cone", "A cone, with or without a tip", Kind::Cylinder { d: 20.0.into(), top: 0.0.into(), h: 20.0.into() }),
            ("Sphere", "A sphere", Kind::Sphere { d: 20.0.into() }),
            ("Ring", "A ring with a round cross-section", Kind::Ring { d: 30.0.into(), thick: 6.0.into() }),
        ] {
            if tile(ui, name, name, tip, false).clicked() {
                app.add_solid(kind);
            }
        }
        let r = tile(ui, "Thread", "Thread", "A metric screw thread, outside or in a hole", false);
        Popup::menu(&r).show(|ui| {
            if ui.button("Rod with a thread").clicked() {
                app.add_thread(false);
            }
            if ui.button("Hole with a thread").on_hover_text("Goes down into the chosen face").clicked() {
                app.add_thread(true);
            }
        });
        ui.separator();
        for (name, tip, revolve) in [("Extrude", "Draw a sketch and give it a depth. On a chosen flat face, or on a plane.", false), ("Revolve", "Draw a sketch and turn it around an axis", true)] {
            let r = tile(ui, name, name, tip, false);
            if let Some((f, _)) = app.flat_face() {
                if r.clicked() {
                    app.add_sketch(Plane::Face(f), revolve);
                }
                continue;
            }
            Popup::menu(&r).show(|ui| {
                ui.label(RichText::new("Draw on").weak());
                for (name, p) in [("Top plane", Plane::Top as fn(Num) -> Plane), ("Front plane", Plane::Front), ("Right plane", Plane::Right)] {
                    if ui.button(name).clicked() {
                        app.add_sketch(p(0.0.into()), revolve);
                    }
                }
                ui.label(RichText::new("or click a flat face first").weak());
            });
        }
        if tile(ui, "Text", "Text", "Letters on the chosen flat face, raised or cut in, or as a body of their own", false).clicked() {
            app.dialog = Dialog::Text(Default::default());
        }
        if tile(ui, "Hole", "Hole", "A hole in the chosen flat face, also for screw heads (H)", false).clicked() {
            app.add_hole();
        }
        ui.separator();
        if tile(ui, "Fillet", "Fillet", "Round the chosen edges (R)", false).clicked() {
            app.add_soft(true);
        }
        if tile(ui, "Chamfer", "Chamfer", "Cut the chosen edges off (C)", false).clicked() {
            app.add_soft(false);
        }
        if tile(ui, "Shell", "Shell", "Hollow out. The chosen faces become openings.", false).clicked() {
            app.add_shell();
        }
        ui.separator();
        if tile(ui, "Row", "Row", "Repeat the selected feature in a line", false).clicked() {
            app.add_pattern(|of| Kind::Row { of, step: [30.0.into(), 0.0.into(), 0.0.into()], n: 3.0.into() });
        }
        if tile(ui, "Circle pattern", "Circle", "Repeat the selected feature around an axis", false).clicked() {
            app.add_pattern(|of| Kind::Circle { of, axis: Axis::Z, center: [0.0.into(), 0.0.into(), 0.0.into()], angle: 360.0.into(), n: 6.0.into() });
        }
        if tile(ui, "Mirror", "Mirror", "Repeat the selected feature as a mirror image", false).clicked() {
            app.add_pattern(|of| Kind::Mirror { of, axis: Axis::X, at: 0.0.into() });
        }
        ui.separator();
        if tile(ui, "Move", "Move", "Move, turn or scale a whole body", false).clicked() {
            app.add_move();
        }
    });
}

/// A field for a size. Arrow keys change plain numbers by 1.
fn field(ui: &mut Ui, v: &Values, name: &str, n: &mut Num, empty: &str) {
    let ok = if n.0.trim().is_empty() && !empty.is_empty() { Ok(0.0) } else { model::show(n, v) };
    let calc = n.plain().is_none() && ok.is_ok() && !n.0.trim().is_empty();
    let note = calc.then(|| format!("= {}", short(*ok.as_ref().unwrap())));
    let w = ui.available_width() - if note.is_some() { 68.0 } else { 0.0 };
    // A name of its own keeps the cursor in the field when something appears above it.
    let mut e = TextEdit::singleline(&mut n.0).id_salt(name).desired_width(w.max(40.0)).hint_text(empty);
    if ok.is_err() {
        e = e.text_color(ui.visuals().error_fg_color);
    }
    let r = ui.add(e);
    r.ctx.accesskit_node_builder(r.id, |a| a.set_label(name));
    if r.has_focus()
        && let Some(x) = n.plain()
    {
        let d = ui.input(|i| i.key_pressed(Key::ArrowUp) as i32 - i.key_pressed(Key::ArrowDown) as i32);
        if d != 0 {
            *n = (x + d as f64).into();
        }
    }
    if let Err(e) = &ok {
        r.on_hover_text(e);
    }
    if let Some(t) = note {
        ui.label(RichText::new(t).weak().small());
    }
}
fn row(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(92.0, ui.spacing().interact_size.y), Sense::hover());
        ui.painter().with_clip_rect(r).text(r.left_center(), egui::Align2::LEFT_CENTER, name, FontId::proportional(13.0), ui.visuals().weak_text_color());
        add(ui);
    });
}
pub fn num(ui: &mut Ui, v: &Values, name: &str, n: &mut Num) {
    row(ui, name, |ui| field(ui, v, name, n, ""));
}
/// Three short fields next to each other.
fn three(ui: &mut Ui, v: &Values, name: &str, n: &mut [Num; 3]) {
    ui.label(RichText::new(name).weak());
    for (i, n) in n.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.colored_label(theme::AXES[i], ["X", "Y", "Z"][i]);
            field(ui, v, &format!("{name} {}", ["X", "Y", "Z"][i]), n, "");
        });
    }
}
fn pick<T: PartialEq + Copy>(ui: &mut Ui, name: &str, now: &mut T, all: &[(T, &str)]) -> bool {
    let old = *now;
    row(ui, name, |ui| {
        let t = all.iter().find(|a| a.0 == *now).map_or("", |a| a.1);
        egui::ComboBox::from_id_salt(name).selected_text(t).width(ui.available_width()).show_ui(ui, |ui| {
            for (v, t) in all {
                ui.selectable_value(now, *v, *t);
            }
        });
    });
    old != *now
}
fn head(ui: &mut Ui, t: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(t).font(FontId::new(13.0, egui::FontFamily::Name(hexa_ui::BOLD.into()))));
}

pub fn model(app: &mut App, ui: &mut Ui) {
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        head(ui, "Features");
        if app.doc.features.is_empty() {
            ui.label(RichText::new("Nothing yet").weak());
        }
        enum Do {
            Edit(u64),
            Move(u64, bool),
            Copy(u64),
            Delete(u64),
        }
        let mut act = None;
        let errors = app.builder.errors().to_vec();
        let n = app.doc.features.len();
        for i in 0..n {
            let f = &app.doc.features[i];
            let (id, name, on, title) = (f.id, f.name.clone(), f.on, f.kind.title());
            let sketch = f.kind.sketch().is_some();
            let error = errors.iter().find(|e| e.0 == id).map(|e| e.1.clone());
            let chosen = app.feature == Some(id);
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 25.0), Sense::click());
            resp.widget_info(|| WidgetInfo::selected(Role::Button, true, chosen, &name));
            let v = ui.visuals();
            let c = if error.is_some() { v.error_fg_color } else if on { v.text_color() } else { v.weak_text_color().gamma_multiply(0.6) };
            let fill = if chosen { Some(v.selection.bg_fill) } else { resp.hovered().then_some(v.widgets.hovered.weak_bg_fill) };
            if let Some(b) = fill {
                ui.painter().rect_filled(r, 5.0, b);
            }
            theme::sign(ui.painter(), Rect::from_center_size(r.left_center() + vec2(15.0, 0.0), vec2(15.0, 15.0)), title, c);
            let text = if on { RichText::new(&name) } else { RichText::new(&name).strikethrough() };
            let g = egui::WidgetText::from(text.color(c)).into_galley(ui, Some(egui::TextWrapMode::Truncate), r.width() - 40.0, egui::TextStyle::Body);
            ui.painter().galley(r.left_center() + vec2(29.0, -g.size().y / 2.0), g, c);
            if error.is_some() {
                ui.painter().text(r.right_center() - vec2(10.0, 0.0), egui::Align2::CENTER_CENTER, "!", FontId::new(14.0, egui::FontFamily::Name(hexa_ui::BOLD.into())), c);
            }
            if resp.clicked() || resp.secondary_clicked() {
                if app.sketch.as_ref().is_some_and(|s| s.feature != id) {
                    app.end_sketch();
                }
                app.select(id);
            }
            if resp.double_clicked() && sketch {
                act = Some(Do::Edit(id));
            }
            let resp = if let Some(e) = &error { resp.on_hover_text(e) } else { resp };
            resp.context_menu(|ui| {
                if sketch && ui.button("Edit sketch").clicked() {
                    act = Some(Do::Edit(id));
                }
                if ui.button(if on { "Switch off" } else { "Switch on" }).clicked() {
                    app.doc.get_mut(id).unwrap().on = !on;
                }
                if ui.add_enabled(i > 0, Button::new("Move up")).clicked() {
                    act = Some(Do::Move(id, false));
                }
                if ui.add_enabled(i + 1 < n, Button::new("Move down")).clicked() {
                    act = Some(Do::Move(id, true));
                }
                ui.separator();
                if item(ui, true, "Duplicate", "Ctrl+D") {
                    act = Some(Do::Copy(id));
                }
                if item(ui, true, "Delete", "Delete") {
                    act = Some(Do::Delete(id));
                }
            });
        }
        match act {
            Some(Do::Edit(id)) if app.sketch.is_none() => app.start_sketch(id),
            Some(Do::Move(id, down)) => app.shift_feature(id, down),
            Some(Do::Copy(id)) => {
                app.select(id);
                app.duplicate();
            }
            Some(Do::Delete(id)) => {
                app.sketch = None;
                app.select(id);
                app.delete();
            }
            _ => {}
        }

        head(ui, "Parameters");
        let mut gone = None;
        for i in 0..app.doc.params.len() {
            let wrong = app.builder.param_errors.get(&i).cloned();
            let values = &app.builder.values;
            let p = &mut app.doc.params[i];
            ui.push_id(("param", i), |ui| {
                ui.horizontal(|ui| {
                    let mut e = TextEdit::singleline(&mut p.name).id_salt("name").desired_width(70.0).hint_text("name");
                    if wrong.as_ref().is_some_and(|w| w.contains("name")) {
                        e = e.text_color(ui.visuals().error_fg_color);
                    }
                    let r = ui.add(e);
                    r.ctx.accesskit_node_builder(r.id, |a| a.set_label(format!("Name {}", i + 1)));
                    if let Some(w) = &wrong {
                        r.on_hover_text(w);
                    }
                    ui.scope(|ui| {
                        ui.set_max_width((ui.available_width() - 28.0).max(60.0));
                        field(ui, values, &format!("Value {}", i + 1), &mut p.value, "");
                    });
                    if ui.add(Button::new("×").frame(false)).on_hover_text("Delete this parameter").clicked() {
                        gone = Some(i);
                    }
                });
            });
        }
        if let Some(i) = gone {
            app.doc.params.remove(i);
        }
        if ui.button("Add parameter").on_hover_text("A size with a name, to use in any field").clicked() {
            let name = (1..).map(|i| format!("size{i}")).find(|n| !app.doc.params.iter().any(|p| p.name == *n)).unwrap();
            app.doc.params.push(Param { name, value: 10.0.into() });
        }

        if app.sketch.is_none() && !app.shown.is_empty() {
            head(ui, "Bodies");
            let bodies: Vec<(u64, [u8; 3])> = app.shown.iter().map(|s| (s.body.id, s.body.color)).collect();
            for (id, mut color) in bodies {
                let name = app.doc.get(id).map_or("Body".into(), |f| f.name.clone());
                ui.horizontal(|ui| {
                    let mut on = !app.hidden.contains(&id);
                    if ui.color_edit_button_srgb(&mut color).on_hover_text("Colour").changed()
                        && let Some(f) = app.doc.get_mut(id)
                    {
                        f.color = Some(color);
                    }
                    if ui.checkbox(&mut on, name).on_hover_text("Shown. Hidden bodies are not exported.").changed() {
                        if on { app.hidden.remove(&id) } else { app.hidden.insert(id) };
                    }
                });
            }
        }
    });
}

pub fn properties(app: &mut App, ui: &mut Ui) {
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        if let Some(s) = app.sketch.clone() {
            return sketch(app, ui, s.feature, s.shape);
        }
        if !app.edges.is_empty() {
            return edges(app, ui);
        }
        if !app.faces.is_empty() {
            faces(app, ui);
        }
        match app.feature {
            Some(id) => feature(app, ui, id),
            None if app.faces.is_empty() => whole(app, ui),
            None => {}
        }
    });
}

fn info(ui: &mut Ui, name: &str, value: String) {
    row(ui, name, |ui| drop(ui.label(value)));
}
fn whole(app: &mut App, ui: &mut Ui) {
    head(ui, "Model");
    let Some((a, b)) = app.bounds() else {
        ui.label(RichText::new("Add a solid or a sketch from the bar above. Its sizes appear here.").weak());
        return;
    };
    let s = b - a;
    info(ui, "Size", format!("{} × {} × {} mm", short2(s.x), short2(s.y), short2(s.z)));
    let (v, area) = app.visible().fold((0.0, 0.0), |(v, a), s| (v + s.body.solid.volume(), a + s.body.solid.area()));
    info(ui, "Volume", format!("{} cm³", short2(v / 1000.0)));
    info(ui, "Surface", format!("{} cm²", short2(area / 100.0)));
    ui.add_space(6.0);
    ui.label(RichText::new("Click a face or an edge, or choose a feature on the left.").weak());
}
fn short2(v: f64) -> String {
    short((v * 100.0).round() / 100.0)
}
fn edges(app: &mut App, ui: &mut Ui) {
    head(ui, &if app.edges.len() == 1 { "Edge".to_string() } else { format!("{} edges", app.edges.len()) });
    let found: Vec<(f64, Option<f64>)> = app.edges.iter().filter_map(|e| app.find_edge(e)).map(|(i, k)| (&app.shown[i], k)).map(|(s, k)| (s.edges[k].length(&s.body.solid), s.edges[k].circle(&s.body.solid))).collect();
    info(ui, "Length", format!("{} mm", short2(found.iter().map(|f| f.0).sum())));
    if let [(_, Some(d))] = found[..] {
        info(ui, "Diameter", format!("{} mm", short2(d)));
    }
    if let [a, b] = app.edges[..].iter().filter_map(|e| app.find_edge(e)).collect::<Vec<_>>()[..] {
        let line = |(i, k): (usize, usize)| app.shown[i].edges[k].lines(&app.shown[i].body.solid).collect::<Vec<_>>();
        let (p, q) = (line(a), line(b));
        info(ui, "Distance", format!("{} mm", short2(crate::geom::gap(&p, &q))));
        // From middle to middle for holes, and the angle between straight ones.
        match found[..] {
            [(_, Some(_)), (_, Some(_))] => {
                let mid = |l: &[(DVec3, DVec3)]| l.iter().map(|s| (s.0 + s.1) / 2.0 * (s.1 - s.0).length()).sum::<DVec3>() / l.iter().map(|s| (s.1 - s.0).length()).sum::<f64>();
                info(ui, "Middles", format!("{} mm", short2(mid(&p).distance(mid(&q)))));
            }
            _ => {
                if let ([a], [b]) = (&p[..], &q[..]) {
                    let turn = (a.1 - a.0).normalize_or_zero().dot((b.1 - b.0).normalize_or_zero()).abs().min(1.0).acos().to_degrees();
                    info(ui, "Angle", format!("{}°", short2(turn)));
                }
            }
        }
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if primary(ui, &CAD, "Fillet").clicked() {
            app.add_soft(true);
        }
        if ui.button("Chamfer").clicked() {
            app.add_soft(false);
        }
    });
    ui.label(RichText::new("Shift and click adds more edges.").weak());
}
fn faces(app: &mut App, ui: &mut Ui) {
    head(ui, &if app.faces.len() == 1 { "Face".to_string() } else { format!("{} faces", app.faces.len()) });
    let area: f64 = app.shown.iter().map(|s| app.faces.iter().map(|f| s.body.solid.face_area(*f)).sum::<f64>()).sum();
    info(ui, "Area", format!("{} mm²", short2(area)));
    if let [a, b] = app.faces[..] {
        let plane = |f| app.shown.iter().find_map(|s| s.body.solid.plane(f));
        if let (Some((p, n)), Some((q, m))) = (plane(a), plane(b)) {
            if n.cross(m).length() < 1e-4 {
                info(ui, "Distance", format!("{} mm", short2((q - p).dot(n).abs())));
            } else {
                info(ui, "Angle", format!("{}°", short2(180.0 - n.dot(m).clamp(-1.0, 1.0).acos().to_degrees())));
            }
        }
    }
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        if let Some((f, _)) = app.flat_face() {
            if ui.button("Sketch here").clicked() {
                app.add_sketch(Plane::Face(f), false);
            }
            if ui.button("Text here").clicked() {
                app.dialog = Dialog::Text(Default::default());
            }
            if ui.button("Hole here").clicked() {
                app.add_hole();
            }
        }
        if ui.button("Fillet").on_hover_text("Rounds all edges around").clicked() {
            app.add_soft(true);
        }
        if ui.button("Shell").clicked() {
            app.add_shell();
        }
    });
}

fn feature(app: &mut App, ui: &mut Ui, id: u64) {
    let Some(old) = app.doc.get(id) else { return };
    let mut f: Feature = old.clone();
    let v = app.builder.values.clone();
    let v = &v;
    ui.push_id(id, |ui| {
        head(ui, f.kind.title());
        row(ui, "Name", |ui| {
            let r = ui.add(TextEdit::singleline(&mut f.name).id_salt("name").desired_width(f32::INFINITY));
            r.ctx.accesskit_node_builder(r.id, |a| a.set_label("Name"));
        });
        let mut edit = false;
        match &mut f.kind {
            Kind::Box { size, round } => {
                for (n, t) in size.iter_mut().zip(["Width (X)", "Depth (Y)", "Height (Z)"]) {
                    num(ui, v, t, n);
                }
                num(ui, v, "Corner radius", round);
            }
            Kind::Cylinder { d, top, h } => {
                num(ui, v, "Diameter", d);
                row(ui, "Top diameter", |ui| field(ui, v, "Top diameter", top, "the same"));
                num(ui, v, "Height", h);
            }
            Kind::Sphere { d } => num(ui, v, "Diameter", d),
            Kind::Ring { d, thick } => {
                num(ui, v, "Diameter", d);
                num(ui, v, "Thickness", thick);
            }
            Kind::Thread { d, pitch, h, gap } => {
                let now = (d.get(v).unwrap_or(0.0), pitch.get(v).unwrap_or(0.0));
                let size = model::THREADS.iter().position(|t| (t.1, t.2) == now).unwrap_or(99);
                let mut new = size;
                let mut all: Vec<(usize, &str)> = model::THREADS.iter().enumerate().map(|(i, t)| (i, t.0)).collect();
                if size == 99 {
                    all.push((99, "Own"));
                }
                if pick(ui, "Size", &mut new, &all) && let Some(t) = model::THREADS.get(new) {
                    (*d, *pitch) = (t.1.into(), t.2.into());
                }
                num(ui, v, "Diameter", d);
                num(ui, v, "Pitch", pitch);
                num(ui, v, "Length", h);
                num(ui, v, "Gap", gap);
                ui.label(RichText::new("The gap makes it larger all around. A printed hole needs about 0.2 mm, so that a screw fits.").weak().small());
            }
            Kind::Extrude { plane, depth, flip, both, through, .. } => {
                edit = primary(ui, &CAD, "Edit sketch").clicked();
                place(ui, v, plane);
                if !*through {
                    num(ui, v, "Depth", depth);
                }
                ui.checkbox(through, "Through everything");
                ui.checkbox(both, "To both sides");
                if !*both {
                    ui.checkbox(flip, "The other way");
                }
            }
            Kind::Revolve { plane, angle, flat, .. } => {
                edit = primary(ui, &CAD, "Edit sketch").clicked();
                place(ui, v, plane);
                num(ui, v, "Angle", angle);
                pick(ui, "Around", flat, &[(false, "Vertical axis"), (true, "Horizontal axis")]);
            }
            Kind::Hole { x, y, d, depth, through, head, head_d, head_depth, .. } => {
                num(ui, v, "Diameter", d);
                ui.checkbox(through, "Through everything");
                if !*through {
                    num(ui, v, "Depth", depth);
                }
                pick(ui, "Screw head", head, &[(Head::Plain, "None"), (Head::Bore, "Cylinder head"), (Head::Sink, "Countersunk, 90°")]);
                if *head != Head::Plain {
                    num(ui, v, "Head diameter", head_d);
                }
                if *head == Head::Bore {
                    num(ui, v, "Head depth", head_depth);
                }
                num(ui, v, "Across", x);
                num(ui, v, "Up", y);
            }
            Kind::Mesh { scale, .. } | Kind::Move { scale } => num(ui, v, "Scale", scale),
            Kind::Round { edges, r } => {
                num(ui, v, "Radius", r);
                info(ui, "Edges", edges.len().to_string());
            }
            Kind::Chamfer { edges, d } => {
                num(ui, v, "Size", d);
                info(ui, "Edges", edges.len().to_string());
            }
            Kind::Shell { open, wall } => {
                num(ui, v, "Wall", wall);
                info(ui, "Openings", open.len().to_string());
            }
            Kind::Row { step, n, .. } => {
                num(ui, v, "Number", n);
                three(ui, v, "Step", step);
            }
            Kind::Circle { axis, center, angle, n, .. } => {
                num(ui, v, "Number", n);
                num(ui, v, "Angle", angle);
                pick(ui, "Around", axis, &[(Axis::X, "X"), (Axis::Y, "Y"), (Axis::Z, "Z")]);
                three(ui, v, "Center", center);
            }
            Kind::Mirror { axis, at, .. } => {
                pick(ui, "Along", axis, &[(Axis::X, "X"), (Axis::Y, "Y"), (Axis::Z, "Z")]);
                num(ui, v, "Mirror at", at);
            }
        }
        if let Some(s) = f.kind.source() {
            info(ui, "Repeats", app.doc.get(s).map_or("nothing".into(), |s| s.name.clone()));
        }
        if f.kind.placed() {
            three(ui, v, "Position", &mut f.at);
            three(ui, v, "Rotation", &mut f.turn);
        }
        if f.kind.is_shape() && f.kind.source().is_none() {
            head(ui, "Result");
            let ops = [(Op::Join, "Join"), (Op::Cut, "Cut away"), (Op::Common, "Keep the overlap"), (Op::New, "New body")];
            if pick(ui, "Does", &mut f.op, &ops)
                && let Kind::Extrude { plane: Plane::Face(_), flip, .. } = &mut f.kind
            {
                // Cutting goes into the face, joining away from it.
                *flip = f.op == Op::Cut || f.op == Op::Common;
            }
        }
        let bodies: Vec<u64> = app.builder.bodies_before(&app.doc, id).iter().map(|b| b.id).collect();
        let used = (f.kind.is_shape() && f.kind.source().is_none() && f.op != Op::New) || matches!(f.kind, Kind::Shell { .. } | Kind::Move { .. });
        if used && (bodies.len() > 1 || f.body.is_some()) {
            let name = |b: Option<u64>| b.map_or("All bodies".into(), |b| app.doc.get(b).map_or("(gone)".into(), |f| f.name.clone()));
            row(ui, "Body", |ui| {
                egui::ComboBox::from_id_salt("body").selected_text(name(f.body)).width(ui.available_width()).show_ui(ui, |ui| {
                    for b in std::iter::once(None).chain(bodies.into_iter().map(Some)) {
                        ui.selectable_value(&mut f.body, b, name(b));
                    }
                });
            });
        }
        // Last, so that it does not move the field that is being typed in.
        if let Some((_, e)) = app.builder.errors().iter().find(|e| e.0 == id) {
            ui.add_space(6.0);
            ui.colored_label(ui.visuals().error_fg_color, format!("This does not work: {e}."));
        }
        if let Some(n) = app.doc.get_mut(id)
            && *n != f
        {
            *n = f;
        }
        if edit {
            app.start_sketch(id);
        }
    });
}
fn place(ui: &mut Ui, v: &Values, p: &mut Plane) {
    let was = match p {
        Plane::Top(_) => 0,
        Plane::Front(_) => 1,
        Plane::Right(_) => 2,
        Plane::Face(_) => 3,
    };
    let all = [(0, "Top"), (1, "Front"), (2, "Right"), (3, "A face")];
    let d = match p {
        Plane::Top(d) | Plane::Front(d) | Plane::Right(d) => d.clone(),
        Plane::Face(_) => 0.0.into(),
    };
    let mut now = was;
    if pick(ui, "Plane", &mut now, &all[..if was == 3 { 4 } else { 3 }]) {
        *p = [Plane::Top, Plane::Front, Plane::Right][now.min(2)](d);
    }
    if let Plane::Top(d) | Plane::Front(d) | Plane::Right(d) = p {
        num(ui, v, "Distance", d);
    }
}

fn sketch(app: &mut App, ui: &mut Ui, id: u64, shape: Option<usize>) {
    head(ui, "Sketch");
    let v = app.builder.values.clone();
    let v = &v;
    let count = app.doc.get(id).and_then(|f| f.kind.sketch()).map_or(0, |k| k.1.len());
    if let Some((_, e)) = app.builder.errors().iter().find(|e| e.0 == id).filter(|_| count > 0) {
        ui.colored_label(ui.visuals().error_fg_color, format!("This does not work: {e}."));
    }
    let Some(i) = shape else {
        ui.label(RichText::new(if count == 0 { "Choose a shape above and drag in the view." } else { "Click a shape to change its sizes. Dashed shapes are holes." }).weak());
        return;
    };
    let Some(s) = app.doc.get_mut(id).and_then(|f| f.kind.shapes_mut()).and_then(|s| s.get_mut(i)) else { return };
    let mut n: Shape = s.clone();
    let mut delete = false;
    ui.push_id((id, i), |ui| {
        let at = |ui: &mut Ui, x: &mut Num, y: &mut Num| {
            num(ui, v, "Middle X", x);
            num(ui, v, "Middle Y", y);
        };
        match &mut n.form {
            Form::Rect { x, y, w, h, round } => {
                num(ui, v, "Width", w);
                num(ui, v, "Height", h);
                num(ui, v, "Corner radius", round);
                at(ui, x, y);
            }
            Form::Circle { x, y, d } => {
                num(ui, v, "Diameter", d);
                at(ui, x, y);
            }
            Form::Polygon { x, y, d, n, turn } => {
                num(ui, v, "Corners", n);
                num(ui, v, "Diameter", d);
                num(ui, v, "Rotation", turn);
                at(ui, x, y);
            }
            Form::Slot { x, y, len, w, turn } => {
                num(ui, v, "Length", len);
                num(ui, v, "Width", w);
                num(ui, v, "Rotation", turn);
                at(ui, x, y);
            }
            Form::Path(p) => {
                ui.label(RichText::new("Corners: X, Y, radius").weak());
                if p.len() > MANY {
                    ui.label(format!("{} corners. Here are the first {MANY}; move the others in the view.", p.len()));
                }
                for (i, c) in p.iter_mut().take(MANY).enumerate() {
                    ui.push_id(i, |ui| {
                        ui.horizontal(|ui| {
                            let w = (ui.available_width() - 16.0) / 3.0;
                            for (n, t) in c.iter_mut().zip(["X", "Y", "radius"]) {
                                let bad = model::show(n, v).is_err();
                                let mut e = TextEdit::singleline(&mut n.0).id_salt(t).desired_width(w - 8.0);
                                if bad {
                                    e = e.text_color(ui.visuals().error_fg_color);
                                }
                                let r = ui.add(e);
                                r.ctx.accesskit_node_builder(r.id, |a| a.set_label(format!("Corner {} {t}", i + 1)));
                            }
                        });
                    });
                }
            }
        }
        ui.checkbox(&mut n.hole, "This is a hole");
        ui.add_space(6.0);
        delete = ui.button("Delete shape").clicked();
    });
    if *s != n {
        *s = n;
    }
    if delete {
        app.delete();
    }
}

pub fn status(app: &mut App, ui: &mut Ui) {
    ui.horizontal_centered(|ui| {
        let t = match (&app.toast, &app.sketch) {
            (Some((t, _)), _) => RichText::new(t),
            (None, Some(s)) => RichText::new(match s.tool {
                Tool::Select => "Drag shapes to move them. Drag the round grips to change their size.",
                Tool::Path => "Click each corner. Click the first one or press Enter to finish.",
                _ => "Drag to draw. Inside another shape it becomes a hole. Alt draws without the grid.",
            })
            .weak(),
            _ if app.waiting() => RichText::new("Calculating…").weak(),
            _ if !app.faces.is_empty() || !app.edges.is_empty() => RichText::new(if app.narrow { "Tap empty space to clear the selection." } else { "Shift and click selects more. Esc clears the selection." }).weak(),
            _ if hexa_ui::touched(ui.ctx()) => RichText::new("One finger turns, two fingers move and zoom.").weak(),
            _ => RichText::new("Right button turns the view, middle button moves it, the wheel zooms.").weak(),
        };
        // On a phone there is room for one thing: what is wrong, or else what to do.
        if app.narrow && !app.builder.errors().is_empty() && app.toast.is_none() {
            let n = app.builder.errors().len();
            ui.label(RichText::new(if n == 1 { "1 feature does not work".to_string() } else { format!("{n} features do not work") }).small().color(ui.visuals().error_fg_color));
            return;
        }
        ui.add(egui::Label::new(t.small()).truncate());
        if app.narrow {
            return;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let small = |t: String| RichText::new(t).small().weak();
            if app.settings.grid {
                ui.label(small(format!("Grid {} mm", short(grid_step(&app.cam)))));
            }
            let n = app.builder.errors().len();
            if n > 0 {
                ui.label(RichText::new(if n == 1 { "1 feature does not work".to_string() } else { format!("{n} features do not work") }).small().color(ui.visuals().error_fg_color));
            }
            if let Some((_, p)) = app.flat_face().map(|f| (f, app.clicked)).filter(|(_, p)| *p != DVec3::ZERO) {
                ui.label(small(format!("X {}  Y {}  Z {}", short2(p.x), short2(p.y), short2(p.z))));
            }
        });
    });
}
