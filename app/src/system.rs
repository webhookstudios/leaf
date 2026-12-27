// Copyright (c) 2026 Kaleb Schuster, MIT License
//! Things Leaf asks of the system: starting at login, and keeping to one running copy.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

// ---- start at login ----------------------------------------------------------------------------

pub mod autostart {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    use std::path::PathBuf;

    fn exe() -> String {
        // An AppImage runs from a temporary mount that is gone at the next login: name the file itself.
        if let Some(image) = std::env::var_os("APPIMAGE").filter(|_| cfg!(target_os = "linux")) {
            return image.to_string_lossy().into_owned();
        }
        let path = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "leaf".into());
        // The package's copy is on the PATH; naming it keeps working across reinstalls.
        if path == "/usr/bin/leaf" { "leaf".into() } else { path }
    }

    #[cfg(target_os = "linux")]
    fn file() -> Option<PathBuf> {
        // The same file 1.x's install.sh --autostart wrote.
        Some(dirs::config_dir()?.join("autostart").join("leaf.desktop"))
    }

    #[cfg(target_os = "linux")]
    pub fn enabled() -> bool {
        file().is_some_and(|f| f.exists())
    }

    #[cfg(target_os = "linux")]
    pub fn set(on: bool) -> std::io::Result<()> {
        let Some(f) = file() else { return Ok(()) };
        if !on {
            return match std::fs::remove_file(&f) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        let exe = exe();
        let exec = if exe.contains(' ') { format!("\"{exe}\"") } else { exe };
        let body = format!(
            "[Desktop Entry]\nType=Application\nName=Leaf\nComment=Sticky notes for your desktop\nExec={exec}\n\
             Icon=leaf\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
        );
        crate::store::write_atomic(&f, body.as_bytes())
    }

    #[cfg(target_os = "macos")]
    fn file() -> Option<PathBuf> {
        Some(dirs::home_dir()?.join("Library/LaunchAgents/io.github.webhookstudios.Leaf.plist"))
    }

    #[cfg(target_os = "macos")]
    pub fn enabled() -> bool {
        file().is_some_and(|f| f.exists())
    }

    #[cfg(target_os = "macos")]
    pub fn set(on: bool) -> std::io::Result<()> {
        let Some(f) = file() else { return Ok(()) };
        if !on {
            return match std::fs::remove_file(&f) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        let exe = exe().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let body = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
             <plist version=\"1.0\"><dict>\n\
             <key>Label</key><string>io.github.webhookstudios.Leaf</string>\n\
             <key>ProgramArguments</key><array><string>{exe}</string></array>\n\
             <key>RunAtLoad</key><true/>\n\
             </dict></plist>\n"
        );
        crate::store::write_atomic(&f, body.as_bytes())
    }

    #[cfg(target_os = "windows")]
    mod reg {
        use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW};

        pub const KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
        pub const NAME: &str = "Leaf";

        pub fn wide(s: &str) -> Vec<u16> {
            s.encode_utf16().chain(std::iter::once(0)).collect()
        }

        pub fn exists() -> bool {
            let (k, n) = (wide(KEY), wide(NAME));
            let mut size = 0u32;
            unsafe {
                RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), std::ptr::null_mut(), &mut size) == 0
            }
        }

        pub fn write(value: &str) -> bool {
            let (k, n, v) = (wide(KEY), wide(NAME), wide(value));
            unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), REG_SZ, v.as_ptr().cast(), (v.len() * 2) as u32) == 0 }
        }

        pub fn delete() {
            let (k, n) = (wide(KEY), wide(NAME));
            unsafe {
                RegDeleteKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr());
            }
        }
    }

    #[cfg(target_os = "windows")]
    pub fn enabled() -> bool {
        reg::exists()
    }

    #[cfg(target_os = "windows")]
    pub fn set(on: bool) -> std::io::Result<()> {
        if on {
            if !reg::write(&format!("\"{}\"", exe())) {
                return Err(std::io::Error::other("couldn't write the Run key"));
            }
        } else {
            reg::delete();
        }
        Ok(())
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    pub fn enabled() -> bool {
        false
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    pub fn set(_on: bool) -> std::io::Result<()> {
        Ok(())
    }
}

// ---- one running copy --------------------------------------------------------------------------

/// What a second launch asks the running Leaf to do.
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Request {
    /// Bring the notes forward.
    Show,
    /// Make a new note.
    New,
}

const HELLO: &str = "leaf-1";

fn port_file() -> PathBuf {
    crate::store::Paths::get().data.join(".leaf-instance")
}

/// Either this is the only Leaf (and gets the listener), or another one is running and has
/// been passed the request.
pub enum Instance {
    First(TcpListener),
    Other,
}

/// The running Leaf listens on a local port that only this computer can reach. A second launch
/// finds it through a small file next to the notes, passes its request on, and quits.
pub fn claim(req: Request) -> Instance {
    if let Ok(port) = std::fs::read_to_string(port_file()) {
        if let Ok(port) = port.trim().parse::<u16>() {
            if ask(port, req) {
                return Instance::Other;
            }
        }
    }
    match TcpListener::bind(("127.0.0.1", 0)) {
        Ok(listener) => {
            if let Ok(addr) = listener.local_addr() {
                let _ = crate::store::write_atomic(&port_file(), addr.port().to_string().as_bytes());
            }
            Instance::First(listener)
        }
        // No local networking: run anyway, just without the one-copy check.
        Err(_) => Instance::First(TcpListener::bind(("127.0.0.1", 0)).unwrap_or_else(|_| panic!("no local socket"))),
    }
}

fn ask(port: u16, req: Request) -> bool {
    let Ok(mut s) = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(400)) else { return false };
    let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
    let msg = match req {
        Request::Show => "show",
        Request::New => "new",
    };
    if writeln!(s, "{HELLO} {msg}").is_err() {
        return false;
    }
    let mut reply = String::new();
    BufReader::new(s).read_line(&mut reply).is_ok() && reply.trim() == format!("{HELLO} ok")
}

/// Answers later launches; each request arrives on `tx`, and `wake` is called after each.
pub fn serve(listener: TcpListener, tx: mpsc::Sender<Request>, wake: impl Fn() + Send + 'static) {
    std::thread::Builder::new()
        .name("leaf-instance".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let mut line = String::new();
                let mut reader = BufReader::new(&stream);
                if reader.read_line(&mut line).is_err() {
                    continue;
                }
                let req = match line.trim().strip_prefix(HELLO).map(str::trim) {
                    Some("new") => Request::New,
                    Some("show") => Request::Show,
                    _ => continue,
                };
                let _ = (&stream).write_all(format!("{HELLO} ok\n").as_bytes());
                if tx.send(req).is_err() {
                    break;
                }
                wake();
            }
        })
        .expect("instance thread");
}

/// Forgets the port file when Leaf quits (only if it's still ours).
pub fn release(listener_port: Option<u16>) {
    if let (Some(port), Ok(saved)) = (listener_port, std::fs::read_to_string(port_file())) {
        if saved.trim() == port.to_string() {
            let _ = std::fs::remove_file(port_file());
        }
    }
}
