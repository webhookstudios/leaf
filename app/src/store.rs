// Copyright (c) 2026 Kaleb Schuster, MIT License
//! Where Leaf keeps things, and the notes file itself.
//!
//! The notes file is the same `notes.json` Leaf 1.x wrote, so people moving up keep their
//! notes, and a note saved here still opens in 1.x. Keys this version doesn't know are kept.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

pub const DEFAULT_COLOR: &str = "yellow";
pub const DEFAULT_SIZE: [i32; 2] = [280, 300];
pub const DEFAULT_FONT_SIZE: u32 = 13;

pub struct Paths {
    /// notes.json and the single-instance port file.
    pub data: PathBuf,
    /// theme.json.
    pub config: PathBuf,
}

impl Paths {
    pub fn get() -> &'static Paths {
        static P: OnceLock<Paths> = OnceLock::new();
        P.get_or_init(|| {
            let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
            let data = env("LEAF_DATA_DIR").unwrap_or_else(default_data_dir);
            let config = env("LEAF_CONFIG_DIR").unwrap_or_else(|| default_config_dir(&data));
            Paths { data, config }
        })
    }

    pub fn notes_file(&self) -> PathBuf {
        self.data.join("notes.json")
    }
}

#[cfg(target_os = "linux")]
fn default_data_dir() -> PathBuf {
    dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("leaf")
}

#[cfg(not(target_os = "linux"))]
fn default_data_dir() -> PathBuf {
    dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("Leaf")
}

/// On Linux, the folder Leaf 1.x kept its theme in; elsewhere, next to the notes.
#[cfg(target_os = "linux")]
fn default_config_dir(_data: &Path) -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("io.github.webhookstudios.Leaf")
}

#[cfg(not(target_os = "linux"))]
fn default_config_dir(data: &Path) -> PathBuf {
    data.to_path_buf()
}

/// Leaf was once called Scrawl. Its notes are copied over the first time Leaf starts (Linux
/// only, where Scrawl ran); the old folder stays as it was, as a backup.
pub fn bring_over_old_notes(paths: &Paths) {
    #[cfg(target_os = "linux")]
    {
        if std::env::var_os("LEAF_DATA_DIR").is_some() || paths.data.exists() {
            return;
        }
        let old = dirs::data_dir().map(|d| d.join("scrawl"));
        if let Some(old) = old.filter(|o| o.is_dir()) {
            let _ = copy_dir(&old, &paths.data);
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = paths;
}

#[cfg(target_os = "linux")]
fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

fn new_id() -> String {
    // 32 hex characters, like the uuid4().hex ids 1.x made.
    use std::hash::{BuildHasher, Hasher};
    let mut out = String::new();
    for i in 0..2u64 {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(i);
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
        out.push_str(&format!("{:016x}", h.finish()));
    }
    out
}

fn default_color() -> String {
    DEFAULT_COLOR.into()
}
fn default_size() -> [i32; 2] {
    DEFAULT_SIZE
}
fn default_font_size() -> u32 {
    DEFAULT_FONT_SIZE
}
fn is_false(b: &bool) -> bool {
    !*b
}

/// One note, as stored. Offsets in `tags` count characters (Unicode scalar values), the same
/// as 1.x, so formatting survives the move in both directions.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Note {
    #[serde(default = "new_id")]
    pub id: String,
    #[serde(default = "default_color")]
    pub color: String,
    #[serde(default = "default_size")]
    pub size: [i32; 2],
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub tags: Vec<(usize, usize, String)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pos: Option<[i32; 2]>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub pinned: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub rolled: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    #[serde(default = "default_font_size")]
    pub font_size: u32,
    /// Anything else in the file, kept as it was.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl Note {
    pub fn new(color: &str, pos: Option<[i32; 2]>) -> Self {
        Note {
            id: new_id(),
            color: color.into(),
            size: DEFAULT_SIZE,
            text: String::new(),
            tags: Vec::new(),
            pos,
            pinned: false,
            rolled: false,
            title: String::new(),
            font: None,
            font_size: DEFAULT_FONT_SIZE,
            extra: Default::default(),
        }
    }
}

pub enum Loaded {
    /// No notes file yet: the first time Leaf runs here.
    FirstRun,
    Notes(Vec<Note>),
}

/// Reads the notes. A file that can't be read is set aside as `notes.json.unreadable-<time>`
/// instead of being overwritten, so nothing is lost.
pub fn load(path: &Path) -> Loaded {
    let raw = match fs::read(path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Loaded::FirstRun,
        Err(_) => return Loaded::Notes(Vec::new()),
    };
    match serde_json::from_slice::<Vec<serde_json::Value>>(&raw) {
        Ok(items) => Loaded::Notes(items.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect()),
        Err(_) => {
            let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            let _ = fs::rename(path, path.with_extension(format!("json.unreadable-{stamp}")));
            Loaded::Notes(Vec::new())
        }
    }
}

/// Writes the file whole and then swaps it in, so a crash never leaves half a file, and makes
/// sure it is on the disk (not just in the system's cache) before returning.
pub fn write_atomic(path: &Path, body: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".{}.tmp", path.file_name().and_then(|n| n.to_str()).unwrap_or("leaf")));
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(body)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)?;
    #[cfg(unix)]
    if let Ok(d) = fs::File::open(dir) {
        let _ = d.sync_all();
    }
    Ok(())
}

pub fn to_json(notes: &[&Note]) -> String {
    serde_json::to_string_pretty(notes).unwrap_or_else(|_| "[]".into())
}

/// Saves in the background a moment after typing stops, and right away when asked (logout,
/// shutdown, quitting).
#[derive(Clone)]
pub struct Saver {
    inner: Arc<(Mutex<SaveState>, Condvar)>,
    path: Arc<PathBuf>,
}

#[derive(Default)]
struct SaveState {
    pending: Option<String>,
    due: Option<Instant>,
}

pub const SAVE_DELAY: Duration = Duration::from_millis(400);

impl Saver {
    pub fn start(path: PathBuf) -> Self {
        let saver = Saver { inner: Arc::new((Mutex::new(SaveState::default()), Condvar::new())), path: Arc::new(path) };
        let s = saver.clone();
        std::thread::Builder::new()
            .name("leaf-saver".into())
            .spawn(move || s.run())
            .expect("saver thread");
        saver
    }

    fn run(&self) {
        let (lock, cv) = &*self.inner;
        let mut st = lock.lock().unwrap();
        loop {
            match st.due {
                None => st = cv.wait(st).unwrap(),
                Some(due) => {
                    let now = Instant::now();
                    if now < due {
                        st = cv.wait_timeout(st, due - now).unwrap().0;
                        continue;
                    }
                    st.due = None;
                    if let Some(body) = st.pending.take() {
                        // Written while holding the lock, so a flush from another thread
                        // can't race this write.
                        let _ = write_atomic(&self.path, body.as_bytes());
                    }
                }
            }
        }
    }

    /// Saves this soon (after `SAVE_DELAY` with no further changes).
    pub fn queue(&self, body: String) {
        let (lock, cv) = &*self.inner;
        let mut st = lock.lock().unwrap();
        st.pending = Some(body);
        st.due = Some(Instant::now() + SAVE_DELAY);
        cv.notify_all();
    }

    /// Writes anything not yet saved, now.
    pub fn flush(&self) {
        let (lock, _) = &*self.inner;
        let mut st = lock.lock().unwrap();
        st.due = None;
        if let Some(body) = st.pending.take() {
            let _ = write_atomic(&self.path, body.as_bytes());
        }
    }

    /// Saves this right away.
    pub fn save_now(&self, body: String) {
        let (lock, _) = &*self.inner;
        let mut st = lock.lock().unwrap();
        st.pending = None;
        st.due = None;
        let _ = write_atomic(&self.path, body.as_bytes());
    }
}

/// Leaf's theme: the shared Sedge theme, light/dark/system, and accent. Same file and keys as
/// 1.x (and the other Sedge apps).
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct ThemeChoice {
    #[serde(default = "sedge")]
    pub theme: String,
    #[serde(default = "system")]
    pub scheme: String,
    #[serde(default)]
    pub accent: String,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

fn sedge() -> String {
    "sedge".into()
}
fn system() -> String {
    "system".into()
}

impl Default for ThemeChoice {
    fn default() -> Self {
        ThemeChoice { theme: sedge(), scheme: system(), accent: String::new(), extra: Default::default() }
    }
}

impl ThemeChoice {
    fn path() -> PathBuf {
        Paths::get().config.join("theme.json")
    }

    /// True when Leaf has kept a look here before (so the shared theme treats this as an update).
    pub fn exists() -> bool {
        Self::path().exists()
    }

    pub fn load() -> Self {
        fs::read(Self::path()).ok().and_then(|raw| serde_json::from_slice(&raw).ok()).unwrap_or_default()
    }

    pub fn save(&self) {
        if let Ok(body) = serde_json::to_string_pretty(self) {
            let _ = write_atomic(&Self::path(), body.as_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_keeps_1x_notes() {
        let raw = r#"[{"color": "gray", "size": [228, 1092], "id": "5f63", "text": "Work\nhi",
            "tags": [[0, 4, "bold"], [5, 7, "scale-1.25"]], "pos": [10, 20], "pinned": true,
            "font_size": 16, "title": "Todo", "font": "Ubuntu", "someday": 3},
            {"text": "fresh"}]"#;
        let items: Vec<serde_json::Value> = serde_json::from_str(raw).unwrap();
        let notes: Vec<Note> = items.into_iter().map(|v| serde_json::from_value(v).unwrap()).collect();
        assert_eq!(notes[0].tags[1], (5, 7, "scale-1.25".to_string()));
        assert_eq!(notes[0].pos, Some([10, 20]));
        assert!(notes[0].pinned && !notes[0].rolled);
        assert_eq!(notes[1].color, "yellow");
        assert_eq!(notes[1].font_size, 13);
        assert_eq!(notes[1].id.len(), 32);
        let back: serde_json::Value = serde_json::from_str(&to_json(&[&notes[0]])).unwrap();
        assert_eq!(back[0]["someday"], 3);
        assert_eq!(back[0]["size"][0], 228);
        assert_eq!(back[0]["tags"][0], serde_json::json!([0, 4, "bold"]));
    }

    #[test]
    fn unreadable_file_is_set_aside() {
        let dir = std::env::temp_dir().join(format!("leaf-test-{}", new_id()));
        fs::create_dir_all(&dir).unwrap();
        let f = dir.join("notes.json");
        fs::write(&f, "{not json").unwrap();
        assert!(matches!(load(&f), Loaded::Notes(v) if v.is_empty()));
        assert!(!f.exists());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        assert!(matches!(load(&f), Loaded::FirstRun));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn saver_writes_after_delay_and_on_flush() {
        let dir = std::env::temp_dir().join(format!("leaf-test-{}", new_id()));
        let f = dir.join("notes.json");
        let s = Saver::start(f.clone());
        s.queue("[1]".into());
        assert!(!f.exists());
        std::thread::sleep(SAVE_DELAY + Duration::from_millis(300));
        assert_eq!(fs::read_to_string(&f).unwrap(), "[1]");
        s.queue("[2]".into());
        s.flush();
        assert_eq!(fs::read_to_string(&f).unwrap(), "[2]");
        fs::remove_dir_all(&dir).unwrap();
    }
}
