//! The state of the program and everything that menus and keys can do.

use super::dialogs::Dialog;
#[cfg(not(target_arch = "wasm32"))]
use super::recovery::Recovery;
#[cfg(target_arch = "wasm32")]
use super::web::{self, Recovery};
use crate::expr::Num;
use crate::geom::{DVec2, DVec3, Edge, FaceId, Frame, Solid, feature_of};
use crate::io;
use crate::model::*;
use crate::view::{Camera, Draws};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const TOAST_TIME: f64 = 5.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// None follows the system.
    pub dark: Option<bool>,
    pub motion: Option<bool>,
    pub grid: bool,
    pub edges: bool,
    /// Positions jump to the grid while dragging and drawing.
    pub snap: bool,
    pub perspective: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Settings { dark: Some(true), motion: None, grid: true, edges: true, snap: true, perspective: false }
    }
}

/// What waits until unsaved work is saved or given up.
#[derive(Clone, Debug, PartialEq)]
pub enum Next {
    New,
    /// None asks for a file.
    Open(Option<PathBuf>),
    Quit,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Select,
    Rect,
    Circle,
    Polygon,
    Slot,
    Path,
}

/// The sketch that is being drawn.
#[derive(Clone, Debug)]
pub struct Sketching {
    pub feature: u64,
    pub tool: Tool,
    pub shape: Option<usize>,
    /// Where a new shape was started, or the corners of a path so far.
    pub pts: Vec<DVec2>,
    /// What is being moved: a part of the shape, and the place it was last at.
    pub drag: Option<(Part, DVec2)>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Whole,
    Size,
    Corner(usize),
}

/// An arrow in the view that changes a size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pull {
    At(usize),
    Depth,
    HoleX,
    HoleY,
}
pub struct Pulling {
    pub what: Pull,
    pub origin: DVec3,
    pub dir: DVec3,
    pub start: f64,
    pub from: Num,
}

/// A body with everything needed to show it.
pub struct Shown {
    pub body: Body,
    pub edges: Vec<Edge>,
    pub shading: Vec<[DVec3; 3]>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Page {
    Model,
    Features,
    Properties,
}

pub struct App {
    pub doc: Document,
    pub builder: Builder,
    pub shown: Vec<Shown>,
    /// Changes when other triangles must go to the graphics card.
    pub shape_rev: u64,
    pub hidden: HashSet<u64>,

    pub feature: Option<u64>,
    pub faces: Vec<FaceId>,
    pub edges: Vec<EdgeRef>,
    /// Where the last face was clicked.
    pub clicked: DVec3,
    pub sketch: Option<Sketching>,
    pub pulling: Option<Pulling>,

    pub cam: Camera,
    pub cam_goal: Option<Camera>,
    pub fit: bool,
    pub renderer: Option<Box<dyn Draws>>,
    /// Shows the inside: the axis of the cut, where it is, and whether the other half is shown.
    pub section: Option<(usize, f64, bool)>,

    prev: Document,
    undo: Vec<(Document, u64)>,
    redo: Vec<(Document, u64)>,
    /// The field or drag that made the last change. More changes by it are one step.
    last_key: Option<u64>,
    rev: u64,
    next_rev: u64,
    saved: u64,
    /// The document has changed but the bodies have not yet.
    stale: Option<f64>,
    pub build_time: f64,

    pub path: Option<PathBuf>,
    pub settings: Settings,
    stored: Settings,
    #[cfg(not(target_arch = "wasm32"))]
    settings_file: Option<PathBuf>,
    pub recovery: Option<Recovery>,
    pub dialog: Dialog,
    /// On a phone, what covers the lower part of the model.
    pub page: Page,
    pub narrow: bool,
    pub toast: Option<(String, f64)>,
    pub now: f64,
    pub quit: bool,
    /// The browser asks for a file after the frame: these endings.
    pub pick: Option<&'static str>,
    pub graphics: String,
}

impl App {
    pub fn new(data: Option<PathBuf>) -> App {
        #[allow(unused_mut)]
        let mut app = App {
            doc: Document::default(),
            builder: Builder::default(),
            shown: vec![],
            shape_rev: 1,
            hidden: HashSet::new(),
            feature: None,
            faces: vec![],
            edges: vec![],
            clicked: DVec3::ZERO,
            sketch: None,
            pulling: None,
            cam: Camera::default(),
            cam_goal: None,
            fit: false,
            renderer: None,
            section: None,
            prev: Document::default(),
            undo: vec![],
            redo: vec![],
            last_key: None,
            rev: 0,
            next_rev: 1,
            saved: 0,
            stale: None,
            build_time: 0.0,
            path: None,
            settings: Settings::default(),
            stored: Settings::default(),
            #[cfg(not(target_arch = "wasm32"))]
            settings_file: None,
            recovery: None,
            dialog: Dialog::None,
            page: Page::Model,
            narrow: false,
            toast: None,
            now: 0.0,
            quit: false,
            pick: None,
            graphics: String::new(),
        };
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(dir) = data {
            let file = dir.join("settings.json");
            app.settings = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
            app.stored = app.settings.clone();
            app.settings_file = Some(file);
            let dir = dir.join("recovery");
            let left = Recovery::orphans(&dir);
            if !left.is_empty() {
                app.dialog = Dialog::Recover(left);
            }
            app.recovery = Recovery::new(&dir);
        }
        #[cfg(target_arch = "wasm32")]
        let _ = data;
        app
    }

    pub fn title(&self) -> String {
        format!("{}{} - HexaCAD", if self.dirty() { "● " } else { "" }, self.name())
    }
    pub fn name(&self) -> String {
        self.path.as_ref().and_then(|p| p.file_name()).map_or("Untitled".into(), |n| n.to_string_lossy().to_string())
    }
    pub fn dirty(&self) -> bool {
        self.rev != self.saved
    }
    pub fn animated(&self) -> bool {
        self.settings.motion.unwrap_or(!super::motion::reduced())
    }
    pub fn say(&mut self, t: impl Into<String>) {
        self.toast = Some((super::theme::keys(&t.into()), self.now + TOAST_TIME));
    }
    pub fn error(&mut self, t: impl Into<String>) {
        self.dialog = Dialog::Message(t.into());
    }
    pub fn store_settings(&mut self) {
        if self.settings == self.stored {
            return;
        }
        self.stored = self.settings.clone();
        #[cfg(target_arch = "wasm32")]
        web::save_settings(&serde_json::to_string(&self.settings).unwrap_or_default());
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(f) = &self.settings_file {
            let _ = io::write_atomic(f, &serde_json::to_vec_pretty(&self.settings).unwrap_or_default());
        }
    }

    // Changes ------------------------------------------------------------------

    /// Notices what has changed in the document since the last call. `key` names the field or the
    /// movement that is in progress.
    pub fn commit(&mut self, key: Option<u64>) {
        let same = self.doc.params == self.prev.params && self.doc.features == self.prev.features;
        if !same {
            if key.is_none() || key != self.last_key {
                self.undo.push((std::mem::replace(&mut self.prev, self.doc.clone()), self.rev));
                if self.undo.len() > 300 {
                    self.undo.remove(0);
                }
            } else {
                self.prev = self.doc.clone();
            }
            self.last_key = key;
            self.redo.clear();
            self.rev = self.next_rev;
            self.next_rev += 1;
            self.stale = Some(self.now);
        }
        // Slow models wait for a short rest while something is being dragged or typed.
        if let Some(t) = self.stale
            && (key.is_none() || self.build_time < 0.15 || self.now - t > 0.35)
        {
            self.build();
        }
    }
    pub fn waiting(&self) -> bool {
        self.stale.is_some()
    }
    pub fn build(&mut self) {
        self.stale = None;
        let start = web_time();
        self.builder.build(&self.doc);
        self.show_bodies();
        self.build_time = web_time() - start;
        // Forgets what is no longer there.
        if self.feature.is_some_and(|f| self.doc.get(f).is_none()) {
            self.feature = None;
        }
        let shown = &self.shown;
        self.faces.retain(|f| shown.iter().any(|s| s.body.solid.face.contains(f)));
        self.edges.retain(|e| shown.iter().any(|s| s.edges.iter().any(|x| (x.a, x.b) == (e.a, e.b))));
        if self.sketch.as_ref().is_some_and(|s| self.doc.get(s.feature).is_none_or(|f| f.kind.sketch().is_none())) {
            self.sketch = None;
            self.show_bodies();
        }
        if let Some(s) = &mut self.sketch {
            let n = self.doc.get(s.feature).and_then(|f| f.kind.sketch()).map_or(0, |k| k.1.len());
            s.shape = s.shape.filter(|i| *i < n);
        }
    }
    /// While drawing, only what comes before the sketch is shown.
    pub fn show_bodies(&mut self) {
        let bodies = match &self.sketch {
            Some(s) => self.builder.bodies_before(&self.doc, s.feature),
            None => self.builder.bodies(),
        };
        let mut old: Vec<Shown> = std::mem::take(&mut self.shown);
        self.shown = bodies
            .iter()
            .map(|b| match old.iter().position(|o| Arc::ptr_eq(&o.body.solid, &b.solid)) {
                Some(i) => Shown { body: b.clone(), ..old.swap_remove(i) },
                None => Shown { body: b.clone(), edges: b.solid.edges(), shading: b.solid.shading() },
            })
            .collect();
        self.shape_rev += 1;
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn undo(&mut self, back: bool) {
        self.commit(None);
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        let Some((d, rev)) = from.pop() else { return };
        to.push((std::mem::replace(&mut self.doc, d.clone()), self.rev));
        (self.prev, self.rev, self.last_key) = (d, rev, None);
        // Meshes are only ever added, so later steps still find theirs.
        for (_, m) in to.iter().map(|t| (t.1, &t.0.meshes)) {
            for (k, v) in m {
                self.doc.meshes.entry(k.clone()).or_insert_with(|| v.clone());
            }
        }
        if let Some(s) = &mut self.sketch {
            s.pts.clear();
            s.drag = None;
        }
        self.build();
    }

    // Selection ----------------------------------------------------------------

    pub fn deselect(&mut self) {
        self.feature = None;
        self.faces.clear();
        self.edges.clear();
    }
    pub fn select(&mut self, id: u64) {
        self.deselect();
        self.feature = Some(id);
    }
    pub fn click_face(&mut self, f: FaceId, at: DVec3, more: bool) {
        self.clicked = at;
        if !more {
            self.deselect();
        }
        if let Some(i) = self.faces.iter().position(|x| *x == f) {
            self.faces.remove(i);
        } else {
            self.faces.push(f);
            self.feature = Some(feature_of(f)).filter(|f| self.doc.get(*f).is_some());
        }
    }
    pub fn click_edge(&mut self, e: EdgeRef, more: bool) {
        if !more {
            self.deselect();
        }
        self.feature = None;
        let old = self.edges.iter().position(|x| (x.a, x.b) == (e.a, e.b) && self.same_edge(x, &e));
        match old {
            Some(i) => {
                self.edges.remove(i);
            }
            None => self.edges.push(e),
        }
    }
    /// The edge of a body that a reference means.
    pub fn find_edge(&self, r: &EdgeRef) -> Option<(usize, usize)> {
        let near = DVec3::from_array(r.near);
        let all = self.shown.iter().enumerate().flat_map(|(i, s)| s.edges.iter().enumerate().map(move |(k, e)| (i, k, e, &s.body.solid)));
        all.filter(|(_, _, e, _)| (e.a, e.b) == (r.a, r.b)).min_by(|x, y| x.2.away(x.3, near).total_cmp(&y.2.away(y.3, near))).map(|(i, k, ..)| (i, k))
    }
    fn same_edge(&self, a: &EdgeRef, b: &EdgeRef) -> bool {
        self.find_edge(a) == self.find_edge(b)
    }
    /// The selected face, if it is the only one and flat.
    pub fn flat_face(&self) -> Option<(FaceId, Frame)> {
        let [f] = self.faces[..] else { return None };
        let (p, n) = self.shown.iter().find_map(|s| s.body.solid.plane(f))?;
        Some((f, Frame::on(p, n)))
    }

    // Features -----------------------------------------------------------------

    /// Adds a feature and selects it.
    pub fn add(&mut self, kind: Kind) -> u64 {
        let first = self.shown.is_empty();
        let id = self.doc.add(kind);
        self.fit |= first;
        self.select(id);
        id
    }
    /// Adds a solid. On a selected flat face it stands there.
    pub fn add_solid(&mut self, kind: Kind) {
        let on = self.flat_face().filter(|(_, f)| f.z.z > 0.999);
        let at = on.map(|_| self.clicked);
        let id = self.add(kind);
        if let (Some(p), Some(f)) = (at, self.doc.get_mut(id)) {
            f.at = [p.x.round().into(), p.y.round().into(), p.z.into()];
        }
    }
    /// A threaded rod, or a hole with a thread: down into the chosen face if it looks up.
    pub fn add_thread(&mut self, hole: bool) {
        let up = self.flat_face().is_some_and(|(_, f)| f.z.z > 0.999);
        self.add_solid(Kind::thread(hole));
        let Some(f) = self.feature.and_then(|id| self.doc.get_mut(id)).filter(|_| hole) else { return };
        f.op = Op::Cut;
        if up && let Some(z) = f.at[2].plain() {
            f.at[2] = (z - 15.0).into();
        } else if !up {
            self.say("The hole goes where its position is. Click a face on top first to put it there.");
        }
    }
    pub fn add_sketch(&mut self, plane: Plane, revolve: bool) {
        let kind = if revolve { Kind::Revolve { plane, shapes: vec![], angle: 360.0.into(), flat: false } } else { Kind::extrude(plane) };
        let id = self.add(kind);
        self.build();
        self.start_sketch(id);
        if let Some(s) = &mut self.sketch {
            s.tool = Tool::Rect;
        }
    }
    pub fn add_hole(&mut self) {
        let Some((face, frame)) = self.flat_face() else {
            return self.say("Click a flat face where the hole should be, then choose Hole again.");
        };
        let p = frame.inside(self.clicked);
        let id = self.add(Kind::Hole { face, x: p.x.round().into(), y: p.y.round().into(), d: 5.0.into(), depth: 10.0.into(), through: true, head: Head::Plain, head_d: 9.0.into(), head_depth: 5.0.into() });
        self.doc.get_mut(id).unwrap().op = Op::Cut;
    }
    pub fn add_soft(&mut self, round: bool) {
        // The edges around chosen faces count as chosen too.
        let mut edges = self.edges.clone();
        if edges.is_empty() {
            edges = self.shown.iter().flat_map(|s| s.edges.iter().filter(|e| self.faces.contains(&e.a) || self.faces.contains(&e.b)).map(|e| edge_ref(e, &s.body.solid))).collect();
        }
        if edges.is_empty() {
            return self.say(format!("Click an edge first, more with Shift, then choose {} again.", if round { "Fillet" } else { "Chamfer" }));
        }
        self.add(if round { Kind::Round { edges, r: 2.0.into() } } else { Kind::Chamfer { edges, d: 1.0.into() } });
    }
    pub fn add_shell(&mut self) {
        if self.shown.is_empty() {
            return self.say("There is no body to hollow out yet.");
        }
        let open = self.faces.clone();
        if open.is_empty() {
            self.say("Hollow and closed. To open it, click faces first, then choose Shell.");
        }
        self.add(Kind::Shell { open, wall: 2.0.into() });
    }
    /// Moves the body of the chosen face or feature, or all of them.
    pub fn add_move(&mut self) {
        if self.shown.is_empty() {
            return self.say("There is no body to move yet.");
        }
        let by_face = self.faces.first().and_then(|f| self.shown.iter().find(|s| s.body.solid.face.contains(f)));
        let by_name = self.feature.and_then(|f| self.shown.iter().find(|s| s.body.id == f));
        let body = by_face.or(by_name).map(|s| s.body.id);
        let id = self.add(Kind::Move { scale: 1.0.into() });
        if let Some(f) = self.doc.get_mut(id) {
            f.body = body;
        }
    }
    /// The feature that a pattern would repeat.
    pub fn repeatable(&self) -> Option<u64> {
        self.feature.filter(|f| self.doc.get(*f).is_some_and(|f| f.kind.is_shape()))
    }
    pub fn add_pattern(&mut self, make: impl Fn(u64) -> Kind) {
        match self.repeatable() {
            Some(of) => {
                let i = self.doc.features.iter().position(|f| f.id == of).unwrap();
                self.add(make(of));
                // Directly after the original, unless something is built on it.
                let f = self.doc.features.pop().unwrap();
                self.doc.features.insert(i + 1, f);
            }
            None => self.say("Select what to repeat in the list on the left, then try again."),
        }
    }
    pub fn delete(&mut self) {
        if let Some(s) = &mut self.sketch {
            let (id, i) = (s.feature, s.shape.take());
            if let (Some(i), Some(shapes)) = (i, self.doc.get_mut(id).and_then(|f| f.kind.shapes_mut())) {
                shapes.remove(i);
            }
            return;
        }
        if let Some(id) = self.feature.take() {
            self.doc.features.retain(|f| f.id != id);
            self.deselect();
        }
    }
    pub fn duplicate(&mut self) {
        let Some(f) = self.feature.and_then(|f| self.doc.get(f)).cloned() else { return };
        let id = self.add(f.kind.clone());
        let n = self.doc.get_mut(id).unwrap();
        (n.op, n.body, n.color, n.at, n.turn) = (f.op, f.body, f.color, f.at, f.turn);
        if n.kind.placed() {
            n.at[0].shift(10.0);
        }
    }
    pub fn shift_feature(&mut self, id: u64, down: bool) {
        let f = &mut self.doc.features;
        let Some(i) = f.iter().position(|f| f.id == id) else { return };
        let j = if down { i + 1 } else { i.wrapping_sub(1) };
        if j < f.len() {
            f.swap(i, j);
        }
    }

    // Sketch and view ------------------------------------------------------------

    pub fn start_sketch(&mut self, id: u64) {
        let Some(frame) = self.builder.frame(&self.doc, id) else {
            return self.say("The face of this sketch is gone. Choose another plane on the right.");
        };
        self.select(id);
        self.sketch = Some(Sketching { feature: id, tool: Tool::Select, shape: None, pts: vec![], drag: None });
        self.show_bodies();
        let mut cam = Camera { perspective: self.settings.perspective, height: self.cam.height, ..Default::default() };
        cam.face(frame.z);
        cam.target = frame.o;
        // The face it lies on fills the view.
        if let Some(Plane::Face(f)) = self.doc.get(id).and_then(|f| f.kind.sketch()).map(|k| k.0) {
            let pts: Vec<DVec3> = self.shown.iter().flat_map(|s| (0..s.body.solid.tri.len()).filter(|&t| s.body.solid.face[t] == *f).flat_map(|t| s.body.solid.corners(t))).collect();
            if let Some(&first) = pts.first() {
                cam.fit(pts.iter().fold((first, first), |(a, b), p| (a.min(*p), b.max(*p))), 1.0);
                cam.height = cam.height.max(20.0);
            }
        }
        self.cam_goal = Some(cam);
    }
    pub fn end_sketch(&mut self) {
        if let Some(s) = self.sketch.take() {
            let empty = self.doc.get(s.feature).and_then(|f| f.kind.sketch()).is_some_and(|k| k.1.is_empty());
            if empty {
                self.doc.features.retain(|f| f.id != s.feature);
                self.deselect();
            }
            self.build();
            let (yaw, pitch) = crate::view::ISO;
            self.cam_goal = Some(Camera { yaw, pitch, ..self.cam });
            self.fit = true;
        }
    }
    pub fn look(&mut self, yaw: f64, pitch: f64) {
        self.cam_goal = Some(Camera { yaw, pitch, ..self.cam_goal.unwrap_or(self.cam) });
    }
    pub fn bounds(&self) -> Option<(DVec3, DVec3)> {
        self.visible().filter_map(|s| s.body.solid.bounds()).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
    }
    /// Cuts through the middle of what is there, or shows everything again.
    pub fn cut_open(&mut self) {
        self.section = match (self.section, self.bounds()) {
            (None, Some((a, b))) => Some((1, (a.y + b.y) / 2.0, false)),
            _ => None,
        };
    }
    pub fn visible(&self) -> impl Iterator<Item = &Shown> {
        self.shown.iter().filter(|s| !self.hidden.contains(&s.body.id))
    }

    // Files ----------------------------------------------------------------------

    /// Does something that would lose unsaved work, after asking.
    pub fn guard(&mut self, next: Next) {
        self.commit(None);
        if self.dirty() { self.dialog = Dialog::Unsaved(next) } else { self.go(next) }
    }
    pub fn go(&mut self, next: Next) {
        self.dialog = Dialog::None;
        match next {
            Next::New => self.set(Document::default(), None),
            Next::Open(Some(p)) => self.open(&p),
            Next::Open(None) => self.ask_open(false),
            Next::Quit => self.quit = true,
        }
    }
    /// Shows another document.
    fn set(&mut self, d: Document, path: Option<PathBuf>) {
        (self.doc, self.prev, self.path) = (d.clone(), d, path);
        (self.undo, self.redo, self.last_key) = (vec![], vec![], None);
        self.rev = self.next_rev;
        self.next_rev += 1;
        self.saved = self.rev;
        self.sketch = None;
        self.pulling = None;
        self.hidden.clear();
        self.deselect();
        self.builder.reset();
        self.build();
        self.cam = Camera { perspective: self.settings.perspective, ..Default::default() };
        self.cam_goal = None;
        self.fit = !self.shown.is_empty();
        if let Some(r) = &self.recovery {
            r.clear();
        }
    }
    fn read(p: &Path) -> Result<Vec<u8>, String> {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = p;
            Ok(web::take_file())
        }
        #[cfg(not(target_arch = "wasm32"))]
        std::fs::read(p).map_err(|e| e.to_string())
    }
    pub fn open(&mut self, p: &Path) {
        match Self::read(p).and_then(|b| io::decode(&b)) {
            Ok(d) => self.set(d, Some(p.into())),
            Err(e) => self.error(format!("Cannot open {}.\n{e}", p.file_name().unwrap_or_default().to_string_lossy())),
        }
    }
    pub fn import(&mut self, p: &Path) {
        let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
        match Self::read(p).and_then(|b| io::import(&name, &b)) {
            Ok(s) => {
                if self.sketch.is_some() {
                    self.end_sketch();
                }
                let id = self.doc.add_mesh(p.file_stem().unwrap_or_default().to_string_lossy().as_ref(), s);
                self.doc.get_mut(id).unwrap().op = Op::New;
                self.select(id);
                self.fit = true;
            }
            Err(e) => self.error(format!("Cannot import {name}.\n{e}")),
        }
    }
    /// Puts the shapes of an SVG drawing into the open sketch, or makes a body of them.
    pub fn import_drawing(&mut self, p: &Path) {
        let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
        let d = match Self::read(p).and_then(|b| crate::svg::read(&b)) {
            Ok(d) => d,
            Err(e) => return self.error(format!("Cannot import {name}.\n{e}")),
        };
        if let Some(id) = self.sketch.as_ref().map(|s| s.feature) {
            if let Some(s) = self.doc.get_mut(id).and_then(|f| f.kind.shapes_mut()) {
                s.extend(d.shapes);
            }
        } else {
            let kind = Kind::Extrude { plane: Plane::Top(0.0.into()), shapes: d.shapes, depth: 5.0.into(), flip: false, both: false, through: false };
            let id = self.doc.add(kind);
            let f = self.doc.get_mut(id).unwrap();
            f.name = p.file_stem().unwrap_or_default().to_string_lossy().into();
            f.op = Op::New;
            self.select(id);
            self.fit = true;
        }
        if !d.left_out.is_empty() {
            self.say(format!("Left out: {}.", d.left_out.join(", ")));
        }
    }
    /// Puts letters on the chosen face, into the open sketch, or makes a body of them.
    pub fn letter(&mut self, w: &super::dialogs::Writing) -> Result<(), String> {
        let v = self.builder.values.clone();
        let (mut shapes, missing) = crate::letters::shapes(&w.text, w.high.get(&v)?, w.bold)?;
        if let Some(id) = self.sketch.as_ref().map(|s| s.feature) {
            if let Some(s) = self.doc.get_mut(id).and_then(|f| f.kind.shapes_mut()) {
                if !s.is_empty() {
                    shapes.iter_mut().for_each(|n| n.hole ^= true);
                }
                s.extend(shapes);
            }
        } else {
            if w.depth.get(&v)? <= 0.0 {
                return Err("The depth must be more than 0".into());
            }
            let face = self.flat_face();
            let mut plane = Plane::Top(0.0.into());
            if let Some((f, frame)) = face {
                plane = Plane::Face(f);
                let mut p = frame.inside(self.clicked);
                if w.middle {
                    let corners = self.shown.iter().flat_map(|s| (0..s.body.solid.tri.len()).filter(move |&t| s.body.solid.face[t] == f).flat_map(|t| s.body.solid.corners(t)));
                    let (a, b) = corners.map(|c| frame.inside(c)).fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |m, c| (m.0.min(c), m.1.max(c)));
                    p = (a + b) / 2.0;
                }
                for c in shapes.iter_mut().filter_map(|s| if let Form::Path(p) = &mut s.form { Some(p) } else { None }).flatten() {
                    for (n, d) in c.iter_mut().zip([p.x, p.y]) {
                        *n = (((n.get(&v)? + d) * 1e4).round() / 1e4).into();
                    }
                }
            }
            let cut = face.is_some() && w.cut;
            let id = self.add(Kind::Extrude { plane, shapes, depth: w.depth.clone(), flip: cut, both: false, through: false });
            let f = self.doc.get_mut(id).unwrap();
            f.name = format!("Text {}", w.text.split_whitespace().next().unwrap_or("").chars().take(20).collect::<String>());
            f.op = if cut { Op::Cut } else if face.is_some() { Op::Join } else { Op::New };
        }
        if !missing.is_empty() {
            self.say(format!("Left out, because the font does not have it: {missing}"));
        }
        Ok(())
    }
    /// A file that was dropped or picked: a document, a mesh or a drawing.
    pub fn arrive(&mut self, p: &Path, ask: bool) {
        match io::extension(p).as_str() {
            e if io::MESHES.contains(&e) => self.import(p),
            "svg" => self.import_drawing(p),
            _ if ask => self.guard(Next::Open(Some(p.into()))),
            _ => self.open(p),
        }
    }
    pub fn ask_open(&mut self, mesh: bool) {
        #[cfg(target_arch = "wasm32")]
        {
            self.pick = Some(if mesh { ".stl,.obj,.3mf,.ply,.off,.svg" } else { ".hexacad" });
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let d = rfd::FileDialog::new();
            let d = if mesh { d.add_filter("Meshes and drawings", &["stl", "obj", "3mf", "ply", "off", "svg"]) } else { d.add_filter("HexaCAD models", &[io::EXT]) };
            if let Some(p) = d.pick_file() {
                if mesh { self.arrive(&p, false) } else { self.open(&p) }
            }
        }
    }
    fn write(p: &Path, b: &[u8]) -> Result<(), String> {
        #[cfg(target_arch = "wasm32")]
        {
            web::save_file(p, b);
            Ok(())
        }
        #[cfg(not(target_arch = "wasm32"))]
        io::write_atomic(p, b)
    }
    /// Returns whether the file was written.
    pub fn save(&mut self, elsewhere: bool) -> bool {
        self.commit(None);
        let p = match &self.path {
            Some(p) if !elsewhere => p.clone(),
            _ => {
                let name = self.path.as_ref().and_then(|p| p.file_stem()).map_or("Untitled".into(), |n| n.to_string_lossy().to_string());
                match ask_save("HexaCAD models", io::EXT, &name) {
                    Some(p) => p,
                    None => return false,
                }
            }
        };
        self.save_to(&p)
    }
    pub fn save_to(&mut self, p: &Path) -> bool {
        match io::encode(&self.doc).and_then(|b| Self::write(p, &b)) {
            Ok(()) => {
                self.saved = self.rev;
                self.path = Some(p.into());
                if let Some(r) = &self.recovery {
                    r.clear();
                }
                self.say(format!("Saved {}", self.name()));
                true
            }
            Err(e) => {
                self.error(e);
                false
            }
        }
    }
    pub fn export(&mut self, ext: &'static str) {
        if self.sketch.is_some() {
            self.end_sketch();
        }
        self.commit(None);
        let bodies: Vec<Body> = self.visible().map(|s| s.body.clone()).collect();
        let b = match io::export(ext, &bodies) {
            Ok(b) => b,
            Err(e) => return self.say(e),
        };
        let name = self.path.as_ref().and_then(|p| p.file_stem()).map_or("Untitled".into(), |n| n.to_string_lossy().to_string());
        let Some(p) = ask_save(&ext.to_uppercase(), ext, &name) else { return };
        match Self::write(&p, &b) {
            Ok(()) => self.say(format!("Exported {}", p.file_name().unwrap_or_default().to_string_lossy())),
            Err(e) => self.error(e),
        }
    }

    pub fn autosave(&mut self) {
        let (rev, now, dirty) = (self.rev, self.now, self.dirty());
        if let Some(r) = &mut self.recovery
            && dirty
            && r.rev != rev
            && now - r.at > 30.0
            && let Ok(b) = io::encode(&self.doc)
            && r.store(&b)
        {
            (r.rev, r.at) = (rev, now);
        }
    }
    pub fn recover(&mut self, file: &Path) {
        match Recovery::read(file).and_then(|b| io::decode(&b)) {
            Ok(d) => {
                self.set(d, None);
                // It is not saved anywhere the user knows.
                self.saved = 0;
                Recovery::discard(file);
            }
            Err(e) => self.error(format!("This work cannot be recovered: {e}")),
        }
    }
}

/// Seconds, also in the browser, where the usual clock does not exist.
fn web_time() -> f64 {
    #[cfg(target_arch = "wasm32")]
    return js_sys::Date::now() / 1000.0;
    #[cfg(not(target_arch = "wasm32"))]
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

pub fn edge_ref(e: &Edge, s: &Solid) -> EdgeRef {
    let (a, b) = e.lines(s).nth(e.sides.len() / 2).unwrap_or_default();
    EdgeRef { a: e.a, b: e.b, near: ((a + b) / 2.0).to_array() }
}

fn ask_save(what: &str, ext: &str, name: &str) -> Option<PathBuf> {
    let name = format!("{name}.{ext}");
    #[cfg(target_arch = "wasm32")]
    {
        let _ = what;
        Some(name.into())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let p = rfd::FileDialog::new().add_filter(what, &[ext]).set_file_name(name).save_file()?;
        Some(if io::extension(&p) == ext {
            p
        } else {
            let mut n = p.into_os_string();
            n.push(format!(".{ext}"));
            n.into()
        })
    }
}
