//! The document: parameters and a list of features. Building it gives the bodies.

use crate::expr::{Num, Values, eval, is_name};
use crate::geom::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Param {
    pub name: String,
    pub value: Num,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub params: Vec<Param>,
    pub features: Vec<Feature>,
    /// Imported meshes by name. They are stored next to the text of the document.
    #[serde(skip)]
    pub meshes: BTreeMap<String, Arc<Solid>>,
    next: u64,
}
impl Default for Document {
    fn default() -> Self {
        Document { params: vec![], features: vec![], meshes: BTreeMap::new(), next: 1 }
    }
}

/// What a feature does with the bodies that are there already.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Op {
    #[default]
    Join,
    Cut,
    Common,
    New,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Axis {
    X,
    Y,
    #[default]
    Z,
}
impl Axis {
    pub const ALL: [Axis; 3] = [Axis::X, Axis::Y, Axis::Z];
    pub fn dir(self) -> DVec3 {
        [DVec3::X, DVec3::Y, DVec3::Z][self as usize]
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Plane {
    /// Seen from above, from the front and from the right, moved by a distance.
    Top(Num),
    Front(Num),
    Right(Num),
    Face(FaceId),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shape {
    /// A hole in the shapes before it.
    pub hole: bool,
    pub form: Form,
}

/// Positions are those of the middle.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Form {
    Rect { x: Num, y: Num, w: Num, h: Num, round: Num },
    Circle { x: Num, y: Num, d: Num },
    /// `d` reaches from corner to corner.
    Polygon { x: Num, y: Num, d: Num, n: Num, turn: Num },
    Slot { x: Num, y: Num, len: Num, w: Num, turn: Num },
    /// Corners with the radius they are rounded with.
    Path(Vec<[Num; 3]>),
}

/// An edge by its two faces. If they meet more than once, the one closest to `near` is meant.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EdgeRef {
    pub a: FaceId,
    pub b: FaceId,
    pub near: [f64; 3],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Head {
    #[default]
    Plain,
    /// For a screw with a cylinder head.
    Bore,
    /// For a screw with a cone head of 90 degrees.
    Sink,
}

/// Usual metric threads: name, diameter and pitch.
pub const THREADS: [(&str, f64, f64); 12] = [
    ("M3", 3.0, 0.5),
    ("M4", 4.0, 0.7),
    ("M5", 5.0, 0.8),
    ("M6", 6.0, 1.0),
    ("M8", 8.0, 1.25),
    ("M10", 10.0, 1.5),
    ("M12", 12.0, 1.75),
    ("M16", 16.0, 2.0),
    ("M20", 20.0, 2.5),
    ("M24", 24.0, 3.0),
    ("M30", 30.0, 3.5),
    ("M36", 36.0, 4.0),
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    Box { size: [Num; 3], round: Num },
    /// `top` is empty for a cylinder and a second diameter for a cone.
    Cylinder { d: Num, top: Num, h: Num },
    Sphere { d: Num },
    Ring { d: Num, thick: Num },
    /// A metric screw thread. `gap` makes it larger all around, for holes that a screw should fit in.
    Thread { d: Num, pitch: Num, h: Num, gap: Num },
    Extrude { plane: Plane, shapes: Vec<Shape>, depth: Num, flip: bool, both: bool, through: bool },
    /// Around the vertical axis of the sketch, or the horizontal one.
    Revolve { plane: Plane, shapes: Vec<Shape>, angle: Num, flat: bool },
    Hole { face: FaceId, x: Num, y: Num, d: Num, depth: Num, through: bool, head: Head, head_d: Num, head_depth: Num },
    Mesh { data: String, scale: Num },
    Round { edges: Vec<EdgeRef>, r: Num },
    Chamfer { edges: Vec<EdgeRef>, d: Num },
    Shell { open: Vec<FaceId>, wall: Num },
    /// The number includes the feature that is repeated.
    Row { of: u64, step: [Num; 3], n: Num },
    Circle { of: u64, axis: Axis, center: [Num; 3], angle: Num, n: Num },
    Mirror { of: u64, axis: Axis, at: Num },
    /// Moves, turns and scales bodies as they are at this place in the list, around their middle.
    Move { scale: Num },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Feature {
    pub id: u64,
    pub name: String,
    pub on: bool,
    pub kind: Kind,
    pub op: Op,
    /// The body that is changed, by the feature that made it. None: all bodies.
    pub body: Option<u64>,
    pub color: Option<[u8; 3]>,
    pub at: [Num; 3],
    pub turn: [Num; 3],
}

fn nums<const N: usize>(v: [f64; N]) -> [Num; N] {
    v.map(Num::from)
}

impl Kind {
    pub fn cube() -> Kind {
        Kind::Box { size: nums([20.0; 3]), round: 0.0.into() }
    }
    pub fn cylinder() -> Kind {
        Kind::Cylinder { d: 20.0.into(), top: Num::default(), h: 20.0.into() }
    }
    /// For a screw, or for a hole that it fits in after 3D printing.
    pub fn thread(hole: bool) -> Kind {
        Kind::Thread { d: 10.0.into(), pitch: 1.5.into(), h: 15.0.into(), gap: if hole { 0.2 } else { 0.0 }.into() }
    }
    pub fn extrude(plane: Plane) -> Kind {
        Kind::Extrude { plane, shapes: vec![], depth: 10.0.into(), flip: false, both: false, through: false }
    }
    pub fn title(&self) -> &'static str {
        match self {
            Kind::Box { .. } => "Box",
            Kind::Cylinder { top, .. } if top.0.trim().is_empty() => "Cylinder",
            Kind::Cylinder { .. } => "Cone",
            Kind::Sphere { .. } => "Sphere",
            Kind::Ring { .. } => "Ring",
            Kind::Thread { .. } => "Thread",
            Kind::Extrude { .. } => "Extrude",
            Kind::Revolve { .. } => "Revolve",
            Kind::Hole { .. } => "Hole",
            Kind::Mesh { .. } => "Mesh",
            Kind::Round { .. } => "Fillet",
            Kind::Chamfer { .. } => "Chamfer",
            Kind::Shell { .. } => "Shell",
            Kind::Row { .. } => "Row",
            Kind::Circle { .. } => "Circle pattern",
            Kind::Mirror { .. } => "Mirror",
            Kind::Move { .. } => "Move",
        }
    }
    /// Whether the feature has a position and a rotation of its own.
    pub fn placed(&self) -> bool {
        matches!(self, Kind::Box { .. } | Kind::Cylinder { .. } | Kind::Sphere { .. } | Kind::Ring { .. } | Kind::Thread { .. } | Kind::Mesh { .. } | Kind::Move { .. })
    }
    /// Whether it makes a shape that is joined or cut, and that patterns can repeat.
    pub fn is_shape(&self) -> bool {
        !matches!(self, Kind::Round { .. } | Kind::Chamfer { .. } | Kind::Shell { .. } | Kind::Move { .. })
    }
    pub fn source(&self) -> Option<u64> {
        match self {
            Kind::Row { of, .. } | Kind::Circle { of, .. } | Kind::Mirror { of, .. } => Some(*of),
            _ => None,
        }
    }
    pub fn sketch(&self) -> Option<(&Plane, &Vec<Shape>)> {
        match self {
            Kind::Extrude { plane, shapes, .. } | Kind::Revolve { plane, shapes, .. } => Some((plane, shapes)),
            _ => None,
        }
    }
    pub fn shapes_mut(&mut self) -> Option<&mut Vec<Shape>> {
        match self {
            Kind::Extrude { shapes, .. } | Kind::Revolve { shapes, .. } => Some(shapes),
            _ => None,
        }
    }
}

impl Document {
    /// Adds a feature at the end and returns its number.
    pub fn add(&mut self, kind: Kind) -> u64 {
        let id = self.next;
        self.next += 1;
        let title = kind.title();
        let n = (1..).find(|n| !self.features.iter().any(|f| f.name == format!("{title} {n}"))).unwrap();
        self.features.push(Feature { id, name: format!("{title} {n}"), on: true, kind, op: Op::Join, body: None, color: None, at: nums([0.0; 3]), turn: nums([0.0; 3]) });
        id
    }
    pub fn add_mesh(&mut self, name: &str, s: Solid) -> u64 {
        let data = format!("mesh-{}", self.next);
        self.meshes.insert(data.clone(), Arc::new(s));
        let id = self.add(Kind::Mesh { data, scale: 1.0.into() });
        self.get_mut(id).unwrap().name = name.into();
        id
    }
    pub fn get(&self, id: u64) -> Option<&Feature> {
        self.features.iter().find(|f| f.id == id)
    }
    pub fn get_mut(&mut self, id: u64) -> Option<&mut Feature> {
        self.features.iter_mut().find(|f| f.id == id)
    }
    /// The values of all parameters, in whatever order they use each other.
    pub fn values(&self) -> (Values, HashMap<usize, String>) {
        let mut v = Values::new();
        let mut open: Vec<usize> = (0..self.params.len()).collect();
        let mut wrong = HashMap::new();
        open.retain(|&i| {
            let n = self.params[i].name.trim();
            let bad = if !is_name(n) {
                "use letters, digits and _ for the name"
            } else if self.params[..i].iter().any(|p| p.name.trim() == n) {
                "this name is there twice"
            } else {
                return true;
            };
            wrong.insert(i, bad.into());
            false
        });
        loop {
            let before = open.len();
            open.retain(|&i| match self.params[i].value.get(&v) {
                Ok(x) => {
                    v.insert(self.params[i].name.trim().into(), x);
                    false
                }
                Err(e) => {
                    wrong.insert(i, e);
                    true
                }
            });
            if open.len() == before {
                break;
            }
        }
        for (i, p) in self.params.iter().enumerate() {
            if v.contains_key(p.name.trim()) && !open.contains(&i) && self.params[..i].iter().all(|q| q.name.trim() != p.name.trim()) {
                wrong.remove(&i);
            }
        }
        (v, wrong)
    }
    /// Meshes that no feature uses are left out of files.
    pub fn used_meshes(&self) -> impl Iterator<Item = (&String, &Arc<Solid>)> {
        self.meshes.iter().filter(|(n, _)| self.features.iter().any(|f| matches!(&f.kind, Kind::Mesh { data, .. } if data == *n)))
    }
    /// After reading a file: numbers for new features must be free.
    pub fn check(&mut self) -> Result<(), String> {
        let mut ids: Vec<u64> = self.features.iter().map(|f| f.id).collect();
        ids.sort_unstable();
        if ids.windows(2).any(|w| w[0] == w[1]) || ids.last().is_some_and(|&i| i > 1 << 32) {
            return Err("the feature numbers in this file are damaged".into());
        }
        self.next = self.next.max(ids.last().map_or(1, |i| i + 1)).min(1 << 33);
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct Body {
    /// The feature that made it.
    pub id: u64,
    pub color: [u8; 3],
    pub solid: Arc<Solid>,
}

/// The result of the features up to one of them.
#[derive(Clone, Default)]
struct State {
    bodies: Vec<Body>,
    /// The shapes each feature made, for patterns.
    shapes: HashMap<u64, Vec<Arc<Solid>>>,
    errors: Vec<(u64, String)>,
}

/// Builds the bodies and keeps what is needed to build only the changed end the next time.
#[derive(Default)]
pub struct Builder {
    steps: Vec<(String, State)>,
    pub values: Values,
    pub param_errors: HashMap<usize, String>,
}

pub const BODY_COLOR: [u8; 3] = [0xBC, 0xBC, 0xBE];

impl Builder {
    pub fn build(&mut self, d: &Document) {
        let (values, wrong) = d.values();
        let mut same = self.values == values;
        (self.values, self.param_errors) = (values, wrong);
        for (i, f) in d.features.iter().enumerate() {
            let key = serde_json::to_string(f).unwrap_or_default();
            same = same && self.steps.get(i).is_some_and(|s| s.0 == key);
            if same {
                continue;
            }
            self.steps.truncate(i);
            let mut s = self.steps.last().map(|s| s.1.clone()).unwrap_or_default();
            if f.on
                && let Err(e) = s.run(f, d, &self.values)
            {
                s.errors.push((f.id, e));
            }
            self.steps.push((key, s));
        }
        self.steps.truncate(d.features.len());
    }
    /// Forgets everything, for another document.
    pub fn reset(&mut self) {
        *self = Builder::default();
    }
    pub fn bodies(&self) -> &[Body] {
        self.steps.last().map_or(&[], |s| &s.1.bodies)
    }
    /// The bodies as a feature finds them.
    pub fn bodies_before(&self, d: &Document, id: u64) -> &[Body] {
        match d.features.iter().position(|f| f.id == id) {
            Some(i) if i > 0 => self.steps.get(i - 1).map_or(&[], |s| &s.1.bodies),
            _ => &[],
        }
    }
    pub fn errors(&self) -> &[(u64, String)] {
        self.steps.last().map_or(&[], |s| &s.1.errors)
    }
    /// The plane of a sketch or a hole, as it is where the feature stands in the list.
    pub fn frame(&self, d: &Document, id: u64) -> Option<Frame> {
        let i = d.features.iter().position(|f| f.id == id)?;
        let none = State::default();
        let s = if i == 0 { &none } else { &self.steps.get(i - 1)?.1 };
        match &d.features[i].kind {
            Kind::Hole { face, .. } => s.frame(&Plane::Face(*face), &self.values).ok(),
            k => s.frame(k.sketch()?.0, &self.values).ok(),
        }
    }
}

fn named(v: Result<f64, String>, what: &str) -> Result<f64, String> {
    v.map_err(|e| format!("{what}: {e}"))
}
fn point(n: &[Num; 3], v: &Values, what: &str) -> Result<DVec3, String> {
    Ok(DVec3::new(named(n[0].get(v), &format!("{what} X"))?, named(n[1].get(v), &format!("{what} Y"))?, named(n[2].get(v), &format!("{what} Z"))?))
}
fn positive(n: &Num, v: &Values, what: &str) -> Result<f64, String> {
    let x = named(n.get(v), what)?;
    if x > 1e-6 && x < 1e7 { Ok(x) } else { Err(format!("{what} must be more than 0")) }
}
fn count(n: &Num, v: &Values, least: usize) -> Result<usize, String> {
    let x = named(n.get(v), "number")?.round();
    if x >= least as f64 && x <= 500.0 { Ok(x as usize) } else { Err(format!("the number must be between {least} and 500")) }
}

/// The outline of one shape of a sketch.
pub fn outline(f: &Form, v: &Values) -> Result<Outline, String> {
    let at = |x: &Num, y: &Num| -> Result<DVec2, String> { Ok(DVec2::new(named(x.get(v), "X")?, named(y.get(v), "Y")?)) };
    match f {
        Form::Rect { x, y, w, h, round } => {
            let (c, w, h) = (at(x, y)?, positive(w, v, "width")? / 2.0, positive(h, v, "height")? / 2.0);
            let r = named(round.get(v), "corner radius")?.max(0.0);
            Outline::corners(&[(-w, -h), (w, -h), (w, h), (-w, h)].map(|(x, y)| (c + DVec2::new(x, y), r)))
        }
        Form::Circle { x, y, d } => Ok(Outline::circle(at(x, y)?, positive(d, v, "diameter")? / 2.0, 0)),
        Form::Polygon { x, y, d, n, turn } => {
            let (c, r, n, turn) = (at(x, y)?, positive(d, v, "diameter")? / 2.0, count(n, v, 3)?, named(turn.get(v), "rotation")?);
            let p: Vec<_> = (0..n).map(|i| (c + DVec2::from_angle((turn + 360.0 * i as f64 / n as f64).to_radians()) * r, 0.0)).collect();
            Outline::corners(&p)
        }
        Form::Slot { x, y, len, w, turn } => {
            let (c, len, w, turn) = (at(x, y)?, positive(len, v, "length")?, positive(w, v, "width")?, named(turn.get(v), "rotation")?);
            if len <= w {
                return Err("the slot must be longer than wide".into());
            }
            let (r, a) = (w / 2.0, DVec2::from_angle(turn.to_radians()));
            let half = pieces(r) / 2;
            let mut o = Outline::default();
            for (side, start) in [(1.0, -90.0f64), (-1.0, 90.0)] {
                for i in 0..=half {
                    let q = DVec2::from_angle((start + 180.0 * i as f64 / half as f64).to_radians()) * r + DVec2::X * side * (len / 2.0 - r);
                    let k = if side > 0.0 { 0 } else { 2 };
                    o.push(c + a.rotate(q), if i < half { k } else { k + 1 });
                }
            }
            Ok(o)
        }
        Form::Path(p) => {
            let p: Vec<_> = p.iter().map(|[x, y, r]| Ok((at(x, y)?, named(r.get(v), "radius")?.max(0.0)))).collect::<Result<_, String>>()?;
            Outline::corners(&p)
        }
    }
}

/// All shapes of a sketch as solids, holes taken out.
fn sketched(shapes: &[Shape], v: &Values, make: impl Fn(Outline, bool) -> Result<Solid, String>) -> Result<Solid, String> {
    if shapes.is_empty() {
        return Err("the sketch is empty".into());
    }
    let mut out = Solid::default();
    for (i, s) in shapes.iter().enumerate() {
        let what = |e| format!("shape {}: {e}", i + 1);
        // Each shape has 32 names for its faces, longer paths share some.
        let s1 = outline(&s.form, v).and_then(|o| make(o, s.hole)).map_err(what)?;
        let s1 = s1.named(|f| if f < 2 { f } else { 2 + i as u64 * 32 + (f - 2) % 32 });
        out = if s.hole { out.combine(&s1, Combine::Subtract) } else if out.is_empty() { Ok(s1) } else { out.combine(&s1, Combine::Add) }.map_err(what)?;
    }
    if out.is_empty() { Err("the holes leave nothing".into()) } else { Ok(out) }
}

impl State {
    fn frame(&self, p: &Plane, v: &Values) -> Result<Frame, String> {
        let (x, y, z, d) = match p {
            Plane::Top(d) => (DVec3::X, DVec3::Y, DVec3::Z, d),
            Plane::Front(d) => (DVec3::X, DVec3::Z, -DVec3::Y, d),
            Plane::Right(d) => (DVec3::Y, DVec3::Z, DVec3::X, d),
            Plane::Face(f) => {
                let found = self.bodies.iter().find_map(|b| b.solid.plane(*f));
                let (p, n) = found.ok_or("the flat face this belongs to is gone")?;
                return Ok(Frame::on(p, n));
            }
        };
        Ok(Frame { o: z * named(d.get(v), "distance")?, x, y, z })
    }
    /// Longer than everything there is.
    fn far(&self) -> f64 {
        self.bodies.iter().filter_map(|b| b.solid.bounds()).map(|(a, b)| a.abs().max(b.abs()).length()).fold(0.0, f64::max) * 2.0 + 10.0
    }

    fn run(&mut self, f: &Feature, d: &Document, v: &Values) -> Result<(), String> {
        match &f.kind {
            Kind::Round { edges, r } => return self.soften(f, edges, positive(r, v, "radius")?, true),
            Kind::Chamfer { edges, d } => return self.soften(f, edges, positive(d, v, "size")?, false),
            Kind::Shell { open, wall } => {
                let wall = positive(wall, v, "wall")?;
                let mut done = false;
                for b in self.bodies.iter_mut().filter(|b| f.body.is_none_or(|i| i == b.id)) {
                    // With openings, only the bodies that have them are meant.
                    if !open.is_empty() && !b.solid.face.iter().any(|f| open.contains(f)) {
                        continue;
                    }
                    b.solid = Arc::new(b.solid.hollow(wall, open)?);
                    done = true;
                }
                return if done { Ok(()) } else { Err("there is no body to hollow out".into()) };
            }
            Kind::Move { scale } => {
                let k = positive(scale, v, "scale")?;
                let at = |n: &[Num; 3]| -> Result<DVec3, String> { Ok(DVec3::new(n[0].get(v)?, n[1].get(v)?, n[2].get(v)?)) };
                let to = Frame::placed(at(&f.at)?, at(&f.turn)?);
                let mut meant: Vec<&mut Body> = self.bodies.iter_mut().filter(|b| f.body.is_none_or(|i| i == b.id)).collect();
                let (lo, hi) = meant
                    .iter()
                    .filter_map(|b| b.solid.bounds())
                    .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
                    .ok_or("there is no body to move")?;
                let mid = (lo + hi) / 2.0;
                for b in &mut meant {
                    b.solid = Arc::new((*b.solid).clone().moved(|p| mid + to.out((p - mid) * k)));
                }
                return Ok(());
            }
            _ => {}
        }
        let shapes = self.shapes(f, d, v)?;
        let (op, body, color) = match f.kind.source().and_then(|s| d.get(s)) {
            // Copies do what the original does.
            Some(s) => {
                let mut s = s;
                while let Some(t) = s.kind.source().and_then(|t| d.get(t)) {
                    s = t;
                }
                (s.op, s.body, f.color.or(s.color))
            }
            None => (f.op, f.body, f.color),
        };
        for s in &shapes {
            self.apply(f.id, op, body, color, s)?;
        }
        self.shapes.insert(f.id, shapes);
        Ok(())
    }

    fn apply(&mut self, id: u64, op: Op, body: Option<u64>, color: Option<[u8; 3]>, s: &Arc<Solid>) -> Result<(), String> {
        let hit: Vec<usize> = (0..self.bodies.len()).filter(|&i| body.is_none_or(|b| b == self.bodies[i].id)).collect();
        if op != Op::New && body.is_some() && hit.is_empty() {
            return Err("the body it belongs to is gone".into());
        }
        match op {
            Op::Join if !hit.is_empty() => {
                let mut all = (**s).clone();
                for &i in &hit {
                    all = self.bodies[i].solid.combine(&all, Combine::Add)?;
                }
                self.bodies[hit[0]].solid = Arc::new(all);
                for &i in hit[1..].iter().rev() {
                    self.bodies.remove(i);
                }
            }
            Op::New | Op::Join => self.bodies.push(Body { id, color: color.unwrap_or(BODY_COLOR), solid: s.clone() }),
            Op::Cut | Op::Common => {
                if hit.is_empty() {
                    return Err("there is no body yet that this could change".into());
                }
                let how = if op == Op::Cut { Combine::Subtract } else { Combine::Intersect };
                let new = hit.iter().map(|&i| self.bodies[i].solid.combine(s, how)).collect::<Result<Vec<_>, _>>()?;
                for (&i, n) in hit.iter().zip(new) {
                    self.bodies[i].solid = Arc::new(n);
                }
                self.bodies.retain(|b| !b.solid.is_empty());
            }
        }
        Ok(())
    }

    /// The shapes a feature adds or takes away.
    fn shapes(&self, f: &Feature, d: &Document, v: &Values) -> Result<Vec<Arc<Solid>>, String> {
        let own = |s: Solid| s.named(|l| face_id(f.id, 0, l as usize));
        let one = |s: Solid| Ok(vec![Arc::new(own(s))]);
        let placed = |s: Solid| -> Result<_, String> {
            let p = Frame::placed(point(&f.at, v, "position")?, point(&f.turn, v, "rotation")?);
            one(s.moved(|q| p.out(q)))
        };
        let line = |p: &[(f64, f64)]| {
            let mut o = Outline::default();
            for (i, (x, y)) in p.iter().enumerate() {
                o.push(DVec2::new(*x, *y), i);
            }
            o
        };
        let source = |id: u64| -> Result<&Vec<Arc<Solid>>, String> {
            let s = d.get(id).ok_or("the feature to repeat is gone")?;
            if !s.kind.is_shape() {
                return Err(format!("{} cannot be repeated", s.name));
            }
            self.shapes.get(&id).ok_or_else(|| format!("{} must come first in the list and work", s.name))
        };
        // Copies of all shapes of a feature, except the first, which is there already.
        let copies = |of: u64, n: usize, at: &dyn Fn(usize, DVec3) -> DVec3, flip: bool| -> Result<Vec<Arc<Solid>>, String> {
            let mut out = vec![];
            let from = source(of)?;
            if from.len() * n > 1000 {
                return Err("these are too many copies".into());
            }
            for i in 1..n {
                for s in from {
                    let s = (**s).clone().moved(|p| at(i, p)).named(|l| in_copy(l, f.id, i));
                    out.push(Arc::new(if flip { s.turned_inside_out() } else { s }));
                }
            }
            Ok(out)
        };
        match &f.kind {
            Kind::Box { size, round } => {
                let (w, h) = (positive(&size[0], v, "width")? / 2.0, positive(&size[1], v, "depth")? / 2.0);
                let r = named(round.get(v), "corner radius")?.max(0.0);
                let o = Outline::corners(&[(-w, -h), (w, -h), (w, h), (-w, h)].map(|(x, y)| (DVec2::new(x, y), r)))?;
                placed(prism(o, 0.0, positive(&size[2], v, "height")?)?)
            }
            Kind::Cylinder { d, top, h } => {
                let (r, h) = (named(d.get(v), "diameter")? / 2.0, positive(h, v, "height")?);
                let t = if top.0.trim().is_empty() { r } else { named(top.get(v), "top diameter")? / 2.0 };
                if r < 0.0 || t < 0.0 || r + t < 1e-6 {
                    return Err("diameter must be more than 0".into());
                }
                placed(if r == t { prism(Outline::circle(DVec2::ZERO, r, 0), 0.0, h)? } else { revolve(line(&[(0.0, 0.0), (r, 0.0), (t, h), (0.0, h)]), 360.0)? })
            }
            Kind::Sphere { d } => {
                let r = positive(d, v, "diameter")? / 2.0;
                let n = pieces(r) / 2;
                let mut o = Outline::default();
                for i in 0..=n {
                    let (s, c) = (std::f64::consts::PI * (i as f64 / n as f64 - 0.5)).sin_cos();
                    o.push(DVec2::new(if i == 0 || i == n { 0.0 } else { c * r }, s * r), 0);
                }
                placed(revolve(o, 360.0)?)
            }
            Kind::Thread { d, pitch, h, gap } => {
                let r = positive(d, v, "diameter")? / 2.0 + named(gap.get(v), "gap")?;
                placed(thread(r, positive(pitch, v, "pitch")?, positive(h, v, "length")?)?)
            }
            Kind::Ring { d, thick } => {
                let (r, t) = (positive(d, v, "diameter")? / 2.0, positive(thick, v, "thickness")? / 2.0);
                if t >= r {
                    return Err("the ring is too thick for its diameter".into());
                }
                placed(revolve(Outline::circle(DVec2::new(r, 0.0), t, 0), 360.0)?)
            }
            Kind::Extrude { plane, shapes, depth, flip, both, through } => {
                let p = self.frame(plane, v)?;
                let len = if *through { self.far() } else { positive(depth, v, "depth")? };
                let (a, b) = if *both { (-len / 2.0, len / 2.0) } else if *flip { (-len, 0.0) } else { (0.0, len) };
                let (a, b) = if *both && *through { (-len, len) } else { (a, b) };
                // Holes reach through, so that no thin skin can stay.
                let s = sketched(shapes, v, |o, hole| prism(o, a - hole as u8 as f64, b + hole as u8 as f64))?;
                one(s.moved(|q| p.out(q)))
            }
            Kind::Revolve { plane, shapes, angle, flat } => {
                let p = self.frame(plane, v)?;
                let angle = named(angle.get(v), "angle")?;
                let s = sketched(shapes, v, |mut o, _| {
                    // The outline in distance from the axis and position along it.
                    let mut left = true;
                    for q in &mut o.pts {
                        if *flat {
                            *q = DVec2::new(q.y, -q.x);
                        }
                        left &= q.x < 1e-9;
                    }
                    if left {
                        for q in &mut o.pts {
                            q.x = -q.x;
                        }
                    }
                    Ok(revolve(o, angle)?.moved(|q| if left { DVec3::new(-q.x, -q.y, q.z) } else { q }))
                })?;
                // Turning starts in the plane of the sketch: distance, out of the plane, along the axis.
                one(s.moved(|q| if *flat { p.out(DVec3::new(-q.z, q.x, -q.y)) } else { p.out(DVec3::new(q.x, q.z, -q.y)) }))
            }
            Kind::Hole { face, x, y, d, depth, through, head, head_d, head_depth } => {
                let p = self.frame(&Plane::Face(*face), v)?;
                let r = positive(d, v, "diameter")? / 2.0;
                let len = if *through { self.far() } else { positive(depth, v, "depth")? };
                let up = 0.01;
                let o = if *head == Head::Plain {
                    line(&[(0.0, -len), (r, -len), (r, up), (0.0, up)])
                } else {
                    let hr = positive(head_d, v, "head diameter")? / 2.0;
                    if hr <= r {
                        return Err("the head must be wider than the hole".into());
                    }
                    let deep = if *head == Head::Bore { positive(head_depth, v, "head depth")? } else { hr - r };
                    if deep >= len {
                        return Err("the hole must be deeper than its head".into());
                    }
                    if *head == Head::Bore { line(&[(0.0, -len), (r, -len), (r, -deep), (hr, -deep), (hr, up), (0.0, up)]) } else { line(&[(0.0, -len), (r, -len), (r, -deep), (hr, 0.0), (hr, up), (0.0, up)]) }
                };
                let c = DVec3::new(named(x.get(v), "X")?, named(y.get(v), "Y")?, 0.0);
                one(revolve(o, 360.0)?.moved(|q| p.out(q + c)))
            }
            Kind::Mesh { data, scale } => {
                let k = positive(scale, v, "scale")?;
                let m = d.meshes.get(data).ok_or("the mesh is missing in this file")?;
                placed((**m).clone().moved(|q| q * k))
            }
            Kind::Row { of, step, n } => {
                let step = point(step, v, "step")?;
                copies(*of, count(n, v, 1)?, &|i, p| p + step * i as f64, false)
            }
            Kind::Circle { of, axis, center, angle, n } => {
                let (c, angle, n) = (point(center, v, "center")?, named(angle.get(v), "angle")?, count(n, v, 1)?);
                // A full turn ends where it began, so its last copy would be the first.
                let one = if angle.abs() > 359.999 { angle / n as f64 } else { angle / (n.max(2) - 1) as f64 };
                copies(*of, n, &|i, p| DMat3::from_axis_angle(axis.dir(), (one * i as f64).to_radians()) * (p - c) + c, false)
            }
            Kind::Mirror { of, axis, at } => {
                let (n, at) = (axis.dir(), named(at.get(v), "position")?);
                copies(*of, 2, &|_, p| p - n * (2.0 * (p.dot(n) - at)), true)
            }
            Kind::Round { .. } | Kind::Chamfer { .. } | Kind::Shell { .. } | Kind::Move { .. } => unreachable!("these change bodies"),
        }
    }

    fn soften(&mut self, f: &Feature, edges: &[EdgeRef], size: f64, round: bool) -> Result<(), String> {
        if edges.is_empty() {
            return Err("no edges are chosen".into());
        }
        let mut left: Vec<(usize, &EdgeRef)> = edges.iter().enumerate().collect();
        for b in &mut self.bodies {
            let all = b.solid.edges();
            let mut now: Option<Solid> = None;
            let mut wrong = None;
            left.retain(|(i, r)| {
                let near = DVec3::from_array(r.near);
                let same = all.iter().filter(|e| (e.a, e.b) == (r.a.min(r.b), r.a.max(r.b)));
                let Some(e) = same.min_by(|x, y| x.away(&b.solid, near).total_cmp(&y.away(&b.solid, near))) else { return true };
                match now.as_ref().unwrap_or(&b.solid).soften(&b.solid, e, size, round, face_id(f.id, 0, *i)) {
                    Ok(s) => now = Some(s),
                    Err(e) => wrong = Some(e),
                }
                false
            });
            if let Some(e) = wrong {
                return Err(e);
            }
            if let Some(s) = now {
                b.solid = Arc::new(s);
            }
        }
        match left.len() {
            0 => Ok(()),
            1 => Err("one of the edges is gone".into()),
            n => Err(format!("{n} of the edges are gone")),
        }
    }
}

/// Checks a value for display next to a field.
pub fn show(n: &Num, v: &Values) -> Result<f64, String> {
    eval(&n.0, v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    fn build(d: &Document) -> Builder {
        let mut b = Builder::default();
        b.build(d);
        b
    }
    fn volume(d: &Document) -> f64 {
        let b = build(d);
        assert_eq!(b.errors(), &[], "no errors");
        b.bodies().iter().map(|b| b.solid.volume()).sum()
    }
    fn near(a: f64, b: f64) {
        assert!((a - b).abs() <= 0.02 * b.abs(), "{a} is not {b}");
    }
    fn rect(w: f64, h: f64) -> Shape {
        Shape { hole: false, form: Form::Rect { x: 0.0.into(), y: 0.0.into(), w: w.into(), h: h.into(), round: 0.0.into() } }
    }
    fn circle(x: f64, y: f64, d: f64, hole: bool) -> Shape {
        Shape { hole, form: Form::Circle { x: x.into(), y: y.into(), d: d.into() } }
    }
    fn drill(face: FaceId) -> Kind {
        Kind::Hole { face, x: 5.0.into(), y: 5.0.into(), d: 4.0.into(), depth: 10.0.into(), through: true, head: Head::Plain, head_d: 8.0.into(), head_depth: 4.0.into() }
    }

    #[test]
    fn parameters_can_use_each_other_in_any_order() {
        let mut d = Document::default();
        for (n, v) in [("b", "a * 2"), ("a", "5"), ("x", "y"), ("y", "x"), ("a", "3"), ("2c", "1")] {
            d.params.push(Param { name: n.into(), value: Num(v.into()) });
        }
        let (v, wrong) = d.values();
        assert_eq!((v["a"], v["b"], v.len()), (5.0, 10.0, 2));
        let mut w: Vec<_> = wrong.keys().copied().collect();
        w.sort();
        assert_eq!(w, [2, 3, 4, 5]);
    }

    #[test]
    fn a_hole_and_a_fillet_follow_a_changed_size() {
        let mut d = Document::default();
        d.params.push(Param { name: "h".into(), value: 20.0.into() });
        let b = d.add(Kind::cube());
        if let Kind::Box { size, .. } = &mut d.get_mut(b).unwrap().kind {
            size[2] = Num("h".into());
        }
        let top = face_id(b, 0, 1);
        let h = d.add(drill(top));
        d.get_mut(h).unwrap().op = Op::Cut;
        near(volume(&d), 8000.0 - PI * 4.0 * 20.0);
        let r = d.add(Kind::Round { edges: vec![EdgeRef { a: top, b: face_id(b, 0, 2), near: [0.0, -10.0, 20.0] }], r: 2.0.into() });
        let part = (4.0 - PI) * 20.0;
        near(volume(&d), 8000.0 - PI * 80.0 - part);
        d.params[0].value = 35.0.into();
        near(volume(&d), 14000.0 - PI * 140.0 - part);
        // The order of the list counts, and what does not work is reported without losing the rest.
        d.get_mut(b).unwrap().on = false;
        let e = build(&d);
        assert_eq!(e.errors().iter().map(|e| e.0).collect::<Vec<_>>(), [h, r]);
    }

    #[test]
    fn sketches_have_holes_and_planes() {
        let mut d = Document::default();
        let e = d.add(Kind::Extrude { plane: Plane::Front(5.0.into()), shapes: vec![rect(20.0, 10.0), circle(0.0, 0.0, 6.0, true), circle(0.0, 0.0, 2.0, false)], depth: 4.0.into(), flip: false, both: false, through: false });
        near(volume(&d), 4.0 * (200.0 - PI * 9.0 + PI));
        let b = build(&d);
        let (lo, hi) = b.bodies()[0].solid.bounds().unwrap();
        assert!((lo - DVec3::new(-10.0, -9.0, -5.0)).length() < 1e-9 && (hi - DVec3::new(10.0, -5.0, 5.0)).length() < 1e-9, "{lo} {hi}");
        // A sketch on its front face that cuts all the way.
        let c = d.add(Kind::Extrude { plane: Plane::Face(face_id(e, 0, 1)), shapes: vec![circle(7.0, 0.0, 2.0, false)], depth: 1.0.into(), flip: true, both: false, through: true });
        d.get_mut(c).unwrap().op = Op::Cut;
        near(volume(&d), 4.0 * (200.0 - PI * 9.0));
        let f = build(&d).frame(&d, c).unwrap();
        assert!((f.z + DVec3::Y).length() < 1e-9 && (f.y - DVec3::Z).length() < 1e-9, "the picture stays upright");
    }

    #[test]
    fn revolved_sketches() {
        for (flat, x, y) in [(false, 10.0, 3.0), (false, -10.0, 3.0), (true, 3.0, 10.0), (true, 3.0, -10.0)] {
            let mut d = Document::default();
            let id = d.add(Kind::Revolve { plane: Plane::Top(0.0.into()), shapes: vec![circle(x, y, 4.0, false)], angle: 90.0.into(), flat });
            near(volume(&d), PI * 4.0 * 10.0 * PI / 2.0);
            // The start lies in the sketch, around the circle that was drawn.
            let b = build(&d);
            let s = &b.bodies()[0].solid;
            let start = (0..s.tri.len()).filter(|&t| s.face[t] == face_id(id, 0, 0)).flat_map(|t| s.corners(t)).collect::<Vec<_>>();
            assert!(start.iter().all(|p| p.z.abs() < 1e-9 && ((p.truncate() - DVec2::new(x, y)).length() - 2.0).abs() < 1e-6), "{flat} {x}");
        }
        let mut d = Document::default();
        d.add(Kind::Revolve { plane: Plane::Top(0.0.into()), shapes: vec![circle(1.0, 0.0, 4.0, false)], angle: 360.0.into(), flat: false });
        assert!(build(&d).errors()[0].1.contains("side of the axis"));
    }

    #[test]
    fn patterns_repeat_what_a_feature_does() {
        let mut d = Document::default();
        d.add(Kind::Box { size: nums([100.0, 100.0, 5.0]), round: 0.0.into() });
        let c = d.add(Kind::cylinder());
        let f = d.get_mut(c).unwrap();
        (f.op, f.at) = (Op::Cut, nums([30.0, 0.0, -5.0]));
        f.kind = Kind::Cylinder { d: 10.0.into(), top: Num::default(), h: 20.0.into() };
        let ring = d.add(Kind::Circle { of: c, axis: Axis::Z, center: nums([0.0; 3]), angle: 360.0.into(), n: 6.0.into() });
        near(volume(&d), 50000.0 - 6.0 * PI * 25.0 * 5.0);
        d.get_mut(ring).unwrap().kind = Kind::Row { of: c, step: nums([0.0, 15.0, 0.0]), n: 3.0.into() };
        near(volume(&d), 50000.0 - 3.0 * PI * 25.0 * 5.0);
        d.get_mut(ring).unwrap().kind = Kind::Mirror { of: c, axis: Axis::X, at: 0.0.into() };
        near(volume(&d), 50000.0 - 2.0 * PI * 25.0 * 5.0);
        // Of a feature that comes later or is gone.
        d.features.swap(1, 2);
        assert_eq!(build(&d).errors().len(), 1);
    }

    #[test]
    fn bodies_stay_apart_until_joined() {
        let mut d = Document::default();
        let a = d.add(Kind::cube());
        let b = d.add(Kind::cube());
        let f = d.get_mut(b).unwrap();
        (f.op, f.at[0]) = (Op::New, 10.0.into());
        assert_eq!(build(&d).bodies().len(), 2);
        let c = d.add(Kind::cube());
        let f = d.get_mut(c).unwrap();
        (f.op, f.body, f.at[2]) = (Op::Cut, Some(a), 10.0.into());
        let v: Vec<f64> = build(&d).bodies().iter().map(|b| b.solid.volume().round()).collect();
        assert_eq!(v, [4000.0, 8000.0]);
        d.get_mut(c).unwrap().op = Op::Join;
        d.get_mut(c).unwrap().body = None;
        assert_eq!(build(&d).bodies().len(), 1);
    }

    #[test]
    fn unchanged_features_are_not_built_again() {
        let mut d = Document::default();
        d.add(Kind::cube());
        let c = d.add(Kind::cylinder());
        let mut b = Builder::default();
        b.build(&d);
        let before = b.steps[0].1.bodies[0].solid.clone();
        d.get_mut(c).unwrap().at[0] = 5.0.into();
        b.build(&d);
        assert!(Arc::ptr_eq(&before, &b.steps[0].1.bodies[0].solid));
        d.features.pop();
        b.build(&d);
        near(b.bodies()[0].solid.volume(), 8000.0);
    }

    #[test]
    fn all_kinds_work_with_their_usual_sizes() {
        let slot = Form::Slot { x: 0.0.into(), y: 0.0.into(), len: 20.0.into(), w: 6.0.into(), turn: 30.0.into() };
        let hexagon = Form::Polygon { x: 0.0.into(), y: 0.0.into(), d: 10.0.into(), n: 6.0.into(), turn: 0.0.into() };
        for (form, area) in [(slot, 14.0 * 6.0 + PI * 9.0), (hexagon, 64.95)] {
            let mut d = Document::default();
            d.add(Kind::Extrude { plane: Plane::Top(0.0.into()), shapes: vec![Shape { hole: false, form }], depth: 2.0.into(), flip: false, both: true, through: false });
            near(volume(&d), 2.0 * area);
        }
        for (k, want) in [
            (Kind::Sphere { d: 20.0.into() }, PI * 4000.0 / 3.0),
            (Kind::Ring { d: 20.0.into(), thick: 4.0.into() }, PI * 4.0 * PI * 20.0),
            (Kind::Cylinder { d: 20.0.into(), top: 0.0.into(), h: 30.0.into() }, PI * 1000.0),
        ] {
            let mut d = Document::default();
            let id = d.add(k);
            d.get_mut(id).unwrap().turn = nums([30.0, 40.0, 50.0]);
            near(volume(&d), want);
        }
        for (head, want) in [(Head::Bore, PI * (4.0 * 20.0 + 12.0 * 4.0)), (Head::Sink, PI * (4.0 * 18.0 + 2.0 / 3.0 * (4.0 + 8.0 + 16.0)))] {
            let mut d = Document::default();
            let b = d.add(Kind::cube());
            let mut k = drill(face_id(b, 0, 1));
            if let Kind::Hole { head: h, .. } = &mut k {
                *h = head;
            }
            let h = d.add(k);
            d.get_mut(h).unwrap().op = Op::Cut;
            let cut = 8000.0 - volume(&d);
            near(cut, want);
        }
    }

    #[test]
    fn bodies_can_be_moved_turned_and_scaled() {
        let mut d = Document::default();
        let a = d.add(Kind::Box { size: nums([20.0, 10.0, 10.0]), round: 0.0.into() });
        let b = d.add(Kind::cube());
        let f = d.get_mut(b).unwrap();
        (f.op, f.at[0]) = (Op::New, 50.0.into());
        let was: Vec<_> = build(&d).bodies().iter().map(|b| b.solid.bounds().unwrap()).collect();
        let m = d.add(Kind::Move { scale: 2.0.into() });
        let f = d.get_mut(m).unwrap();
        (f.body, f.at, f.turn) = (Some(a), nums([0.0, 0.0, 7.0]), nums([0.0, 0.0, 90.0]));
        let now: Vec<_> = build(&d).bodies().iter().map(|b| b.solid.bounds().unwrap()).collect();
        assert_eq!(was[1], now[1]);
        let size = now[0].1 - now[0].0;
        assert!((size - DVec3::new(20.0, 40.0, 20.0)).length() < 1e-6, "{size}");
        let step = (now[0].0 + now[0].1 - was[0].0 - was[0].1) / 2.0;
        assert!((step - DVec3::new(0.0, 0.0, 7.0)).length() < 1e-6, "{step}");
        assert!(closed(&build(&d).bodies()[0].solid));
        // Its faces keep their names, so a hole still finds its place.
        let h = d.add(drill(face_id(a, 0, 1)));
        d.get_mut(h).unwrap().op = Op::Cut;
        assert_eq!(build(&d).errors().len(), 0);
        d.get_mut(m).unwrap().kind = Kind::Move { scale: 0.0.into() };
        assert_eq!(build(&d).errors().len(), 1);
    }

    /// Every edge has exactly one triangle on each side.
    fn closed(s: &Solid) -> bool {
        let mut n: HashMap<(u32, u32), i32> = HashMap::new();
        for t in &s.tri {
            for k in 0..3 {
                *n.entry((t[k], t[(k + 1) % 3])).or_default() += 1;
            }
        }
        n.iter().all(|((a, b), c)| *c == 1 && n.get(&(*b, *a)) == Some(&1))
    }

    #[test]
    fn everyday_parts_stay_whole() {
        for corner in [0.0, 6.0] {
            for face in [0, 1] {
                // A box with one side rounded all the way round, then hollowed out from the other.
                let mut d = Document::default();
                let b = d.add(Kind::Box { size: nums([60.0, 40.0, 20.0]), round: corner.into() });
                let e = build(&d);
                let s = &e.bodies()[0].solid;
                let (f, other) = (face_id(b, 0, face), face_id(b, 0, 1 - face));
                let edges: Vec<EdgeRef> = s
                    .edges()
                    .iter()
                    .filter(|e| e.a == f || e.b == f)
                    .map(|e| {
                        let (p, q) = e.lines(s).nth(e.sides.len() / 2).unwrap();
                        EdgeRef { a: e.a, b: e.b, near: ((p + q) / 2.0).to_array() }
                    })
                    .collect();
                assert!(edges.len() >= 4);
                for round in [true, false] {
                    let mut d = d.clone();
                    d.add(if round { Kind::Round { edges: edges.clone(), r: 3.0.into() } } else { Kind::Chamfer { edges: edges.clone(), d: 3.0.into() } });
                    let around = if corner > 0.0 { 200.0 - 12.0 * 4.0 + 12.0 * PI } else { 200.0 };
                    let part = if round { (4.0 - PI) / 4.0 * 9.0 } else { 4.5 };
                    let full = 20.0 * (2400.0 - (4.0 - PI) * corner * corner);
                    let r = build(&d);
                    assert_eq!(r.errors(), &[], "{corner} {face} {round}");
                    let s = &r.bodies()[0].solid;
                    assert!(closed(s));
                    let cut = (full - s.volume()) / (part * around);
                    assert!((0.9..1.05).contains(&cut), "{corner} {face} {round}: {cut}");
                    d.add(Kind::Shell { open: vec![other], wall: 1.5.into() });
                    let r = build(&d);
                    assert_eq!(r.errors(), &[], "shell {corner} {face} {round}");
                    let s = &r.bodies()[0].solid;
                    assert!(closed(s) && s.volume() < full * 0.4 && s.volume() > 3000.0, "{}", s.volume());
                }
            }
        }
    }

    #[test]
    fn many_holes_are_quick_enough() {
        let mut d = Document::default();
        let b = d.add(Kind::Box { size: nums([200.0, 200.0, 5.0]), round: 0.0.into() });
        let mut k = drill(face_id(b, 0, 1));
        if let Kind::Hole { x, y, .. } = &mut k {
            (*x, *y) = (Num::from(-90.0), Num::from(-90.0));
        }
        let h = d.add(k);
        d.get_mut(h).unwrap().op = Op::Cut;
        d.add(Kind::Row { of: h, step: nums([10.0, 0.0, 0.0]), n: 15.0.into() });
        let start = std::time::Instant::now();
        let v = volume(&d);
        eprintln!("15 holes: {:?}", start.elapsed());
        near(200000.0 - v, 15.0 * PI * 4.0 * 5.0);
        assert!(closed(&build(&d).bodies()[0].solid));
        assert!(start.elapsed().as_secs() < 10);
    }
}
