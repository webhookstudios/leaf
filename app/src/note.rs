// Copyright (c) 2026 Kaleb Schuster, MIT License
//! One sticky note: its own borderless window with a header (new, title, pin, menu, delete),
//! a grab bar down the left that shows on hover, the text, and a resize corner.

use std::time::{Duration, Instant};

use egui::text::{CCursor, CCursorRange};
use egui::{Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, Ui, Vec2, ViewportCommand};
use sedge_kit::icons;

use crate::fonts::Fonts;
use crate::screen;
use crate::store::Note;
use crate::text;

/// name, paper, header, text — the same colors as 1.x.
pub const COLORS: [(&str, &str, [u8; 3], [u8; 3], [u8; 3]); 7] = [
    ("yellow", "Yellow", [0xff, 0xf7, 0xa8], [0xf5, 0xe6, 0x6b], [0x3a, 0x35, 0x00]),
    ("pink", "Pink", [0xff, 0xc9, 0xde], [0xf7, 0xa3, 0xc4], [0x4a, 0x15, 0x30]),
    ("blue", "Blue", [0xc7, 0xe6, 0xff], [0x9c, 0xcd, 0xf5], [0x0e, 0x2f, 0x4a]),
    ("green", "Green", [0xd0, 0xf5, 0xc0], [0xa8, 0xe0, 0x8e], [0x1c, 0x3d, 0x0f]),
    ("orange", "Orange", [0xff, 0xd9, 0xa8], [0xf7, 0xbb, 0x72], [0x4a, 0x2a, 0x05]),
    ("purple", "Purple", [0xe2, 0xd4, 0xff], [0xc6, 0xb0, 0xf5], [0x2b, 0x17, 0x50]),
    ("gray", "Gray", [0xe8, 0xe8, 0xe8], [0xcf, 0xcf, 0xcf], [0x22, 0x22, 0x22]),
];

pub const FONT_SIZES: [u32; 8] = [10, 11, 12, 13, 14, 16, 18, 22];
pub const MIN_SIZE: Vec2 = Vec2::new(170.0, 210.0);
pub const HEADER_H: f32 = 26.0;
const BAR_W: f32 = 14.0;
const GRIP: f32 = 18.0;
/// How long after Leaf moves or resizes a window before its size is trusted again.
const SETTLE: Duration = Duration::from_millis(700);

pub struct Colors {
    pub paper: Color32,
    pub header: Color32,
    pub text: Color32,
}

pub fn colors(name: &str) -> Colors {
    let c = COLORS.iter().find(|c| c.0 == name).unwrap_or(&COLORS[0]);
    let rgb = |v: [u8; 3]| Color32::from_rgb(v[0], v[1], v[2]);
    Colors { paper: rgb(c.2), header: rgb(c.3), text: rgb(c.4) }
}

/// What a note asks the app to do.
pub enum Action {
    New,
    Delete,
    /// Closed by the system (not deleted): gone until Leaf is opened again.
    Hide,
    Theme,
    Font,
    Autostart(bool),
    Changed,
}

struct Drag {
    /// Where the pointer is inside the window, in points.
    grab: Vec2,
    areas: Vec<Rect>,
    from_title: bool,
    last_sent: Option<Pos2>,
}

/// What has been sent to the window so far.
#[derive(Default, PartialEq, Clone)]
pub struct Applied {
    pub pinned: Option<bool>,
    pub rolled: Option<bool>,
    pub title: Option<String>,
}

pub struct NoteUi {
    drag: Option<Drag>,
    title_edit: Option<String>,
    title_focus: bool,
    title_click: Option<Instant>,
    pub last_text: String,
    pub settle_until: Instant,
    pub confirm_delete: bool,
    pub applied: Applied,
    pub focus_text: bool,
    /// The selection the formatting pop-up acts on.
    selection: Option<(usize, usize)>,
    popup_rect: Option<Rect>,
}

impl NoteUi {
    pub fn new(note: &Note) -> Self {
        NoteUi {
            drag: None,
            title_edit: None,
            title_focus: false,
            title_click: None,
            last_text: note.text.clone(),
            settle_until: Instant::now() + Duration::from_millis(1500),
            confirm_delete: false,
            applied: Applied::default(),
            focus_text: false,
            selection: None,
            popup_rect: None,
        }
    }
}

pub fn text_id(note: &Note) -> Id {
    Id::unique(("leaf-text", &note.id))
}

/// A note's window when it's first opened.
pub fn builder(note: &Note) -> egui::ViewportBuilder {
    let h = if note.rolled { HEADER_H } else { (note.size[1] as f32).max(MIN_SIZE.y) };
    let mut b = egui::ViewportBuilder::default()
        .with_title(window_title(note))
        .with_app_id("leaf")
        .with_decorations(false)
        .with_resizable(true)
        .with_inner_size([(note.size[0] as f32).max(MIN_SIZE.x), h])
        .with_min_inner_size(if note.rolled { Vec2::new(MIN_SIZE.x, HEADER_H) } else { MIN_SIZE })
        .with_window_level(if note.pinned { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal });
    if let Some(p) = note.pos {
        b = b.with_position([p[0] as f32, p[1] as f32]);
    }
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/leaf-256.png")) {
        b = b.with_icon(icon);
    }
    b
}

pub fn window_title(note: &Note) -> String {
    if note.title.trim().is_empty() { "Sticky Note".into() } else { note.title.trim().to_string() }
}

/// Keeps the window in step with the note (on top, rolled up, title).
fn sync_window(ctx: &egui::Context, note: &Note, st: &mut NoteUi) {
    if st.applied.pinned != Some(note.pinned) {
        if st.applied.pinned.is_some() {
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(if note.pinned { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal }));
        }
        st.applied.pinned = Some(note.pinned);
    }
    let title = window_title(note);
    if st.applied.title.as_ref() != Some(&title) {
        if st.applied.title.is_some() {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
        }
        st.applied.title = Some(title);
    }
    if st.applied.rolled != Some(note.rolled) {
        if st.applied.rolled.is_some() {
            let w = (note.size[0] as f32).max(MIN_SIZE.x);
            if note.rolled {
                ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(Vec2::new(MIN_SIZE.x, HEADER_H)));
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(w, HEADER_H)));
            } else {
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(w, (note.size[1] as f32).max(MIN_SIZE.y))));
                ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(MIN_SIZE));
            }
            st.settle_until = Instant::now() + SETTLE;
        }
        st.applied.rolled = Some(note.rolled);
    }
}

/// Moves and sizes the window to the note's saved place (used when the main window starts
/// showing a different note).
pub fn place_window(ctx: &egui::Context, note: &Note, st: &mut NoteUi) {
    let h = if note.rolled { HEADER_H } else { (note.size[1] as f32).max(MIN_SIZE.y) };
    ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(if note.rolled { Vec2::new(MIN_SIZE.x, HEADER_H) } else { MIN_SIZE }));
    ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new((note.size[0] as f32).max(MIN_SIZE.x), h)));
    if let Some(p) = note.pos {
        ctx.send_viewport_cmd(ViewportCommand::OuterPosition(Pos2::new(p[0] as f32, p[1] as f32)));
    }
    ctx.send_viewport_cmd(ViewportCommand::WindowLevel(if note.pinned { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal }));
    ctx.send_viewport_cmd(ViewportCommand::Title(window_title(note)));
    st.applied = Applied { pinned: Some(note.pinned), rolled: Some(note.rolled), title: Some(window_title(note)) };
    st.settle_until = Instant::now() + SETTLE;
}

/// Remembers where the window is and how big, once the system has settled it.
fn record_geometry(ctx: &egui::Context, note: &mut Note, st: &NoteUi) -> bool {
    if Instant::now() < st.settle_until || st.drag.is_some() {
        return false;
    }
    let (outer, inner) = ctx.input(|i| (i.viewport().outer_rect, i.viewport().inner_rect));
    let (Some(outer), Some(inner)) = (outer, inner) else { return false };
    let mut changed = false;
    let pos = [outer.min.x.round() as i32, outer.min.y.round() as i32];
    if note.pos != Some(pos) {
        note.pos = Some(pos);
        changed = true;
    }
    let w = inner.width().round() as i32;
    let h = inner.height().round() as i32;
    if w > 0 && note.size[0] != w {
        note.size[0] = w;
        changed = true;
    }
    if !note.rolled && h >= MIN_SIZE.y as i32 - 1 && note.size[1] != h {
        note.size[1] = h;
        changed = true;
    }
    changed
}

/// The pointer on the desktop, in points.
fn global_pointer(ctx: &egui::Context) -> Option<Pos2> {
    let ppp = ctx.input(|i| i.viewport().native_pixels_per_point).unwrap_or(1.0);
    if let Some(c) = screen::cursor() {
        return Some(Pos2::new(c.x / ppp, c.y / ppp));
    }
    let outer = ctx.input(|i| i.viewport().outer_rect)?;
    let local = ctx.input(|i| i.pointer.latest_pos())?;
    Some(outer.min + local.to_vec2())
}

fn start_drag(ctx: &egui::Context, st: &mut NoteUi, from_title: bool) {
    let Some(grab) = ctx.input(|i| i.pointer.press_origin()) else { return };
    let ppp = ctx.input(|i| i.viewport().native_pixels_per_point).unwrap_or(1.0);
    let mut areas: Vec<Rect> = screen::work_areas().into_iter().map(|r| Rect::from_min_max((r.min.to_vec2() / ppp).to_pos2(), (r.max.to_vec2() / ppp).to_pos2())).collect();
    if areas.is_empty() {
        if let Some(m) = ctx.input(|i| i.viewport().monitor_size) {
            // Without the system's help: the main screen, below a menu bar on a Mac.
            let top = if cfg!(target_os = "macos") { 25.0 } else { 0.0 };
            areas.push(Rect::from_min_max(Pos2::new(0.0, top), m.to_pos2()));
        }
    }
    st.drag = Some(Drag { grab: grab.to_vec2(), areas, from_title, last_sent: None });
}

fn continue_drag(ctx: &egui::Context, st: &mut NoteUi) {
    let Some(d) = &mut st.drag else { return };
    let Some(g) = global_pointer(ctx) else { return };
    let size = ctx.input(|i| i.viewport().outer_rect).map(|r| r.size()).unwrap_or(MIN_SIZE);
    let mut target = g - d.grab;
    if let Some(area) = d.areas.iter().find(|a| a.contains(g)).or(d.areas.first()) {
        target = screen::snap(target, size, *area);
    }
    let target = target.round();
    if d.last_sent != Some(target) {
        ctx.send_viewport_cmd(ViewportCommand::OuterPosition(target));
        d.last_sent = Some(target);
    }
}

fn end_drag(st: &mut NoteUi) {
    st.drag = None;
    st.settle_until = Instant::now() + Duration::from_millis(250);
}

/// A flat icon button in the note's own colors.
fn note_button(ui: &mut Ui, icon: &str, tip: &str, color: Color32, hover: Color32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(26.0, 22.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(5), hover);
    }
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, icon, FontId::proportional(15.0), color);
    resp.on_hover_text(tip)
}

pub struct Env<'a> {
    pub fonts: &'a mut Fonts,
    pub autostart: bool,
    pub theme_ok: bool,
}

/// Draws a note in the window `ui` belongs to.
pub fn show(ui: &mut Ui, note: &mut Note, st: &mut NoteUi, env: &mut Env, actions: &mut Vec<Action>) {
    let ctx = ui.ctx().clone();
    sync_window(&ctx, note, st);
    if ctx.input(|i| i.viewport().close_requested()) {
        actions.push(Action::Hide);
    }

    let c = colors(&note.color);
    let hover = Color32::from_black_alpha(30);
    let full = ctx.content_rect();
    let painter = ui.painter().clone();
    painter.rect_filled(full, CornerRadius::ZERO, c.paper);

    // ---- keys ----
    let focused = ctx.input(|i| i.viewport().focused).unwrap_or(true);
    if focused && st.title_edit.is_none() && !st.confirm_delete {
        let cmd = |k| egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, k);
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(egui::Key::N))) {
            actions.push(Action::New);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(egui::Key::W))) {
            request_delete(note, st, actions);
        }
        if let Some((s, e)) = st.selection {
            let len = note.text.chars().count();
            if ctx.input_mut(|i| i.consume_shortcut(&cmd(egui::Key::B))) {
                text::toggle(&mut note.tags, text::BOLD, s, e, len);
                actions.push(Action::Changed);
            }
            if ctx.input_mut(|i| i.consume_shortcut(&cmd(egui::Key::U))) {
                text::toggle(&mut note.tags, text::UNDERLINE, s, e, len);
                actions.push(Action::Changed);
            }
        }
    }

    // ---- header ----
    let header = Rect::from_min_size(full.min, Vec2::new(full.width(), HEADER_H));
    painter.rect_filled(header, CornerRadius::ZERO, c.header);
    let head_resp = ui.interact(header, Id::unique(("leaf-head", &note.id)), Sense::click_and_drag());
    let mut title_rect = Rect::NOTHING;
    let mut menu_resp = None;
    let mut hui = ui.new_child(egui::UiBuilder::new().max_rect(header.shrink2(Vec2::new(3.0, 3.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    hui.spacing_mut().item_spacing.x = 0.0;
    if note_button(&mut hui, icons::PLUS, "New note (Ctrl+N)", c.text, hover).clicked() {
        actions.push(Action::New);
    }
    hui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |hui| {
        if note_button(hui, icons::X, "Delete note (Ctrl+W)", c.text, hover).clicked() {
            request_delete(note, st, actions);
        }
        menu_resp = Some(note_button(hui, icons::LIST, "Color, font and theme", c.text, hover));
        let pin_color = if note.pinned { c.text } else { c.text.gamma_multiply(0.45) };
        let pin_tip = if note.pinned { "Stop keeping on top" } else { "Keep on top" };
        if note_button(hui, icons::PUSH_PIN, pin_tip, pin_color, hover).clicked() {
            note.pinned = !note.pinned;
            actions.push(Action::Changed);
        }
        // The title fills what's left.
        let avail = hui.available_rect_before_wrap();
        title_rect = avail.shrink2(Vec2::new(4.0, 0.0));
        if let Some(buf) = &mut st.title_edit {
            let mut child = hui.new_child(egui::UiBuilder::new().max_rect(title_rect.shrink2(Vec2::new(0.0, 2.0))));
            child.visuals_mut().extreme_bg_color = Color32::from_white_alpha(130);
            child.visuals_mut().text_cursor.stroke.color = c.text;
            child.visuals_mut().selection.bg_fill = c.paper;
            let te = egui::TextEdit::singleline(buf)
                .id(Id::unique(("leaf-title", &note.id)))
                .hint_text("Title")
                .char_limit(80)
                .text_color(c.text)
                .font(FontId::new(12.0, crate::fonts::default_faces().bold))
                .margin(egui::Margin::symmetric(4, 1))
                .desired_width(title_rect.width());
            let r = child.add(te);
            if st.title_focus {
                r.request_focus();
                st.title_focus = false;
            }
            let enter = r.lost_focus();
            let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
            if esc {
                st.title_edit = None;
                st.focus_text = !note.rolled;
            } else if enter {
                note.title = buf.trim().to_string();
                st.title_edit = None;
                st.focus_text = !note.rolled;
                actions.push(Action::Changed);
            }
        } else {
            let (text, color) = if note.title.trim().is_empty() { ("Title", c.text.gamma_multiply(0.45)) } else { (note.title.trim(), c.text) };
            let galley = hui.painter().layout(text.to_string(), FontId::new(12.0, crate::fonts::default_faces().bold), color, f32::INFINITY);
            let clip = hui.painter().with_clip_rect(title_rect);
            clip.galley(Pos2::new(title_rect.left(), title_rect.center().y - galley.size().y / 2.0), galley.clone(), color);
            if galley.size().x > title_rect.width() {
                // Fade out a title that doesn't fit.
                let fade = Rect::from_min_max(Pos2::new(title_rect.right() - 14.0, header.top()), Pos2::new(title_rect.right(), header.bottom()));
                clip.rect_filled(fade, CornerRadius::ZERO, c.header.gamma_multiply(0.85));
            }
        }
    });

    // Header clicks: a click on the title renames (after a moment, in case it's a
    // double-click), a double-click rolls up, right-click renames, a drag moves.
    if head_resp.double_clicked() {
        st.title_click = None;
        st.title_edit = None;
        note.rolled = !note.rolled;
        st.focus_text = !note.rolled;
        actions.push(Action::Changed);
    } else if head_resp.clicked() && st.title_edit.is_none() {
        if head_resp.interact_pointer_pos().is_some_and(|p| title_rect.contains(p)) {
            st.title_click = Some(Instant::now());
        }
    } else if head_resp.secondary_clicked() {
        start_title_edit(note, st);
    }
    if let Some(t) = st.title_click {
        let gap = Duration::from_secs_f64(ctx.options(|o| o.input_options.max_double_click_delay));
        if t.elapsed() > gap {
            st.title_click = None;
            start_title_edit(note, st);
        } else {
            ctx.request_repaint_after(gap - t.elapsed());
        }
    }
    if head_resp.drag_started() {
        start_drag(&ctx, st, true);
    }
    if head_resp.hovered() && st.title_edit.is_none() {
        head_resp.clone().on_hover_text("Drag to move • click the title to rename • double-click to roll up");
    }

    if let Some(m) = &menu_resp {
        menu(note, m, env, actions);
    }

    // ---- body ----
    if !note.rolled {
        let body = Rect::from_min_max(Pos2::new(full.left(), header.bottom()), full.max);
        let bar = Rect::from_min_max(body.min, Pos2::new(body.left() + BAR_W, body.bottom()));
        let bar_resp = ui.interact(bar, Id::unique(("leaf-bar", &note.id)), Sense::drag());
        let show_bar = bar_resp.hovered() || st.drag.as_ref().is_some_and(|d| !d.from_title);
        if show_bar {
            painter.rect_filled(bar, CornerRadius::ZERO, c.header);
            painter.text(bar.center(), Align2::CENTER_CENTER, icons::DOTS_SIX_VERTICAL, FontId::proportional(13.0), c.text.gamma_multiply(0.6));
            ctx.set_cursor_icon(egui::CursorIcon::Grab);
        }
        let bar_resp = bar_resp.on_hover_text("Drag to move");
        if bar_resp.drag_started() {
            start_drag(&ctx, st, false);
        }

        // Room on both sides of the text, like 1.x (the scroll bar sits in the right one).
        let text_rect = Rect::from_min_max(Pos2::new(bar.right() + 4.0, body.top()), Pos2::new(body.right() - 6.0, body.bottom()));
        let mut tui = ui.new_child(egui::UiBuilder::new().max_rect(text_rect).layout(egui::Layout::top_down(egui::Align::Min)));
        tui.set_clip_rect(text_rect);
        body_text(&mut tui, note, st, env, &c, actions);

        // Resize corner.
        let grip = Rect::from_min_size(full.max - Vec2::splat(GRIP), Vec2::splat(GRIP));
        let grip_resp = ui.interact(grip, Id::unique(("leaf-grip", &note.id)), Sense::drag());
        let g = grip.shrink(4.0);
        painter.add(egui::Shape::convex_polygon(vec![g.right_top(), g.right_bottom(), g.left_bottom()], Color32::from_black_alpha(90), Stroke::NONE));
        if grip_resp.hovered() || grip_resp.dragged() {
            ctx.set_cursor_icon(egui::CursorIcon::ResizeSouthEast);
        }
        if grip_resp.drag_started() {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(egui::ResizeDirection::SouthEast));
        }
    }

    // ---- moving ----
    if st.drag.is_some() {
        if ctx.input(|i| i.pointer.primary_down()) {
            continue_drag(&ctx, st);
            ctx.request_repaint();
        } else {
            end_drag(st);
        }
    }

    painter.rect_stroke(full, CornerRadius::ZERO, Stroke::new(1.0, Color32::from_black_alpha(64)), egui::StrokeKind::Inside);

    if st.confirm_delete {
        confirm_delete(ui, full, &c, st, actions);
    }

    if record_geometry(&ctx, note, st) {
        actions.push(Action::Changed);
    }
    if Instant::now() < st.settle_until {
        ctx.request_repaint_after(SETTLE);
    }
}

fn start_title_edit(note: &Note, st: &mut NoteUi) {
    st.title_edit = Some(note.title.clone());
    st.title_focus = true;
}

fn request_delete(note: &Note, st: &mut NoteUi, actions: &mut Vec<Action>) {
    if note.text.trim().is_empty() {
        actions.push(Action::Delete);
    } else {
        st.confirm_delete = true;
    }
}

fn confirm_delete(ui: &mut Ui, full: Rect, c: &Colors, st: &mut NoteUi, actions: &mut Vec<Action>) {
    ui.painter().rect_filled(full, CornerRadius::ZERO, c.paper.gamma_multiply(0.85));
    let p = sedge_kit::palette(ui.ctx());
    egui::Area::new(Id::unique("leaf-confirm")).order(egui::Order::Foreground).anchor(Align2::CENTER_CENTER, Vec2::ZERO).show(ui.ctx(), |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_max_width(full.width() - 40.0);
            ui.label(egui::RichText::new("Delete this note?").strong());
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    st.confirm_delete = false;
                }
                let del = egui::Button::new(egui::RichText::new("Delete").color(p.accent_fg).strong()).fill(p.accent_bg);
                if ui.add(del).clicked() {
                    st.confirm_delete = false;
                    actions.push(Action::Delete);
                }
            });
        });
    });
}

fn body_text(ui: &mut Ui, note: &mut Note, st: &mut NoteUi, env: &mut Env, c: &Colors, actions: &mut Vec<Action>) {
    let ctx = ui.ctx().clone();
    let id = text_id(note);
    let faces = env.fonts.faces(&ctx, note.font.as_deref());
    let size = note.font_size as f32;
    let runs = note.tags.clone();
    let color = c.text;
    let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, wrap: f32| {
        let job = text::layout(buf.as_str(), &runs, &faces, size, color, wrap);
        ui.fonts_mut(|f| f.layout_job(job))
    };
    {
        let v = ui.visuals_mut();
        v.selection.bg_fill = c.header;
        v.selection.stroke = Stroke::new(1.0, c.text);
        // The typing cursor in the note's own text color, so it shows on every paper.
        v.text_cursor.stroke = Stroke::new(1.6, c.text);
    }
    let avail = ui.available_size();
    let out = egui::ScrollArea::vertical()
        .id_salt(("leaf-scroll", &note.id))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            egui::TextEdit::multiline(&mut note.text)
                .id(id)
                .frame(egui::Frame::NONE)
                .margin(egui::Margin { left: 0, right: 4, top: 8, bottom: 20 })
                .desired_width(f32::INFINITY)
                .min_size(Vec2::new(avail.x, avail.y))
                .lock_focus(true)
                .layouter(&mut layouter)
                .show(ui)
        })
        .inner;

    if st.focus_text {
        out.response.response.request_focus();
        st.focus_text = false;
    }

    if note.text != st.last_text {
        text::follow_edit(&mut note.tags, &st.last_text, &note.text);
        st.last_text = note.text.clone();
        actions.push(Action::Changed);
    }

    // The selection, while the text has the keyboard.
    // The text's own focus, even while the window itself is in the background.
    let has_focus = ctx.memory(|m| m.has_focus(id));
    let sel = out.cursor_range.and_then(|r| {
        let (a, b) = (r.primary.index.0, r.secondary.index.0);
        (a != b).then(|| (a.min(b), a.max(b)))
    });
    let over_popup = st.popup_rect.is_some_and(|r| ctx.input(|i| i.pointer.latest_pos()).is_some_and(|p| r.contains(p)));
    if has_focus {
        st.selection = sel;
    } else if !over_popup {
        // Clicking the pop-up takes the keyboard from the text for a moment; anything else
        // ends the selection.
        st.selection = None;
    }
    st.popup_rect = None;

    if let Some((s, e)) = st.selection {
        if !ctx.input(|i| i.pointer.primary_down()) && st.drag.is_none() {
            let r = out.galley.pos_from_cursor(CCursor::new(s)).translate(out.galley_pos.to_vec2());
            selection_popup(ui, note, st, id, (s, e), r, out.text_clip_rect, actions);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn selection_popup(ui: &mut Ui, note: &mut Note, st: &mut NoteUi, text_id: Id, (s, e): (usize, usize), at: Rect, clip: Rect, actions: &mut Vec<Action>) {
    let ctx = ui.ctx().clone();
    let full = ctx.content_rect();
    let w = 4.0 * 34.0 + 3.0 * 4.0 + 12.0;
    let h = 2.0 * 30.0 + 4.0 + 12.0;
    let mut pos = Pos2::new(at.left() - 10.0, at.top().max(clip.top()) - h - 4.0);
    if pos.y < full.top() + HEADER_H {
        pos.y = (at.bottom().min(clip.bottom()) + 4.0).min(full.bottom() - h);
    }
    pos.x = pos.x.clamp(full.left() + 2.0, (full.right() - w - 2.0).max(full.left() + 2.0));
    let len = note.text.chars().count();
    let mut done = false;
    let mut keep_focus = false;
    let shown = egui::Area::new(Id::unique(("leaf-sel", &note.id))).order(egui::Order::Foreground).fixed_pos(pos).show(&ctx, |ui| {
        egui::Frame::popup(ui.style()).inner_margin(6).show(ui, |ui| {
            let btn = |ui: &mut Ui, label: egui::RichText, tip: &str| ui.add_sized([34.0, 30.0], egui::Button::new(label)).on_hover_text(tip).clicked();
            ui.spacing_mut().item_spacing = Vec2::splat(4.0);
            ui.horizontal(|ui| {
                if btn(ui, egui::RichText::new(icons::SCISSORS), "Cut") {
                    let chosen: String = note.text.chars().skip(s).take(e - s).collect();
                    ctx.copy_text(chosen);
                    let start = note.text.char_indices().nth(s).map(|(b, _)| b).unwrap_or(note.text.len());
                    let end = note.text.char_indices().nth(e).map(|(b, _)| b).unwrap_or(note.text.len());
                    note.text.replace_range(start..end, "");
                    set_cursor(&ctx, text_id, s, s);
                    done = true;
                }
                if btn(ui, egui::RichText::new(icons::COPY), "Copy") {
                    ctx.copy_text(note.text.chars().skip(s).take(e - s).collect());
                    done = true;
                }
                if btn(ui, egui::RichText::new(icons::CLIPBOARD_TEXT), "Paste") {
                    ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
                    done = true;
                }
            });
            ui.horizontal(|ui| {
                if btn(ui, egui::RichText::new("B").strong(), "Bold (Ctrl+B)") {
                    text::toggle(&mut note.tags, text::BOLD, s, e, len);
                    keep_focus = true;
                }
                if btn(ui, egui::RichText::new("U").underline(), "Underline (Ctrl+U)") {
                    text::toggle(&mut note.tags, text::UNDERLINE, s, e, len);
                    keep_focus = true;
                }
                if btn(ui, egui::RichText::new("A−"), "Smaller") {
                    text::step_scale(&mut note.tags, s, e, -1, len);
                    keep_focus = true;
                }
                if btn(ui, egui::RichText::new("A+"), "Bigger") {
                    text::step_scale(&mut note.tags, s, e, 1, len);
                    keep_focus = true;
                }
            });
        });
    });
    st.popup_rect = Some(shown.response.rect);
    if done || keep_focus {
        ctx.memory_mut(|m| m.request_focus(text_id));
        actions.push(Action::Changed);
    }
    if done {
        st.selection = None;
    }
}

fn set_cursor(ctx: &egui::Context, id: Id, a: usize, b: usize) {
    if let Some(mut state) = egui::TextEdit::load_state(ctx, id) {
        state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(a), CCursor::new(b))));
        egui::TextEdit::store_state(ctx, id, state);
    }
}

/// Selects characters `a..b` of a note's text (used by tests).
pub fn select(ctx: &egui::Context, note: &Note, st: &mut NoteUi, a: usize, b: usize) {
    set_cursor(ctx, text_id(note), a, b);
    st.focus_text = true;
}

fn menu(note: &mut Note, button: &egui::Response, env: &mut Env, actions: &mut Vec<Action>) {
    egui::Popup::menu(button).width(150.0).show(|ui| {
        let p = sedge_kit::palette(ui.ctx());
        ui.spacing_mut().item_spacing = Vec2::splat(6.0);
        egui::Grid::new("leaf-colors").spacing(Vec2::splat(6.0)).show(ui, |ui| {
            for (i, (name, label, ..)) in COLORS.iter().enumerate() {
                let (rect, resp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
                let cc = colors(name);
                ui.painter().circle_filled(rect.center(), 12.0, cc.header);
                ui.painter().circle_stroke(rect.center(), 12.0, Stroke::new(1.0, Color32::from_black_alpha(50)));
                if note.color == *name {
                    ui.painter().circle_stroke(rect.center(), 14.0, Stroke::new(2.0, p.accent));
                    ui.painter().text(rect.center(), Align2::CENTER_CENTER, icons::CHECK, FontId::proportional(13.0), cc.text);
                }
                if resp.on_hover_text(*label).clicked() && note.color != *name {
                    note.color = name.to_string();
                    actions.push(Action::Changed);
                }
                if i % 4 == 3 {
                    ui.end_row();
                }
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            let label = note.font.clone().unwrap_or_else(|| "Default font".into());
            let short: String = if label.chars().count() > 14 { label.chars().take(13).chain(std::iter::once('…')).collect() } else { label.clone() };
            if ui.button(short).on_hover_text("Choose a font for this note").clicked() {
                actions.push(Action::Font);
                ui.close();
            }
            if note.font.is_some() && ui.small_button(icons::X).on_hover_text("Back to the default font").clicked() {
                note.font = None;
                actions.push(Action::Changed);
            }
        });
        ui.horizontal(|ui| {
            let i = FONT_SIZES.iter().enumerate().min_by_key(|(_, s)| (**s as i32 - note.font_size as i32).abs()).map(|(i, _)| i).unwrap_or(3);
            if ui.add_enabled(i > 0, egui::Button::new("A−")).on_hover_text("Smaller text").on_disabled_hover_text("Smaller text — this is the smallest size").clicked() {
                note.font_size = FONT_SIZES[i - 1];
                actions.push(Action::Changed);
            }
            if ui.add_enabled(i + 1 < FONT_SIZES.len(), egui::Button::new("A+")).on_hover_text("Bigger text").on_disabled_hover_text("Bigger text — this is the biggest size").clicked() {
                note.font_size = FONT_SIZES[i + 1];
                actions.push(Action::Changed);
            }
            if env.theme_ok && ui.button(icons::PALETTE).on_hover_text("Theme: colors for Leaf's menus and windows. Notes keep their own colors.").clicked() {
                actions.push(Action::Theme);
                ui.close();
            }
        });
        ui.separator();
        let mut on = env.autostart;
        if ui.checkbox(&mut on, "Start at login").changed() {
            actions.push(Action::Autostart(on));
        }
    });
}

