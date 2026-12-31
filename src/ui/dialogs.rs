//! Questions, messages and help.

use super::app::{App, Next};
#[cfg(not(target_arch = "wasm32"))]
use super::recovery::Recovery;
use super::theme;
use crate::expr::Num;
#[cfg(target_arch = "wasm32")]
use super::web::Recovery;
use eframe::egui::{self, Id, Key, Modal, RichText, Ui};
use hexa_ui::{CAD, primary};
use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Dialog {
    #[default]
    None,
    Message(String),
    Unsaved(Next),
    Recover(Vec<PathBuf>),
    Help,
    /// Every command, by its name.
    Search,
    Text(Writing),
}

/// What the text dialog holds.
#[derive(Clone, Debug, PartialEq)]
pub struct Writing {
    pub text: String,
    pub high: Num,
    pub bold: bool,
    pub cut: bool,
    pub depth: Num,
    /// In the middle of the chosen face, or where it was clicked.
    pub middle: bool,
    pub error: String,
}
impl Default for Writing {
    fn default() -> Self {
        Writing { text: String::new(), high: 10.0.into(), bold: true, cut: false, depth: 2.0.into(), middle: true, error: String::new() }
    }
}

const HELP: &[(&str, &str)] = &[
    ("Turn the view", "Drag with the right button, or on empty space"),
    ("Move the view", "Drag with the middle button, or Shift and drag"),
    ("Zoom", "Mouse wheel"),
    ("On a touch screen", "One finger turns, two move and zoom"),
    ("Show everything", "F"),
    ("Slanted, front, right, top view", "0, 1, 2, 3"),
    ("Select more", "Shift and click"),
    ("Hole in the chosen face", "H"),
    ("Sketch on the chosen face", "S"),
    ("Fillet, chamfer on chosen edges", "R, C"),
    ("Edit a sketch", "Double-click it in the list"),
    ("Finish a line sketch", "Enter, or click the first corner"),
    ("Draw without the grid", "Hold Alt"),
    ("Search all commands", "Ctrl+K"),
    ("Undo, redo", "Ctrl+Z, Ctrl+Y"),
    ("Duplicate, delete", "Ctrl+D, Delete"),
    ("New, open, save, save as", "Ctrl+N, Ctrl+O, Ctrl+S, Ctrl+Shift+S"),
    ("Export STL", "Ctrl+E"),
];

pub fn show(app: &mut App, ctx: &egui::Context) {
    let d = app.dialog.clone();
    if d == Dialog::None {
        return;
    }
    let r = Modal::new(Id::unique("dialog")).frame(egui::Frame::popup(&ctx.global_style()).inner_margin(16)).show(ctx, |ui| {
        ui.set_max_width(hexa_ui::fit(ui.ctx(), 460.0));
        match &d {
            Dialog::Message(t) => {
                ui.label(t);
                ui.add_space(10.0);
                if primary(ui, &CAD, "OK").clicked() || ui.input(|i| i.key_pressed(Key::Enter)) {
                    app.dialog = Dialog::None;
                }
            }
            Dialog::Unsaved(next) => {
                ui.heading("Save your changes?");
                ui.label(format!("{} has changes that are not saved.", app.name()));
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if primary(ui, &CAD, "Save").clicked() {
                        app.dialog = Dialog::None;
                        if app.save(false) {
                            app.go(next.clone());
                        }
                    }
                    if ui.button("Don't save").clicked() {
                        app.go(next.clone());
                    }
                    if ui.button("Cancel").clicked() {
                        app.dialog = Dialog::None;
                    }
                });
            }
            Dialog::Recover(files) => recover(app, ui, files),
            Dialog::Text(w) => text(app, ui, w),
            Dialog::Search => {
                super::search::show(app, ui);
            }
            Dialog::Help => {
                ui.heading("Mouse and keys");
                ui.add_space(4.0);
                let narrow = hexa_ui::narrow(ui.ctx());
                egui::ScrollArea::vertical().max_height(ui.ctx().content_rect().height() * 0.6).show(ui, |ui| {
                    egui::Grid::new("help").num_columns(if narrow { 1 } else { 2 }).spacing([24.0, 6.0]).show(ui, |ui| {
                        for (what, how) in HELP {
                            ui.label(*what);
                            if narrow {
                                ui.end_row();
                            }
                            ui.label(RichText::new(theme::keys(how)).weak());
                            ui.end_row();
                        }
                    });
                });
                ui.add_space(6.0);
                ui.label(RichText::new("Every size can be a calculation, such as width / 2 - 3, with the parameters on the left. Units: mm, cm, m, in.").weak());
                ui.label(RichText::new(format!("HexaCAD {}  ·  {}", env!("CARGO_PKG_VERSION"), app.graphics)).weak().small());
                ui.add_space(8.0);
                if primary(ui, &CAD, "Close").clicked() {
                    app.dialog = Dialog::None;
                }
            }
            Dialog::None => {}
        }
    });
    if app.dialog != Dialog::Search {
        super::search::forget(ctx);
    }
    // Left work must be kept or thrown away on purpose.
    if r.should_close() && std::mem::discriminant(&app.dialog) == std::mem::discriminant(&d) && !matches!(d, Dialog::Recover(_)) {
        app.dialog = Dialog::None;
        super::search::forget(ctx);
    }
}

fn text(app: &mut App, ui: &mut Ui, w: &Writing) {
    let mut w = w.clone();
    ui.heading("Text");
    let r = ui.add(egui::TextEdit::multiline(&mut w.text).id_salt("writing").desired_rows(2).desired_width(f32::INFINITY).hint_text("What it should say"));
    r.ctx.accesskit_node_builder(r.id, |a| a.set_label("Writing"));
    if ui.memory(|m| m.focused().is_none()) && w == Writing::default() {
        r.request_focus();
    }
    let values = app.builder.values.clone();
    super::panels::num(ui, &values, "Capitals (mm)", &mut w.high);
    ui.checkbox(&mut w.bold, "Bold");
    let sketch = app.sketch.is_some();
    let face = app.flat_face().is_some() && !sketch;
    if !sketch {
        super::panels::num(ui, &values, "Depth", &mut w.depth);
    }
    if face {
        ui.horizontal(|ui| {
            ui.radio_value(&mut w.cut, false, "Raised");
            ui.radio_value(&mut w.cut, true, "Cut in");
        });
        ui.checkbox(&mut w.middle, "In the middle of the face").on_hover_text("Off: where the face was clicked");
    }
    let t = match (sketch, face) {
        (true, _) => "It is added to this sketch. If there are shapes already, the letters become holes in them.",
        (_, true) => "It is put on the chosen face.",
        _ => "It becomes a new body. To write on something, choose a flat face first.",
    };
    ui.label(RichText::new(t).weak());
    if !w.error.is_empty() {
        ui.colored_label(ui.visuals().error_fg_color, &w.error);
    }
    ui.add_space(8.0);
    let mut done = false;
    ui.horizontal(|ui| {
        if primary(ui, &CAD, "Add text").clicked() {
            match app.letter(&w) {
                Ok(()) => done = true,
                Err(e) => w.error = format!("{e}."),
            }
        }
        done |= ui.button("Cancel").clicked();
    });
    app.dialog = if done { Dialog::None } else { Dialog::Text(w) };
}

fn recover(app: &mut App, ui: &mut Ui, files: &[PathBuf]) {
    ui.heading("Recover unsaved work?");
    ui.label("HexaCAD did not close normally. This work was not saved:");
    ui.add_space(6.0);
    let mut left = files.to_vec();
    let mut open = None;
    for f in files {
        ui.horizontal(|ui| {
            ui.label(Recovery::time(f).unwrap_or_else(|| "Unknown time".into()));
            // One document fits into a window, so the others stay for the next start.
            if primary(ui, &CAD, "Open").clicked() {
                open = Some(f.clone());
            }
            if ui.button("Delete").clicked() {
                Recovery::discard(f);
                left.retain(|x| x != f);
            }
        });
    }
    ui.add_space(8.0);
    let later = ui.button("Later").clicked();
    if let Some(f) = open {
        app.dialog = Dialog::None;
        app.recover(&f);
    } else if later || left.is_empty() {
        app.dialog = Dialog::None;
    } else {
        app.dialog = Dialog::Recover(left);
    }
}
