//! Turns the filled areas of an SVG drawing into the shapes of a sketch.

use crate::geom::{Outline, prism};
use crate::model::{Form, Shape};
use glam::DVec2;
use kurbo::{Affine, BezPath, PathEl, Point, Shape as _};
use roxmltree::{Document as Xml, Node};
use std::collections::HashMap;

/// More would take too long to build.
const MOST_SHAPES: usize = 300;
const MOST_CORNERS: usize = 400;
/// How far a curve may be from its straight pieces, in mm.
const CLOSE: f64 = 0.03;

pub struct Drawing {
    pub shapes: Vec<Shape>,
    /// What could not be taken over, for the person.
    pub left_out: Vec<String>,
}

#[derive(Clone, Debug)]
struct Style {
    fill: String,
    stroke: String,
    even: bool,
    show: bool,
}

struct Reader<'a> {
    classes: HashMap<String, String>,
    ids: HashMap<&'a str, Node<'a, 'a>>,
    /// Filled things in the order they are painted: contours, even-odd, white.
    filled: Vec<(Vec<Vec<DVec2>>, bool, bool)>,
    /// Closed lines without a filling. They count together, as in drawings for a laser cutter.
    lines: Vec<Vec<DVec2>>,
    open: usize,
    text: usize,
    pictures: usize,
}

/// Millimetres in an SVG length without a unit are pixels, 96 to an inch.
fn length(t: &str) -> Option<f64> {
    let t = t.trim();
    let end = t.find(|c: char| c.is_ascii_alphabetic() && c != 'e' && c != 'E' || c == '%').unwrap_or(t.len());
    let v: f64 = t[..end].trim().parse().ok()?;
    Some(v * match t[end..].trim() {
        "mm" => 1.0,
        "cm" => 10.0,
        "in" => 25.4,
        "pt" => 25.4 / 72.0,
        "pc" => 25.4 / 6.0,
        "" | "px" => 25.4 / 96.0,
        _ => return None,
    })
}
fn numbers(t: &str) -> Vec<f64> {
    t.split([',', ' ', '\t', '\n', '\r']).filter_map(|x| x.parse().ok()).collect()
}
fn transform(t: &str) -> Affine {
    let mut all = Affine::IDENTITY;
    for part in t.split(')') {
        let Some((name, v)) = part.split_once('(') else { continue };
        let v = numbers(v);
        let at = |i: usize| v.get(i).copied();
        all *= match (name.trim_matches([' ', ',', '\n', '\r', '\t']), at(0)) {
            ("matrix", Some(_)) if v.len() == 6 => Affine::new([v[0], v[1], v[2], v[3], v[4], v[5]]),
            ("translate", Some(x)) => Affine::translate((x, at(1).unwrap_or(0.0))),
            ("scale", Some(x)) => Affine::scale_non_uniform(x, at(1).unwrap_or(x)),
            ("rotate", Some(a)) => Affine::rotate_about(a.to_radians(), Point::new(at(1).unwrap_or(0.0), at(2).unwrap_or(0.0))),
            ("skewX", Some(a)) => Affine::skew(a.to_radians().tan(), 0.0),
            ("skewY", Some(a)) => Affine::skew(0.0, a.to_radians().tan()),
            _ => Affine::IDENTITY,
        };
    }
    all
}
fn area(p: &[DVec2]) -> f64 {
    (0..p.len()).map(|i| p[i].perp_dot(p[(i + 1) % p.len()])).sum::<f64>() / 2.0
}
/// How often a contour goes around a point.
fn around(c: &[DVec2], p: DVec2) -> i32 {
    let mut n = 0;
    for i in 0..c.len() {
        let (a, b) = (c[i], c[(i + 1) % c.len()]);
        if (a.y <= p.y) != (b.y <= p.y) {
            let side = (b - a).perp_dot(p - a);
            if (side > 0.0) == (b.y > a.y) {
                n += if b.y > a.y { 1 } else { -1 };
            }
        }
    }
    n
}
/// Leaves out points that hardly change the line.
fn thin(p: &[DVec2], close: f64) -> Vec<DVec2> {
    let n = p.len();
    if n < 4 {
        return p.to_vec();
    }
    // The farthest point from the first splits the loop in two lines.
    let far = (0..n).max_by(|a, b| p[*a].distance(p[0]).total_cmp(&p[*b].distance(p[0]))).unwrap();
    let mut keep = vec![false; n + 1];
    (keep[0], keep[far]) = (true, true);
    let mut todo = vec![(0, far), (far, n)];
    while let Some((a, b)) = todo.pop() {
        let (pa, pb) = (p[a], p[b % n]);
        let along = (pb - pa).normalize_or_zero();
        let away = |i: usize| if along == DVec2::ZERO { p[i].distance(pa) } else { (p[i] - pa).perp_dot(along).abs() };
        if let Some(i) = (a + 1..b).max_by(|x, y| away(*x).total_cmp(&away(*y))).filter(|i| away(*i) > close) {
            keep[i] = true;
            todo.extend([(a, i), (i, b)]);
        }
    }
    (0..n).filter(|i| keep[*i]).map(|i| p[i]).collect()
}

impl<'a> Reader<'a> {
    fn style(&self, n: Node, old: &Style) -> Style {
        let mut s = old.clone();
        let mut set = |k: &str, v: &str| match (k.trim(), v.trim().trim_end_matches("!important").trim()) {
            (_, "inherit") => {}
            ("fill", v) => s.fill = v.to_lowercase(),
            ("stroke", v) => s.stroke = v.to_lowercase(),
            ("fill-rule", v) => s.even = v == "evenodd",
            ("display", "none") => s.show = false,
            ("visibility", v) => s.show = v == "visible",
            ("opacity" | "fill-opacity", v) if v.parse() == Ok(0.0) => s.fill = "none".into(),
            _ => {}
        };
        for a in n.attributes() {
            set(a.name(), a.value());
        }
        let own = n.attribute("style").unwrap_or("");
        let of_class = n.attribute("class").unwrap_or("").split_whitespace().filter_map(|c| self.classes.get(c)).map(|c| c.as_str());
        for text in of_class.chain([own]) {
            text.split(';').filter_map(|p| p.split_once(':')).for_each(|(k, v)| set(k, v));
        }
        s
    }
    fn walk(&mut self, n: Node<'a, 'a>, to: Affine, style: &Style, deep: usize) {
        if !n.is_element() || deep > 60 || self.filled.len() + self.lines.len() > 20_000 {
            return;
        }
        let style = self.style(n, style);
        if !style.show {
            return;
        }
        let to = to * transform(n.attribute("transform").unwrap_or(""));
        let v = |k: &str| n.attribute(k).and_then(length).map_or(0.0, |v| v * 96.0 / 25.4);
        let path = match n.tag_name().name() {
            "svg" | "g" | "a" | "switch" => {
                n.children().for_each(|c| self.walk(c, to, &style, deep + 1));
                return;
            }
            "use" => {
                let of = n.attributes().find(|a| a.name() == "href").and_then(|a| self.ids.get(a.value().trim_start_matches('#')).copied());
                if let Some(of) = of {
                    let to = to * Affine::translate((v("x"), v("y")));
                    if of.tag_name().name() == "symbol" {
                        of.children().for_each(|c| self.walk(c, to, &style, deep + 1));
                    } else {
                        self.walk(of, to, &style, deep + 1);
                    }
                }
                return;
            }
            "text" => {
                self.text += 1;
                return;
            }
            "image" => {
                self.pictures += 1;
                return;
            }
            "path" => BezPath::from_svg(n.attribute("d").unwrap_or("")).unwrap_or_default(),
            "rect" => {
                let (x, y, w, h) = (v("x"), v("y"), v("width"), v("height"));
                if w <= 0.0 || h <= 0.0 {
                    return;
                }
                let r = if n.has_attribute("rx") { v("rx") } else { v("ry") }.min(w / 2.0).min(h / 2.0);
                kurbo::RoundedRect::new(x, y, x + w, y + h, r).to_path(1e-3)
            }
            "circle" => kurbo::Circle::new((v("cx"), v("cy")), v("r")).to_path(1e-3),
            "ellipse" => kurbo::Ellipse::new((v("cx"), v("cy")), (v("rx"), v("ry")), 0.0).to_path(1e-3),
            k @ ("polygon" | "polyline") => {
                let mut b = BezPath::new();
                for (i, p) in numbers(n.attribute("points").unwrap_or("")).chunks_exact(2).enumerate() {
                    if i == 0 { b.move_to((p[0], p[1])) } else { b.line_to((p[0], p[1])) }
                }
                if k == "polygon" && !b.is_empty() {
                    b.close_path();
                }
                b
            }
            "line" => {
                self.open += (style.stroke != "none") as usize;
                return;
            }
            _ => return,
        };
        let (mut all, mut now, mut closed): (Vec<(Vec<DVec2>, bool)>, Vec<DVec2>, bool) = (vec![], vec![], false);
        let flush = |now: &mut Vec<DVec2>, closed: &mut bool, all: &mut Vec<(Vec<DVec2>, bool)>| {
            let mut p = std::mem::take(now);
            if p.len() > 2 && p[0].distance(p[p.len() - 1]) < 1e-3 {
                p.pop();
                *closed = true;
            }
            if p.len() > 1 {
                all.push((p, *closed));
            }
            *closed = false;
        };
        // The y axis of an SVG points down.
        let at = |p: Point| DVec2::new(p.x, -p.y);
        kurbo::flatten((to * path).iter(), CLOSE / 3.0, |e| match e {
            PathEl::MoveTo(p) => {
                flush(&mut now, &mut closed, &mut all);
                now.push(at(p));
            }
            PathEl::LineTo(p) => now.push(at(p)),
            PathEl::ClosePath => {
                let first = now.first().copied();
                closed = true;
                flush(&mut now, &mut closed, &mut all);
                now.extend(first);
            }
            _ => {}
        });
        flush(&mut now, &mut closed, &mut all);
        if style.fill != "none" && style.fill != "transparent" {
            let white = matches!(style.fill.replace(' ', "").as_str(), "white" | "#fff" | "#ffffff" | "rgb(255,255,255)");
            self.filled.push((all.into_iter().map(|a| a.0).collect(), style.even, white));
        } else if style.stroke != "none" {
            for (p, closed) in all {
                if closed { self.lines.push(p) } else { self.open += 1 }
            }
        }
    }
}

/// The areas and holes of contours that belong together, the largest first.
fn areas(contours: Vec<Vec<DVec2>>, even: bool) -> Vec<(bool, Vec<DVec2>)> {
    let mut c: Vec<Vec<DVec2>> = contours.into_iter().map(|c| thin(&c, CLOSE)).filter(|c| c.len() > 2 && area(c).abs() > 1e-3).collect();
    c.sort_by(|a, b| area(b).abs().total_cmp(&area(a).abs()));
    let filled = |n: i32| if even { n % 2 != 0 } else { n != 0 };
    let mut out = vec![];
    for (i, own) in c.iter().enumerate() {
        let edge = (own[0] + own[1]) / 2.0;
        let outside: i32 = c.iter().enumerate().filter(|(k, _)| *k != i).map(|(_, o)| around(o, edge)).sum();
        let inside = outside + if area(own) > 0.0 { 1 } else { -1 };
        if filled(inside) != filled(outside) {
            out.push((!filled(inside), own.clone()));
        }
    }
    out
}

/// The shapes lie around the middle, in mm.
pub fn read(b: &[u8]) -> Result<Drawing, String> {
    let text = std::str::from_utf8(b).map_err(|_| "This is not an SVG drawing.")?.trim_start_matches('\u{feff}');
    let options = roxmltree::ParsingOptions { allow_dtd: true, nodes_limit: 500_000, ..Default::default() };
    let xml = Xml::parse_with_options(text, options).map_err(|e| format!("This is not an SVG drawing: {e}"))?;
    let root = xml.root_element();
    if root.tag_name().name() != "svg" {
        return Err("This is not an SVG drawing.".into());
    }
    let mut classes: HashMap<String, String> = HashMap::new();
    for css in xml.descendants().filter(|n| n.tag_name().name() == "style").filter_map(|n| n.text()) {
        for (names, rules) in css.split('}').filter_map(|r| r.split_once('{')) {
            for name in names.split(',').filter_map(|n| n.trim().strip_prefix('.')) {
                let all = classes.entry(name.to_string()).or_default();
                all.push_str(rules);
                all.push(';');
            }
        }
    }
    let ids = xml.descendants().filter_map(|n| Some((n.attribute("id")?, n))).collect();
    // From the units of the drawing to mm.
    let view = root.attribute("viewBox").map(numbers).filter(|v| v.len() == 4 && v[2] > 0.0 && v[3] > 0.0);
    let (w, h) = (root.attribute("width").and_then(length), root.attribute("height").and_then(length));
    let k = match (&view, w, h) {
        (Some(v), Some(w), _) if w > 0.0 => w / v[2],
        (Some(v), _, Some(h)) if h > 0.0 => h / v[3],
        _ => 25.4 / 96.0,
    };
    let mut r = Reader { classes, ids, filled: vec![], lines: vec![], open: 0, text: 0, pictures: 0 };
    let style = Style { fill: "black".into(), stroke: "none".into(), even: false, show: true };
    r.walk(root, Affine::scale(k), &style, 0);

    let all_white = r.filled.iter().all(|f| f.2);
    let mut found: Vec<(bool, Vec<DVec2>)> = vec![];
    for (contours, even, white) in r.filled {
        let new = areas(contours, even);
        if white && !all_white {
            // White on something is a hole in it. A white sheet behind everything is nothing.
            if !found.is_empty() {
                found.extend(new.into_iter().filter(|s| !s.0).map(|s| (true, s.1)));
            }
        } else {
            found.extend(new);
        }
    }
    found.extend(areas(r.lines, true));

    let mut left_out = vec![];
    let count = found.len();
    // Each one must work alone, or the whole sketch would fail.
    let mut good: Vec<(bool, Vec<DVec2>)> = vec![];
    for (hole, mut p) in found.into_iter().take(MOST_SHAPES) {
        let mut close = CLOSE;
        while p.len() > MOST_CORNERS {
            close *= 1.5;
            p = thin(&p, close);
        }
        let mut o = Outline::default();
        p.iter().enumerate().for_each(|(i, q)| o.push(*q, i));
        if o.clean().and_then(|o| prism(o, 0.0, 1.0)).is_ok() && (!hole || !good.is_empty()) {
            good.push((hole, p));
        }
    }
    if good.is_empty() {
        return Err(match r.text {
            0 => "There are no closed shapes in this drawing.",
            _ => "There is only text in this drawing. Turn the text into paths first, in the program it was made with.",
        }.into());
    }
    let mut note = |n: usize, one: &str, many: &str| if n > 0 { left_out.push(format!("{n} {}", if n == 1 { one } else { many })) };
    note(r.text, "text", "texts");
    note(r.pictures, "picture", "pictures");
    note(r.open, "open line", "open lines");
    note(count - good.len(), "shape that crosses itself or is too much", "shapes that cross themselves or are too many");

    let all = || good.iter().flat_map(|g| &g.1);
    let (a, b) = all().fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |m, p| (m.0.min(*p), m.1.max(*p)));
    let mid = (a + b) / 2.0;
    // Four digits are enough, and keep files small.
    let tidy = |v: f64| (v * 1e4).round() / 1e4;
    let shapes = good.iter().map(|(hole, p)| Shape { hole: *hole, form: Form::Path(p.iter().map(|q| [tidy(q.x - mid.x).into(), tidy(q.y - mid.y).into(), 0.0.into()]).collect()) }).collect();
    Ok(Drawing { shapes, left_out })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Builder, Document, Kind, Plane};

    /// The area of what a drawing gives, by building it 1 mm thick.
    fn built(svg: &str) -> f64 {
        let d = read(svg.as_bytes()).unwrap();
        let mut doc = Document::default();
        doc.add(Kind::Extrude { plane: Plane::Top(0.0.into()), shapes: d.shapes, depth: 1.0.into(), flip: false, both: false, through: false });
        let mut b = Builder::default();
        b.build(&doc);
        assert!(b.errors().is_empty(), "{:?}", b.errors());
        b.bodies().iter().map(|b| b.solid.volume()).sum()
    }
    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < b * 0.01, "{a} {b}");
    }
    const MM: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="50mm" viewBox="0 0 200 100""#;

    #[test]
    fn sizes_and_holes() {
        // Two units are a millimetre here.
        near(built(&format!(r#"{MM}><rect x="10" y="10" width="40" height="20"/></svg>"#)), 200.0);
        near(built(&format!(r#"{MM}><circle cx="50" cy="50" r="20"/></svg>"#)), 314.16);
        let ring = "M0 0H40V40H0Z M10 10H30V30H10Z";
        near(built(&format!(r#"{MM}><path fill-rule="evenodd" d="{ring}"/></svg>"#)), 300.0);
        near(built(&format!(r#"{MM}><path d="{ring}"/></svg>"#)), 400.0);
        near(built(&format!(r#"{MM}><path d="M0 0H40V40H0Z M10 10V30H30V10Z"/></svg>"#)), 300.0);
        // Lines only, as for a laser cutter.
        near(built(&format!(r#"{MM}><g fill="none" stroke="red"><rect width="40" height="40"/><circle cx="20" cy="20" r="10"/><path d="M0 0L5 5"/></g></svg>"#)), 400.0 - 78.54);
        // Without any size, 96 units are an inch.
        near(built(r#"<svg xmlns="http://www.w3.org/2000/svg"><rect width="96" height="96"/></svg>"#), 645.16);
    }
    #[test]
    fn groups_styles_and_copies() {
        let t = r#"<g transform="translate(10,5) scale(2)"><rect width="10" height="10"/></g>"#;
        near(built(&format!("{MM}>{t}</svg>")), 100.0);
        let t = r##"<defs><style>.a{fill:none}.b{fill:#ff0000}</style><rect id="r" width="20" height="20"/></defs><rect class="a" width="90" height="90"/><use href="#r" class="b"/><use href="#r" x="50"/>"##;
        near(built(&format!("{MM}>{t}</svg>")), 200.0);
        // A white sheet behind, and a white hole in front.
        let t = r##"<rect width="200" height="100" fill="#FFF"/><rect width="40" height="40"/><rect x="10" y="10" width="20" height="20" style="fill:white"/>"##;
        near(built(&format!("{MM}>{t}</svg>")), 300.0);
        near(built(&format!(r#"{MM}><path d="M0 20A20 20 0 1 1 40 20A20 20 0 1 1 0 20Z"/></svg>"#)), 314.16);
    }
    #[test]
    fn the_right_way_up_and_in_the_middle() {
        // A triangle with its tip at the top of the page.
        let d = read(format!(r#"{MM}><path d="M20 0L40 40H0Z"/><text>Hi</text></svg>"#).as_bytes()).unwrap();
        let Form::Path(p) = &d.shapes[0].form else { panic!() };
        let p: Vec<(f64, f64)> = p.iter().map(|q| (q[0].get(&Default::default()).unwrap(), q[1].get(&Default::default()).unwrap())).collect();
        assert_eq!(p, [(0.0, 10.0), (10.0, -10.0), (-10.0, -10.0)]);
        assert_eq!(d.left_out, ["1 text"]);
    }
    #[test]
    fn bad_drawings_say_so() {
        for t in ["", "hello", "<html/>", "<svg/>", r#"<svg><path d="M0 0L"/><rect width="-5" height="3"/><polygon points="1"/></svg>"#, r##"<svg><g id="a"><use href="#a"/></g></svg>"##] {
            assert!(read(t.as_bytes()).is_err(), "{t}");
        }
        assert!(read(br#"<svg><text>A</text></svg>"#).err().unwrap().contains("only text"));
        // One shape that crosses itself does not spoil the rest.
        let d = read(br#"<svg><path d="M0 0L50 50L50 0L0 40Z"/><rect width="20" height="20"/></svg>"#).unwrap();
        assert_eq!((d.shapes.len(), d.left_out.len()), (1, 1));
    }
}
