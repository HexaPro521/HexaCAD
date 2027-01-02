//! Finds every command by a few letters of its name or of what it does.

use super::app::{App, Next, Tool};
use super::dialogs::Dialog;
use super::panels::VIEWS;
use super::theme::{self, keys};
use crate::expr::Num;
use crate::model::{Axis, Kind, Plane};
use eframe::egui::{self, FontId, Id, Key, Modifiers, Pos2, Rect, ScrollArea, Sense, TextEdit, Ui, Role, WidgetInfo, vec2};

type Run = Box<dyn Fn(&mut App)>;
struct Command {
    name: String,
    /// What it does, which is searched too.
    tip: &'static str,
    key: &'static str,
    sign: &'static str,
    run: Run,
}

fn all(app: &App) -> Vec<Command> {
    let mut v: Vec<Command> = vec![];
    let mut add = |on: bool, name: &str, tip, key, sign, run: Run| {
        if on {
            v.push(Command { name: name.into(), tip, key, sign, run });
        }
    };
    let free = app.sketch.is_none();
    add(true, "Text", "Write letters on the chosen flat face, raised or cut in, or as a body", "", "Text", Box::new(|a| a.dialog = Dialog::Text(Default::default())));
    let some = app.feature.is_some();
    if free {
        add(true, "Box", "Cube, block: a new body", "", "Box", Box::new(|a| a.add_solid(Kind::cube())));
        add(true, "Cylinder", "Rod, disc: a new body", "", "Cylinder", Box::new(|a| a.add_solid(Kind::cylinder())));
        add(true, "Cone", "A new body, with or without a tip", "", "Cone", Box::new(|a| a.add_solid(Kind::Cylinder { d: 20.0.into(), top: 0.0.into(), h: 20.0.into() })));
        add(true, "Sphere", "Ball: a new body", "", "Sphere", Box::new(|a| a.add_solid(Kind::Sphere { d: 20.0.into() })));
        add(true, "Ring", "Torus: a new body with a round cross-section", "", "Ring", Box::new(|a| a.add_solid(Kind::Ring { d: 30.0.into(), thick: 6.0.into() })));
        add(true, "Rod with a thread", "Metric screw, bolt: a new body", "", "Thread", Box::new(|a| a.add_thread(false)));
        add(true, "Hole with a thread", "Metric nut: cut down into the chosen face", "", "Thread", Box::new(|a| a.add_thread(true)));
        for (revolve, name, tip) in [(false, "Extrude", "Draw a sketch and give it a depth"), (true, "Revolve", "Draw a sketch and turn it around an axis")] {
            if let Some((f, _)) = app.flat_face() {
                add(true, &format!("{name} on the chosen face"), tip, if revolve { "" } else { "S" }, name, Box::new(move |a| a.add_sketch(Plane::Face(f), revolve)));
            }
            for (on, plane) in [("the top plane", Plane::Top as fn(Num) -> Plane), ("the front plane", Plane::Front), ("the right plane", Plane::Right)] {
                add(true, &format!("{name} on {on}"), tip, "", name, Box::new(move |a| a.add_sketch(plane(0.0.into()), revolve)));
            }
        }
        add(true, "Hole", "Drill a hole in the chosen flat face, also for screw heads", "H", "Hole", Box::new(|a| a.add_hole()));
        add(true, "Fillet", "Round the chosen edges", "R", "Fillet", Box::new(|a| a.add_soft(true)));
        add(true, "Chamfer", "Cut the chosen edges off, bevel", "C", "Chamfer", Box::new(|a| a.add_soft(false)));
        add(true, "Shell", "Hollow out. The chosen faces become openings", "", "Shell", Box::new(|a| a.add_shell()));
        add(true, "Row", "Repeat the selected feature in a line, pattern", "", "Row", Box::new(|a| a.add_pattern(|of| Kind::Row { of, step: [30.0.into(), 0.0.into(), 0.0.into()], n: 3.0.into() })));
        add(true, "Circle pattern", "Repeat the selected feature around an axis", "", "Circle pattern", Box::new(|a| a.add_pattern(|of| Kind::Circle { of, axis: Axis::Z, center: [0.0.into(), 0.0.into(), 0.0.into()], angle: 360.0.into(), n: 6.0.into() })));
        add(true, "Mirror", "Repeat the selected feature as a mirror image", "", "Mirror", Box::new(|a| a.add_pattern(|of| Kind::Mirror { of, axis: Axis::X, at: 0.0.into() })));
        add(true, "Move", "Move, turn, rotate or scale a whole body", "", "Move", Box::new(|a| a.add_move()));
    } else {
        for (t, name, tip) in [(Tool::Select, "Select", "Choose and move shapes"), (Tool::Rect, "Rectangle", "Drag from corner to corner"), (Tool::Circle, "Circle", "Drag from the middle"), (Tool::Polygon, "Polygon", "Drag from the middle to a corner"), (Tool::Slot, "Slot", "Drag from one round end to the other"), (Tool::Path, "Lines", "Click each corner, then the first one again")] {
            add(true, name, tip, "", name, Box::new(move |a| {
                if let Some(s) = &mut a.sketch {
                    s.tool = t;
                    s.pts.clear();
                }
            }));
        }
        add(true, "Finish sketch", "Back to the model", "", "", Box::new(|a| a.end_sketch()));
    }
    add(app.can_undo(), "Undo", "Take the last change back", "Ctrl+Z", "", Box::new(|a| a.undo(true)));
    add(app.can_redo(), "Redo", "Make the change again", "Ctrl+Y", "", Box::new(|a| a.undo(false)));
    add(some, "Duplicate", "Copy the selected feature", "Ctrl+D", "", Box::new(|a| a.duplicate()));
    add(some, "Delete", "Remove the selected feature", "Delete", "", Box::new(|a| a.delete()));
    for (i, (name, yaw, pitch)) in VIEWS.into_iter().enumerate() {
        add(true, &format!("View: {}", name.to_lowercase()), "Turn the view", ["0", "1", "2", "3"][i], "", Box::new(move |a| a.look(yaw, pitch)));
    }
    add(true, "Show everything", "Fit, zoom to the whole model", "F", "", Box::new(|a| a.fit = true));
    add(app.section.is_some() || app.bounds().is_some(), "Section", "Cut it open to look inside", "", "", Box::new(|a| a.cut_open()));
    add(true, "Perspective", "Turn on or off", "", "", Box::new(|a| a.settings.perspective ^= true));
    add(true, "Grid", "Show or hide the grid", "", "", Box::new(|a| a.settings.grid ^= true));
    add(true, "Snap to the grid", "Turn on or off", "", "", Box::new(|a| a.settings.snap ^= true));
    add(true, "Edges", "Show or hide the lines of the edges", "", "", Box::new(|a| a.settings.edges ^= true));
    add(true, "Dark theme", "Colours of the window", "", "", Box::new(|a| a.settings.dark = Some(true)));
    add(true, "Light theme", "Colours of the window", "", "", Box::new(|a| a.settings.dark = Some(false)));
    add(true, "New", "Start an empty model", "Ctrl+N", "", Box::new(|a| a.guard(Next::New)));
    add(true, "Open…", "A model from a file", "Ctrl+O", "", Box::new(|a| a.guard(Next::Open(None))));
    add(true, "Save", "Keep the model in its file", "Ctrl+S", "", Box::new(|a| {
        a.save(false);
    }));
    add(true, "Save as…", "Keep the model in another file", "Ctrl+Shift+S", "", Box::new(|a| {
        a.save(true);
    }));
    add(true, "Import STL, 3MF, OBJ or SVG…", "Bring in a mesh or a flat drawing from another program", "", "", Box::new(|a| a.ask_open(true)));
    add(true, "Export STL…", "For 3D printing", "Ctrl+E", "", Box::new(|a| a.export("stl")));
    add(true, "Export 3MF…", "For 3D printing, with colours", "", "", Box::new(|a| a.export("3mf")));
    add(true, "Export OBJ…", "For other 3D programs", "", "", Box::new(|a| a.export("obj")));
    add(true, "Mouse and keys", "Help, shortcuts", "F1", "", Box::new(|a| a.dialog = Dialog::Help));
    if free {
        for f in &app.doc.features {
            let id = f.id;
            add(true, &format!("Select {}", f.name), "A feature of this model", "", f.kind.title(), Box::new(move |a| a.select(id)));
        }
    }
    v
}

/// The places in the list that fit, the best first.
fn fits(all: &[Command], query: &str) -> Vec<usize> {
    let q = query.to_lowercase();
    let words: Vec<&str> = q.split_whitespace().collect();
    let mut v: Vec<(usize, usize)> = all.iter().enumerate().filter_map(|(i, c)| {
        let name = c.name.to_lowercase();
        let both = format!("{name} {}", c.tip.to_lowercase());
        words.iter().all(|w| both.contains(w)).then(|| {
            let how = if name.starts_with(&q) { 0 } else if words.iter().all(|w| name.contains(w)) { 1 } else { 2 };
            (how, i)
        })
    }).collect();
    v.sort();
    v.into_iter().map(|x| x.1).collect()
}

fn ids() -> (Id, Id) {
    (Id::unique("command-query"), Id::unique("command-at"))
}
/// The next search starts empty.
pub fn forget(ctx: &egui::Context) {
    let (id, at) = ids();
    ctx.data_mut(|d| {
        d.remove::<String>(id);
        d.remove::<usize>(at);
    });
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let (id, at_id) = ids();
    let mut q: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let mut at: usize = ui.data(|d| d.get_temp(at_id)).unwrap_or(0);
    let (up, down, enter) = ui.input_mut(|i| (i.consume_key(Modifiers::NONE, Key::ArrowUp), i.consume_key(Modifiers::NONE, Key::ArrowDown), i.consume_key(Modifiers::NONE, Key::Enter)));
    ui.set_width(hexa_ui::fit(ui.ctx(), 460.0));
    let r = ui.add(TextEdit::singleline(&mut q).hint_text("Search all commands").desired_width(f32::INFINITY).margin(8));
    r.ctx.accesskit_node_builder(r.id, |a| a.set_label("Command"));
    r.request_focus();
    let list = all(app);
    let found = fits(&list, &q);
    if r.changed() {
        at = 0;
    }
    at = (at + down as usize).saturating_sub(up as usize).min(found.len().saturating_sub(1));
    let mut run = enter.then(|| found.get(at).copied()).flatten();
    ui.add_space(6.0);
    let touch = if hexa_ui::narrow(ui.ctx()) { 42.0 } else { 30.0 };
    ScrollArea::vertical().max_height((ui.ctx().content_rect().height() * 0.55).min(420.0)).min_scrolled_height((ui.ctx().content_rect().height() * 0.55).min(420.0)).auto_shrink([false, true]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        for (n, &i) in found.iter().enumerate() {
            let c = &list[i];
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), touch), Sense::click());
            resp.widget_info(|| WidgetInfo::selected(Role::Button, true, n == at, &c.name));
            let v = ui.visuals();
            if n == at || resp.hovered() {
                ui.painter().rect_filled(r, 6.0, if n == at { v.selection.bg_fill } else { v.widgets.hovered.weak_bg_fill });
            }
            if n == at && (up || down) {
                resp.scroll_to_me(None);
            }
            let (text, weak) = (v.text_color(), v.weak_text_color());
            theme::sign(ui.painter(), Rect::from_center_size(r.left_center() + vec2(17.0, 0.0), vec2(16.0, 16.0)), c.sign, text);
            let end = ui.painter().text(r.right_center() - vec2(10.0, 0.0), egui::Align2::RIGHT_CENTER, keys(c.key), FontId::proportional(12.0), weak).left();
            let name = ui.painter().text(Pos2::new(r.left() + 34.0, r.center().y), egui::Align2::LEFT_CENTER, &c.name, FontId::proportional(14.0), text).right();
            let tip = Rect::from_min_max(Pos2::new(name + 12.0, r.top()), Pos2::new(end - 8.0, r.bottom()));
            if tip.width() > 20.0 {
                let mut job = egui::text::LayoutJob::simple_singleline(c.tip.into(), FontId::proportional(12.0), weak);
                job.wrap = egui::text::TextWrapping::truncate_at_width(tip.width());
                let g = ui.painter().layout_job(job);
                ui.painter().galley(tip.left_center() - vec2(0.0, g.size().y / 2.0), g, weak);
            }
            if resp.clicked() {
                run = Some(i);
            }
        }
        if found.is_empty() {
            ui.weak("Nothing has this name.");
        }
    });
    if let Some(i) = run {
        forget(ui.ctx());
        // The command may open a question of its own.
        app.dialog = Dialog::None;
        (list[i].run)(app);
        return;
    }
    ui.data_mut(|d| {
        d.insert_temp(id, q);
        d.insert_temp(at_id, at);
    });
}
