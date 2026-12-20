// Copyright (c) 2026 Kaleb Schuster, MIT License
//! All the notes, each in its own window, plus the Theme and font windows.
//!
//! The program's main window always shows the first open note; every other note gets a
//! window of its own. When the first note is deleted or closed, the main window takes over
//! the next one (moving to where that note was).

use std::collections::HashSet;
use std::sync::mpsc;

use egui::{Id, Ui, ViewportBuilder, ViewportCommand, ViewportId};

use crate::fonts::Fonts;
use crate::note::{self, Action, NoteUi};
use crate::store::{self, Note, Saver, ThemeChoice};
use crate::system::{self, Request};

pub struct Entry {
    pub note: Note,
    pub ui: NoteUi,
}

struct FontWindow {
    note: String,
    search: String,
    pick: Option<String>,
}

pub struct LeafApp {
    pub notes: Vec<Entry>,
    /// Closed by the system this session; they come back next time Leaf opens.
    hidden: HashSet<String>,
    /// The note the main window shows.
    root_note: Option<String>,
    saver: Saver,
    fonts: Fonts,
    theme: ThemeChoice,
    look: Option<(ThemeChoice, bool)>,
    theme_open: bool,
    /// Keeps Leaf in the shared Sedge look (webhookstudios/theme.json).
    follower: sedge_kit::shared::Follower,
    font_window: Option<FontWindow>,
    requests: mpsc::Receiver<Request>,
    autostart: bool,
    quitting: bool,
    pub test: Option<crate::test::Script>,
}

fn viewport_id(id: &str) -> ViewportId {
    ViewportId::from_hash_of(("leaf-note", id))
}

impl LeafApp {
    pub fn new(cc: &eframe::CreationContext<'_>, notes: Vec<Note>, saver: Saver, requests: mpsc::Receiver<Request>) -> Self {
        let fonts = Fonts::new(&cc.egui_ctx);
        let existed = ThemeChoice::exists();
        let mut theme = ThemeChoice::load();
        let follower = sedge_kit::shared::Follower::new("io.github.webhookstudios.Leaf", "Leaf", &mut theme.theme, &mut theme.scheme, &mut theme.accent, existed);
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let mut app = LeafApp {
            notes: notes.into_iter().map(|note| Entry { ui: NoteUi::new(&note), note }).collect(),
            hidden: HashSet::new(),
            root_note: None,
            saver,
            fonts,
            theme,
            look: None,
            theme_open: false,
            follower,
            font_window: None,
            requests,
            autostart: system::autostart::enabled(),
            quitting: false,
            test: crate::test::Script::from_env(),
        };
        if app.notes.is_empty() {
            app.new_note(None);
        }
        // The main window was opened at the first note's place already.
        app.root_note = app.notes.first().map(|e| e.note.id.clone());
        app
    }

    fn visible(&self) -> Vec<usize> {
        (0..self.notes.len()).filter(|i| !self.hidden.contains(&self.notes[*i].note.id)).collect()
    }

    pub fn save_soon(&self) {
        self.saver.queue(store::to_json(&self.notes.iter().map(|e| &e.note).collect::<Vec<_>>()));
    }

    pub fn save_now(&self) {
        self.saver.save_now(store::to_json(&self.notes.iter().map(|e| &e.note).collect::<Vec<_>>()));
    }

    pub fn new_note(&mut self, after: Option<usize>) -> usize {
        // A random paper (gray is left for people to pick), a little below the last note.
        let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0) as usize;
        let color = note::COLORS[n % 6].0;
        let from = after.or_else(|| self.visible().last().copied());
        let pos = from.and_then(|i| self.notes[i].note.pos).map(|p| [p[0] + 30, p[1] + 30]);
        let note = Note::new(color, pos);
        let mut ui = NoteUi::new(&note);
        ui.focus_text = true;
        self.notes.push(Entry { note, ui });
        self.save_soon();
        self.notes.len() - 1
    }

    fn apply_look(&mut self, ctx: &egui::Context) {
        let t = &mut self.theme;
        if self.follower.poll(ctx, &mut t.theme, &mut t.scheme, &mut t.accent) {
            t.save();
        }
        let system_dark = crate::desktop_dark().unwrap_or_else(|| ctx.system_theme().map(|t| t == egui::Theme::Dark).unwrap_or(false));
        let look = (self.theme.clone(), system_dark);
        if self.look.as_ref() != Some(&look) {
            let p = sedge_kit::Palette::resolve(&self.theme.theme, &self.theme.scheme, &self.theme.accent, system_dark);
            sedge_kit::apply(ctx, &p);
            crisp_text(ctx);
            self.look = Some(look);
        }
    }

    fn handle_requests(&mut self, ctx: &egui::Context) {
        while let Ok(req) = self.requests.try_recv() {
            match req {
                Request::New => {
                    self.new_note(None);
                }
                Request::Show => {
                    self.hidden.clear();
                    for e in &self.notes {
                        let vid = if Some(&e.note.id) == self.root_note.as_ref() { ViewportId::ROOT } else { viewport_id(&e.note.id) };
                        ctx.send_viewport_cmd_to(vid, ViewportCommand::Focus);
                    }
                }
            }
        }
    }

    pub fn frame(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.handle_requests(&ctx);
        self.apply_look(&ctx);
        self.fonts.update(&ctx);

        let visible = self.visible();
        let Some(&root) = visible.first() else {
            self.quit(&ctx);
            return;
        };
        let mut todo: Vec<(String, Action)> = Vec::new();

        // The main window: the first open note.
        {
            let e = &mut self.notes[root];
            if self.root_note.as_ref() != Some(&e.note.id) {
                note::place_window(&ctx, &e.note, &mut e.ui);
                e.ui.focus_text = true;
                self.root_note = Some(e.note.id.clone());
            }
            let mut env = note::Env { fonts: &mut self.fonts, autostart: self.autostart, theme_ok: true };
            let mut actions = Vec::new();
            note::show(ui, &mut e.note, &mut e.ui, &mut env, &mut actions);
            todo.extend(actions.into_iter().map(|a| (e.note.id.clone(), a)));
        }
        if ctx.input(|i| i.viewport().close_requested()) && visible.len() > 1 && !self.quitting {
            // Only this note closes; the main window moves on to the next one.
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        }

        // Every other note in a window of its own.
        for &i in &visible[1..] {
            let e = &mut self.notes[i];
            let builder = note::builder(&e.note);
            let fonts = &mut self.fonts;
            let autostart = self.autostart;
            let actions = ctx.show_viewport_immediate(viewport_id(&e.note.id), builder_once(&ctx, &e.note, builder), |ui, _| {
                let mut env = note::Env { fonts, autostart, theme_ok: true };
                let mut actions = Vec::new();
                note::show(ui, &mut e.note, &mut e.ui, &mut env, &mut actions);
                actions
            });
            todo.extend(actions.into_iter().map(|a| (e.note.id.clone(), a)));
        }

        self.theme_window(&ctx);
        self.font_window(&ctx);

        if let Some(mut t) = self.test.take() {
            t.tick(&ctx, self);
            self.test = Some(t);
        }

        if self.quitting {
            return;
        }
        for (id, action) in todo {
            self.act(&ctx, &id, action);
        }
    }

    fn act(&mut self, ctx: &egui::Context, id: &str, action: Action) {
        let Some(i) = self.notes.iter().position(|e| e.note.id == id) else { return };
        match action {
            Action::New => {
                self.new_note(Some(i));
            }
            Action::Changed => self.save_soon(),
            Action::Delete => {
                self.notes.remove(i);
                self.save_now();
                if self.notes.is_empty() {
                    self.quit(ctx);
                }
            }
            Action::Hide => {
                self.hidden.insert(id.to_string());
                if self.visible().is_empty() {
                    self.quit(ctx);
                }
            }
            Action::Theme => self.theme_open = true,
            Action::Font => {
                self.fonts.list(ctx);
                self.font_window = Some(FontWindow { note: id.to_string(), search: String::new(), pick: self.notes[i].note.font.clone() });
            }
            Action::Autostart(on) => {
                let _ = system::autostart::set(on);
                self.autostart = system::autostart::enabled();
            }
        }
    }

    pub fn quit(&mut self, ctx: &egui::Context) {
        self.quitting = true;
        self.save_now();
        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
    }

    fn theme_window(&mut self, ctx: &egui::Context) {
        if !self.theme_open {
            return;
        }
        let builder = ViewportBuilder::default().with_title("Theme").with_app_id("leaf").with_inner_size([300.0, 420.0]).with_resizable(false);
        let mut close = false;
        let mut changed = false;
        let theme = &mut self.theme;
        let follower = &mut self.follower;
        ctx.show_viewport_immediate(ViewportId::from_hash_of("leaf-theme"), builder, |ui, _| {
            close = ui.ctx().input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape));
            let p = sedge_kit::palette(ui.ctx());
            egui::CentralPanel::default().frame(egui::Frame::new().fill(p.window_bg).inner_margin(14)).show(ui, |ui| {
                ui.label(egui::RichText::new("Colors for Leaf's menus and windows. Notes keep their own colors.").small().color(p.muted));
                ui.add_space(6.0);
                changed = sedge_kit::shared::picker(ui, follower, &mut theme.theme, &mut theme.scheme, &mut theme.accent).changed;
            });
        });
        if changed {
            self.theme.save();
        }
        if close {
            self.theme_open = false;
        }
    }

    fn font_window(&mut self, ctx: &egui::Context) {
        let Some(fw) = &mut self.font_window else { return };
        let families = self.fonts.families();
        let preview = fw.pick.as_deref().map(|f| self.fonts.faces(ctx, Some(f)).regular).unwrap_or_else(|| crate::fonts::default_faces().regular);
        let builder = ViewportBuilder::default().with_title("Choose a font").with_app_id("leaf").with_inner_size([360.0, 480.0]).with_min_inner_size([300.0, 360.0]);
        let mut done: Option<Option<Option<String>>> = None; // Some(None) = cancel, Some(Some(x)) = choose x
        ctx.show_viewport_immediate(ViewportId::from_hash_of("leaf-font"), builder, |ui, _| {
            let ctx = ui.ctx().clone();
            if ctx.input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape)) {
                done = Some(None);
            }
            let p = sedge_kit::palette(&ctx);
            egui::CentralPanel::default().frame(egui::Frame::new().fill(p.window_bg).inner_margin(14)).show(ui, |ui| {
                egui::Panel::bottom("leaf-font-buttons").frame(egui::Frame::NONE).show(ui, |ui| {
                    ui.add_space(8.0);
                    egui::Frame::new().fill(p.card_bg).corner_radius(10).inner_margin(10).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(egui::RichText::new("The quick brown fox jumps over the lazy dog").family(preview.clone()).size(18.0));
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("Default font").on_hover_text("Your computer's own font").clicked() {
                            fw.pick = None;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if sedge_kit::suggested_button(ui, "Choose").clicked() {
                                done = Some(Some(fw.pick.clone()));
                            }
                            if ui.button("Cancel").clicked() {
                                done = Some(None);
                            }
                        });
                    });
                });
                ui.add(egui::TextEdit::singleline(&mut fw.search).hint_text("Search fonts").desired_width(f32::INFINITY));
                ui.add_space(6.0);
                match &families {
                    None => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("Finding your fonts…");
                        });
                    }
                    Some(all) => {
                        let q = fw.search.to_lowercase();
                        let shown: Vec<&String> = all.iter().filter(|f| q.is_empty() || f.to_lowercase().contains(&q)).collect();
                        let row_h = 26.0;
                        egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, row_h, shown.len(), |ui, range| {
                            for f in &shown[range] {
                                let on = fw.pick.as_deref() == Some(f.as_str());
                                let b = egui::Button::selectable(on, f.as_str()).min_size(egui::vec2(ui.available_width(), row_h - 2.0)).right_text("");
                                if ui.add(b).clicked() {
                                    fw.pick = Some((*f).clone());
                                }
                            }
                        });
                    }
                }
            });
        });
        if let Some(result) = done {
            let fw = self.font_window.take().unwrap();
            if let Some(font) = result {
                if let Some(e) = self.notes.iter_mut().find(|e| e.note.id == fw.note) {
                    e.note.font = font;
                    self.save_soon();
                }
            }
        }
    }

    pub fn shown(&self) -> Vec<usize> {
        self.visible()
    }

    pub fn theme_is_open(&self) -> bool {
        self.theme_open
    }

    pub fn font_is_open(&self) -> bool {
        self.font_window.is_some()
    }

    pub fn open_theme(&mut self) {
        self.theme_open = true;
    }

    pub fn open_font_window(&mut self, ctx: &egui::Context, i: usize) {
        let id = self.notes[i].note.id.clone();
        self.act(ctx, &id, Action::Font);
    }

    pub fn root_id(&self, i: usize) -> ViewportId {
        if Some(&self.notes[i].note.id) == self.root_note.as_ref() { ViewportId::ROOT } else { viewport_id(&self.notes[i].note.id) }
    }
}

/// egui turns any change in a window's builder into commands for that window. A note's
/// window is told what to do directly instead, so it is given the builder it opened with.
fn builder_once(ctx: &egui::Context, note: &Note, fresh: ViewportBuilder) -> ViewportBuilder {
    let id = Id::unique(("leaf-builder", &note.id));
    if let Some(b) = ctx.data(|d| d.get_temp::<ViewportBuilder>(id)) {
        return b;
    }
    ctx.data_mut(|d| d.insert_temp(id, fresh.clone()));
    fresh
}

/// For the main window, which opens before any note is drawn.
pub fn root_builder(first: Option<&Note>) -> ViewportBuilder {
    match first {
        Some(n) => note::builder(n),
        None => note::builder(&Note::new(store::DEFAULT_COLOR, None)),
    }
}

/// Text drawn the way dark-on-light text wants, whatever the theme: notes are always dark
/// text on light paper. egui's dark-mode setting thickens glyphs (good for light text on dark,
/// heavy and smudgy for dark text), and placing glyphs at fractions of a pixel softens them.
/// LEAF_TEXT=<transfer>,<binning>,<hint> picks other settings when comparing.
fn crisp_text(ctx: &egui::Context) {
    use egui::epaint::FontColorTransferFunction as Tf;
    let mut style = (*ctx.global_style()).clone();
    let o = &mut style.visuals.text_options;
    o.color_transfer_function = Tf::Off;
    o.subpixel_binning = false;
    o.font_hinting = true;
    if let Ok(v) = std::env::var("LEAF_TEXT") {
        let p: Vec<&str> = v.split(',').collect();
        o.color_transfer_function = match p.first().copied() {
            Some("dark") => Tf::TwoCoverageMinusCoverageSq,
            Some(g) if g.starts_with('g') => Tf::Gamma(g[1..].parse().unwrap_or(1.0)),
            _ => Tf::Off,
        };
        o.subpixel_binning = p.get(1) == Some(&"bin");
        o.font_hinting = p.get(2) != Some(&"nohint");
    }
    ctx.set_global_style(style);
}
