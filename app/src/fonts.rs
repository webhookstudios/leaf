// Copyright (c) 2026 Kaleb Schuster, MIT License
//! Fonts for the notes: the computer's own interface font by default (as in 1.x), or any
//! font installed on the computer. Public Sans stands in when neither can be found.
//!
//! The computer's fonts are listed in the background the first time they're needed, and a
//! font is only loaded into Leaf once a note uses it.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use egui::{FontData, FontFamily};

use crate::text::Faces;

pub fn default_faces() -> Faces {
    Faces { regular: FontFamily::Name("leaf-note".into()), bold: FontFamily::Name("leaf-note-bold".into()) }
}

fn faces_for(family: &str) -> Faces {
    Faces { regular: FontFamily::Name(format!("leaf:{family}").into()), bold: FontFamily::Name(format!("leaf:{family}:bold").into()) }
}

struct Loaded {
    regular: (Vec<u8>, u32),
    bold: Option<(Vec<u8>, u32)>,
}

#[derive(Default)]
struct Shared {
    db: Option<Arc<fontdb::Database>>,
    listing: bool,
    families: Vec<String>,
}

/// The computer's own interface font, which notes use unless one is picked (1.x did too).
fn system_family() -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        let out = std::process::Command::new("gsettings").args(["get", "org.gnome.desktop.interface", "font-name"]).output().ok()?;
        let name = String::from_utf8_lossy(&out.stdout).trim().trim_matches('\'').to_string();
        // "Ubuntu Sans 11" -> "Ubuntu Sans"
        let family = name.rsplit_once(' ').filter(|(_, size)| size.parse::<f32>().is_ok()).map(|(f, _)| f.to_string()).unwrap_or(name);
        (!family.is_empty()).then_some(family)
    }
    #[cfg(target_os = "windows")]
    {
        Some("Segoe UI".into())
    }
    #[cfg(target_os = "macos")]
    {
        Some("Helvetica Neue".into())
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        None
    }
}

#[derive(Default)]
pub struct Fonts {
    /// The system font notes use by default, once known to be there.
    system: Option<String>,
    shared: Arc<Mutex<Shared>>,
    loaded: BTreeMap<String, Loaded>,
    /// Families asked for before the list was ready.
    waiting: Vec<String>,
    /// Families that couldn't be found (the note shows the default font).
    missing: Vec<String>,
    dirty: bool,
}

impl Fonts {
    /// Starts listing the computer's fonts, if not done yet.
    pub fn list(&self, ctx: &egui::Context) {
        let mut s = self.shared.lock().unwrap();
        if s.db.is_some() || s.listing {
            return;
        }
        s.listing = true;
        let shared = self.shared.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut db = fontdb::Database::new();
            db.load_system_fonts();
            let mut families: Vec<String> = db
                .faces()
                .filter_map(|f| f.families.iter().find(|(_, l)| *l == fontdb::Language::English_UnitedStates).or(f.families.first()).map(|(n, _)| n.clone()))
                .filter(|n| !n.starts_with('.'))
                .collect();
            families.sort_by_key(|f| f.to_lowercase());
            families.dedup();
            let mut s = shared.lock().unwrap();
            s.db = Some(Arc::new(db));
            s.families = families;
            s.listing = false;
            ctx.request_repaint();
        });
    }

    /// The computer's font families, once listed.
    pub fn families(&self) -> Option<Vec<String>> {
        let s = self.shared.lock().unwrap();
        s.db.as_ref().map(|_| s.families.clone())
    }

    /// The faces a note with this font uses this frame. Unknown fonts are loaded (and shown on
    /// a later frame); until then, and if they can't be found, the default font is used.
    pub fn faces(&mut self, ctx: &egui::Context, family: Option<&str>) -> Faces {
        let system = self.system.clone();
        let Some(family) = family.or(system.as_deref()) else { return default_faces() };
        if self.loaded.contains_key(family) {
            return faces_for(family);
        }
        if !self.missing.iter().any(|m| m == family) && !self.waiting.iter().any(|w| w == family) {
            self.waiting.push(family.to_string());
            self.list(ctx);
        }
        default_faces()
    }

    /// Loads waiting fonts once the list is ready, and hands egui the new set of fonts.
    /// Call once per frame, before any note is drawn.
    pub fn update(&mut self, ctx: &egui::Context) {
        if !self.waiting.is_empty() {
            let db = self.shared.lock().unwrap().db.clone();
            if let Some(db) = db {
                for family in std::mem::take(&mut self.waiting) {
                    match load(&db, &family) {
                        Some(l) => {
                            self.loaded.insert(family, l);
                            self.dirty = true;
                        }
                        None => self.missing.push(family),
                    }
                }
            }
        }
        if self.dirty {
            self.dirty = false;
            ctx.set_fonts(self.definitions());
        }
    }

    /// Starts with Leaf's own font set, and looks for the system font in the background.
    pub fn new(ctx: &egui::Context) -> Self {
        let mut f = Fonts { system: system_family(), ..Default::default() };
        f.install(ctx);
        if let Some(sys) = f.system.clone() {
            f.waiting.push(sys);
            f.list(ctx);
        }
        f
    }

    pub fn install(&self, ctx: &egui::Context) {
        ctx.set_fonts(self.definitions());
    }

    fn definitions(&self) -> egui::FontDefinitions {
        let mut defs = sedge_kit::font_definitions();
        let fallback = defs.families[&FontFamily::Proportional].clone();
        let with_fallback = |first: &str| {
            let mut v = vec![first.to_string()];
            v.extend(fallback.iter().cloned());
            v
        };
        defs.font_data.insert("leaf-bold".into(), Arc::new(FontData::from_static(sedge_kit::PUBLIC_SANS_BOLD)));
        defs.families.insert(default_faces().regular, with_fallback("public-sans"));
        defs.families.insert(default_faces().bold, with_fallback("leaf-bold"));
        for (family, l) in &self.loaded {
            let reg = format!("leaf:{family}");
            let bold = format!("leaf:{family}:bold");
            let mut regular = FontData::from_owned(l.regular.0.clone());
            regular.index = l.regular.1;
            defs.font_data.insert(reg.clone(), Arc::new(regular.clone().tweak(sedge_kit::weight(400.0))));
            let bold_data = match &l.bold {
                Some((b, i)) => {
                    let mut d = FontData::from_owned(b.clone());
                    d.index = *i;
                    d
                }
                // No bold face: a variable font may still have a bold weight.
                None => regular.tweak(sedge_kit::weight(700.0)),
            };
            defs.font_data.insert(bold.clone(), Arc::new(bold_data));
            let f = faces_for(family);
            defs.families.insert(f.regular, with_fallback(&reg));
            defs.families.insert(f.bold, with_fallback(&bold));
        }
        defs
    }
}

fn load(db: &fontdb::Database, family: &str) -> Option<Loaded> {
    let families = [fontdb::Family::Name(family)];
    let query = |weight| fontdb::Query { families: &families, weight, stretch: fontdb::Stretch::Normal, style: fontdb::Style::Normal };
    let face = |id| db.with_face_data(id, |data, index| (data.to_vec(), index));
    let regular_id = db.query(&query(fontdb::Weight::NORMAL))?;
    let regular = face(regular_id)?;
    let bold = db.query(&query(fontdb::Weight::BOLD)).filter(|id| *id != regular_id).and_then(face);
    Some(Loaded { regular, bold })
}
