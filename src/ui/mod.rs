//! The user interface.

pub mod app;
pub mod dialogs;
pub mod gpu;
pub mod motion;
pub mod panels;
mod search;
#[cfg(not(target_arch = "wasm32"))]
pub mod recovery;
pub mod theme;
pub mod viewport;
#[cfg(target_arch = "wasm32")]
pub mod web;

use app::{App, Next, Page, Tool};
use eframe::egui::{self, Frame, Key, KeyboardShortcut, Margin, Modifiers, Panel, ViewportCommand};

pub struct Gui {
    pub app: App,
    title: String,
    dark: Option<Option<bool>>,
    /// Counts presses of the pointer, to tell one drag from the next.
    presses: u64,
    /// How many features there were, to notice a new one.
    features: usize,
}

impl Gui {
    pub fn new(cc: &eframe::CreationContext, mut app: App) -> Gui {
        let ctx = &cc.egui_ctx;
        ctx.set_fonts(hexa_ui::fonts());
        hexa_ui::install(ctx, &hexa_ui::CAD);
        hexa_ui::motion(ctx, app.animated());
        app.renderer = cc.wgpu_render_state.as_ref().map(crate::view::Renderer::new);
        Gui { app, title: String::new(), dark: None, presses: 0, features: 0 }
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let app = &mut self.app;
        app.now = ctx.input(|i| i.time);
        let on = app.animated();
        if (ctx.global_style().animation_time > 0.0) != on {
            hexa_ui::motion(&ctx, on);
        }
        if self.dark != Some(app.settings.dark) {
            self.dark = Some(app.settings.dark);
            ctx.set_theme(match app.settings.dark {
                None => egui::ThemePreference::System,
                Some(true) => egui::ThemePreference::Dark,
                Some(false) => egui::ThemePreference::Light,
            });
        }
        if ctx.input(|i| i.viewport().close_requested()) && !app.quit {
            app.commit(None);
            if app.dirty() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                app.guard(Next::Quit);
            } else {
                app.quit = true;
            }
        }
        #[cfg(target_arch = "wasm32")]
        web::update(app, &ctx);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(f) = ctx.input(|i| i.raw.dropped_files.first().cloned()) {
            app.arrive(f.path(), true);
        }
        if let Some((_, end)) = &app.toast {
            let left = (*end - app.now) as f32;
            if left < 0.0 { app.toast = None } else { ctx.request_repaint_after_secs(left + 0.05) }
        }
        app.autosave();
        if app.dirty() && app.recovery.is_some() {
            ctx.request_repaint_after_secs(10.0);
        }
        if app.dialog == dialogs::Dialog::None && !egui::Popup::is_any_open(&ctx) {
            keys(app, &ctx);
        }

        let p = theme::get(&ctx);
        let bar = |x: i8, y: i8| Frame::new().inner_margin(Margin::symmetric(x, y)).fill(p.panel);
        hexa_ui::follow_touch(&ctx);
        hexa_ui::strip(ui, &hexa_ui::CAD);
        app.narrow = hexa_ui::narrow(&ctx);
        let before = std::mem::replace(&mut self.features, app.doc.features.len());
        if app.narrow {
            // A phone: the model stays in sight, and one list or the properties cover its lower part.
            let n = app.doc.features.len();
            if n == before + 1 && app.sketch.is_none() {
                app.page = Page::Properties;
            }
            Panel::top("menu").frame(bar(6, 2)).show(ui, |ui| hexa_ui::swipe(ui, "menu", |ui| panels::menu(app, ui)));
            Panel::bottom("pages").frame(bar(4, 0)).show(ui, |ui| hexa_ui::pages(ui, &mut app.page, &[(Page::Model, "Model"), (Page::Features, "Features"), (Page::Properties, "Properties")]));
            Panel::bottom("tools").frame(bar(6, 4)).show(ui, |ui| hexa_ui::swipe(ui, "tools", |ui| panels::toolbar(app, ui)));
            let half = ctx.content_rect().height() * 0.4;
            match app.page {
                Page::Model => {
                    Panel::bottom("status").frame(bar(8, 0)).exact_size(28.0).show(ui, |ui| panels::status(app, ui));
                }
                Page::Features => {
                    Panel::bottom("sheet").frame(bar(12, 8)).exact_size(half).resizable(false).show(ui, |ui| panels::model(app, ui));
                }
                Page::Properties => {
                    Panel::bottom("sheet").frame(bar(12, 8)).exact_size(half).resizable(false).show(ui, |ui| panels::properties(app, ui));
                }
            }
            egui::CentralPanel::no_frame().show(ui, |ui| viewport::show(app, ui));
        } else {
            Panel::top("menu").frame(bar(6, 2)).show(ui, |ui| panels::menu(app, ui));
            Panel::top("tools").frame(bar(6, 4)).show(ui, |ui| panels::toolbar(app, ui));
            Panel::bottom("status").frame(bar(8, 0)).exact_size(28.0).show(ui, |ui| panels::status(app, ui));
            Panel::left("model").frame(bar(8, 8)).default_size(230.0).size_range(170.0..=420.0).show(ui, |ui| panels::model(app, ui));
            Panel::right("properties").frame(bar(10, 8)).default_size(270.0).size_range(230.0..=420.0).show(ui, |ui| panels::properties(app, ui));
            egui::CentralPanel::no_frame().show(ui, |ui| viewport::show(app, ui));
        }
        dialogs::show(app, &ctx);
        #[cfg(target_arch = "wasm32")]
        web::can_go_back(app.dialog != dialogs::Dialog::None || app.sketch.is_some() || (app.narrow && app.page != Page::Model) || egui::Popup::is_any_open(&ctx));

        if ctx.input(|i| i.pointer.any_pressed()) {
            self.presses += 1;
        }
        let held = ctx.input(|i| i.pointer.any_down() || i.pointer.any_released());
        let key = match ctx.memory(|m| m.focused()) {
            Some(f) if ctx.text_edit_focused() => Some(f.value()),
            _ if held => Some(self.presses),
            _ => None,
        };
        app.commit(key);
        if app.waiting() {
            ctx.request_repaint_after_secs(0.1);
        }
        app.store_settings();
        #[cfg(target_arch = "wasm32")]
        if let Some(kinds) = app.pick.take() {
            web::pick(&ctx, kinds);
        }
        let t = app.title();
        if t != self.title {
            #[cfg(target_arch = "wasm32")]
            web::state(&t, app.dirty());
            ctx.send_viewport_cmd(ViewportCommand::Title(t.clone()));
            self.title = t;
        }
        if app.quit {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}

impl eframe::App for Gui {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }
}

/// Runs shortcuts. Those without Ctrl only work while nothing is typed.
fn keys(app: &mut App, ctx: &egui::Context) {
    let hit = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k)));
    let (ctrl, shift) = (Modifiers::COMMAND, Modifiers::COMMAND | Modifiers::SHIFT);
    if hit(shift, Key::S) {
        app.save(true);
    }
    if hit(ctrl, Key::S) {
        app.save(false);
    }
    if hit(ctrl, Key::O) {
        app.guard(Next::Open(None));
    }
    if hit(ctrl, Key::N) {
        app.guard(Next::New);
    }
    if hit(ctrl, Key::E) {
        app.export("stl");
    }
    if hit(ctrl, Key::K) {
        app.dialog = dialogs::Dialog::Search;
    }
    if hit(Modifiers::NONE, Key::F1) {
        app.dialog = dialogs::Dialog::Help;
    }
    if ctx.text_edit_focused() {
        return;
    }
    if hit(shift, Key::Z) || hit(ctrl, Key::Y) {
        app.undo(false);
    }
    if hit(ctrl, Key::Z) {
        app.undo(true);
    }
    if hit(ctrl, Key::D) {
        app.duplicate();
    }
    let hit = |k| hit(Modifiers::NONE, k);
    if hit(Key::Delete) || hit(Key::Backspace) {
        app.delete();
    }
    if hit(Key::F) {
        app.fit = true;
    }
    for (k, i) in [(Key::Num0, 0), (Key::Num1, 1), (Key::Num2, 2), (Key::Num3, 3)] {
        if hit(k) {
            let (_, yaw, pitch) = panels::VIEWS[i];
            app.look(yaw, pitch);
        }
    }
    if hit(Key::Enter) && app.sketch.as_ref().is_some_and(|s| s.tool == Tool::Path) {
        viewport::close_path(app);
    }
    if app.narrow && app.page != Page::Model && hit(Key::Escape) {
        app.page = Page::Model;
    } else if hit(Key::Escape) {
        match &mut app.sketch {
            Some(s) if !s.pts.is_empty() => s.pts.clear(),
            Some(s) if s.tool != Tool::Select => s.tool = Tool::Select,
            Some(s) if s.shape.is_some() => s.shape = None,
            Some(_) => app.end_sketch(),
            None => app.deselect(),
        }
    }
    if app.sketch.is_none() {
        if hit(Key::H) {
            app.add_hole();
        }
        if hit(Key::R) {
            app.add_soft(true);
        }
        if hit(Key::C) {
            app.add_soft(false);
        }
        if hit(Key::S)
            && let Some((f, _)) = app.flat_face()
        {
            app.add_sketch(crate::model::Plane::Face(f), false);
        }
    }
}
