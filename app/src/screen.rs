// Copyright (c) 2026 Kaleb Schuster, MIT License
//! Where the screens are, and where the pointer is, in the system's own pixels.
//!
//! Notes are moved by Leaf itself rather than by the window manager, so a note dragged to the
//! edge of the screen snaps there instead of being tiled or maximized. That needs the usable
//! area of each screen (without panels and docks) and the pointer's place on the desktop.

use egui::{Pos2, Rect};

/// Usable area of each screen, in physical pixels. Empty when the system won't say.
pub fn work_areas() -> Vec<Rect> {
    imp::work_areas()
}

/// The pointer, in physical pixels on the desktop. None when the system won't say.
pub fn cursor() -> Option<Pos2> {
    imp::cursor()
}

#[cfg(target_os = "linux")]
mod imp {
    use std::sync::{Mutex, OnceLock};

    use egui::{Pos2, Rect};
    use x11rb::connection::Connection;
    use x11rb::protocol::randr::ConnectionExt as _;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _};
    use x11rb::rust_connection::RustConnection;

    struct X {
        conn: RustConnection,
        root: u32,
    }

    /// Only used when the notes run through X11 (see main.rs).
    fn x() -> Option<&'static Mutex<X>> {
        static X11: OnceLock<Option<Mutex<X>>> = OnceLock::new();
        X11.get_or_init(|| {
            if !crate::USING_X11.load(std::sync::atomic::Ordering::Relaxed) {
                return None;
            }
            let (conn, screen) = x11rb::connect(None).ok()?;
            let root = conn.setup().roots.get(screen)?.root;
            Some(Mutex::new(X { conn, root }))
        })
        .as_ref()
    }

    pub fn work_areas() -> Vec<Rect> {
        let Some(x) = x() else { return Vec::new() };
        let x = x.lock().unwrap();
        let monitors: Vec<Rect> = x
            .conn
            .randr_get_monitors(x.root, true)
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|r| {
                r.monitors
                    .iter()
                    .map(|m| Rect::from_min_size(Pos2::new(m.x as f32, m.y as f32), egui::vec2(m.width as f32, m.height as f32)))
                    .collect()
            })
            .unwrap_or_default();
        // The desktop's usable area (the top bar and docks left out), shared by all screens.
        let area = x
            .conn
            .intern_atom(true, b"_NET_WORKAREA")
            .ok()
            .and_then(|c| c.reply().ok())
            .and_then(|a| x.conn.get_property(false, x.root, a.atom, AtomEnum::CARDINAL, 0, 4).ok())
            .and_then(|c| c.reply().ok())
            .and_then(|p| {
                let v: Vec<u32> = p.value32()?.collect();
                (v.len() >= 4).then(|| Rect::from_min_size(Pos2::new(v[0] as f32, v[1] as f32), egui::vec2(v[2] as f32, v[3] as f32)))
            });
        monitors
            .into_iter()
            .map(|m| match area {
                Some(a) if m.intersects(a) && m.intersect(a).area() > 0.0 => m.intersect(a),
                _ => m,
            })
            .collect()
    }

    pub fn cursor() -> Option<Pos2> {
        let x = x()?.lock().unwrap();
        let p = x.conn.query_pointer(x.root).ok()?.reply().ok()?;
        Some(Pos2::new(p.root_x as f32, p.root_y as f32))
    }
}

#[cfg(target_os = "windows")]
mod imp {
    use egui::{Pos2, Rect};
    use windows_sys::Win32::Foundation::{LPARAM, POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;

    unsafe extern "system" fn each(monitor: HMONITOR, _dc: HDC, _rect: *mut RECT, data: LPARAM) -> i32 {
        unsafe {
            let out = &mut *(data as *mut Vec<Rect>);
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(monitor, &mut info) != 0 {
                let w = info.rcWork;
                out.push(Rect::from_min_max(Pos2::new(w.left as f32, w.top as f32), Pos2::new(w.right as f32, w.bottom as f32)));
            }
        }
        1
    }

    pub fn work_areas() -> Vec<Rect> {
        let mut out: Vec<Rect> = Vec::new();
        unsafe {
            EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(each), &mut out as *mut Vec<Rect> as LPARAM);
        }
        out
    }

    pub fn cursor() -> Option<Pos2> {
        let mut p = POINT { x: 0, y: 0 };
        (unsafe { GetCursorPos(&mut p) } != 0).then(|| Pos2::new(p.x as f32, p.y as f32))
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
mod imp {
    use egui::{Pos2, Rect};

    pub fn work_areas() -> Vec<Rect> {
        Vec::new()
    }

    pub fn cursor() -> Option<Pos2> {
        None
    }
}

/// Pixels from a screen edge at which a note snaps to it.
pub const SNAP: f32 = 24.0;

/// Snaps a note at `pos` (size `size`) to the edges and corners of the area it's on.
pub fn snap(pos: Pos2, size: egui::Vec2, area: Rect) -> Pos2 {
    let snap_dist = SNAP;
    let mut p = pos;
    if (p.x - area.left()).abs() <= snap_dist {
        p.x = area.left();
    } else if (p.x + size.x - area.right()).abs() <= snap_dist {
        p.x = area.right() - size.x;
    }
    if (p.y - area.top()).abs() <= snap_dist {
        p.y = area.top();
    } else if (p.y + size.y - area.bottom()).abs() <= snap_dist {
        p.y = area.bottom() - size.y;
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snaps_to_corners_and_edges_only_when_close() {
        let area = Rect::from_min_size(Pos2::new(0.0, 32.0), egui::vec2(1920.0, 1048.0));
        let size = egui::vec2(280.0, 300.0);
        assert_eq!(snap(Pos2::new(10.0, 40.0), size, area), Pos2::new(0.0, 32.0));
        assert_eq!(snap(Pos2::new(1630.0, 770.0), size, area), Pos2::new(1640.0, 780.0));
        assert_eq!(snap(Pos2::new(500.0, 500.0), size, area), Pos2::new(500.0, 500.0));
    }
}
