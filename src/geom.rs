//! Solids as closed triangle meshes: making them, combining them and measuring them.
//!
//! Every triangle carries the name of the face it belongs to. The names survive all operations, so
//! that a sketch or a rounded edge finds its face again after a size has changed.

use boolmesh::prelude::{Manifold, OpType, compute_boolean};
pub use glam::{DMat3, DVec2, DVec3};
use std::collections::{BTreeMap, HashMap};
use std::f64::consts::{PI, TAU};

/// Which feature made a face, in which copy, and which of its faces it is.
pub type FaceId = u64;
pub fn face_id(feature: u64, copy: usize, local: usize) -> FaceId {
    feature << 24 | (copy as u64 & 0xFFF) << 12 | (local as u64 & 0xFFF)
}
pub fn feature_of(f: FaceId) -> u64 {
    f >> 24
}
/// The same face in another copy of a pattern.
pub fn in_copy(f: FaceId, feature: u64, copy: usize) -> FaceId {
    // Mixes in the earlier copy, so that patterns of patterns keep their faces apart.
    let old = (f >> 12 & 0xFFF) as usize;
    face_id(feature, old * 61 + copy, (f & 0xFFF) as usize)
}

/// How far a curve may be from its straight pieces, in mm.
pub const TOLERANCE: f64 = 0.02;
/// The number of pieces for a full circle.
pub fn pieces(r: f64) -> usize {
    let n = PI / (1.0 - (TOLERANCE / r.max(TOLERANCE * 2.0))).acos();
    ((n / 4.0).ceil() as usize * 4).clamp(16, 256)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Solid {
    pub pos: Vec<DVec3>,
    pub tri: Vec<[u32; 3]>,
    pub face: Vec<FaceId>,
}

/// A closed outline. Piece `i` goes from point `i` to the next one and makes the face `id[i]`.
#[derive(Clone, Debug, Default)]
pub struct Outline {
    pub pts: Vec<DVec2>,
    pub id: Vec<usize>,
}

fn area2(p: &[DVec2]) -> f64 {
    (0..p.len()).map(|i| p[i].perp_dot(p[(i + 1) % p.len()])).sum()
}

impl Outline {
    pub fn push(&mut self, p: DVec2, id: usize) {
        self.pts.push(p);
        self.id.push(id);
    }
    pub fn circle(c: DVec2, r: f64, id: usize) -> Outline {
        let n = pieces(r);
        let mut o = Outline::default();
        for i in 0..n {
            o.push(c + DVec2::from_angle(TAU * i as f64 / n as f64) * r, id);
        }
        o
    }
    /// Corners joined by straight lines. Corners with a radius are rounded.
    pub fn corners(p: &[(DVec2, f64)]) -> Result<Outline, String> {
        let n = p.len();
        if n < 3 {
            return Err("an outline needs at least three corners".into());
        }
        let mut o = Outline::default();
        for i in 0..n {
            let (at, r) = p[i];
            let (a, b) = (p[(i + n - 1) % n].0, p[(i + 1) % n].0);
            if r <= 1e-9 {
                o.push(at, i);
                continue;
            }
            let (u, v) = ((a - at).normalize_or_zero(), (b - at).normalize_or_zero());
            let half = u.dot(v).clamp(-1.0, 1.0).acos() / 2.0;
            if half > PI / 2.0 - 1e-6 {
                o.push(at, i);
                continue;
            }
            let s = r / half.tan();
            let room = |q: DVec2, k: usize| (q - at).length() + 1e-9 >= s + p[k].1.min(1e-12);
            if !room(a, (i + n - 1) % n) || !room(b, (i + 1) % n) {
                return Err(format!("the radius {r} does not fit into a corner"));
            }
            let c = at + (u + v).normalize() * (r / half.sin());
            let (from, to) = (at + u * s - c, at + v * s - c);
            let sweep = from.angle_to(to);
            let k = ((sweep.abs() / TAU * pieces(r) as f64).ceil() as usize).max(2);
            for j in 0..=k {
                let q = c + DVec2::from_angle(sweep * j as f64 / k as f64).rotate(from);
                // The last point starts the next straight line.
                o.push(q, if j < k { n + i } else { i });
            }
        }
        Ok(o)
    }
    /// Counterclockwise, without double points or points on a straight line.
    pub fn clean(mut self) -> Result<Outline, String> {
        if self.pts.iter().any(|p| !p.is_finite()) {
            return Err("a position is not a number".into());
        }
        let size = self.pts.iter().fold(0.0f64, |m, p| m.max((*p - self.pts[0]).length()));
        loop {
            let n = self.pts.len();
            if n < 3 {
                return Err("the outline has no area".into());
            }
            let bad = (0..n).find(|&i| {
                let (a, b, c) = (self.pts[(i + n - 1) % n], self.pts[i], self.pts[(i + 1) % n]);
                (b - a).length() < 1e-9 * size.max(1.0) || ((b - a).perp_dot(c - b).abs() < 1e-9 * (b - a).length() * (c - b).length() && (b - a).dot(c - b) > 0.0)
            });
            let Some(i) = bad else { break };
            // The piece before takes over, unless the point was a double: then the piece after does.
            let double = (self.pts[i] - self.pts[(i + n - 1) % n]).length() < 1e-9 * size.max(1.0);
            if double {
                self.id[(i + n - 1) % n] = self.id[i];
            }
            self.pts.remove(i);
            self.id.remove(i);
        }
        if area2(&self.pts).abs() < 1e-12 {
            return Err("the outline has no area".into());
        }
        if area2(&self.pts) < 0.0 {
            self.pts.reverse();
            self.id.reverse();
            self.id.rotate_left(1);
        }
        Ok(self)
    }
    /// Cuts the area into triangles that use every point.
    fn triangles(&self) -> Result<Vec<[usize; 3]>, String> {
        let p = &self.pts;
        let mut left: Vec<usize> = (0..p.len()).collect();
        let mut out = vec![];
        let turn = |a: usize, b: usize, c: usize| (p[b] - p[a]).perp_dot(p[c] - p[b]);
        let scale = area2(p).abs() * 1e-13;
        let mut i = 0;
        let mut tried = 0;
        while left.len() > 3 {
            let n = left.len();
            if tried > n {
                return Err("the outline crosses itself".into());
            }
            let (a, b, c) = (left[(i + n - 1) % n], left[i % n], left[(i + 1) % n]);
            let ear = turn(a, b, c) > scale && !left.iter().any(|&q| q != a && q != b && q != c && turn(a, b, q) >= -scale && turn(b, c, q) >= -scale && turn(c, a, q) >= -scale && inside(p, [a, b, c], q));
            if ear {
                out.push([a, b, c]);
                left.remove(i % n);
                // Goes on with the next but one, for better shaped triangles.
                i = (i % n + 1) % left.len();
                tried = 0;
            } else {
                i = (i + 1) % n;
                tried += 1;
            }
        }
        if turn(left[0], left[1], left[2]) <= 0.0 {
            return Err("the outline crosses itself".into());
        }
        out.push([left[0], left[1], left[2]]);
        Ok(out)
    }
}
/// Whether a point is in a triangle or on its edge.
fn inside(p: &[DVec2], t: [usize; 3], q: usize) -> bool {
    (0..3).all(|k| {
        let (a, b) = (p[t[k]], p[t[(k + 1) % 3]]);
        (b - a).perp_dot(p[q] - a) >= -1e-10 * (b - a).length() * ((p[q] - a).length() + 1e-12)
    })
}

/// An outline moved up from `z0` to `z1`. Faces: 0 below, 1 above, then those of the outline.
pub fn prism(o: Outline, z0: f64, z1: f64) -> Result<Solid, String> {
    if z1 - z0 < 1e-6 {
        return Err("the height must be more than 0".into());
    }
    let o = o.clean()?;
    let n = o.pts.len() as u32;
    let mut s = Solid::default();
    for z in [z0, z1] {
        s.pos.extend(o.pts.iter().map(|p| p.extend(z)));
    }
    for t in o.triangles()? {
        let [a, b, c] = t.map(|i| i as u32);
        s.add([a, c, b], 0);
        s.add([a + n, b + n, c + n], 1);
    }
    for i in 0..n {
        let j = (i + 1) % n;
        let id = 2 + o.id[i as usize] as u64;
        s.add([i, j, j + n], id);
        s.add([i, j + n, i + n], id);
    }
    Ok(s)
}

/// A rod with a metric screw thread (60 degrees, right-handed) of radius `r` from Z = 0 to `h`.
/// Faces: 0 and 1 below and above, then the crest, a flank, the root and the other flank.
pub fn thread(r: f64, pitch: f64, h: f64) -> Result<Solid, String> {
    let root = r - pitch * 5.0 / 16.0 * 3f64.sqrt();
    if root < r * 0.3 {
        return Err("the pitch is too large for this diameter".into());
    }
    if h / pitch > 200.0 {
        return Err("this thread has more than 200 turns".into());
    }
    // Where each part of a turn begins, and how far from the axis.
    let parts = [(0.0, r), (1.0 / 8.0, r), (7.0 / 16.0, root), (11.0 / 16.0, root), (1.0, r)];
    let far = |t: f64| {
        let t = t.rem_euclid(1.0);
        let i = (1..4).rev().find(|i| parts[*i].0 <= t).unwrap_or(0);
        let ((a, p), (b, q)) = (parts[i], parts[i + 1]);
        p + (q - p) * (t - a) / (b - a)
    };
    let steps = pieces(r).max(32);
    let rows = ((h / pitch).ceil() as usize + 2) * 4;
    let mut s = Solid::default();
    let mut known: HashMap<[i64; 3], u32> = HashMap::new();
    let mut point = |s: &mut Solid, p: DVec3| *known.entry([p.x, p.y, p.z].map(|v| (v * 1e7).round() as i64)).or_insert_with(|| {
        s.pos.push(p);
        s.pos.len() as u32 - 1
    });
    // One column of points for each step around, the last one on top of the first.
    let columns: Vec<Vec<u32>> = (0..=steps).map(|i| {
        let turn = i as f64 / steps as f64;
        let (sin, cos) = (TAU * (i % steps) as f64 / steps as f64).sin_cos();
        (0..=rows).map(|j| {
            let z = (pitch * ((j / 4) as f64 - 1.0 + parts[j % 4].0 + turn)).clamp(0.0, h);
            // Close to the ends it is cut off flat.
            let z = if z < 1e-6 { 0.0 } else if h - z < 1e-6 { h } else { z };
            let x = far(z / pitch - turn + 1e-12);
            point(&mut s, DVec3::new(x * cos, x * sin, z))
        }).collect()
    }).collect();
    for c in columns.windows(2) {
        for j in 0..rows {
            let (a, b, up, over) = (c[0][j], c[1][j], c[1][j + 1], c[0][j + 1]);
            for t in [[a, b, up], [a, up, over]] {
                if t[0] != t[1] && t[1] != t[2] && t[2] != t[0] {
                    s.add(t, 2 + (j % 4) as u64);
                }
            }
        }
    }
    let (low, high) = (point(&mut s, DVec3::ZERO), point(&mut s, DVec3::Z * h));
    for c in columns.windows(2) {
        s.add([low, c[1][0], c[0][0]], 0);
        s.add([high, c[0][rows], c[1][rows]], 1);
    }
    Ok(s)
}

/// An outline of distance from the axis and height, turned around the Z axis by `angle` in
/// degrees. Faces: 0 and 1 where it starts and ends, then those of the outline.
pub fn revolve(o: Outline, angle: f64) -> Result<Solid, String> {
    if !(0.01..=360.0).contains(&angle) {
        return Err("the angle must be between 0 and 360".into());
    }
    let mut o = o.clean()?;
    let far = o.pts.iter().fold(0.0f64, |m, p| m.max(p.x.abs()));
    if o.pts.iter().any(|p| p.x < -1e-7 * far) {
        return Err("the outline must stay on one side of the axis".into());
    }
    for p in &mut o.pts {
        if p.x < 1e-7 * far {
            p.x = 0.0;
        }
    }
    let full = angle > 359.999;
    let steps = ((pieces(far) as f64 * angle / 360.0).ceil() as usize).max(3);
    let rings = if full { steps } else { steps + 1 };
    let n = o.pts.len();
    let mut s = Solid::default();
    // Points on the axis exist only once.
    let mut at = vec![vec![0u32; n]; rings];
    for (r, ring) in at.iter_mut().enumerate() {
        let (sin, cos) = (angle.to_radians() * r as f64 / steps as f64).sin_cos();
        for (i, p) in o.pts.iter().enumerate() {
            if p.x == 0.0 && r > 0 {
                continue;
            }
            ring[i] = s.pos.len() as u32;
            s.pos.push(DVec3::new(p.x * cos, p.x * sin, p.y));
        }
    }
    let first = at[0].clone();
    for ring in &mut at {
        for i in 0..n {
            if o.pts[i].x == 0.0 {
                ring[i] = first[i];
            }
        }
    }
    for r in 0..steps {
        let (a, b) = (&at[r], &at[(r + 1) % rings]);
        for i in 0..n {
            let j = (i + 1) % n;
            let id = 2 + o.id[i] as u64;
            for t in [[a[i], b[i], b[j]], [a[i], b[j], a[j]]] {
                if t[0] != t[1] && t[1] != t[2] && t[2] != t[0] {
                    s.add(t, id);
                }
            }
        }
    }
    if !full {
        for [a, b, c] in o.triangles()? {
            s.add([at[0][a], at[0][b], at[0][c]], 0);
            let e = &at[steps];
            s.add([e[a], e[c], e[b]], 1);
        }
    }
    Ok(s)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Combine {
    Add,
    Subtract,
    Intersect,
}

/// Where something is and how it is turned: `z` points out of a sketch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub o: DVec3,
    pub x: DVec3,
    pub y: DVec3,
    pub z: DVec3,
}
impl Default for Frame {
    fn default() -> Self {
        Frame { o: DVec3::ZERO, x: DVec3::X, y: DVec3::Y, z: DVec3::Z }
    }
}
impl Frame {
    pub fn out(&self, p: DVec3) -> DVec3 {
        self.o + self.x * p.x + self.y * p.y + self.z * p.z
    }
    pub fn inside(&self, p: DVec3) -> DVec3 {
        let d = p - self.o;
        DVec3::new(d.dot(self.x), d.dot(self.y), d.dot(self.z))
    }
    /// A plane through `p`. Its axes and its middle depend only on the plane, not on `p`.
    pub fn on(p: DVec3, n: DVec3) -> Frame {
        let x = if n.z.abs() > 0.9999 { DVec3::X } else { DVec3::Z.cross(n).normalize() };
        Frame { o: n * n.dot(p), x, y: n.cross(x).normalize(), z: n }
    }
    /// Turned around X, then Y, then Z, in degrees.
    pub fn placed(at: DVec3, turn: DVec3) -> Frame {
        let m = DMat3::from_rotation_z(turn.z.to_radians()) * DMat3::from_rotation_y(turn.y.to_radians()) * DMat3::from_rotation_x(turn.x.to_radians());
        Frame { o: at, x: m.x_axis, y: m.y_axis, z: m.z_axis }
    }
}

/// Where a line meets a solid.
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub dist: f64,
    pub at: DVec3,
    pub tri: usize,
}

impl Solid {
    fn add(&mut self, t: [u32; 3], face: FaceId) {
        self.tri.push(t);
        self.face.push(face);
    }
    pub fn is_empty(&self) -> bool {
        self.tri.is_empty()
    }
    pub fn corners(&self, t: usize) -> [DVec3; 3] {
        self.tri[t].map(|i| self.pos[i as usize])
    }
    /// Its length is twice the area of the triangle.
    pub fn cross(&self, t: usize) -> DVec3 {
        let [a, b, c] = self.corners(t);
        (b - a).cross(c - a)
    }
    pub fn normal(&self, t: usize) -> DVec3 {
        self.cross(t).normalize_or_zero()
    }
    /// Gives the faces their final names.
    pub fn named(mut self, f: impl Fn(FaceId) -> FaceId) -> Solid {
        for id in &mut self.face {
            *id = f(*id);
        }
        self
    }
    pub fn moved(mut self, f: impl Fn(DVec3) -> DVec3) -> Solid {
        for p in &mut self.pos {
            *p = f(*p);
        }
        self
    }
    pub fn turned_inside_out(mut self) -> Solid {
        for t in &mut self.tri {
            t.swap(1, 2);
        }
        self
    }
    pub fn bounds(&self) -> Option<(DVec3, DVec3)> {
        let first = *self.pos.first()?;
        Some(self.pos.iter().fold((first, first), |(a, b), p| (a.min(*p), b.max(*p))))
    }
    pub fn volume(&self) -> f64 {
        let o = self.pos.first().copied().unwrap_or_default();
        (0..self.tri.len())
            .map(|t| {
                let [a, b, c] = self.corners(t).map(|p| p - o);
                a.dot(b.cross(c)) / 6.0
            })
            .sum()
    }
    pub fn area(&self) -> f64 {
        (0..self.tri.len()).map(|t| self.cross(t).length() / 2.0).sum()
    }
    pub fn face_area(&self, f: FaceId) -> f64 {
        (0..self.tri.len()).filter(|&t| self.face[t] == f).map(|t| self.cross(t).length() / 2.0).sum()
    }

    pub fn combine(&self, other: &Solid, how: Combine) -> Result<Solid, String> {
        let apart = match (self.bounds(), other.bounds()) {
            (Some(a), Some(b)) => (0..3).any(|i| a.0[i] > b.1[i] + 1e-6 || b.0[i] > a.1[i] + 1e-6),
            _ => true,
        };
        if apart {
            return Ok(match how {
                Combine::Subtract => self.clone(),
                Combine::Intersect => Solid::default(),
                Combine::Add => {
                    let (mut s, n) = (self.clone(), self.pos.len() as u32);
                    s.pos.extend(&other.pos);
                    s.tri.extend(other.tri.iter().map(|t| t.map(|i| i + n)));
                    s.face.extend(&other.face);
                    s
                }
            });
        }
        // The names travel through the operation as small numbers.
        let mut names: Vec<FaceId> = self.face.iter().chain(&other.face).copied().collect();
        names.sort_unstable();
        names.dedup();
        let pack = |s: &Solid| {
            let pos: Vec<f64> = s.pos.iter().flat_map(|p| p.to_array()).collect();
            let idx: Vec<usize> = s.tri.iter().flatten().map(|&i| i as usize).collect();
            let val: Vec<f64> = s.face.iter().flat_map(|f| [names.binary_search(f).unwrap() as f64; 3]).collect();
            Manifold::new_with_values(&pos, &idx, &val)
        };
        let op = match how {
            Combine::Add => OpType::Add,
            Combine::Subtract => OpType::Subtract,
            Combine::Intersect => OpType::Intersect,
        };
        let r = match compute_boolean(&pack(self)?, &pack(other)?, op) {
            Ok(r) => r,
            Err(e) if e.contains("empty") => return Ok(Solid::default()),
            Err(e) => return Err(format!("the shapes could not be combined ({e})")),
        };
        let mut s = Solid { pos: r.ps, ..Default::default() };
        for (h, v) in r.hs.chunks_exact(3).zip(r.vals.chunks_exact(3)) {
            let i = (v[0].round() as usize).min(names.len() - 1);
            s.add([h[0].tail as u32, h[1].tail as u32, h[2].tail as u32], names[i]);
        }
        Ok(s)
    }

    pub fn hit(&self, from: DVec3, dir: DVec3) -> Option<Hit> {
        let mut best: Option<Hit> = None;
        for t in 0..self.tri.len() {
            if let Some(d) = self.crosses(t, from, dir)
                && best.is_none_or(|b| d < b.dist)
            {
                best = Some(Hit { dist: d, at: from + dir * d, tri: t });
            }
        }
        best
    }
    fn crosses(&self, t: usize, from: DVec3, dir: DVec3) -> Option<f64> {
        let [a, b, c] = self.corners(t);
        let (e, f) = (b - a, c - a);
        let h = dir.cross(f);
        let det = e.dot(h);
        if det.abs() < 1e-14 {
            return None;
        }
        let s = from - a;
        let u = s.dot(h) / det;
        let q = s.cross(e);
        let v = dir.dot(q) / det;
        let d = f.dot(q) / det;
        (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && d > 0.0).then_some(d)
    }
    pub fn contains(&self, p: DVec3) -> bool {
        // An odd direction, so that the line does not run along an edge.
        let dir = DVec3::new(0.5773, 0.3719, 0.7270).normalize();
        (0..self.tri.len()).filter(|&t| self.crosses(t, p, dir).is_some()).count() % 2 == 1
    }

    /// A point on a flat face and its direction. None if the face is gone or curved.
    pub fn plane(&self, f: FaceId) -> Option<(DVec3, DVec3)> {
        let mut found: Option<(DVec3, DVec3)> = None;
        for t in (0..self.tri.len()).filter(|&t| self.face[t] == f && self.cross(t).length() > 1e-9) {
            let n = self.normal(t);
            match found {
                None => found = Some((self.corners(t)[0], n)),
                Some((_, m)) if m.dot(n) < 0.99999 => return None,
                _ => {}
            }
        }
        found
    }

    /// Directions for smooth shading, one per corner of each triangle.
    pub fn shading(&self) -> Vec<[DVec3; 3]> {
        let mut around: HashMap<(u32, FaceId), Vec<DVec3>> = HashMap::new();
        for (t, c) in self.tri.iter().enumerate() {
            for i in c {
                around.entry((*i, self.face[t])).or_default().push(self.cross(t));
            }
        }
        (0..self.tri.len())
            .map(|t| {
                let n = self.normal(t);
                self.tri[t].map(|i| around[&(i, self.face[t])].iter().filter(|m| m.normalize_or_zero().dot(n) > 0.8).sum::<DVec3>().normalize_or(n))
            })
            .collect()
    }

    /// The visible edges, each as a line of points.
    pub fn edges(&self) -> Vec<Edge> {
        let mut pairs: HashMap<(u32, u32), [u32; 2]> = HashMap::new();
        for (t, c) in self.tri.iter().enumerate() {
            for k in 0..3 {
                let (a, b) = (c[k], c[(k + 1) % 3]);
                let e = pairs.entry((a.min(b), a.max(b))).or_insert([u32::MAX; 2]);
                e[(a > b) as usize] = t as u32;
            }
        }
        let mut groups: BTreeMap<(FaceId, FaceId), Vec<((u32, u32), [u32; 2])>> = BTreeMap::new();
        for (k, [s, t]) in pairs {
            if s == u32::MAX || t == u32::MAX {
                continue;
            }
            let (f, g) = (self.face[s as usize], self.face[t as usize]);
            let cos = self.normal(s as usize).dot(self.normal(t as usize));
            if (f != g && cos < 0.9999) || cos < 0.8 {
                let sides = if f <= g { [s, t] } else { [t, s] };
                groups.entry((f.min(g), f.max(g))).or_default().push((k, sides));
            }
        }
        let mut out = vec![];
        for ((a, b), mut lines) in groups {
            // The order of a hash map is random; files and tests want the same one each time.
            lines.sort_unstable();
            let mut at: HashMap<u32, Vec<usize>> = HashMap::new();
            for (i, ((p, q), _)) in lines.iter().enumerate() {
                at.entry(*p).or_default().push(i);
                at.entry(*q).or_default().push(i);
            }
            let mut used = vec![false; lines.len()];
            // Lines with an end start there; what is left are rings.
            let ends = lines.iter().flat_map(|((p, q), _)| [*p, *q]).filter(|p| at[p].len() != 2).collect::<Vec<_>>();
            let rings = lines.iter().map(|((p, _), _)| *p).collect::<Vec<_>>();
            for start in ends.into_iter().chain(rings) {
                while let Some(&first) = at[&start].iter().find(|&&i| !used[i]) {
                    let mut e = Edge { a, b, pts: vec![start], sides: vec![], closed: false };
                    let (mut here, mut next) = (start, Some(first));
                    while let Some(i) = next {
                        used[i] = true;
                        let ((p, q), sides) = lines[i];
                        here = if p == here { q } else { p };
                        e.sides.push(sides);
                        e.pts.push(here);
                        next = if at[&here].len() == 2 { at[&here].iter().copied().find(|&i| !used[i]) } else { None };
                    }
                    if here == start && e.pts.len() > 3 {
                        e.closed = true;
                        e.pts.pop();
                    }
                    out.push(e);
                }
            }
        }
        out
    }

    /// Takes the inside away and leaves walls. `open` are faces without a wall.
    pub fn hollow(&self, wall: f64, open: &[FaceId]) -> Result<Solid, String> {
        if wall <= 1e-6 {
            return Err("the wall must be thicker than 0".into());
        }
        let mut planes: Vec<Vec<(DVec3, f64)>> = vec![vec![]; self.pos.len()];
        for (t, c) in self.tri.iter().enumerate() {
            let n = self.normal(t);
            // Reaches a little through the openings.
            let d = if open.contains(&self.face[t]) { wall * 0.5 + 0.1 } else { -wall };
            for i in c {
                let list = &mut planes[*i as usize];
                if n != DVec3::ZERO && !list.iter().any(|(m, e)| m.dot(n) > 0.999999 && *e == d) {
                    list.push((n, d));
                }
            }
        }
        // The point that has the wanted distance from all planes around a corner.
        let mut inner = self.clone();
        for (p, list) in inner.pos.iter_mut().zip(&planes) {
            let (mut m, mut v) = (DMat3::from_diagonal(DVec3::splat(1e-9)), DVec3::ZERO);
            for (n, d) in list {
                m += DMat3::from_cols(*n * n.x, *n * n.y, *n * n.z);
                v += *n * *d;
            }
            *p += m.inverse() * v;
        }
        let flipped = (0..self.tri.len()).any(|t| inner.cross(t).dot(self.normal(t)) < -1e-9);
        let left = inner.volume();
        if flipped || !left.is_finite() || left <= 0.0 {
            return Err("the wall is too thick for this shape".into());
        }
        self.combine(&inner, Combine::Subtract)
    }

    /// Rounds an edge with a radius, or cuts it off flat at a distance.
    pub fn soften(&self, on: &Solid, e: &Edge, size: f64, round: bool, id: FaceId) -> Result<Solid, String> {
        let (tool, outer) = on.edge_tool(e, size, round)?;
        self.combine(&tool.named(|_| id), if outer { Combine::Subtract } else { Combine::Add })
    }

    /// What has to go at an outer edge or be filled at an inner one, and which of the two it is.
    fn edge_tool(&self, e: &Edge, size: f64, round: bool) -> Result<(Solid, bool), String> {
        if size <= 1e-6 {
            return Err("the size must be more than 0".into());
        }
        let p: Vec<DVec3> = e.pts.iter().map(|&i| self.pos[i as usize]).collect();
        let n = p.len();
        let lines = e.sides.len();
        struct Piece {
            along: DVec3,
            /// The corners of the cross-section, relative to the edge.
            off: Vec<DVec3>,
            into: DVec3,
        }
        let mut outer = None;
        // Enough for the sharpest edge there is; every cross-section needs the same number.
        let steps = if round { pieces(size) / 2 } else { 1 };
        let mut list = vec![];
        for i in 0..lines {
            let (a, b) = (p[i], p[(i + 1) % n]);
            let along = (b - a).normalize_or_zero();
            let side = |t: u32| {
                let m = self.normal(t as usize);
                let d = m.cross(along);
                let third = self.corners(t as usize).into_iter().map(|c| (c - a).dot(d)).fold(0.0, |x: f64, y| if y.abs() > x.abs() { y } else { x });
                (m, if third < 0.0 { -d } else { d })
            };
            let ((na, ta), (nb, tb)) = (side(e.sides[i][0]), side(e.sides[i][1]));
            let is_outer = ta.dot(nb) < 0.0;
            if *outer.get_or_insert(is_outer) != is_outer {
                return Err("the edge turns from an outer into an inner one".into());
            }
            let half = ta.dot(tb).clamp(-1.0, 1.0).acos() / 2.0;
            let into = (ta + tb).normalize_or_zero();
            if half < 0.02 || into == DVec3::ZERO || half > PI / 2.0 - 0.005 {
                return Err("the faces at this edge are almost flat or folded".into());
            }
            let s = if round { size / half.tan() } else { size };
            let extra = (s * 0.02).max(1e-3) * if is_outer { 1.0 } else { -1.0 };
            let (qa, qb) = (ta * s, tb * s);
            let mut off = vec![];
            for k in 0..=steps {
                let f = k as f64 / steps as f64;
                off.push(if !round {
                    if k == 0 { qa } else { qb }
                } else {
                    let c = into * (size / half.sin());
                    let (u, v) = ((qa - c) / size, (qb - c) / size);
                    let w = PI - 2.0 * half;
                    c + (u * ((1.0 - f) * w).sin() + v * (f * w).sin()) / w.sin() * size
                });
            }
            off.push(qb + nb * extra);
            off.push(-into * (extra.abs() / half.sin()));
            off.push(qa + na * extra);
            list.push(Piece { along, off, into });
        }
        let outer = outer.ok_or("the edge is gone")?;
        // One cross-section at every point; at bends in the plane between the two pieces.
        let slide = |l: &Piece, m: DVec3| -> Vec<DVec3> { l.off.iter().map(|o| *o - l.along * (o.dot(m) / l.along.dot(m))).collect() };
        let mut rings: Vec<Vec<DVec3>> = vec![];
        for i in 0..n {
            let before = if i > 0 { Some(&list[i - 1]) } else if e.closed { list.last() } else { None };
            let after = if i < lines { Some(&list[i]) } else { None };
            rings.push(match (before, after) {
                (Some(x), Some(y)) => {
                    let m = (x.along + y.along).normalize_or(x.along);
                    if x.along.dot(m) < 0.2 {
                        return Err("the edge has a sharp bend".into());
                    }
                    slide(x, m).iter().zip(slide(y, m)).map(|(u, v)| p[i] + (*u + v) / 2.0).collect()
                }
                (x, y) => {
                    let l = x.or(y).unwrap();
                    let out = if x.is_some() { l.along } else { -l.along };
                    let s = l.off[0].length();
                    // Goes on beyond the end, unless the edge ends at a wall.
                    let d = (s * 1e-3).min(1e-3);
                    let more = if outer && !self.contains(p[i] + out * d + l.into * d) { s * 1.05 } else { 0.0 };
                    l.off.iter().map(|o| p[i] + *o + out * more).collect()
                }
            });
        }
        let k = rings[0].len();
        let mut tool = Solid { pos: rings.iter().flatten().copied().collect(), ..Default::default() };
        for i in 0..lines {
            let (r, s) = (i * k, (i + 1) % n * k);
            for j in 0..k {
                if (tool.pos[s + j] - tool.pos[r + j]).dot(list[i].along) <= 0.0 {
                    return Err("the size does not fit on this edge".into());
                }
                let j2 = (j + 1) % k;
                tool.add([(r + j) as u32, (r + j2) as u32, (s + j2) as u32], 0);
                tool.add([(r + j) as u32, (s + j2) as u32, (s + j) as u32], 0);
            }
        }
        if !e.closed {
            let l = &list[0];
            let (x, y) = (l.into, l.along.cross(l.into));
            let mut flat = Outline { pts: l.off.iter().map(|o| DVec2::new(o.dot(x), o.dot(y))).collect(), id: vec![0; k] };
            let ccw = area2(&flat.pts) > 0.0;
            if !ccw {
                flat.pts.reverse();
            }
            let last = (n - 1) * k;
            for t in flat.triangles()? {
                let [a, b, c] = t.map(|i| if ccw { i } else { k - 1 - i });
                let [a, b, c] = if ccw { [a, b, c] } else { [a, c, b] };
                // The sides run from the first end to the last with the outline on the left.
                tool.add([a as u32, c as u32, b as u32], 0);
                tool.add([(last + a) as u32, (last + b) as u32, (last + c) as u32], 0);
            }
        }
        if tool.volume() < 0.0 {
            tool = tool.turned_inside_out();
        }
        Ok((tool, outer))
    }
}

/// An edge between the faces `a` and `b`.
#[derive(Clone, Debug)]
pub struct Edge {
    pub a: FaceId,
    pub b: FaceId,
    pub pts: Vec<u32>,
    /// The triangles beside each piece, in `a` and in `b`.
    pub sides: Vec<[u32; 2]>,
    pub closed: bool,
}
/// The shortest distance between two chains of straight pieces.
pub fn gap(a: &[(DVec3, DVec3)], b: &[(DVec3, DVec3)]) -> f64 {
    let two = |(p, q): (DVec3, DVec3), (r, s): (DVec3, DVec3)| {
        let (d, e, w) = (q - p, s - r, p - r);
        let (dd, ee, de) = (d.length_squared(), e.length_squared(), d.dot(e));
        let to = |x: DVec3, from: DVec3, d: DVec3, l: f64| if l > 1e-18 { ((x - from).dot(d) / l).clamp(0.0, 1.0) } else { 0.0 };
        let den = dd * ee - de * de;
        // Where the lines come closest, then the ends, which settle all other cases.
        let mut best = f64::MAX;
        if den > 1e-12 * dd * ee {
            let t = (de * e.dot(w) - ee * d.dot(w)) / den;
            let u = (dd * e.dot(w) - de * d.dot(w)) / den;
            if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
                best = (w + d * t - e * u).length();
            }
        }
        for x in [p, q] {
            best = best.min((r + e * to(x, r, e, ee) - x).length());
        }
        for x in [r, s] {
            best = best.min((p + d * to(x, p, d, dd) - x).length());
        }
        best
    };
    a.iter().flat_map(|x| b.iter().map(move |y| two(*x, *y))).fold(f64::MAX, f64::min)
}
impl Edge {
    pub fn lines<'a>(&'a self, s: &'a Solid) -> impl Iterator<Item = (DVec3, DVec3)> + 'a {
        let n = self.pts.len();
        (0..self.sides.len()).map(move |i| (s.pos[self.pts[i] as usize], s.pos[self.pts[(i + 1) % n] as usize]))
    }
    pub fn length(&self, s: &Solid) -> f64 {
        self.lines(s).map(|(a, b)| (b - a).length()).sum()
    }
    /// Its distance from a point.
    pub fn away(&self, s: &Solid, p: DVec3) -> f64 {
        self.lines(s)
            .map(|(a, b)| {
                let d = b - a;
                (a + d * ((p - a).dot(d) / d.length_squared().max(1e-30)).clamp(0.0, 1.0) - p).length()
            })
            .fold(f64::MAX, f64::min)
    }
    /// The diameter, if the edge is a full circle.
    pub fn circle(&self, s: &Solid) -> Option<f64> {
        if !self.closed || self.pts.len() < 12 {
            return None;
        }
        let p: Vec<DVec3> = self.pts.iter().map(|&i| s.pos[i as usize]).collect();
        // Points need not be spaced evenly, so the middle of the bounds is not enough: use three of them.
        let (a, b, c) = (p[0], p[p.len() / 3], p[p.len() * 2 / 3]);
        let (u, v) = (b - a, c - a);
        let w = u.cross(v);
        let mid = a + (w.cross(u) * v.length_squared() + v.cross(w) * u.length_squared()) / (2.0 * w.length_squared());
        let r = (a - mid).length();
        p.iter().all(|q| ((*q - mid).length() - r).abs() < r * 1e-3).then_some(r * 2.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_have_a_distance() {
        let v = DVec3::new;
        let x = [(v(0.0, 0.0, 0.0), v(10.0, 0.0, 0.0))];
        for (other, want) in [
            ((v(0.0, 3.0, 4.0), v(10.0, 3.0, 4.0)), 5.0),
            // Crossing above the middle, beyond the end, touching, and a point.
            ((v(5.0, -5.0, 2.0), v(5.0, 5.0, 2.0)), 2.0),
            ((v(13.0, 4.0, 0.0), v(20.0, 4.0, 0.0)), 5.0),
            ((v(10.0, 0.0, 0.0), v(10.0, 9.0, 0.0)), 0.0),
            ((v(5.0, 7.0, 0.0), v(5.0, 7.0, 0.0)), 7.0),
        ] {
            assert!((gap(&x, &[other]) - want).abs() < 1e-9 && (gap(&[other], &x) - want).abs() < 1e-9, "{other:?}");
        }
    }

    fn cube(a: f64) -> Solid {
        block(DVec3::splat(a))
    }
    fn block(s: DVec3) -> Solid {
        let h = s / 2.0;
        let o = Outline::corners(&[(-h.x, -h.y), (h.x, -h.y), (h.x, h.y), (-h.x, h.y)].map(|(x, y)| (DVec2::new(x, y), 0.0))).unwrap();
        prism(o, 0.0, s.z).unwrap()
    }
    fn rod(r: f64, z0: f64, z1: f64) -> Solid {
        prism(Outline::circle(DVec2::ZERO, r, 0), z0, z1).unwrap()
    }
    fn near(a: f64, b: f64, part: f64) {
        assert!((a - b).abs() <= part * b.abs(), "{a} is not {b}");
    }
    fn closed(s: &Solid) {
        let mut n: HashMap<(u32, u32), i32> = HashMap::new();
        for t in &s.tri {
            for k in 0..3 {
                *n.entry((t[k], t[(k + 1) % 3])).or_default() += 1;
            }
        }
        for ((a, b), c) in &n {
            assert_eq!((*c, n.get(&(*b, *a))), (1, Some(&1)), "open edge");
        }
    }

    #[test]
    fn solids_have_the_right_volume() {
        let c = cube(10.0);
        closed(&c);
        near(c.volume(), 1000.0, 1e-12);
        near(c.area(), 600.0, 1e-12);
        let r = rod(5.0, 0.0, 10.0);
        closed(&r);
        near(r.volume(), PI * 250.0, 0.01);
        // A ball: half a circle turned around the axis.
        let mut o = Outline::default();
        for i in 0..=40 {
            o.push(DVec2::from_angle(PI * (i as f64 / 40.0 - 0.5)) * 5.0, 0);
        }
        let b = revolve(o, 360.0).unwrap();
        closed(&b);
        near(b.volume(), PI * 125.0 * 4.0 / 3.0, 0.01);
        let q = revolve(Outline::circle(DVec2::new(10.0, 0.0), 2.0, 0), 90.0).unwrap();
        closed(&q);
        near(q.volume(), PI * 4.0 * 10.0 * PI / 2.0, 0.03);
    }

    #[test]
    fn outlines_of_any_shape_are_filled() {
        // Many corners in line with each other, which trips up common methods.
        let p: Vec<_> = [(0, 0), (6, 0), (6, 1), (5, 1), (5, 2), (6, 2), (6, 3), (0, 3), (0, 2), (1, 2), (1, 1), (0, 1)].map(|(x, y)| (DVec2::new(x as f64, y as f64), 0.0)).to_vec();
        let s = prism(Outline::corners(&p).unwrap(), 0.0, 1.0).unwrap();
        closed(&s);
        near(s.volume(), 16.0, 1e-9);
        let back: Vec<_> = p.iter().rev().copied().collect();
        near(prism(Outline::corners(&back).unwrap(), 0.0, 1.0).unwrap().volume(), 16.0, 1e-9);
        let cross = [(0.0, 0.0), (1.0, 1.0), (1.0, 0.0), (0.0, 1.2)].map(|(x, y)| (DVec2::new(x, y), 0.0));
        assert!(prism(Outline::corners(&cross).unwrap(), 0.0, 1.0).is_err());
        // Rounded corners.
        let r = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)].map(|(x, y)| (DVec2::new(x, y), 2.0));
        near(prism(Outline::corners(&r).unwrap(), 0.0, 1.0).unwrap().volume(), 100.0 - (4.0 - PI) * 4.0, 2e-3);
        let r = r.map(|(p, _)| (p, 6.0));
        assert!(Outline::corners(&r).and_then(|o| prism(o, 0.0, 1.0)).is_err());
    }

    #[test]
    fn combining_keeps_faces_and_stays_closed() {
        let c = cube(10.0).named(|f| face_id(1, 0, f as usize));
        let r = rod(3.0, -1.0, 11.0).named(|f| face_id(2, 0, f as usize));
        let s = c.combine(&r, Combine::Subtract).unwrap();
        closed(&s);
        near(s.volume(), 1000.0 - PI * 90.0, 0.01);
        assert!(s.face.contains(&face_id(2, 0, 2)) && s.face.contains(&face_id(1, 0, 1)));
        assert!(!s.face.contains(&face_id(2, 0, 0)), "the end of the drill is not part of the block");
        // The hole that ends exactly at the surface.
        let s = c.combine(&rod(3.0, 0.0, 10.0), Combine::Subtract).unwrap();
        closed(&s);
        near(s.volume(), 1000.0 - PI * 90.0, 0.01);
        near(c.combine(&r, Combine::Add).unwrap().volume(), 1000.0 + PI * 18.0, 0.01);
        near(c.combine(&r, Combine::Intersect).unwrap().volume(), PI * 90.0, 0.01);
        assert!(c.combine(&cube(20.0).moved(|p| p - DVec3::Z), Combine::Subtract).unwrap().is_empty());
        // Two blocks side by side become one without a wall between them.
        let two = c.combine(&cube(10.0).moved(|p| p + DVec3::X * 10.0), Combine::Add).unwrap();
        closed(&two);
        near(two.area(), 1000.0, 1e-9);
    }

    #[test]
    fn threads_are_closed_and_have_their_volume() {
        for (r, p, h) in [(5.0, 1.5, 20.0), (1.5, 0.5, 6.0), (10.0, 2.5, 1.0), (4.0, 1.25, 1.25), (4.0, 1.25, 7.3), (3.0, 1.0, 0.2)] {
            let s = thread(r, p, h).unwrap();
            closed(&s);
            // The mean of the area over one turn.
            let root = r - p * 5.0 / 16.0 * 3f64.sqrt();
            let area = PI * (r * r / 8.0 + root * root / 4.0 + (r * r + r * root + root * root) / 3.0 * 5.0 / 8.0);
            assert!((s.volume() / (area * h) - 1.0).abs() < 0.01, "{r} {p} {h}: {} {}", s.volume(), area * h);
            let (a, b) = s.bounds().unwrap();
            assert!((b.z - a.z - h).abs() < 1e-9 && b.x <= r + 1e-9);
        }
        assert!(thread(1.0, 2.0, 5.0).is_err() && thread(5.0, 0.01, 50.0).is_err());
    }

    #[test]
    fn edges_are_lines_between_faces() {
        assert_eq!(cube(10.0).edges().len(), 12);
        let r = rod(5.0, 0.0, 10.0);
        let e = r.edges();
        assert_eq!(e.len(), 2);
        near(e[0].circle(&r).unwrap(), 10.0, 1e-9);
        assert!(e.iter().all(|e| e.closed));
    }

    #[test]
    fn straight_edges_can_be_rounded_and_cut_off() {
        let c = cube(10.0);
        let up = |c: &Solid| c.edges().into_iter().find(|e| e.lines(c).all(|(a, b)| (a - b).normalize().z.abs() > 0.99)).unwrap();
        let s = c.soften(&c, &up(&c), 2.0, true, 99).unwrap();
        closed(&s);
        near(s.volume(), 1000.0 - (4.0 - PI) * 10.0, 1e-3);
        assert!(s.face.contains(&99));
        let s = c.soften(&c, &up(&c), 2.0, false, 99).unwrap();
        near(s.volume(), 980.0, 1e-9);
        // All of them, one after the other.
        let mut s = c.clone();
        for e in c.edges() {
            s = s.soften(&c, &e, 1.0, true, 99).unwrap();
            closed(&s);
        }
        assert!((960.0..980.0).contains(&s.volume()), "{}", s.volume());
    }

    #[test]
    fn round_and_inner_edges_work_too() {
        let r = rod(5.0, 0.0, 10.0);
        let s = r.soften(&r, &r.edges()[0], 1.0, false, 99).unwrap();
        closed(&s);
        // A ring with a triangle as its cross-section; its middle is a third in from the edge.
        near(r.volume() - s.volume(), 0.5 * TAU * (5.0 - 1.0 / 3.0), 0.01);
        assert!(r.soften(&r, &r.edges()[0], 6.0, true, 99).is_err());
        // A rod on a plate: the ring between them is filled.
        let p = block(DVec3::new(30.0, 30.0, 5.0)).named(|f| f + 100);
        let s = p.combine(&rod(5.0, 5.0, 15.0), Combine::Add).unwrap();
        let e = s.edges().into_iter().find(|e| e.closed && s.pos[e.pts[0] as usize].z < 6.0).unwrap();
        let t = s.soften(&s, &e, 2.0, true, 99).unwrap();
        closed(&t);
        let part = (1.0 - PI / 4.0) * 4.0;
        near(t.volume() - s.volume(), part * TAU * 5.45, 0.02);
    }

    #[test]
    fn hollow_leaves_walls() {
        let c = cube(10.0);
        let s = c.hollow(1.0, &[1]).unwrap();
        closed(&s);
        near(s.volume(), 1000.0 - 8.0 * 8.0 * 9.0, 1e-6);
        near(c.hollow(1.0, &[]).unwrap().volume(), 1000.0 - 512.0, 1e-6);
        assert!(c.hollow(6.0, &[]).is_err());
        let r = rod(5.0, 0.0, 10.0);
        near(r.hollow(1.0, &[1]).unwrap().volume(), PI * (250.0 - 16.0 * 9.0), 0.01);
    }

    #[test]
    fn planes_do_not_depend_on_the_point() {
        let n = DVec3::new(1.0, 2.0, 0.5).normalize();
        let a = Frame::on(n * 3.0 + n.cross(DVec3::X) * 7.0, n);
        let b = Frame::on(n * 3.0, n);
        assert!((a.o - b.o).length() < 1e-9 && a.x == b.x);
        let p = DVec3::new(1.0, 2.0, 3.0);
        assert!((a.inside(a.out(p)) - p).length() < 1e-9);
    }
}
