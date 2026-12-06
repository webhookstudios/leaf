// Copyright (c) 2026 Kaleb Schuster, MIT License
//! Leaf: sticky notes for your desktop, on Linux, Windows and Mac.

#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

mod app;
mod fonts;
mod note;
mod screen;
mod store;
mod system;
mod test;
mod text;

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

/// True when the notes run through X11 (on Linux), where Leaf may place its own windows.
pub static USING_X11: AtomicBool = AtomicBool::new(false);

/// The desktop's light or dark setting, where Leaf can read it itself (GNOME): 0 unknown,
/// 1 light, 2 dark.
static DESKTOP_DARK: AtomicU8 = AtomicU8::new(0);
static CTX: OnceLock<egui::Context> = OnceLock::new();

pub fn desktop_dark() -> Option<bool> {
    match DESKTOP_DARK.load(Ordering::Relaxed) {
        1 => Some(false),
        2 => Some(true),
        _ => None,
    }
}

#[cfg(target_os = "linux")]
fn watch_desktop_scheme() {
    fn read() -> u8 {
        let out = std::process::Command::new("gsettings").args(["get", "org.gnome.desktop.interface", "color-scheme"]).output();
        match out {
            Ok(o) if o.status.success() => {
                if String::from_utf8_lossy(&o.stdout).contains("prefer-dark") { 2 } else { 1 }
            }
            _ => 0,
        }
    }
    DESKTOP_DARK.store(read(), Ordering::Relaxed);
    if DESKTOP_DARK.load(Ordering::Relaxed) == 0 {
        return;
    }
    std::thread::spawn(|| {
        loop {
            std::thread::sleep(std::time::Duration::from_secs(3));
            let now = read();
            if DESKTOP_DARK.swap(now, Ordering::Relaxed) != now {
                if let Some(ctx) = CTX.get() {
                    ctx.request_repaint();
                }
            }
        }
    });
}

#[cfg(not(target_os = "linux"))]
fn watch_desktop_scheme() {}

struct Shell(app::LeafApp);

impl eframe::App for Shell {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.0.frame(ui);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.0.save_now();
    }
}

const HELP: &str = "Leaf: sticky notes for your desktop.

Usage: leaf [--new]

  -n, --new       make a new note (in the Leaf that's already open, if there is one)
  --version       show the version
  --self-check    check that Leaf's parts work, without opening a window
";

fn self_check() -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!("leaf-self-check-{}", std::process::id()));
    let file = dir.join("notes.json");
    let mut note = store::Note::new("blue", Some([10, 20]));
    note.text = "Héllo world".into();
    text::toggle(&mut note.tags, text::BOLD, 0, 5, 11);
    store::write_atomic(&file, store::to_json(&[&note]).as_bytes()).map_err(|e| format!("write: {e}"))?;
    let back = match store::load(&file) {
        store::Loaded::Notes(v) => v,
        store::Loaded::FirstRun => return Err("notes file missing after writing".into()),
    };
    let _ = std::fs::remove_dir_all(&dir);
    if back != vec![note] {
        return Err("notes changed on the way through the file".into());
    }
    let defs = fonts::Fonts::default();
    let _ = defs; // building the font set needs no window
    let _ = sedge_kit::font_definitions();
    Ok(())
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print!("{HELP}");
        return Ok(());
    }
    if args.iter().any(|a| a == "--version") {
        println!("Leaf {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if args.iter().any(|a| a == "--self-check") {
        match self_check() {
            Ok(()) => {
                println!("Leaf {}: self-check passed", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            Err(e) => {
                eprintln!("Leaf self-check failed: {e}");
                std::process::exit(1);
            }
        }
    }
    let make_new = args.iter().any(|a| a == "--new" || a == "-n");
    let req = if make_new { system::Request::New } else { system::Request::Show };

    let paths = store::Paths::get();
    store::bring_over_old_notes(paths);
    let listener = match system::claim(req) {
        system::Instance::Other => return Ok(()),
        system::Instance::First(l) => l,
    };
    let port = listener.local_addr().ok().map(|a| a.port());

    let notes = match store::load(&paths.notes_file()) {
        store::Loaded::FirstRun => {
            // A sticky note is only useful if it's there when you sit down, so Leaf starts at
            // login from the first run (switch it off in any note's menu).
            if std::env::var_os("LEAF_DATA_DIR").is_none() && !system::autostart::enabled() {
                let _ = system::autostart::set(true);
            }
            Vec::new()
        }
        store::Loaded::Notes(v) => v,
    };
    let had_notes = !notes.is_empty();
    let saver = store::Saver::start(paths.notes_file());

    // Logout, shutdown or Ctrl+C: save what's pending right away.
    {
        let saver = saver.clone();
        let _ = ctrlc::set_handler(move || {
            saver.flush();
            system::release(port);
            std::process::exit(0);
        });
    }

    watch_desktop_scheme();

    let viewport = app::root_builder(notes.first());
    let mut options = eframe::NativeOptions { viewport, ..Default::default() };

    // Wayland doesn't let programs place their own windows, and notes must come back where
    // they were left, so on Linux the notes go through X11 (XWayland) when it's there.
    #[cfg(target_os = "linux")]
    if std::env::var_os("DISPLAY").is_some() && std::env::var_os("LEAF_WAYLAND").is_none() {
        USING_X11.store(true, Ordering::Relaxed);
        options.event_loop_builder = Some(Box::new(|b| {
            use winit::platform::x11::EventLoopBuilderExtX11;
            b.with_x11();
        }));
    }
    #[cfg(not(target_os = "linux"))]
    let _ = &mut options;

    let result = eframe::run_native(
        "Leaf",
        options,
        Box::new(move |cc| {
            let _ = CTX.set(cc.egui_ctx.clone());
            let (tx, rx) = std::sync::mpsc::channel();
            let ctx = cc.egui_ctx.clone();
            system::serve(listener, tx, move || ctx.request_repaint());
            let mut leaf = app::LeafApp::new(cc, notes, saver, rx);
            if make_new && had_notes {
                leaf.new_note(None);
            }
            Ok(Box::new(Shell(leaf)))
        }),
    );
    system::release(port);
    result
}
