//! Files: the app's own `.hexacad`, and STL, OBJ and 3MF for other programs.

use crate::geom::{DVec3, Solid};
use crate::model::{Body, Document};
use std::collections::HashMap;
use std::io::{Cursor, Read, Write};
use std::path::Path;
use std::sync::Arc;
use zip::write::SimpleFileOptions;

pub const EXT: &str = hexa_ui::CAD.ext;
/// Raised when older versions could no longer read the files.
const VERSION: u64 = 1;

#[derive(serde::Serialize, serde::Deserialize)]
struct File<D> {
    app: String,
    version: u64,
    document: D,
}

pub fn extension(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// A zip with `document.json` and the imported meshes.
pub fn encode(d: &Document) -> Result<Vec<u8>, String> {
    let run = || -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        let mut z = zip::ZipWriter::new(Cursor::new(vec![]));
        z.start_file("document.json", SimpleFileOptions::default())?;
        z.write_all(&serde_json::to_vec_pretty(&File { app: "HexaCAD".into(), version: VERSION, document: d })?)?;
        for (name, s) in d.used_meshes() {
            z.start_file(format!("{name}.bin"), SimpleFileOptions::default())?;
            let mut b = vec![];
            b.extend((s.pos.len() as u32).to_le_bytes());
            b.extend(s.pos.iter().flat_map(|p| p.to_array()).flat_map(f64::to_le_bytes));
            for (t, f) in s.tri.iter().zip(&s.face) {
                b.extend(t.iter().chain([&(*f as u32)]).flat_map(|i| i.to_le_bytes()));
            }
            z.write_all(&b)?;
        }
        Ok(z.finish()?.into_inner())
    };
    run().map_err(|e| format!("The file could not be made: {e}"))
}

pub fn decode(b: &[u8]) -> Result<Document, String> {
    let bad = |_| "This is not a HexaCAD file, or it is damaged.".to_string();
    let mut z = zip::ZipArchive::new(Cursor::new(b)).map_err(|_| bad(()))?;
    let mut text = vec![];
    z.by_name("document.json").map_err(|_| bad(()))?.take(100_000_000).read_to_end(&mut text).map_err(|_| bad(()))?;
    let head: File<serde_json::Value> = serde_json::from_slice(&text).map_err(|_| bad(()))?;
    if head.version > VERSION {
        return Err("This file was made by a newer version of HexaCAD.".into());
    }
    let mut d: Document = serde_json::from_value(head.document).map_err(|e| format!("The file is damaged: {e}"))?;
    let names: Vec<String> = z.file_names().filter_map(|n| n.ok()?.strip_suffix(".bin").map(String::from)).collect();
    for name in names {
        let mut b = vec![];
        z.by_name(&format!("{name}.bin")).map_err(|_| bad(()))?.take(2_000_000_000).read_to_end(&mut b).map_err(|_| bad(()))?;
        d.meshes.insert(name, Arc::new(mesh(&b).ok_or("A mesh in this file is damaged.")?));
    }
    d.check()?;
    Ok(d)
}
fn mesh(b: &[u8]) -> Option<Solid> {
    let (n, b) = b.split_first_chunk::<4>()?;
    let (p, t) = b.split_at_checked((u32::from_le_bytes(*n) as usize).checked_mul(24)?)?;
    let v: Vec<f64> = p.chunks_exact(8).map(|c| f64::from_le_bytes(c.try_into().unwrap())).collect();
    let pos: Vec<DVec3> = v.chunks_exact(3).map(DVec3::from_slice).collect();
    let i: Vec<u32> = t.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect();
    // Three corners and the face.
    let (tri, face): (Vec<[u32; 3]>, Vec<u64>) = i.chunks_exact(4).map(|t| ([t[0], t[1], t[2]], t[3] as u64)).unzip();
    if tri.iter().flatten().any(|&i| i as usize >= pos.len()) || pos.iter().any(|p| !p.is_finite()) {
        return None;
    }
    Some(Solid { pos, tri, face })
}

/// Makes a solid from separate triangles, as other programs store them.
fn weld(tris: Vec<[DVec3; 3]>) -> Result<Solid, String> {
    if tris.is_empty() {
        return Err("There are no triangles in this file.".into());
    }
    if tris.iter().flatten().any(|p| !p.is_finite() || p.abs().max_element() > 1e9) {
        return Err("This file has positions that are not numbers.".into());
    }
    let mut at: HashMap<[i64; 3], u32> = HashMap::new();
    let mut s = Solid::default();
    for t in tris {
        let t = t.map(|p| {
            // Files keep about seven digits, so points that belong together can differ a little.
            *at.entry((p * 1e4).round().to_array().map(|c| c as i64)).or_insert_with(|| {
                s.pos.push(p);
                s.pos.len() as u32 - 1
            })
        });
        if t[0] != t[1] && t[1] != t[2] && t[2] != t[0] {
            s.tri.push(t);
            s.face.push(0);
        }
    }
    let mut sides: HashMap<(u32, u32), i32> = HashMap::new();
    for t in &s.tri {
        for k in 0..3 {
            *sides.entry((t[k], t[(k + 1) % 3])).or_default() += 1;
        }
    }
    if sides.iter().any(|((a, b), n)| *n != 1 || sides.get(&(*b, *a)) != Some(&1)) {
        return Err("The mesh in this file has holes or loose faces. HexaCAD can only use closed meshes; repair it in the program it comes from.".into());
    }
    let s = if s.volume() < 0.0 { s.turned_inside_out() } else { s };
    Ok(Solid { face: flat_faces(&s), ..s })
}
/// Numbers the flat faces, so that they can be sketched on. Curved ones become one face per triangle group.
fn flat_faces(s: &Solid) -> Vec<u64> {
    let mut beside: HashMap<(u32, u32), usize> = HashMap::new();
    for (t, c) in s.tri.iter().enumerate() {
        for k in 0..3 {
            beside.insert((c[k], c[(k + 1) % 3]), t);
        }
    }
    let mut face = vec![u64::MAX; s.tri.len()];
    let mut next = 0;
    for start in 0..s.tri.len() {
        if face[start] != u64::MAX {
            continue;
        }
        let n = s.normal(start);
        let mut todo = vec![start];
        while let Some(t) = todo.pop() {
            if face[t] != u64::MAX || s.normal(t).dot(n) < 0.99999 {
                continue;
            }
            face[t] = next;
            let c = s.tri[t];
            todo.extend((0..3).map(|k| beside[&(c[(k + 1) % 3], c[k])]));
        }
        next += 1;
    }
    // More faces than names: then there are none, and the mesh is one curved face.
    if next > 0xFF0 { vec![0; s.tri.len()] } else { face }
}

/// What `import` reads.
pub const MESHES: [&str; 5] = ["stl", "obj", "3mf", "ply", "off"];
/// Reads a mesh. The name says what kind it is.
pub fn import(name: &str, b: &[u8]) -> Result<Solid, String> {
    let three = |l: &str| -> Option<DVec3> {
        let mut i = l.split_whitespace().map(|x| x.parse::<f64>());
        Some(DVec3::new(i.next()?.ok()?, i.next()?.ok()?, i.next()?.ok()?))
    };
    match extension(Path::new(name)).as_str() {
        "stl" => {
            let count = b.get(80..84).map(|c| u32::from_le_bytes(c.try_into().unwrap()) as usize).unwrap_or(0);
            // Some binary files also start with "solid", so the size decides.
            if count > 0 && (b.len() as u64 == 84 + count as u64 * 50 || !b.starts_with(b"solid")) {
                let f = |t: &[u8], i: usize| f32::from_le_bytes(t[12 + i * 4..16 + i * 4].try_into().unwrap()) as f64;
                return weld(b[84..].chunks_exact(50).take(count).map(|t| [0, 3, 6].map(|i| DVec3::new(f(t, i), f(t, i + 1), f(t, i + 2)))).collect());
            }
            let text = String::from_utf8_lossy(b);
            let v: Vec<DVec3> = text.lines().filter_map(|l| l.trim().strip_prefix("vertex")).filter_map(three).collect();
            weld(v.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect())
        }
        "obj" => {
            let text = String::from_utf8_lossy(b);
            let (mut vs, mut tris) = (vec![], vec![]);
            for l in text.lines() {
                if let Some(r) = l.trim().strip_prefix("v ") {
                    vs.push(three(r).ok_or("A point in this file cannot be read.")?);
                } else if let Some(r) = l.trim().strip_prefix("f ") {
                    let f: Vec<DVec3> = r
                        .split_whitespace()
                        .filter_map(|p| {
                            let i: i64 = p.split('/').next()?.parse().ok()?;
                            vs.get(if i < 0 { vs.len() as i64 + i } else { i - 1 } as usize).copied()
                        })
                        .collect();
                    tris.extend((2..f.len()).map(|i| [f[0], f[i - 1], f[i]]));
                }
            }
            weld(tris)
        }
        "off" => {
            let text = String::from_utf8_lossy(b);
            let mut w = text.lines().map(|l| l.split('#').next().unwrap_or("")).flat_map(str::split_whitespace).peekable();
            if w.peek().is_some_and(|t| t.ends_with("OFF")) {
                w.next();
            }
            let mut n = || w.next().and_then(|t| t.parse::<f64>().ok()).ok_or("This OFF file is damaged.");
            let (points, faces) = (n()? as usize, n()? as usize);
            n()?;
            let mut vs = vec![];
            for _ in 0..points {
                vs.push(DVec3::new(n()?, n()?, n()?));
            }
            // Colours can follow the numbers of a face, so faces are read line by line.
            let lines = text.lines().map(|l| l.split('#').next().unwrap_or("").trim()).filter(|l| !l.is_empty());
            let skip = lines.clone().take_while(|l| l.ends_with("OFF")).count() + 1 + points;
            let mut tris = vec![];
            for l in lines.skip(skip).take(faces) {
                let i: Vec<usize> = l.split_whitespace().map_while(|t| t.parse().ok()).collect();
                let f: Vec<DVec3> = i.iter().skip(1).take(i.first().copied().unwrap_or(0)).filter_map(|i| vs.get(*i).copied()).collect();
                tris.extend((2..f.len()).map(|i| [f[0], f[i - 1], f[i]]));
            }
            weld(tris)
        }
        "ply" => weld(ply(b).ok_or("This PLY file cannot be read.")?),
        "3mf" => weld(from_3mf(b)?),
        _ => Err("Only STL, OBJ, 3MF, PLY and OFF files can be imported.".into()),
    }
}

/// PLY, as 3D scanners write it: text, or numbers in either order of bytes.
fn ply(b: &[u8]) -> Option<Vec<[DVec3; 3]>> {
    let end = b.windows(10).position(|w| w == b"end_header")?;
    let body = end + 10 + b[end + 10..].iter().position(|c| *c == b'\n')? + 1;
    let head = std::str::from_utf8(&b[..end]).ok()?;
    // Each element: its name, how many, and its properties as (list length, kind, name).
    let mut all: Vec<(&str, usize, Vec<(Option<&str>, &str, &str)>)> = vec![];
    let mut form = "";
    for l in head.lines() {
        let w: Vec<&str> = l.split_whitespace().collect();
        match w[..] {
            ["format", f, ..] => form = f,
            ["element", name, n] => all.push((name, n.parse().ok()?, vec![])),
            ["property", "list", n, k, name] => all.last_mut()?.2.push((Some(n), k, name)),
            ["property", k, name] => all.last_mut()?.2.push((None, k, name)),
            _ => {}
        }
    }
    let mut at = body;
    let mut next = |kind: &str| -> Option<f64> {
        if form == "ascii" {
            at += b[at..].iter().position(|c| !c.is_ascii_whitespace())?;
            let n = b[at..].iter().position(|c| c.is_ascii_whitespace()).unwrap_or(b.len() - at);
            at += n;
            return std::str::from_utf8(&b[at - n..at]).ok()?.parse().ok();
        }
        let n = match kind { "char" | "uchar" | "int8" | "uint8" => 1, "short" | "ushort" | "int16" | "uint16" => 2, "double" | "float64" => 8, _ => 4 };
        let mut v = [0; 8];
        v[..n].copy_from_slice(b.get(at..at + n)?);
        at += n;
        if form.contains("big") {
            v[..n].reverse();
        }
        let u = u64::from_le_bytes(v);
        Some(match kind {
            "char" | "int8" => u as i8 as f64,
            "short" | "int16" => u as i16 as f64,
            "int" | "int32" => u as i32 as f64,
            "float" | "float32" => f32::from_bits(u as u32) as f64,
            "double" | "float64" => f64::from_bits(u),
            _ => u as f64,
        })
    };
    let (mut vs, mut tris) = (vec![], vec![]);
    for (name, n, props) in &all {
        for _ in 0..*n {
            let mut p = DVec3::ZERO;
            for (list, kind, what) in props {
                match list {
                    Some(l) => {
                        let mut f = vec![];
                        for _ in 0..next(l)? as usize {
                            f.push(next(kind)?);
                        }
                        if *name == "face" && what.starts_with("vertex_ind") {
                            let f: Vec<DVec3> = f.iter().filter_map(|i| vs.get(*i as usize).copied()).collect();
                            tris.extend((2..f.len()).map(|i| [f[0], f[i - 1], f[i]]));
                        }
                    }
                    None => {
                        let v = next(kind)?;
                        match *what { "x" => p.x = v, "y" => p.y = v, "z" => p.z = v, _ => {} }
                    }
                }
            }
            if *name == "vertex" {
                vs.push(p);
            }
        }
    }
    Some(tris)
}
/// 3MF, with its parts where the file puts them.
fn from_3mf(b: &[u8]) -> Result<Vec<[DVec3; 3]>, String> {
    use glam::{DAffine3, DMat3};
    let bad = || "This is not a 3MF file, or it is damaged.".to_string();
    let mut z = zip::ZipArchive::new(Cursor::new(b)).map_err(|_| bad())?;
    let names: Vec<String> = z.file_names().flatten().map(|n| n.into_owned()).filter(|n| n.to_lowercase().ends_with(".model")).collect();
    let mut texts = HashMap::new();
    for n in names {
        let mut t = String::new();
        z.by_name(&n).map_err(|_| bad())?.take(1 << 30).read_to_string(&mut t).map_err(|_| bad())?;
        texts.insert(format!("/{}", n.trim_start_matches('/')), t);
    }
    let docs: HashMap<&str, roxmltree::Document> = texts.iter().filter_map(|(n, t)| Some((n.as_str(), roxmltree::Document::parse_with_options(t, roxmltree::ParsingOptions { nodes_limit: u32::MAX, ..Default::default() }).ok()?))).collect();
    let root = docs.keys().copied().find(|n| n.eq_ignore_ascii_case("/3D/3dmodel.model")).or(docs.keys().copied().next()).ok_or_else(bad)?;
    let scale = match docs[root].root_element().attribute("unit") { Some("micron") => 0.001, Some("centimeter") => 10.0, Some("inch") => 25.4, Some("foot") => 304.8, Some("meter") => 1000.0, _ => 1.0 };
    let place = |n: &roxmltree::Node| {
        let v: Vec<f64> = n.attribute("transform").unwrap_or("").split_whitespace().filter_map(|x| x.parse().ok()).collect();
        if v.len() == 12 { DAffine3 { matrix3: DMat3::from_cols_slice(&v[..9]), translation: DVec3::from_slice(&v[9..]) } } else { DAffine3::IDENTITY }
    };
    let mut out = vec![];
    // File, object, place and depth.
    let mut todo: Vec<(&str, &str, DAffine3, u32)> = vec![];
    for i in docs[root].descendants().filter(|n| n.tag_name().name() == "item") {
        let file = i.attributes().find(|a| a.name() == "path").map_or(root, |a| a.value());
        todo.push((file, i.attribute("objectid").unwrap_or(""), place(&i), 0));
    }
    while let Some((file, id, at, deep)) = todo.pop() {
        let Some(o) = docs.get(file).and_then(|d| d.descendants().find(|n| n.tag_name().name() == "object" && n.attribute("id") == Some(id))) else { continue };
        for c in o.children() {
            match c.tag_name().name() {
                "components" if deep < 16 && todo.len() < 10_000 => {
                    for p in c.children().filter(|n| n.tag_name().name() == "component") {
                        let f = p.attributes().find(|a| a.name() == "path").map_or(file, |a| a.value());
                        todo.push((f, p.attribute("objectid").unwrap_or(""), at * place(&p), deep + 1));
                    }
                }
                "mesh" => {
                    let n = |t: &roxmltree::Node, k: &str| t.attribute(k).and_then(|v| v.trim().parse::<f64>().ok());
                    let vs: Vec<DVec3> = c.descendants().filter(|n| n.tag_name().name() == "vertex").map(|t| at.transform_point3(DVec3::new(n(&t, "x").unwrap_or(0.0), n(&t, "y").unwrap_or(0.0), n(&t, "z").unwrap_or(0.0))) * scale).collect();
                    out.extend(c.descendants().filter(|n| n.tag_name().name() == "triangle").filter_map(|t| {
                        let p = |k| vs.get(n(&t, k)? as usize).copied();
                        Some([p("v1")?, p("v2")?, p("v3")?])
                    }));
                }
                _ => {}
            }
        }
    }
    Ok(out)
}

/// Writes bodies in the format that the extension names.
pub fn export(ext: &str, bodies: &[Body]) -> Result<Vec<u8>, String> {
    if bodies.is_empty() {
        return Err("There is no body to export.".into());
    }
    match ext {
        "stl" => {
            let n: usize = bodies.iter().map(|b| b.solid.tri.len()).sum();
            let mut o = b"HexaCAD, sizes in mm".to_vec();
            o.resize(80, 0);
            o.extend((n as u32).to_le_bytes());
            for b in bodies {
                for t in 0..b.solid.tri.len() {
                    let [p, q, r] = b.solid.corners(t);
                    for v in [b.solid.normal(t), p, q, r] {
                        o.extend(v.as_vec3().to_array().into_iter().flat_map(f32::to_le_bytes));
                    }
                    o.extend([0, 0]);
                }
            }
            Ok(o)
        }
        "obj" => {
            let mut o = String::from("# HexaCAD, sizes in mm\n");
            let mut first = 1;
            for (i, b) in bodies.iter().enumerate() {
                o += &format!("o body{}\n", i + 1);
                for p in &b.solid.pos {
                    o += &format!("v {:.6} {:.6} {:.6}\n", p.x, p.y, p.z);
                }
                for t in &b.solid.tri {
                    let [a, b, c] = t.map(|i| i + first);
                    o += &format!("f {a} {b} {c}\n");
                }
                first += b.solid.pos.len() as u32;
            }
            Ok(o.into_bytes())
        }
        "3mf" => three_mf(bodies).map_err(|e| format!("The file could not be made: {e}")),
        _ => Err("Choose STL, OBJ or 3MF as the file type.".into()),
    }
}

fn three_mf(bodies: &[Body]) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let mut m = String::from(r#"<?xml version="1.0" encoding="UTF-8"?><model unit="millimeter" xml:lang="en" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02"><metadata name="Application">HexaCAD</metadata><resources><basematerials id="1">"#);
    for (i, b) in bodies.iter().enumerate() {
        let [r, g, l] = b.color;
        m += &format!(r##"<base name="Color {}" displaycolor="#{r:02X}{g:02X}{l:02X}"/>"##, i + 1);
    }
    m += "</basematerials>";
    for (i, b) in bodies.iter().enumerate() {
        m += &format!(r#"<object id="{}" type="model" pid="1" pindex="{i}"><mesh><vertices>"#, i + 2);
        for p in &b.solid.pos {
            m += &format!(r#"<vertex x="{:.6}" y="{:.6}" z="{:.6}"/>"#, p.x, p.y, p.z);
        }
        m += "</vertices><triangles>";
        for [a, b, c] in &b.solid.tri {
            m += &format!(r#"<triangle v1="{a}" v2="{b}" v3="{c}"/>"#);
        }
        m += "</triangles></mesh></object>";
    }
    m += "</resources><build>";
    for i in 0..bodies.len() {
        m += &format!(r#"<item objectid="{}"/>"#, i + 2);
    }
    m += "</build></model>";
    let mut z = zip::ZipWriter::new(Cursor::new(vec![]));
    for (name, text) in [
        ("[Content_Types].xml", r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/></Types>"#),
        ("_rels/.rels", r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/></Relationships>"#),
        ("3D/3dmodel.model", &m),
    ] {
        z.start_file(name, SimpleFileOptions::default())?;
        z.write_all(text.as_bytes())?;
    }
    Ok(z.finish()?.into_inner())
}

/// Replaces a file only once the new content is completely on the disk.
#[cfg(not(target_arch = "wasm32"))]
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".{}.tmp", std::process::id()));
    let tmp = std::path::PathBuf::from(tmp);
    let run = || -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    };
    run().map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        match e.kind() {
            std::io::ErrorKind::PermissionDenied => "This file cannot be written. It may be open in another program or read-only.".to_string(),
            _ => format!("The file cannot be written: {e}"),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expr::Num;
    use crate::model::{Builder, Kind, Param};

    fn sample() -> (Document, Builder) {
        let mut d = Document::default();
        d.params.push(Param { name: "h".into(), value: Num("2 * 10".into()) });
        d.add(Kind::cube());
        let c = d.add(Kind::cylinder());
        d.get_mut(c).unwrap().at[2] = Num("h - 5".into());
        let mut b = Builder::default();
        b.build(&d);
        (d, b)
    }

    #[test]
    fn documents_come_back_the_same() {
        let (mut d, b) = sample();
        d.add_mesh("Part", (*b.bodies()[0].solid).clone().named(|f| f & 0xFFF));
        d.meshes.insert("unused".into(), Arc::new(Solid::default()));
        let mut e = decode(&encode(&d).unwrap()).unwrap();
        d.meshes.remove("unused");
        assert_eq!(d, e);
        assert_eq!(d.add(Kind::cube()), e.add(Kind::cube()));
        for b in [&b""[..], b"hello", &encode(&d).unwrap()[..200]] {
            assert!(decode(b).is_err());
        }
    }

    #[test]
    fn meshes_survive_a_round_trip() {
        let (_, b) = sample();
        let want = b.bodies()[0].solid.volume();
        for ext in ["stl", "obj", "3mf"] {
            let s = import(&format!("a.{ext}"), &export(ext, b.bodies()).unwrap()).unwrap();
            assert!((s.volume() - want).abs() < 1e-3 * want, "{ext}");
            assert!(s.plane(s.face[0]).is_some());
        }
        let mut z = zip::ZipArchive::new(Cursor::new(export("3mf", b.bodies()).unwrap())).unwrap();
        let mut t = String::new();
        z.by_name("3D/3dmodel.model").unwrap().read_to_string(&mut t).unwrap();
        assert_eq!(t.matches("<triangle ").count(), b.bodies()[0].solid.tri.len());
        let text = "solid x\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid";
        assert!(import("a.stl", text.as_bytes()).unwrap_err().contains("closed"));
        let points = [[0, 0, 0], [3, 0, 0], [0, 3, 0], [0, 0, 3]];
        let faces = [[0, 2, 1], [0, 1, 3], [1, 2, 3], [2, 0, 3]];
        let v: String = points.iter().map(|p| format!("{} {} {}\n", p[0], p[1], p[2])).collect();
        let f: String = faces.iter().map(|p| format!("3 {} {} {}\n", p[0], p[1], p[2])).collect();
        let off = format!("OFF\n# made by hand\n4 4 0\n{v}{f}");
        let head = |k: &str| format!("ply\nformat {k} 1.0\nelement vertex 4\nproperty float x\nproperty float y\nproperty float z\nelement face 4\nproperty list uchar int vertex_indices\nend_header\n");
        let text = head("ascii") + &v + &f;
        let mut bin = head("binary_big_endian").into_bytes();
        points.iter().flatten().for_each(|c| bin.extend((*c as f32).to_be_bytes()));
        faces.iter().for_each(|f| {
            bin.push(3);
            f.iter().for_each(|i| bin.extend((*i as i32).to_be_bytes()));
        });
        for (name, b) in [("a.off", off.as_bytes()), ("a.ply", text.as_bytes()), ("b.ply", &bin)] {
            assert!((import(name, b).unwrap().volume() - 4.5).abs() < 1e-6, "{name}");
            assert!(import(name, &b[..b.len() / 2]).is_err());
        }
        assert!(import("a.stl", b"").is_err() && import("a.step", b"").is_err());
    }
}
