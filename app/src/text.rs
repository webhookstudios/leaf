// Copyright (c) 2026 Kaleb Schuster, MIT License
//! Formatting inside a note: bold, underline and bigger or smaller words, kept as runs of
//! character offsets (the `tags` list in notes.json).

use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontFamily, FontId, Stroke};

pub type Run = (usize, usize, String);

/// Word sizes, relative to the note's text size. The names match 1.x's (`scale-1.25`).
pub const SCALES: [(f32, &str); 7] =
    [(0.7, "scale-0.7"), (0.85, "scale-0.85"), (1.0, ""), (1.25, "scale-1.25"), (1.5, "scale-1.5"), (2.0, "scale-2.0"), (2.6, "scale-2.6")];

/// Line spacing, as a multiple of the text size (close to 1.x's).
const LINE: f32 = 1.3;

pub const BOLD: &str = "bold";
pub const UNDERLINE: &str = "underline";

fn is_known(name: &str) -> bool {
    name == BOLD || name == UNDERLINE || SCALES.iter().any(|(_, n)| !n.is_empty() && *n == name)
}

fn scale_of(name: &str) -> Option<f32> {
    SCALES.iter().find(|(_, n)| !n.is_empty() && *n == name).map(|(s, _)| *s)
}

/// Drops runs that are empty, out of range or unknown, and joins touching runs of the same kind.
pub fn clean(runs: &mut Vec<Run>, len: usize) {
    runs.retain(|(s, e, n)| s < e && *e <= len && is_known(n));
    runs.sort_by(|a, b| a.2.cmp(&b.2).then(a.0.cmp(&b.0)));
    let mut out: Vec<Run> = Vec::with_capacity(runs.len());
    for r in runs.drain(..) {
        if let Some(last) = out.last_mut() {
            if last.2 == r.2 && r.0 <= last.1 {
                last.1 = last.1.max(r.1);
                continue;
            }
        }
        out.push(r);
    }
    out.sort_by(|a, b| a.0.cmp(&b.0).then(a.2.cmp(&b.2)));
    *runs = out;
}

/// Moves the runs along after the text changed from `old` to `new`. Text typed inside a run
/// joins it; text typed at either end of a run doesn't (the same as 1.x).
pub fn follow_edit(runs: &mut Vec<Run>, old: &str, new: &str) {
    if old == new {
        return;
    }
    let a: Vec<char> = old.chars().collect();
    let b: Vec<char> = new.chars().collect();
    let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let max_suffix = a.len().min(b.len()) - prefix;
    let suffix = a.iter().rev().zip(b.iter().rev()).take(max_suffix).take_while(|(x, y)| x == y).count();
    let del_end = a.len() - suffix; // removed: prefix..del_end of old
    let inserted = b.len() - suffix - prefix; // added at prefix
    let removed = del_end - prefix;
    for r in runs.iter_mut() {
        let shift = |x: usize| {
            if x <= prefix {
                x
            } else if x >= del_end {
                x - removed
            } else {
                prefix
            }
        };
        r.0 = shift(r.0);
        r.1 = shift(r.1);
        if inserted > 0 {
            if r.0 < prefix && prefix < r.1 {
                r.1 += inserted;
            } else if prefix <= r.0 {
                r.0 += inserted;
                r.1 += inserted;
            }
        }
    }
    clean(runs, b.len());
}

fn covered(runs: &[Run], name: &str, s: usize, e: usize) -> bool {
    let mut at = s;
    let mut spans: Vec<(usize, usize)> = runs.iter().filter(|r| r.2 == name).map(|r| (r.0, r.1)).collect();
    spans.sort();
    for (rs, re) in spans {
        if rs <= at && re > at {
            at = re;
        }
        if at >= e {
            return true;
        }
    }
    at >= e
}

fn remove(runs: &mut Vec<Run>, name: &str, s: usize, e: usize) {
    let mut out = Vec::with_capacity(runs.len() + 1);
    for r in runs.drain(..) {
        if r.2 != name || r.1 <= s || r.0 >= e {
            out.push(r);
            continue;
        }
        if r.0 < s {
            out.push((r.0, s, r.2.clone()));
        }
        if r.1 > e {
            out.push((e, r.1, r.2));
        }
    }
    *runs = out;
}

/// Bold or underline on the selected characters: off if all of them have it, else on.
pub fn toggle(runs: &mut Vec<Run>, name: &str, s: usize, e: usize, len: usize) {
    if s >= e {
        return;
    }
    if covered(runs, name, s, e) {
        remove(runs, name, s, e);
    } else {
        runs.push((s, e, name.to_string()));
    }
    clean(runs, len);
}

/// The word size at a character (1.0 when it has none).
pub fn scale_at(runs: &[Run], at: usize) -> f32 {
    runs.iter().filter(|r| r.0 <= at && at < r.1).find_map(|r| scale_of(&r.2)).unwrap_or(1.0)
}

/// One step bigger (+1) or smaller (-1), starting from the size of the first selected character.
pub fn step_scale(runs: &mut Vec<Run>, s: usize, e: usize, delta: i32, len: usize) {
    if s >= e {
        return;
    }
    let cur = scale_at(runs, s);
    let i = SCALES.iter().enumerate().min_by(|a, b| (a.1.0 - cur).abs().total_cmp(&(b.1.0 - cur).abs())).map(|(i, _)| i).unwrap_or(2);
    let j = (i as i32 + delta).clamp(0, SCALES.len() as i32 - 1) as usize;
    for (_, n) in SCALES {
        if !n.is_empty() {
            remove(runs, n, s, e);
        }
    }
    if !SCALES[j].1.is_empty() {
        runs.push((s, e, SCALES[j].1.to_string()));
    }
    clean(runs, len);
}

/// The fonts a note's text uses.
#[derive(Clone)]
pub struct Faces {
    pub regular: FontFamily,
    pub bold: FontFamily,
}

/// Lays the text out with its formatting.
pub fn layout(text: &str, runs: &[Run], faces: &Faces, size: f32, color: Color32, wrap: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap;
    // Every place a run starts or ends, as character offsets.
    let n = text.chars().count();
    let mut cuts: Vec<usize> = runs.iter().flat_map(|r| [r.0.min(n), r.1.min(n)]).collect();
    cuts.push(0);
    cuts.push(n);
    cuts.sort_unstable();
    cuts.dedup();
    let bytes: Vec<usize> = text.char_indices().map(|(b, _)| b).chain(std::iter::once(text.len())).collect();
    for w in cuts.windows(2) {
        let (s, e) = (w[0], w[1]);
        if s == e {
            continue;
        }
        let on = |name: &str| runs.iter().any(|r| r.2 == name && r.0 <= s && e <= r.1);
        let scale = scale_at(runs, s);
        let family = if on(BOLD) { faces.bold.clone() } else { faces.regular.clone() };
        let fmt = TextFormat {
            font_id: FontId::new(size * scale, family),
            line_height: Some(size * scale * LINE),
            color,
            underline: if on(UNDERLINE) { Stroke::new((size * scale / 13.0).max(1.0), color) } else { Stroke::NONE },
            ..Default::default()
        };
        job.append(&text[bytes[s]..bytes[e]], 0.0, fmt);
    }
    if n == 0 {
        // Gives an empty note a cursor of the right height.
        job.append("", 0.0, TextFormat { font_id: FontId::new(size, faces.regular.clone()), line_height: Some(size * LINE), color, ..Default::default() });
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(s: usize, e: usize, n: &str) -> Run {
        (s, e, n.to_string())
    }

    #[test]
    fn typing_inside_a_run_grows_it_but_not_at_its_ends() {
        let mut runs = vec![r(2, 5, BOLD)];
        follow_edit(&mut runs, "abcdefg", "abcXdefg");
        assert_eq!(runs, vec![r(2, 6, BOLD)]);
        follow_edit(&mut runs, "abcXdefg", "abYcXdefg");
        assert_eq!(runs, vec![r(3, 7, BOLD)]);
        follow_edit(&mut runs, "abYcXdefg", "abYcXdeZfg");
        assert_eq!(runs, vec![r(3, 7, BOLD)]);
    }

    #[test]
    fn deleting_shrinks_or_drops_runs() {
        let mut runs = vec![r(2, 5, BOLD), r(6, 8, UNDERLINE)];
        follow_edit(&mut runs, "0123456789", "01789");
        assert_eq!(runs, vec![r(2, 3, UNDERLINE)]);
        let mut runs = vec![r(1, 3, BOLD)];
        follow_edit(&mut runs, "héllo wörld", "héllo");
        assert_eq!(runs, vec![r(1, 3, BOLD)]);
    }

    #[test]
    fn replacing_a_selection() {
        let mut runs = vec![r(0, 10, BOLD)];
        follow_edit(&mut runs, "aaaaaaaaaa", "aaaXaaa");
        assert_eq!(runs, vec![r(0, 7, BOLD)]);
    }

    #[test]
    fn toggling_and_scaling() {
        let mut runs = vec![];
        toggle(&mut runs, BOLD, 2, 6, 10);
        toggle(&mut runs, BOLD, 4, 8, 10);
        assert_eq!(runs, vec![r(2, 8, BOLD)]);
        toggle(&mut runs, BOLD, 3, 5, 10);
        assert_eq!(runs, vec![r(2, 3, BOLD), r(5, 8, BOLD)]);
        step_scale(&mut runs, 0, 4, 1, 10);
        assert_eq!(scale_at(&runs, 0), 1.25);
        step_scale(&mut runs, 0, 4, 1, 10);
        assert_eq!(scale_at(&runs, 3), 1.5);
        step_scale(&mut runs, 0, 4, -2, 10);
        assert!(runs.iter().all(|x| !x.2.starts_with("scale")));
        step_scale(&mut runs, 0, 4, -5, 10);
        assert_eq!(scale_at(&runs, 1), 0.7);
    }

    #[test]
    fn layout_splits_on_every_run_edge() {
        let faces = Faces { regular: FontFamily::Proportional, bold: FontFamily::Monospace };
        let job = layout("añb cd", &[r(1, 3, BOLD), r(2, 6, "scale-2.0")], &faces, 10.0, Color32::BLACK, 100.0);
        let parts: Vec<&str> = job.sections.iter().map(|s| &job.text[s.byte_range.start.0..s.byte_range.end.0]).collect();
        assert_eq!(parts, vec!["a", "ñ", "b", " cd"]);
        assert_eq!(job.sections[2].format.font_id.size, 20.0);
        assert_eq!(job.sections[2].format.font_id.family, FontFamily::Monospace);
    }
}
