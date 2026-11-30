//! The tweak panel: every number in `tweak::Tweaks` as a tree of draggable
//! rows. [`] opens it anywhere.

use super::msg::Msg;
use super::widgets::*;
use crate::tweak::{self, Regen};
use glam::{Vec2, Vec4};
use std::collections::BTreeSet;
use std::rc::Rc;

// DECISION tweak-panel [deliberate]: The tweak panel lists every tweak as a folding tree down the right of the screen. Drag a row sideways to change its value (Shift for fine steps), right-click it to reset it; changed values show in gold, and hovering shows the knob's notes and default. Live groups change as you drag; content waits for you to let go, then rebuilds; galaxy numbers wait for NEW GALAXY.
//   why: the player wants to set the game's numbers by hand, by feel, rather than have them decided in code.
/// The panel's own state, kept in the `View`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TweakPanel {
    /// Unfolded groups, by path.
    pub open: BTreeSet<Rc<str>>,
    /// First line shown.
    pub scroll: usize,
}

/// A line of the tree.
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Group { path: Rc<str>, depth: usize, open: bool },
    Knob { index: usize, depth: usize },
}

/// The tree's visible lines: groups, and the knobs of unfolded groups.
pub fn lines(p: &TweakPanel) -> Vec<Line> {
    let mut out = vec![];
    let mut last: Vec<String> = vec![];
    for (index, slot) in tweak::layout().iter().enumerate() {
        let segs: Vec<&str> = slot.path.split('.').collect();
        let groups = segs.len() - 1;
        let prefix = |d: usize| -> Rc<str> { segs[..=d].join(".").into() };
        let shown = |d: usize| (0..d).all(|a| p.open.contains(&prefix(a)));
        let common = segs[..groups].iter().zip(&last).take_while(|(a, b)| **a == b.as_str()).count();
        out.extend((common..groups).filter(|&d| shown(d)).map(|d| Line::Group { open: p.open.contains(&prefix(d)), path: prefix(d), depth: d }));
        if shown(groups) {
            out.push(Line::Knob { index, depth: groups })
        }
        last = segs[..groups].iter().map(|s| s.to_string()).collect();
    }
    out
}

/// Where the panel sits.
pub fn rect(sc: &Screen) -> Rect {
    let w = 230.0 * sc.s;
    Rect::new(sc.w - w - 8.0 * sc.s, 8.0 * sc.s, w, sc.h - 16.0 * sc.s)
}

/// How many tree lines fit under the header and over the notes.
fn rows(sc: &Screen) -> usize {
    let r = rect(sc);
    ((r.h - sc.line() * 6.0) / sc.line()).max(1.0) as usize
}

pub fn clamp_scroll(p: &TweakPanel, sc: &Screen) -> usize {
    p.scroll.min(lines(p).len().saturating_sub(rows(sc)))
}

fn fmt(v: f32, integer: bool) -> String {
    if integer { format!("{v:.0}") } else { format!("{v}") }
}

pub fn view(p: &TweakPanel, sc: &Screen) -> Vec<Widget> {
    let s = sc.s;
    let l = sc.line();
    let r = rect(sc);
    let mut v: Vec<Widget> = panel(r).into();
    v.push(Widget::Blocker { r });
    v.push(text(r.x + 4.0 * s, r.y + 3.0 * s, "TWEAKS", ACCENT));
    let saves = if tweak::SAVES { "SAVED TO TWEAKS.RON" } else { "WEB: NOT SAVED" };
    v.push(text(r.x + 46.0 * s, r.y + 3.0 * s, saves, DIM));
    let stale = tweak::galaxy_stale();
    let regen = Rect::new(r.x + r.w - 64.0 * s, r.y + 2.0 * s, 60.0 * s, l);
    v.push(button(regen, if stale { "NEW GALAXY!" } else { "NEW GALAXY" }, Msg::Regenerate, true));

    let values = tweak::values();
    let layout = tweak::layout();
    let top = r.y + l * 1.6;
    let indent = 7.0 * s;
    let all = lines(p);
    let scroll = clamp_scroll(p, sc);
    let mut hovered = None;
    for (n, line) in all.iter().skip(scroll).take(rows(sc)).enumerate() {
        let y = top + l * n as f32;
        let row = Rect::new(r.x + 2.0 * s, y, r.w - 4.0 * s, l);
        if row.contains(sc.mouse) {
            v.push(Widget::Fill { r: row, c: Vec4::new(0.3, 0.7, 0.85, 0.12) });
        }
        match line {
            Line::Group { path, depth, open } => {
                let name = path.rsplit('.').next().unwrap_or(path);
                let regen = match (depth, tweak::Tweaks::regen(path)) {
                    (0, Regen::Models) => "  (REBUILDS)",
                    (0, Regen::Galaxy) => "  (NEW GALAXY)",
                    _ => "",
                };
                let label = format!("{} {}{regen}", if *open { "-" } else { "+" }, name.to_uppercase());
                v.push(text(r.x + 4.0 * s + indent * *depth as f32, y + 1.5 * s, label, ACCENT));
                v.push(Widget::Hot { r: row, msg: Msg::TweakFold(path.clone()) });
            }
            &Line::Knob { index, depth } => {
                let slot = &layout[index];
                let value = values[index];
                let name = slot.path.rsplit('.').next().unwrap_or(&slot.path);
                let changed = value != slot.default;
                v.push(text(r.x + 4.0 * s + indent * depth as f32, y + 1.5 * s, name, if changed { TEXT } else { DIM }));
                let shown = fmt(value, slot.integer);
                v.push(text(r.x + r.w - 6.0 * s - sc.text_w(&shown, 1.0), y + 1.5 * s, shown, if changed { GOLD } else { TEXT }));
                v.push(Widget::Knob { r: row, index: index as u32 });
                if row.contains(sc.mouse) {
                    hovered = Some(index)
                }
            }
        }
    }
    // Notes on the knob under the pointer, or how to work the panel.
    let notes: Vec<String> = match hovered {
        Some(i) => {
            let slot = &layout[i];
            let doc = slot.doc.lines().map(str::trim).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ");
            [slot.path.to_uppercase(), format!("DEFAULT {}  (RIGHT-CLICK RESETS)", fmt(slot.default, slot.integer))].into_iter().chain(wrap(&doc, sc, r.w - 8.0 * s)).collect()
        }
        None => ["DRAG A ROW SIDEWAYS  (SHIFT: FINE)".into(), "RIGHT-CLICK: DEFAULT   WHEEL: SCROLL".into(), "[`] CLOSES".into()].into(),
    };
    let base = r.y + r.h - l * 4.2;
    v.push(Widget::Fill { r: Rect::new(r.x + 2.0 * s, base - 2.0 * s, r.w - 4.0 * s, 1.0 * s), c: EDGE });
    v.extend(notes.into_iter().take(4).enumerate().map(|(i, t)| text(r.x + 4.0 * s, base + l * i as f32, t, DIM)));
    v
}

/// Greedy word wrap to a pixel width.
fn wrap(t: &str, sc: &Screen, width: f32) -> Vec<String> {
    t.split_whitespace().fold(vec![], |mut lines: Vec<String>, word| {
        match lines.last_mut() {
            Some(last) if sc.text_w(&format!("{last} {word}"), 1.0) <= width => {
                last.push(' ');
                last.push_str(word)
            }
            _ => lines.push(word.to_string()),
        }
        lines
    })
}

/// How far one pixel of drag moves knob `i`.
pub fn step(i: usize) -> f32 {
    let slot = &tweak::layout()[i];
    let base = if slot.default != 0.0 { slot.default.abs() } else { 1.0 };
    if slot.integer { (base * 0.004).max(1.0 / 12.0) } else { base * 0.004 }
}

/// Is the pointer over the open panel?
pub fn over(p: Option<&TweakPanel>, sc: &Screen, at: Vec2) -> bool {
    p.is_some() && rect(sc).contains(at)
}
