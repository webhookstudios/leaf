// Copyright (c) 2026 Kaleb Schuster, MIT License
//! Test mode, for checking Leaf without a person at the keyboard:
//!
//!   LEAF_TEST="type:Hello;select:0-5;bold;shot:bold;quit" LEAF_SHOT_DIR=<dir> leaf
//!
//! Steps act on the first open note (`note:N` picks another), one step every 0.4 s:
//! type:<text>, select:A-B, bold, underline, bigger, smaller, roll, pin, color:<name>,
//! font:<family>, size:<n>, title:<text>, new, delete, theme, fontwin, move:X,Y, wait:<ms>,
//! shot:<name> (a picture of the main window), xshot:<name> (every Leaf window, through X11),
//! dump (notes as JSON to stdout), quit.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::ViewportCommand;

use crate::app::LeafApp;
use crate::text;

type Slot = Arc<Mutex<Vec<(String, Arc<egui::ColorImage>)>>>;

pub struct Script {
    steps: Vec<String>,
    at: usize,
    next: Instant,
    note: usize,
    dir: std::path::PathBuf,
    shots: Slot,
    waiting_shots: usize,
}

impl Script {
    pub fn from_env() -> Option<Self> {
        let s = std::env::var("LEAF_TEST").ok()?;
        Some(Script {
            steps: s.split(';').map(|x| x.to_string()).filter(|x| !x.is_empty()).collect(),
            at: 0,
            next: Instant::now() + Duration::from_millis(1200),
            note: 0,
            dir: std::env::var_os("LEAF_SHOT_DIR").map(Into::into).unwrap_or_else(std::env::temp_dir),
            shots: Default::default(),
            waiting_shots: 0,
        })
    }

    pub fn tick(&mut self, ctx: &egui::Context, app: &mut LeafApp) {
        ctx.request_repaint_after(Duration::from_millis(100));
        {
            let mut got = self.shots.lock().unwrap();
            for (name, img) in got.drain(..) {
                let raw: Vec<u8> = img.pixels().iter().flat_map(|c| c.to_array()).collect();
                let path = self.dir.join(format!("{name}.png"));
                let _ = image::save_buffer(&path, &raw, img.width() as u32, img.height() as u32, image::ColorType::Rgba8);
                eprintln!("leaf-test: saved {}", path.display());
                self.waiting_shots -= 1;
            }
        }
        if self.waiting_shots > 0 && Instant::now() > self.next + Duration::from_secs(4) {
            eprintln!("leaf-test: {} picture(s) never came", self.waiting_shots);
            self.waiting_shots = 0;
        }
        if self.waiting_shots > 0 || Instant::now() < self.next || self.at >= self.steps.len() {
            return;
        }
        let step = self.steps[self.at].clone();
        self.at += 1;
        self.next = Instant::now() + Duration::from_millis(400);
        eprintln!("leaf-test: {step}");
        let (cmd, arg) = step.split_once(':').unwrap_or((step.as_str(), ""));
        let n = self.note.min(app.notes.len().saturating_sub(1));
        let len = app.notes.get(n).map(|e| e.note.text.chars().count()).unwrap_or(0);
        let sel = |app: &LeafApp| -> (usize, usize) {
            let _ = app;
            SEL.with(|s| s.get())
        };
        match cmd {
            "note" => self.note = arg.parse().unwrap_or(0),
            "wait" => self.next = Instant::now() + Duration::from_millis(arg.parse().unwrap_or(500)),
            "type" => {
                let e = &mut app.notes[n];
                e.note.text.push_str(&arg.replace("\\n", "\n"));
            }
            "focus" => ctx.send_viewport_cmd_to(app.root_id(n), ViewportCommand::Focus),
            "select" => {
                let (a, b) = arg.split_once('-').map(|(a, b)| (a.parse().unwrap_or(0), b.parse().unwrap_or(0))).unwrap_or((0, 0));
                SEL.with(|s| s.set((a, b)));
                let e = &mut app.notes[n];
                crate::note::select(ctx, &e.note, &mut e.ui, a, b);
            }
            "bold" | "underline" => {
                let (a, b) = sel(app);
                text::toggle(&mut app.notes[n].note.tags, if cmd == "bold" { text::BOLD } else { text::UNDERLINE }, a, b, len);
            }
            "bigger" | "smaller" => {
                let (a, b) = sel(app);
                text::step_scale(&mut app.notes[n].note.tags, a, b, if cmd == "bigger" { 1 } else { -1 }, len);
            }
            "roll" => app.notes[n].note.rolled = !app.notes[n].note.rolled,
            "pin" => app.notes[n].note.pinned = !app.notes[n].note.pinned,
            "color" => app.notes[n].note.color = arg.into(),
            "font" => app.notes[n].note.font = (!arg.is_empty()).then(|| arg.to_string()),
            "size" => app.notes[n].note.font_size = arg.parse().unwrap_or(13),
            "title" => app.notes[n].note.title = arg.into(),
            "new" => {
                app.new_note(None);
            }
            "delete" => {
                app.notes.remove(n);
            }
            "move" => {
                if let Some((x, y)) = arg.split_once(',') {
                    let p = egui::pos2(x.parse().unwrap_or(0.0), y.parse().unwrap_or(0.0));
                    ctx.send_viewport_cmd_to(app.root_id(n), ViewportCommand::OuterPosition(p));
                }
            }
            "theme" => app.open_theme(),
            "fontwin" => app.open_font_window(ctx, n),
            "shot" => {
                let mut ids: Vec<(String, egui::ViewportId)> = app.shown().into_iter().map(|i| (format!("{arg}-note{i}"), app.root_id(i))).collect();
                if app.theme_is_open() {
                    ids.push((format!("{arg}-theme"), egui::ViewportId::from_hash_of("leaf-theme")));
                }
                if app.font_is_open() {
                    ids.push((format!("{arg}-font"), egui::ViewportId::from_hash_of("leaf-font")));
                }
                for (name, id) in ids {
                    eprintln!("leaf-test: picture of {id:?} as {name}");
                    let slot = self.shots.clone();
                    self.waiting_shots += 1;
                    ctx.send_viewport_cmd_to(id, ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                        slot.lock().unwrap().push((name.clone(), img));
                    })));
                }
            }
            "xshot" => xshot(&self.dir, arg),
            "dump" => println!("{}", crate::store::to_json(&app.notes.iter().map(|e| &e.note).collect::<Vec<_>>())),
            "quit" => app.quit(ctx),
            _ => eprintln!("leaf-test: unknown step {step}"),
        }
        app.save_soon();
    }
}

thread_local! {
    static SEL: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
}

/// Pictures of every window this Leaf has open, taken through X11 (Linux only).
#[cfg(target_os = "linux")]
fn xshot(dir: &std::path::Path, name: &str) {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, ImageFormat};
    let Ok((conn, screen)) = x11rb::connect(None) else { return };
    let root = conn.setup().roots[screen].root;
    let atom = |n: &[u8]| conn.intern_atom(false, n).ok().and_then(|c| c.reply().ok()).map(|a| a.atom).unwrap_or(0);
    let (pid_atom, name_atom, utf8) = (atom(b"_NET_WM_PID"), atom(b"_NET_WM_NAME"), atom(b"UTF8_STRING"));
    let me = std::process::id();
    let Some(tree) = conn.query_tree(root).ok().and_then(|c| c.reply().ok()) else { return };
    // Decorated windows sit one level down, inside the window manager's frame.
    let mut wins = Vec::new();
    for w in tree.children {
        wins.push(w);
        if let Some(t) = conn.query_tree(w).ok().and_then(|c| c.reply().ok()) {
            wins.extend(t.children);
        }
    }
    for w in wins {
        let pid = conn.get_property(false, w, pid_atom, AtomEnum::CARDINAL, 0, 1).ok().and_then(|c| c.reply().ok()).and_then(|p| p.value32().and_then(|mut v| v.next()));
        if pid != Some(me) {
            continue;
        }
        let Some(attrs) = conn.get_window_attributes(w).ok().and_then(|c| c.reply().ok()) else { continue };
        if attrs.map_state != x11rb::protocol::xproto::MapState::VIEWABLE {
            continue;
        }
        let title = conn.get_property(false, w, name_atom, utf8, 0, 64).ok().and_then(|c| c.reply().ok()).map(|p| String::from_utf8_lossy(&p.value).replace([' ', '/'], "_")).unwrap_or_default();
        let class = conn.get_property(false, w, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 64).ok().and_then(|c| c.reply().ok()).map(|p| String::from_utf8_lossy(&p.value).replace('\0', "|")).unwrap_or_default();
        eprintln!("leaf-test: window {title} class {class}");
        let Some(g) = conn.get_geometry(w).ok().and_then(|c| c.reply().ok()) else { continue };
        let Some(img) = conn.get_image(ImageFormat::Z_PIXMAP, w, 0, 0, g.width, g.height, !0).ok().and_then(|c| c.reply().ok()) else { continue };
        let rgba: Vec<u8> = img.data.chunks(4).flat_map(|p| [p[2], p[1], p[0], 255]).collect();
        let pos = conn.translate_coordinates(w, root, 0, 0).ok().and_then(|c| c.reply().ok()).map(|t| (t.dst_x, t.dst_y)).unwrap_or((0, 0));
        let path = dir.join(format!("{name}-{title}-at{}x{}.png", pos.0, pos.1));
        if image::save_buffer(&path, &rgba, g.width as u32, g.height as u32, image::ColorType::Rgba8).is_ok() {
            eprintln!("leaf-test: saved {}", path.display());
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn xshot(_dir: &std::path::Path, _name: &str) {}
