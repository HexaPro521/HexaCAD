//! Turns writing into the shapes of a sketch.

use crate::model::Shape;
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, pen::SvgPen};
use skrifa::{FontRef, MetadataProvider};
use std::fmt::Write;

/// The outlines of a text, in the middle, with capitals `high` mm high. Several lines are centred.
/// Also gives the signs that the font does not have.
pub fn shapes(text: &str, high: f64, bold: bool) -> Result<(Vec<Shape>, String), String> {
    if !(0.5..=1000.0).contains(&high) {
        return Err("The height must be from 0.5 to 1000 mm".into());
    }
    let fonts = hexa_ui::fonts();
    let family = if bold { eframe::egui::FontFamily::Name(hexa_ui::BOLD.into()) } else { eframe::egui::FontFamily::Proportional };
    let data = fonts.families.get(&family).and_then(|f| fonts.font_data.get(f.first()?)).ok_or("There is no font")?;
    let font = FontRef::new((*data.font).as_ref()).map_err(|e| e.to_string())?;
    let (size, place) = (Size::unscaled(), LocationRef::default());
    let m = font.metrics(size, place);
    let (widths, map, glyphs) = (font.glyph_metrics(size, place), font.charmap(), font.outline_glyphs());
    let em = m.units_per_em as f64;
    let capital = m.cap_height.map_or(em * 0.7, |c| c as f64);
    let mut missing = String::new();
    let mut paths = String::new();
    for (row, line) in text.lines().enumerate() {
        let ids: Vec<_> = line.chars().filter_map(|c| {
            let id = map.map(c);
            if id.is_none() && !c.is_whitespace() && !missing.contains(c) {
                missing.push(c);
            }
            id
        }).collect();
        let wide: f64 = ids.iter().map(|g| widths.advance_width(*g).unwrap_or(0.0) as f64).sum();
        let mut x = -wide / 2.0;
        for g in ids {
            if let Some(o) = glyphs.get(g) {
                let mut pen = SvgPen::default();
                o.draw(DrawSettings::unhinted(size, place), &mut pen).map_err(|e| e.to_string())?;
                // Letters grow upwards, drawings downwards.
                let _ = write!(paths, r#"<path transform="translate({x} {}) scale(1 -1)" d="{pen}"/>"#, row as f64 * em * 1.25);
            }
            x += widths.advance_width(g).unwrap_or(0.0) as f64;
        }
    }
    let wide = 1000.0 * high / capital;
    let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{wide}mm" viewBox="0 0 1000 1000">{paths}</svg>"#);
    let d = crate::svg::read(svg.as_bytes()).map_err(|_| if missing.is_empty() { "Write something first".to_string() } else { format!("The font does not have {missing}") })?;
    if let Some(l) = d.left_out.first() {
        return Err(format!("This is too much for one text: {l}"));
    }
    Ok((d.shapes, missing))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Builder, Document, Form, Kind, Plane};

    fn size(s: &[Shape]) -> (f64, f64) {
        let v = Default::default();
        let (mut a, mut b) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
        for s in s {
            let Form::Path(p) = &s.form else { panic!() };
            for q in p {
                let (x, y) = (q[0].get(&v).unwrap(), q[1].get(&v).unwrap());
                (a, b) = ((a.0.min(x), a.1.min(y)), (b.0.max(x), b.1.max(y)));
            }
        }
        (b.0 - a.0, b.1 - a.1)
    }
    fn volume(s: Vec<Shape>) -> f64 {
        let mut doc = Document::default();
        doc.add(Kind::Extrude { plane: Plane::Top(0.0.into()), shapes: s, depth: 1.0.into(), flip: false, both: false, through: false });
        let mut b = Builder::default();
        b.build(&doc);
        assert!(b.errors().is_empty(), "{:?}", b.errors());
        b.bodies().iter().map(|b| b.solid.volume()).sum()
    }
    #[test]
    fn letters_have_their_size_and_holes() {
        let (s, missing) = shapes("H", 10.0, false).unwrap();
        assert!(s.len() == 1 && missing.is_empty() && (size(&s).1 - 10.0).abs() < 0.01, "{:?}", size(&s));
        // B has two holes, i two parts.
        for (t, all, holes) in [("B", 3, 2), ("i", 2, 0), ("o", 2, 1), ("8", 3, 2)] {
            let s = shapes(t, 10.0, true).unwrap().0;
            assert_eq!((s.len(), s.iter().filter(|s| s.hole).count()), (all, holes), "{t}");
        }
        let thin = volume(shapes("Box 8", 10.0, false).unwrap().0);
        assert!(thin > 20.0 && volume(shapes("Box 8", 10.0, true).unwrap().0) > thin * 1.1);
        // Twice as high is four times the area.
        assert!((volume(shapes("Box 8", 20.0, false).unwrap().0) / thin - 4.0).abs() < 0.05);
        assert!(size(&shapes("A\nB", 10.0, false).unwrap().0).1 > 22.0);
    }
    #[test]
    fn all_usual_signs_can_be_built() {
        let all: String = ('!'..='~').chain("ÀÉÎÖÜàçéêëîïôöùûüßñ€°Ωдж".chars()).collect();
        for bold in [false, true] {
            for c in all.chars() {
                let (s, missing) = shapes(&c.to_string(), 8.0, bold).unwrap_or_else(|e| panic!("{c}: {e}"));
                assert!(missing.is_empty() && volume(s) > 0.0, "{c}");
            }
        }
    }
    #[test]
    fn what_cannot_be_written() {
        assert!(shapes("  \n", 10.0, false).is_err() && shapes("A", 0.0, false).is_err() && shapes("A", f64::NAN, false).is_err());
        assert!(shapes("漢", 10.0, false).unwrap_err().contains('漢'));
        assert_eq!(shapes("A漢", 10.0, false).unwrap().1, "漢");
        assert!(shapes(&"m".repeat(2000), 10.0, false).is_err());
    }
}
