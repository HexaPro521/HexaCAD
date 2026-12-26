//! The 3D view: looking around, choosing, pulling arrows and drawing sketches.

use super::app::{App, Part, Pull, Pulling, Sketching, Tool, edge_ref};
use super::theme;
use crate::expr::{Num, Values, short};
use crate::geom::{DVec2, DVec3, FaceId, Frame, feature_of};
use crate::model::*;
use crate::view::{Camera, Line, Vertex, grid_step};
use eframe::egui::{self, Align2, Color32, CursorIcon, FontId, Id, Painter, PointerButton, Pos2, Rect, Response, RichText, Sense, Shape as Paint, Stroke, Ui, vec2};
use hexa_ui::Palette;

/// What is under the pointer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Under {
    pub face: Option<(FaceId, DVec3)>,
    /// Body and edge.
    pub edge: Option<(usize, usize)>,
}

fn away(p: Pos2, a: Pos2, b: Pos2) -> (f32, f32) {
    let d = b - a;
    let t = ((p - a).dot(d) / d.length_sq().max(1e-9)).clamp(0.0, 1.0);
    ((a + d * t - p).length(), t)
}
fn reach(app: &App) -> f64 {
    let grid = grid_step(&app.cam) * 90.0;
    let far = app.bounds().map_or(0.0, |(a, b)| (a - app.cam.target).abs().max((b - app.cam.target).abs()).length());
    grid.max(far) + app.cam.height * 0.1
}

pub fn under(app: &App, at: Pos2, r: Rect) -> Under {
    let (from, dir) = app.cam.ray(at, r, reach(app));
    let mut out = Under::default();
    let mut depth = f64::MAX;
    for s in app.visible() {
        if let Some(h) = s.body.solid.hit(from, dir)
            && h.dist < depth
        {
            depth = h.dist;
            out.face = Some((s.body.solid.face[h.tri], h.at));
        }
    }
    let mut best = 6.0;
    for (i, s) in app.shown.iter().enumerate().filter(|(_, s)| !app.hidden.contains(&s.body.id)) {
        for (k, e) in s.edges.iter().enumerate() {
            for (a, b) in e.lines(&s.body.solid) {
                let (Some(p), Some(q)) = (app.cam.project(a, r), app.cam.project(b, r)) else { continue };
                let (d, t) = away(at, p, q);
                // Edges behind a face cannot be seen, so they cannot be chosen.
                if d < best && (a + (b - a) * t as f64 - from).dot(dir) < depth + app.cam.height * 0.012 {
                    best = d;
                    out.edge = Some((i, k));
                }
            }
        }
    }
    out
}

/// The arrows of the selected feature: where they start, and the way one unit goes.
fn pulls(app: &App) -> Vec<(Pull, DVec3, DVec3)> {
    let (Some(f), v) = (app.feature.and_then(|f| app.doc.get(f)), &app.builder.values) else { return vec![] };
    if !f.on || app.sketch.is_some() {
        return vec![];
    }
    let get = |n: &Num| n.get(v).unwrap_or(0.0);
    if f.kind.placed() {
        let o = DVec3::new(get(&f.at[0]), get(&f.at[1]), get(&f.at[2]));
        return Axis::ALL.iter().enumerate().map(|(i, a)| (Pull::At(i), o, a.dir())).collect();
    }
    let Some(p) = app.builder.frame(&app.doc, f.id) else { return vec![] };
    match &f.kind {
        Kind::Extrude { shapes, depth, flip, both, through: false, .. } => {
            let pts: Vec<DVec2> = shapes.iter().filter_map(|s| outline(&s.form, v).ok()).flat_map(|o| o.pts).collect();
            let Some(&first) = pts.first() else { return vec![] };
            let (lo, hi) = pts.iter().fold((first, first), |(a, b), p| (a.min(*p), b.max(*p)));
            let dir = p.z * if *both { 0.5 } else if *flip { -1.0 } else { 1.0 };
            vec![(Pull::Depth, p.out(((lo + hi) / 2.0).extend(0.0)) + dir * get(depth), dir)]
        }
        Kind::Hole { x, y, .. } => {
            let o = p.out(DVec3::new(get(x), get(y), 0.0));
            vec![(Pull::HoleX, o, p.x), (Pull::HoleY, o, p.y)]
        }
        _ => vec![],
    }
}
fn pulled(f: &mut Feature, what: Pull) -> Option<&mut Num> {
    Some(match (what, &mut f.kind) {
        (Pull::At(i), _) => &mut f.at[i],
        (Pull::Depth, Kind::Extrude { depth, .. }) => depth,
        (Pull::HoleX, Kind::Hole { x, .. }) => x,
        (Pull::HoleY, Kind::Hole { y, .. }) => y,
        _ => return None,
    })
}
/// The ends of an arrow on the screen. None if it points at the viewer.
fn arrow(cam: &Camera, r: Rect, o: DVec3, dir: DVec3) -> Option<(Pos2, Pos2)> {
    let len = 64.0 * cam.height / r.height() as f64;
    let (a, b) = (cam.project(o, r)?, cam.project(o + dir.normalize() * len, r)?);
    ((b - a).length() > 12.0).then_some((a, b))
}
/// How far along an arrow the pointer is.
fn along(app: &App, at: Pos2, r: Rect, o: DVec3, d: DVec3) -> Option<f64> {
    let (from, ray) = app.cam.ray(at, r, reach(app));
    let w = o - from;
    let (a, b) = (d.dot(d), d.dot(ray));
    let det = a - b * b;
    (det > 1e-6).then(|| (b * ray.dot(w) - d.dot(w)) / det)
}

/// Where the section is, at the top of the view.
fn section(app: &mut App, ui: &mut Ui, r: Rect) {
    let (Some((mut axis, mut at, mut flip)), Some((lo, hi))) = (app.section, app.bounds()) else { return };
    let mut on = true;
    egui::Area::new(Id::unique("section")).fixed_pos(r.left_top() + vec2(10.0, 10.0)).order(egui::Order::Middle).show(ui.ctx(), |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_max_width((r.width() - 40.0).min(330.0));
            ui.horizontal(|ui| {
                ui.label("Section");
                for (i, n) in ["X", "Y", "Z"].into_iter().enumerate() {
                    if ui.selectable_label(axis == i, n).on_hover_text("Cut across this direction").clicked() {
                        (axis, at) = (i, (lo[i] + hi[i]) / 2.0);
                    }
                }
                flip ^= ui.button("Flip").on_hover_text("Show the other half").clicked();
                on = !ui.button("Close").clicked();
            });
            let size = (hi[axis] - lo[axis]).max(1e-3);
            ui.spacing_mut().slider_width = ui.available_width() - 74.0;
            let s = ui.add(egui::Slider::new(&mut at, lo[axis] - size * 0.01..=hi[axis] + size * 0.01).max_decimals(2));
            ui.ctx().accesskit_node_builder(s.id, |a| a.set_label("Place of the section"));
        });
    });
    app.section = on.then_some((axis, at, flip));
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let r = ui.available_rect_before_wrap();
    if r.width() < 2.0 || r.height() < 2.0 {
        return;
    }
    let ctx = ui.ctx().clone();
    let p = theme::get(&ctx);
    let view = ui.interact(r, Id::unique("view"), Sense::click_and_drag()).on_hover_cursor(CursorIcon::Default);
    if view.clicked() || view.drag_started() {
        // Ends typing in a field.
        view.request_focus();
    }
    camera(app, &ctx, r);
    let mut under_now = Under::default();
    let hover = view.hover_pos().filter(|_| !ctx.input(|i| i.pointer.any_down()));
    // First what is under the pointer, so that the view stays still while something is moved.
    if app.sketch.is_some() {
        draw_sketch(app, ui, &view, r);
    } else {
        choose(app, ui, &view, r);
        if let Some(at) = hover {
            under_now = under(app, at, r);
        }
    }
    move_view(app, ui, &view, r);

    // The picture.
    if let Some(mut g) = app.renderer.take() {
        let key = Id::unique(("mesh", app.shape_rev, &app.faces, app.feature, under_now.face.map(|f| f.0).filter(|_| under_now.edge.is_none()), app.hidden.iter().fold(0u64, |a, b| a ^ (b + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15))));
        let slot = Id::unique("mesh-key");
        if ctx.data(|d| d.get_temp::<Id>(slot)) != Some(key) {
            g.set_mesh(&triangles(app, &under_now));
            ctx.data_mut(|d| d.insert_temp(slot, key));
        }
        g.set_lines(&lines(app, &under_now, &p));
        let id = g.draw(&app.cam, r.size(), ctx.pixels_per_point(), reach(app), p.bg, app.section.map(|(axis, at, flip)| {
            let side = if flip { 1.0 } else { -1.0 };
            // The half that is nearer in the usual view goes away.
            (DVec3::AXES[axis] * side, at * side)
        }));
        ui.painter().image(id, r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        app.renderer = Some(g);
    } else {
        ui.painter().rect_filled(r, 0.0, p.bg);
        ui.painter().text(r.center(), Align2::CENTER_CENTER, "The 3D view needs a graphics driver that works.", FontId::proportional(14.0), p.dim);
    }

    section(app, ui, r);
    let paint = ui.painter_at(r);
    triad(&app.cam, &paint, r, &p);
    if app.sketch.is_some() {
        show_sketch(app, ui, &paint, r, &p);
    } else {
        let at = view.hover_pos();
        for (what, o, d) in pulls(app) {
            if let Some((a, b)) = arrow(&app.cam, r, o, d) {
                let own = app.pulling.as_ref().is_some_and(|x| x.what == what);
                let near = app.pulling.is_none() && at.is_some_and(|q| away(q, a, b).0 < 8.0);
                let c = match what {
                    Pull::At(i) => theme::AXES[i],
                    Pull::HoleX => theme::AXES[0],
                    Pull::HoleY => theme::AXES[1],
                    Pull::Depth => p.accent,
                };
                let c = if own || near { c.lerp_to_gamma(Color32::WHITE, 0.4) } else { c };
                paint.circle_filled(a, 3.5, c);
                let u = (b - a).normalized();
                paint.line_segment([a, b - u * 10.0], Stroke::new(2.5, c));
                paint.add(Paint::convex_polygon(vec![b, b - u * 13.0 + u.rot90() * 5.5, b - u * 13.0 - u.rot90() * 5.5], c, Stroke::NONE));
                if own && let Some(n) = app.feature.and_then(|f| app.doc.get(f)).cloned().as_mut().and_then(|f| pulled(f, what)) {
                    let t = n.get(&app.builder.values).map(short).unwrap_or_default();
                    label(&paint, b + vec2(12.0, -12.0), &format!("{t} mm"), &p);
                }
                if near || own {
                    ctx.set_cursor_icon(CursorIcon::Grab);
                }
            }
        }
    }
    if app.doc.features.is_empty() {
        welcome(app, ui, r);
    }
}

fn label(paint: &Painter, at: Pos2, t: &str, p: &Palette) {
    let g = paint.layout_no_wrap(t.into(), FontId::proportional(12.5), p.text);
    let r = Rect::from_min_size(at, g.size()).expand2(vec2(6.0, 3.0));
    paint.rect_filled(r, 4.0, p.window);
    paint.galley(at, g, p.text);
}

fn welcome(app: &mut App, ui: &Ui, r: Rect) {
    egui::Area::new(Id::unique("welcome")).order(egui::Order::Middle).fixed_pos(r.center()).pivot(Align2::CENTER_CENTER).show(ui.ctx(), |ui| {
        egui::Frame::popup(ui.style()).inner_margin(18).show(ui, |ui| {
            ui.set_width(300.0);
            ui.vertical_centered(|ui| {
                ui.heading("Start a model");
                ui.label(RichText::new("Add a solid, or draw a sketch and extrude it.").weak());
                ui.add_space(8.0);
                if hexa_ui::primary_sized(ui, &hexa_ui::CAD, "Box", vec2(200.0, 30.0)).clicked() {
                    app.add_solid(Kind::cube());
                }
                if ui.add(egui::Button::new("Sketch from above").min_size(vec2(200.0, 28.0))).clicked() {
                    app.add_sketch(Plane::Top(0.0.into()), false);
                }
                if ui.add(egui::Button::new("Open a file…").min_size(vec2(200.0, 28.0))).clicked() {
                    app.guard(super::app::Next::Open(None));
                }
            });
        });
    });
}

fn camera(app: &mut App, ctx: &egui::Context, r: Rect) {
    app.cam.perspective = app.settings.perspective;
    if std::mem::take(&mut app.fit)
        && let Some(b) = app.bounds()
    {
        let mut c = app.cam_goal.unwrap_or(app.cam);
        c.fit(b, (r.width() / r.height()) as f64);
        app.cam_goal = Some(c);
    }
    if let Some(goal) = app.cam_goal {
        let dt = ctx.input(|i| i.stable_dt).min(0.05) as f64;
        let k = if app.animated() { 1.0 - (-dt * 14.0).exp() } else { 1.0 };
        let c = &mut app.cam;
        let turn = std::f64::consts::TAU;
        let yaw = (goal.yaw - c.yaw + turn * 1.5).rem_euclid(turn) - turn / 2.0;
        let done = yaw.abs() + (goal.pitch - c.pitch).abs() < 1e-3 && (goal.target - c.target).length() < 1e-3 * goal.height && (goal.height / c.height - 1.0).abs() < 1e-3;
        if done || k == 1.0 {
            *c = Camera { perspective: c.perspective, ..goal };
            app.cam_goal = None;
        } else {
            c.yaw += yaw * k;
            c.pitch += (goal.pitch - c.pitch) * k;
            c.target += (goal.target - c.target) * k;
            c.height *= (goal.height / c.height).powf(k);
        }
        ctx.request_repaint();
    }
}

fn move_view(app: &mut App, ui: &Ui, view: &Response, r: Rect) {
    let (scroll, pinch, shift, touch) = ui.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta(), i.modifiers.shift, i.multi_touch()));
    if let Some(at) = ui.input(|i| i.pointer.hover_pos()).filter(|_| view.contains_pointer()) {
        let by = (scroll as f64 * 0.0025).exp() * pinch as f64;
        if by != 1.0 {
            app.cam_goal = None;
            app.cam.zoom(by, at, r);
        }
    }
    if let Some(t) = touch {
        app.cam.pan(t.translation_delta, r);
        app.cam_goal = None;
        return;
    }
    let d = view.drag_delta();
    if d == egui::Vec2::ZERO {
        return;
    }
    let left = view.dragged_by(PointerButton::Primary) && app.sketch.is_none() && app.pulling.is_none();
    if view.dragged_by(PointerButton::Middle) || (shift && (left || view.dragged_by(PointerButton::Secondary))) {
        app.cam.pan(d, r);
        app.cam_goal = None;
    } else if left || view.dragged_by(PointerButton::Secondary) {
        app.cam.turn(d);
        app.cam_goal = None;
    }
}

fn choose(app: &mut App, ui: &Ui, view: &Response, r: Rect) {
    let (press, alt, more) = ui.input(|i| (i.pointer.press_origin(), i.modifiers.alt, i.modifiers.shift || i.modifiers.command));
    if view.drag_started_by(PointerButton::Primary)
        && let Some(at) = press
    {
        let hit = pulls(app).into_iter().find(|(_, o, d)| arrow(&app.cam, r, *o, *d).is_some_and(|(a, b)| away(at, a, b).0 < if hexa_ui::touched(ui.ctx()) { 18.0 } else { 8.0 }));
        if let Some((what, origin, dir)) = hit
            && let Some(start) = along(app, at, r, origin, dir)
            && let Some(from) = app.feature.and_then(|f| app.doc.get_mut(f)).and_then(|f| pulled(f, what)).cloned()
        {
            app.pulling = Some(Pulling { what, origin, dir, start, from });
        }
    }
    if let Some(x) = app.pulling.take() {
        let snap = if app.settings.snap && !alt { grid_step(&app.cam) / 10.0 } else { 0.001 };
        if view.dragged_by(PointerButton::Primary)
            && let Some(at) = view.interact_pointer_pos()
        {
            if let Some(now) = along(app, at, r, x.origin, x.dir) {
                let by = now - x.start;
                let mut n = x.from.clone();
                match n.plain() {
                    Some(v) => {
                        let v = ((v + by) / snap).round() * snap;
                        n = if x.what == Pull::Depth { v.max(snap) } else { v }.into();
                    }
                    None => n.shift((by / snap).round() * snap),
                }
                if let Some(f) = app.feature.and_then(|f| app.doc.get_mut(f)).and_then(|f| pulled(f, x.what)) {
                    *f = n;
                }
            }
            app.pulling = Some(x);
        }
        return;
    }
    if view.clicked()
        && let Some(at) = view.interact_pointer_pos()
    {
        let u = under(app, at, r);
        if let Some((i, k)) = u.edge {
            let s = &app.shown[i];
            let e = edge_ref(&s.edges[k], &s.body.solid);
            app.click_edge(e, more);
        } else if let Some((f, p)) = u.face {
            app.click_face(f, p, more);
        } else if !more {
            app.deselect();
        }
    }
    if view.double_clicked()
        && let Some(id) = app.feature
        && app.doc.get(id).is_some_and(|f| f.kind.sketch().is_some())
    {
        app.start_sketch(id);
    }
}

fn triangles(app: &App, u: &Under) -> Vec<Vertex> {
    let mut out = vec![];
    let over = u.face.map(|f| f.0).filter(|_| u.edge.is_none());
    for s in app.visible() {
        let own = Color32::from_rgb(s.body.color[0], s.body.color[1], s.body.color[2]);
        for (t, n) in s.shading.iter().enumerate() {
            let f = s.body.solid.face[t];
            let mut c = own;
            if app.faces.contains(&f) {
                c = c.lerp_to_gamma(theme::chosen(), 0.9);
            } else if app.feature == Some(feature_of(f)) {
                c = c.lerp_to_gamma(theme::chosen(), 0.35);
            }
            if over == Some(f) {
                c = c.lerp_to_gamma(Color32::WHITE, 0.18);
            }
            for (at, n) in s.body.solid.corners(t).into_iter().zip(n) {
                out.push(Vertex { at: at.as_vec3().to_array(), normal: n.as_vec3().to_array(), color: c.to_array() });
            }
        }
    }
    out
}

fn lines(app: &App, u: &Under, p: &Palette) -> Vec<Line> {
    let mut out = vec![];
    if app.settings.grid {
        // In the plane of the sketch, otherwise on the ground.
        let f = app.sketch.as_ref().and_then(|s| app.builder.frame(&app.doc, s.feature)).unwrap_or_default();
        let step = grid_step(&app.cam);
        let c = f.inside(app.cam.target);
        let n = 60;
        let (thin, thick) = if p.dark { (18, 40) } else { (28, 60) };
        let ink = |a: u8| if p.dark { Color32::from_white_alpha(a) } else { Color32::from_black_alpha(a) };
        for (x, y) in [(DVec3::X, DVec3::Y), (DVec3::Y, DVec3::X)] {
            let (i0, j0) = ((c.dot(x) / step).round(), (c.dot(y) / step).round());
            for i in -n..=n {
                let k = i0 + i as f64;
                let at = |j: i32| f.out(x * k * step + y * (j0 + j as f64) * step);
                let axis = k == 0.0;
                // On the ground and in sketches, the lines through the origin have the colours of the axes.
                let color = if axis {
                    let w = if x == DVec3::X { f.y } else { f.x };
                    let i = (0..3).find(|i| w.abs()[*i] > 0.99);
                    i.map_or(ink(thick * 2), |i| theme::AXES[i].gamma_multiply(0.8))
                } else {
                    ink(if k.rem_euclid(10.0) == 0.0 { thick } else { thin })
                };
                out.push(Line::new(at(-n), at(n), color, if axis { 1.6 } else { 1.0 }));
            }
        }
    }
    let chosen: Vec<_> = app.edges.iter().filter_map(|e| app.find_edge(e)).collect();
    let dark = if p.dark { Color32::from_gray(18) } else { Color32::from_gray(50) };
    for (i, s) in app.shown.iter().enumerate().filter(|(_, s)| !app.hidden.contains(&s.body.id)) {
        for (k, e) in s.edges.iter().enumerate() {
            let (c, w) = if chosen.contains(&(i, k)) {
                (p.accent, 4.0)
            } else if u.edge == Some((i, k)) {
                (p.accent.gamma_multiply(0.9), 3.0)
            } else if app.settings.edges {
                (dark, 1.4)
            } else {
                continue;
            };
            out.extend(e.lines(&s.body.solid).map(|(a, b)| Line::new(a, b, c, w)));
        }
    }
    out
}

fn triad(cam: &Camera, paint: &Painter, r: Rect, p: &Palette) {
    let o = r.left_bottom() + vec2(46.0, -46.0);
    let [x, y, z] = cam.axes();
    let mut axes: Vec<(usize, DVec3)> = Axis::ALL.iter().map(|a| a.dir()).enumerate().collect();
    // Those that point away are drawn first.
    axes.sort_by(|a, b| a.1.dot(z).total_cmp(&b.1.dot(z)));
    for (i, a) in axes {
        let d = vec2(a.dot(x) as f32, -a.dot(y) as f32);
        paint.line_segment([o, o + d * 26.0], Stroke::new(2.0, theme::AXES[i]));
        if d.length() > 0.2 {
            paint.text(o + d * 26.0 + d.normalized() * 9.0, Align2::CENTER_CENTER, ["X", "Y", "Z"][i], FontId::proportional(11.5), p.dim);
        }
    }
}

// Sketches ---------------------------------------------------------------------------

/// Where the pointer is in the plane of the sketch.
fn on_plane(app: &App, f: &Frame, at: Pos2, r: Rect) -> Option<DVec2> {
    let (from, dir) = app.cam.ray(at, r, reach(app));
    let k = dir.dot(f.z);
    if k.abs() < 1e-3 {
        return None;
    }
    Some(f.inside(from + dir * ((f.o - from).dot(f.z) / k)).truncate())
}
/// Jumps to corners of the model, middles of shapes, or the grid.
fn snap(app: &App, f: &Frame, at: Pos2, r: Rect, free: bool) -> Option<DVec2> {
    let q = on_plane(app, f, at, r)?;
    if !app.settings.snap || free {
        return Some(q);
    }
    let px = app.cam.height / r.height() as f64;
    let s = app.sketch.as_ref()?;
    let mut near: Vec<DVec2> = vec![DVec2::ZERO];
    near.extend(&s.pts);
    if s.drag.is_none()
        && let Some((_, shapes)) = app.doc.get(s.feature).and_then(|f| f.kind.sketch())
    {
        near.extend(shapes.iter().filter_map(|s| middle(&s.form, &app.builder.values)));
    }
    for b in app.visible() {
        for e in &b.edges {
            // Round edges have many points; their corners are of no use.
            let ends = if e.pts.len() > 8 { &e.pts[..1] } else { &e.pts[..] };
            near.extend(ends.iter().map(|&i| f.inside(b.body.solid.pos[i as usize])).filter(|p| p.z.abs() < 1e-6 && !e.closed).map(|p| p.truncate()));
        }
    }
    let step = grid_step(&app.cam) / 10.0;
    // A whole shape moves by steps, wherever it was taken.
    if s.tool == Tool::Select && s.drag.is_none_or(|d| d.0 == Part::Whole) {
        return Some((q / step).round() * step);
    }
    let best = near.into_iter().min_by(|a, b| (*a - q).length().total_cmp(&(*b - q).length()))?;
    if (best - q).length() < 8.0 * px {
        return Some(best);
    }
    Some((q / step).round() * step)
}
fn middle(f: &Form, v: &Values) -> Option<DVec2> {
    match f {
        Form::Rect { x, y, .. } | Form::Circle { x, y, .. } | Form::Polygon { x, y, .. } | Form::Slot { x, y, .. } => Some(DVec2::new(x.get(v).ok()?, y.get(v).ok()?)),
        Form::Path(_) => None,
    }
}
/// The points that can be dragged to change a shape.
fn grips(f: &Form, v: &Values) -> Vec<(Part, DVec2)> {
    let get = |n: &Num| n.get(v).unwrap_or(0.0);
    let c = middle(f, v).unwrap_or_default();
    match f {
        Form::Rect { w, h, .. } => vec![(Part::Size, c + DVec2::new(get(w), get(h)) / 2.0)],
        Form::Circle { d, .. } => vec![(Part::Size, c + DVec2::X * get(d) / 2.0)],
        Form::Polygon { d, turn, .. } => vec![(Part::Size, c + DVec2::from_angle(get(turn).to_radians()) * get(d) / 2.0)],
        Form::Slot { len, turn, .. } => vec![(Part::Size, c + DVec2::from_angle(get(turn).to_radians()) * get(len) / 2.0)],
        Form::Path(p) => p.iter().enumerate().map(|(i, [x, y, _])| (Part::Corner(i), DVec2::new(get(x), get(y)))).collect(),
    }
}
fn change(f: &mut Form, part: Part, to: DVec2, by: DVec2, v: &Values) {
    let c = middle(f, v).unwrap_or_default();
    let d = to - c;
    let angle = || Num::from(d.to_angle().to_degrees());
    match (part, f) {
        (Part::Whole, Form::Rect { x, y, .. } | Form::Circle { x, y, .. } | Form::Polygon { x, y, .. } | Form::Slot { x, y, .. }) => {
            x.shift(by.x);
            y.shift(by.y);
        }
        (Part::Whole, Form::Path(p)) => {
            for [x, y, _] in p {
                x.shift(by.x);
                y.shift(by.y);
            }
        }
        (Part::Corner(i), Form::Path(p)) => {
            if let Some([x, y, _]) = p.get_mut(i) {
                x.shift(by.x);
                y.shift(by.y);
            }
        }
        (Part::Size, Form::Rect { w, h, .. }) if d.x.abs() > 1e-6 && d.y.abs() > 1e-6 => {
            *w = (d.x.abs() * 2.0).into();
            *h = (d.y.abs() * 2.0).into();
        }
        (Part::Size, Form::Circle { d: size, .. }) if d.length() > 1e-6 => *size = (d.length() * 2.0).into(),
        (Part::Size, Form::Polygon { d: size, turn, .. }) if d.length() > 1e-6 => (*size, *turn) = ((d.length() * 2.0).into(), angle()),
        (Part::Size, Form::Slot { len, w, turn, .. }) if d.length() * 2.0 > w.get(v).unwrap_or(0.0) + 1e-6 => (*len, *turn) = ((d.length() * 2.0).into(), angle()),
        _ => {}
    }
}
fn holds(pts: &[DVec2], p: DVec2) -> bool {
    let n = pts.len();
    (0..n).filter(|&i| {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x
    })
    .count()
        % 2
        == 1
}
fn shapes_of(app: &App) -> Vec<(bool, Vec<DVec2>)> {
    let k = app.sketch.as_ref().and_then(|s| app.doc.get(s.feature)).and_then(|f| f.kind.sketch());
    k.map(|(_, s)| s.iter().map(|s| (s.hole, outline(&s.form, &app.builder.values).map(|o| o.pts).unwrap_or_default())).collect()).unwrap_or_default()
}
/// The shape between two points.
fn drawn(tool: Tool, a: DVec2, b: DVec2) -> Option<Form> {
    let d = b - a;
    let m = (a + b) / 2.0;
    let n = |v: f64| Num::from(v);
    if d.length() < 1e-6 {
        return None;
    }
    Some(match tool {
        Tool::Rect if d.x.abs() > 1e-6 && d.y.abs() > 1e-6 => Form::Rect { x: n(m.x), y: n(m.y), w: n(d.x.abs()), h: n(d.y.abs()), round: n(0.0) },
        Tool::Circle => Form::Circle { x: n(a.x), y: n(a.y), d: n(d.length() * 2.0) },
        Tool::Polygon => Form::Polygon { x: n(a.x), y: n(a.y), d: n(d.length() * 2.0), n: n(6.0), turn: n(d.to_angle().to_degrees()) },
        // Drawn from the middle of one round end to that of the other.
        Tool::Slot => Form::Slot { x: n(m.x), y: n(m.y), len: n(d.length() * 1.4), w: n(d.length() * 0.4), turn: n(d.to_angle().to_degrees()) },
        _ => return None,
    })
}
fn put(app: &mut App, form: Form) {
    let pts = outline(&form, &app.builder.values).map(|o| o.pts).unwrap_or_default();
    let old = shapes_of(app);
    // Inside of what is there already, a hole is meant.
    let filled = |p: &DVec2| old.iter().fold(false, |on, (hole, o)| if holds(o, *p) { !hole } else { on });
    let hole = !pts.is_empty() && pts.iter().all(filled);
    let Some(s) = &mut app.sketch else { return };
    s.pts.clear();
    if let Some(shapes) = app.doc.get_mut(s.feature).and_then(|f| f.kind.shapes_mut()) {
        shapes.push(Shape { hole, form });
        s.shape = Some(shapes.len() - 1);
    }
}
pub fn close_path(app: &mut App) {
    let Some(s) = &app.sketch else { return };
    if s.pts.len() < 3 {
        return app.say("Lines need at least three corners.");
    }
    let form = Form::Path(s.pts.iter().map(|p| [p.x.into(), p.y.into(), 0.0.into()]).collect());
    match outline(&form, &app.builder.values).and_then(|o| crate::geom::prism(o, 0.0, 1.0)) {
        Ok(_) => put(app, form),
        Err(e) => app.say(format!("This does not work: {e}.")),
    }
}

fn draw_sketch(app: &mut App, ui: &Ui, view: &Response, r: Rect) {
    if ui.input(|i| i.multi_touch()).is_some() {
        // Two fingers move the view, so what the first one began is not meant.
        if let Some(s) = app.sketch.as_mut().filter(|s| s.tool != Tool::Path) {
            s.pts.clear();
            s.drag = None;
        }
        return;
    }
    let Some(Sketching { feature, tool, shape, .. }) = app.sketch.clone() else { return };
    let Some(f) = app.builder.frame(&app.doc, feature) else { return app.end_sketch() };
    let (press, free) = ui.input(|i| (i.pointer.press_origin(), i.modifiers.alt));
    let v = app.builder.values.clone();
    let px = app.cam.height / r.height() as f64;
    let near = if hexa_ui::touched(ui.ctx()) { 20.0 } else { 9.0 };
    let at_shape = |app: &App, q: DVec2| {
        let all = shapes_of(app);
        let line = all.iter().rposition(|(_, o)| (0..o.len()).any(|i| {
            let (a, b) = (o[i], o[(i + 1) % o.len()]);
            let d = b - a;
            (a + d * ((q - a).dot(d) / d.length_squared().max(1e-30)).clamp(0.0, 1.0) - q).length() < 7.0 * px
        }));
        line.or_else(|| all.iter().rposition(|(_, o)| holds(o, q)))
    };
    if view.drag_started_by(PointerButton::Primary)
        && let Some(at) = press
        && let (Some(q), Some(s)) = (on_plane(app, &f, at, r), snap(app, &f, at, r, free))
    {
        match tool {
            Tool::Select => {
                let grip = shape.and_then(|i| app.doc.get(feature)?.kind.sketch()?.1.get(i)).and_then(|s| grips(&s.form, &v).into_iter().find(|g| (g.1 - q).length() < near * px));
                let hit = if grip.is_some() { shape } else { at_shape(app, q) };
                let k = app.sketch.as_mut().unwrap();
                k.shape = hit;
                k.drag = hit.map(|_| grip.map_or((Part::Whole, s), |g| (g.0, g.1)));
            }
            Tool::Path => {}
            _ => app.sketch.as_mut().unwrap().pts = vec![s],
        }
    }
    if view.dragged_by(PointerButton::Primary)
        && let Some((part, last)) = app.sketch.as_ref().and_then(|s| s.drag)
        && let Some(to) = view.interact_pointer_pos().and_then(|at| snap(app, &f, at, r, free))
        && to != last
    {
        app.sketch.as_mut().unwrap().drag = Some((part, to));
        if let Some(s) = app.sketch.as_ref().unwrap().shape.and_then(|i| app.doc.get_mut(feature)?.kind.shapes_mut()?.get_mut(i)) {
            change(&mut s.form, part, to, to - last, &v);
        }
    }
    if view.drag_stopped_by(PointerButton::Primary) {
        let s = app.sketch.as_mut().unwrap();
        s.drag = None;
        let from = s.pts.first().copied().filter(|_| tool != Tool::Path);
        if let Some(a) = from {
            let b = view.interact_pointer_pos().and_then(|at| snap(app, &f, at, r, free));
            app.sketch.as_mut().unwrap().pts.clear();
            if let Some(form) = b.and_then(|b| drawn(tool, a, b)) {
                put(app, form);
            }
        }
    }
    if view.clicked()
        && let Some(at) = view.interact_pointer_pos()
        && let (Some(q), Some(s)) = (on_plane(app, &f, at, r), snap(app, &f, at, r, free))
    {
        match tool {
            Tool::Select => app.sketch.as_mut().unwrap().shape = at_shape(app, q),
            Tool::Path => {
                let k = app.sketch.as_mut().unwrap();
                if k.pts.len() > 2 && (k.pts[0] - s).length() < near * px {
                    close_path(app);
                } else if k.pts.last() != Some(&s) {
                    k.pts.push(s);
                }
            }
            // A click without a drag gives a usual size.
            _ => {
                let d = grid_step(&app.cam) / 2.0;
                let half = if tool == Tool::Rect { DVec2::new(d, d) } else { DVec2::X * d };
                if let Some(form) = drawn(tool, if tool == Tool::Rect { s - half } else { s }, s + half) {
                    put(app, form);
                }
            }
        }
    }
}

fn show_sketch(app: &App, ui: &Ui, paint: &Painter, r: Rect, p: &Palette) {
    let Some(s) = &app.sketch else { return };
    let Some(f) = app.builder.frame(&app.doc, s.feature) else { return };
    let v = &app.builder.values;
    let to = |q: DVec2| app.cam.project(f.out(q.extend(0.0)), r);
    let ring = |o: &[DVec2]| -> Vec<Pos2> { o.iter().chain(o.first()).filter_map(|q| to(*q)).collect() };
    for (i, (hole, o)) in shapes_of(app).iter().enumerate() {
        let on = s.shape == Some(i);
        let line = Stroke::new(if on { 3.0 } else { 2.0 }, if on { p.accent } else { p.accent.gamma_multiply(0.75) });
        paint.extend(if *hole { Paint::dashed_line(&ring(o), line, 7.0, 4.0) } else { vec![Paint::line(ring(o), line)] });
    }
    let here = ui.input(|i| i.pointer.hover_pos()).filter(|q| r.contains(*q));
    let free = ui.input(|i| i.modifiers.alt);
    let snapped = here.and_then(|at| snap(app, &f, at, r, free));
    let grip = |q: DVec2| {
        if let Some(q) = to(q) {
            paint.circle(q, 4.5, p.window, Stroke::new(2.0, p.accent));
        }
    };
    if let Some(form) = s.shape.and_then(|i| app.doc.get(s.feature)?.kind.sketch()?.1.get(i)).map(|s| &s.form) {
        for (_, q) in grips(form, v) {
            grip(q);
        }
        if s.drag.is_some()
            && let Some(at) = here
        {
            label(paint, at + vec2(16.0, 10.0), &describe(form, v), p);
        }
    }
    if s.tool == Tool::Select {
        return;
    }
    let Some(q) = snapped else { return };
    if s.tool == Tool::Path {
        let pts: Vec<Pos2> = s.pts.iter().chain([&q]).filter_map(|q| to(*q)).collect();
        paint.add(Paint::line(pts, Stroke::new(2.0, p.accent)));
        s.pts.iter().for_each(|q| grip(*q));
        if let (Some(a), Some(at)) = (s.pts.last(), here) {
            label(paint, at + vec2(16.0, 10.0), &format!("{} mm", short((q - *a).length())), p);
        }
    } else if let Some(form) = s.pts.first().and_then(|a| drawn(s.tool, *a, q)) {
        if let Ok(o) = outline(&form, v) {
            paint.add(Paint::line(ring(&o.pts), Stroke::new(2.0, p.accent)));
        }
        if let Some(at) = here {
            label(paint, at + vec2(16.0, 10.0), &describe(&form, v), p);
        }
    }
    if let Some(at) = to(q) {
        paint.circle_filled(at, 3.0, p.accent);
    }
    ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
}
fn describe(f: &Form, v: &Values) -> String {
    let get = |n: &Num| n.get(v).map(short).unwrap_or("?".into());
    match f {
        Form::Rect { w, h, .. } => format!("{} × {} mm", get(w), get(h)),
        Form::Circle { d, .. } | Form::Polygon { d, .. } => format!("Ø {} mm", get(d)),
        Form::Slot { len, w, .. } => format!("{} × {} mm", get(len), get(w)),
        Form::Path(p) => format!("{} corners", p.len()),
    }
}
