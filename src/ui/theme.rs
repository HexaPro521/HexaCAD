//! Colours, and the small pictures on the buttons.

use eframe::egui::{self, Color32, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};
use hexa_ui::{CAD, Palette};

pub fn get(ctx: &egui::Context) -> Palette {
    Palette::new(&CAD, ctx.global_style().visuals.dark_mode)
}
/// Chosen things in the view: darker than the accent of the dark theme, so that they stand out
/// from light bodies.
pub fn chosen() -> Color32 {
    Palette::dark(&CAD).accent.lerp_to_gamma(Palette::light(&CAD).accent, 0.45)
}
/// X, Y and Z, as in other modelling programs.
pub const AXES: [Color32; 3] = [Color32::from_rgb(0xE5, 0x5A, 0x5A), Color32::from_rgb(0x5F, 0xB3, 0x5F), Color32::from_rgb(0x5A, 0x8F, 0xE8)];

pub fn on_mac() -> bool {
    #[cfg(target_arch = "wasm32")]
    return super::web::on_mac();
    #[cfg(not(target_arch = "wasm32"))]
    cfg!(target_os = "macos")
}
/// Shortcut names as this system writes them.
pub fn keys(t: &str) -> String {
    if on_mac() { t.replace("Ctrl", "Cmd") } else { t.into() }
}

/// Draws the sign of a feature or a tool.
pub fn sign(p: &Painter, r: Rect, name: &str, c: Color32) {
    let s = Stroke::new(1.4, c);
    let at = |x: f32, y: f32| -> Pos2 { pos2(r.left() + r.width() * x / 16.0, r.top() + r.height() * y / 16.0) };
    let k = r.width() / 16.0;
    let line = |pts: &[(f32, f32)]| {
        p.add(Shape::line(pts.iter().map(|(x, y)| at(*x, *y)).collect(), s));
    };
    let oval = |x: f32, y: f32, w: f32, h: f32| {
        p.add(Shape::ellipse_stroke(at(x, y), vec2(w * k, h * k), s));
    };
    let bow = |x: f32, y: f32, r: f32, from: f32, to: f32| {
        let n = 12;
        p.add(Shape::line((0..=n).map(|i| (from + (to - from) * i as f32 / n as f32).to_radians()).map(|a| at(x + r * a.cos(), y + r * a.sin())).collect(), s));
    };
    match name {
        "Box" => {
            line(&[(8.0, 1.5), (13.6, 4.7), (13.6, 11.3), (8.0, 14.5), (2.4, 11.3), (2.4, 4.7), (8.0, 1.5)]);
            line(&[(2.4, 4.7), (8.0, 8.0), (13.6, 4.7)]);
            line(&[(8.0, 8.0), (8.0, 14.5)]);
        }
        "Cylinder" => {
            oval(8.0, 3.8, 5.0, 2.0);
            line(&[(3.0, 3.8), (3.0, 12.2)]);
            line(&[(13.0, 3.8), (13.0, 12.2)]);
            line(&[(3.0, 12.2), (4.5, 13.6), (8.0, 14.2), (11.5, 13.6), (13.0, 12.2)]);
        }
        "Text" => {
            line(&[(2.5, 4.5), (2.5, 2.0), (13.5, 2.0), (13.5, 4.5)]);
            line(&[(8.0, 2.0), (8.0, 14.0)]);
            line(&[(5.5, 14.0), (10.5, 14.0)]);
        }
        "Cone" => {
            line(&[(3.0, 12.2), (8.0, 1.5), (13.0, 12.2)]);
            line(&[(3.0, 12.2), (4.5, 13.6), (8.0, 14.2), (11.5, 13.6), (13.0, 12.2)]);
        }
        "Sphere" => {
            oval(8.0, 8.0, 6.2, 6.2);
            oval(8.0, 8.0, 6.2, 2.2);
        }
        "Thread" => {
            line(&[(5.0, 2.0), (11.0, 2.0)]);
            line(&[(5.0, 14.0), (11.0, 14.0)]);
            for y in [2.0, 5.0, 8.0, 11.0] {
                line(&[(5.0, y), (3.0, y + 1.5), (5.0, y + 3.0), (13.0, y + 1.5), (11.0, y)]);
            }
        }
        "Ring" => {
            oval(8.0, 8.0, 6.6, 4.6);
            oval(8.0, 7.4, 2.8, 1.4);
        }
        "Extrude" => {
            line(&[(2.0, 11.0), (8.0, 14.0), (14.0, 11.0), (8.0, 8.0), (2.0, 11.0)]);
            line(&[(8.0, 11.0), (8.0, 1.5)]);
            line(&[(5.4, 4.2), (8.0, 1.5), (10.6, 4.2)]);
        }
        "Revolve" => {
            line(&[(8.0, 1.5), (8.0, 14.5)]);
            line(&[(10.0, 4.0), (13.5, 4.0), (13.5, 9.0), (10.0, 9.0), (10.0, 4.0)]);
            line(&[(12.0, 11.0), (8.0, 12.6), (4.0, 11.0), (2.5, 8.5)]);
            line(&[(2.0, 11.0), (2.4, 8.2), (5.0, 9.0)]);
        }
        "Hole" => {
            line(&[(1.8, 6.0), (8.0, 2.8), (14.2, 6.0), (14.2, 10.0), (8.0, 13.2), (1.8, 10.0), (1.8, 6.0)]);
            oval(8.0, 6.2, 2.8, 1.5);
            line(&[(5.2, 6.2), (5.2, 9.0)]);
            line(&[(10.8, 6.2), (10.8, 9.0)]);
        }
        "Fillet" => {
            line(&[(2.0, 14.0), (2.0, 10.0)]);
            bow(10.0, 10.0, 8.0, 180.0, 270.0);
            line(&[(10.0, 2.0), (14.0, 2.0)]);
        }
        "Chamfer" => line(&[(2.0, 14.0), (2.0, 9.0), (9.0, 2.0), (14.0, 2.0)]),
        "Shell" => {
            line(&[(2.0, 2.5), (2.0, 13.5), (14.0, 13.5), (14.0, 2.5), (11.2, 2.5), (11.2, 10.7), (4.8, 10.7), (4.8, 2.5), (2.0, 2.5)]);
        }
        "Row" => {
            for x in [1.5, 6.3, 11.1] {
                line(&[(x, 6.2), (x + 3.4, 6.2), (x + 3.4, 9.8), (x, 9.8), (x, 6.2)]);
            }
        }
        "Circle pattern" => {
            for i in 0..6 {
                let a = (i as f32 * 60.0).to_radians();
                p.circle_stroke(at(8.0 + 5.3 * a.sin(), 8.0 - 5.3 * a.cos()), 1.6 * k, s);
            }
        }
        "Mirror" => {
            line(&[(8.0, 1.5), (8.0, 14.5)]);
            line(&[(5.6, 3.5), (5.6, 12.5), (1.5, 12.5), (5.6, 3.5)]);
            line(&[(10.4, 3.5), (10.4, 12.5), (14.5, 12.5), (10.4, 3.5)]);
        }
        "Move" => {
            line(&[(8.0, 1.5), (8.0, 14.5)]);
            line(&[(1.5, 8.0), (14.5, 8.0)]);
            for (x, y) in [(0.0, -1.0), (0.0, 1.0), (-1.0, 0.0), (1.0, 0.0)] {
                let tip = |a: f32, b: f32| (8.0 + x * a + y * b, 8.0 + y * a + x * b);
                line(&[tip(4.4, -2.1), tip(6.5, 0.0), tip(4.4, 2.1)]);
            }
        }
        "Mesh" => {
            line(&[(2.0, 12.5), (8.0, 2.5), (14.0, 12.5), (2.0, 12.5)]);
            line(&[(5.0, 7.5), (11.0, 7.5), (8.0, 12.5), (5.0, 7.5)]);
        }
        "Select" => line(&[(4.0, 2.0), (4.0, 13.0), (7.0, 10.2), (9.0, 14.5), (10.8, 13.6), (8.9, 9.4), (12.8, 9.0), (4.0, 2.0)]),
        "Rectangle" => line(&[(2.0, 3.8), (14.0, 3.8), (14.0, 12.2), (2.0, 12.2), (2.0, 3.8)]),
        "Circle" => oval(8.0, 8.0, 6.0, 6.0),
        "Polygon" => line(&[(8.0, 1.6), (13.6, 4.8), (13.6, 11.2), (8.0, 14.4), (2.4, 11.2), (2.4, 4.8), (8.0, 1.6)]),
        "Slot" => {
            bow(5.0, 8.0, 3.6, 90.0, 270.0);
            bow(11.0, 8.0, 3.6, -90.0, 90.0);
            line(&[(5.0, 4.4), (11.0, 4.4)]);
            line(&[(5.0, 11.6), (11.0, 11.6)]);
        }
        "Lines" => {
            line(&[(2.0, 13.0), (5.0, 3.5), (9.0, 9.0), (14.0, 3.0)]);
            for (x, y) in [(2.0, 13.0), (5.0, 3.5), (9.0, 9.0), (14.0, 3.0)] {
                p.circle_filled(at(x, y), 1.7 * k, c);
            }
        }
        _ => {}
    }
}
