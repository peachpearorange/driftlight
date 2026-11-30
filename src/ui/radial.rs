//! Radial menus: hold the left button on something and its commands unfold
//! in a ring round the pointer. An item with choices of its own (ranges to
//! orbit at, say) opens an outer ring over its own sector.
//!
//! Pure: `items` says what's on offer, `hit` where the pointer is, `view`
//! draws it and `release` turns a button release into messages.

use super::msg::Msg;
use super::view::fmt_dist;
use super::widgets::*;
use crate::sim::combat::hostile;
use crate::sim::world::*;
use glam::{Vec2, Vec4};
use std::f32::consts::{PI, TAU};

// DECISION radial-menus [deliberate]: Pressing the left button on a contact, an overview row or a map object opens an EVE-style radial menu round the pointer at once (it fades in over a tenth of a second, so a quick click barely shows it). Drag onto an item and let go to pick it; items with choices (orbit, keep-range and warp distances) unfold an outer ring over their own sector when hovered, and letting go on the item itself takes its default. Letting go where you pressed is a click: select it (twice quickly: fly to it, or centre the map on it). Letting go outside closes it. Empty space in flight needs a half-second hold, so dragging to look round still works. (tweaks: radial.*)
//   why: the player asked for menus with no hold delay that act on release, not release-then-click.
//   alt: a quarter-second hold, with the menu staying open for a click (the previous scheme).
crate::tweaks! {
    pub struct Tweaks {
        /// Open space needs the left button held twice this long to open its menu, seconds.
        hold: f32 = 0.25,
        /// Two clicks on the same thing within this long are a double-click, seconds.
        double: f32 = 0.4,
        /// A pause before the menu shows, so a quick click doesn't flash one, seconds.
        delay: f32 = 0.07,
        /// The menu unfolds over this long, seconds.
        unfold: f32 = 0.14,
        /// Size the menu unfolds from, as a share of its full size.
        unfold_from: f32 = 0.55,
        /// Radius of the middle (click) zone, UI units.
        dead_zone: f32 = 15.0,
        /// Outer radius of the inner ring, UI units.
        inner: f32 = 48.0,
        /// Outer radius of the outer ring, UI units.
        outer: f32 = 86.0,
        /// Angular width of one outer-ring choice, radians.
        kid: f32 = 0.42,
    }
}

/// A pictogram for a menu item.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Glyph {
    Approach,
    Orbit,
    Range,
    Attack,
    Mine,
    Dock,
    Jump,
    Target,
    Look,
    Map,
    Stop,
    Fly,
    Warp,
    Shields,
    Centre,
    Route,
    System,
    Swap,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub label: String,
    pub glyph: Glyph,
    /// What picking it sends (empty for an item that only opens a ring).
    pub msgs: Vec<Msg>,
    /// The outer ring's choices.
    pub kids: Vec<Item>,
    /// Which choice letting go on the item itself takes.
    pub default: usize,
    pub on: bool,
}

fn item(label: &str, glyph: Glyph, msgs: Vec<Msg>) -> Item {
    Item { label: label.into(), glyph, msgs, kids: vec![], default: 0, on: true }
}

fn ring_of(label: &str, glyph: Glyph, kids: Vec<Item>, default: usize) -> Item {
    Item { label: label.into(), glyph, msgs: vec![], kids, default, on: true }
}

/// Warp-to distances: from the surface, wider round big things.
fn warp_ranges(w: &World, t: Target) -> [f32; 5] {
    if w.target_radius(t) > 2_000.0 {
        [2_000.0, 5_000.0, 10_000.0, 25_000.0, 50_000.0]
    } else {
        [0.0, 1_000.0, 5_000.0, 10_000.0, 30_000.0]
    }
}

/// Distances to offer for orbiting or keeping range: wider round big things.
fn ranges(w: &World, t: Target) -> [f32; 5] {
    if w.target_radius(t) > 2_000.0 {
        [2_000.0, 5_000.0, 10_000.0, 25_000.0, 50_000.0]
    } else {
        [500.0, 1_000.0, 2_500.0, 5_000.0, 10_000.0]
    }
}

// DECISION own-ship-menu [deliberate]: Pressing on your own ship on the map gives it its own radial: all stop, centre the view on it (and keep it there), and back to the flight view.
//   why: the player asked for their ship's radial menu on the map; the usual approach and orbit commands make no sense aimed at yourself.
/// Commands for your own ship, from the map.
fn own_items(w: &World, t: Target) -> Vec<Item> {
    let moving = w.view.autopilot || w.player_ship().is_some_and(|s| s.body.vel.length() > 1.0);
    vec![
        Item { on: moving, ..item("ALL STOP", Glyph::Stop, vec![Msg::Stop]) },
        item("FLIGHT VIEW", Glyph::Fly, vec![Msg::ToggleMap]),
        item("CENTRE VIEW", Glyph::Centre, vec![Msg::MapSelect(Some(MapSel::Object(t))), Msg::MapFocus]),
    ]
}

/// The ship commands for a target: shared by flight and the map.
fn target_items(w: &World, t: Target, on_map: bool) -> Vec<Item> {
    let me = w.player_ship();
    if on_map && t == Target::Ship(w.player.ship) {
        return own_items(w, t);
    }
    let fight = match t {
        Target::Ship(id) => me.zip(w.ships.get(&id)).is_some_and(|(m, o)| hostile(w, m, o)),
        Target::Asteroid(_) => true,
        _ => false,
    };
    let rs = ranges(w, t);
    let dist = |r: f32| fmt_dist(r).to_uppercase();
    let mut v = vec![
        item("APPROACH", Glyph::Approach, vec![Msg::Approach(t)]),
        ring_of("ORBIT", Glyph::Orbit, rs.iter().map(|&r| item(&dist(r), Glyph::Orbit, vec![Msg::Orbit(t, r)])).collect(), 1),
        ring_of("KEEP AT RANGE", Glyph::Range, rs.iter().map(|&r| item(&dist(r), Glyph::Range, vec![Msg::KeepRange(t, r)])).collect(), 1),
    ];
    let far = me.is_some_and(|m| w.target_system(t) == Some(m.system) && w.target_pos(t).is_some_and(|p| p.distance(m.body.pos) - w.target_radius(t) > crate::tweak::tweaks().world.warp_min));
    if far {
        let label = |r: f32| if r == 0.0 { "AT 0".to_string() } else { dist(r) };
        v.push(ring_of("WARP TO", Glyph::Warp, warp_ranges(w, t).iter().map(|&r| item(&label(r), Glyph::Warp, vec![Msg::WarpTo(t, r)])).collect(), 0));
    }
    if fight {
        let (label, glyph) = if matches!(t, Target::Asteroid(_)) { ("MINE", Glyph::Mine) } else { ("ATTACK", Glyph::Attack) };
        v.push(item(label, glyph, vec![Msg::Engage(t)]));
    }
    match t {
        Target::Station(_) => v.push(item("DOCK", Glyph::Dock, vec![Msg::DockAt(t)])),
        Target::Gate(_) => v.push(item("JUMP", Glyph::Jump, vec![Msg::Approach(t)])),
        _ => {}
    }
    v.push(Item { on: w.view.target != Some(t), ..item("SET TARGET", Glyph::Target, vec![Msg::SetTarget(t)]) });
    if let Target::Ship(id) = t {
        v.push(item("TAKE OVER", Glyph::Swap, vec![Msg::MindSwap(id)]));
    }
    if on_map {
        v.push(item("CENTRE VIEW", Glyph::Centre, vec![Msg::MapSelect(Some(MapSel::Object(t))), Msg::MapFocus]));
    } else {
        v.push(item("LOOK AT", Glyph::Look, vec![Msg::LookAt(t)]));
        v.push(item("SHOW ON MAP", Glyph::Map, vec![Msg::ShowOnMap(t)]));
    }
    v
}

/// The menu's title and its items.
pub fn items(w: &World, subject: Subject) -> (String, Vec<Item>) {
    let here = w.here();
    match subject {
        Subject::Target(t) => (w.target_name(t), target_items(w, t, false)),
        Subject::Space(dir) => (
            "OPEN SPACE".into(),
            vec![
                item("FLY THIS WAY", Glyph::Fly, vec![Msg::FlyToward(dir)]),
                item("ALL STOP", Glyph::Stop, vec![Msg::Stop]),
                item("MAP", Glyph::Map, vec![Msg::ToggleMap]),
            ],
        ),
        Subject::Map(MapSel::Object(t)) => (w.target_name(t), target_items(w, t, true)),
        Subject::Map(MapSel::System(id)) | Subject::Map(MapSel::Star(id)) => {
            let mut v = vec![];
            if id != here {
                v.push(item("PLOT ROUTE", Glyph::Route, vec![Msg::PlotRoute(id)]));
            }
            if w.view.map.scope == MapScope::Galaxy || w.view.map.sys != id {
                v.push(item("VIEW SYSTEM", Glyph::System, vec![Msg::MapShow(id)]));
            }
            let sel = if w.view.map.scope == MapScope::Galaxy { MapSel::System(id) } else { MapSel::Star(id) };
            v.push(item("CENTRE VIEW", Glyph::Centre, vec![Msg::MapSelect(Some(sel)), Msg::MapFocus]));
            if w.view.map.scope == MapScope::System {
                v.push(item("GALAXY", Glyph::Map, vec![Msg::MapScope(MapScope::Galaxy)]));
            }
            (format!("{} SYSTEM", w.sys(id).name), v)
        }
    }
}

/// What a click on a hot spot would do, as a radial subject.
pub fn subject_of(msg: &Msg) -> Option<Subject> {
    match msg {
        Msg::Approach(t) => Some(Subject::Target(*t)),
        Msg::MapSelect(Some(sel)) => Some(Subject::Map(*sel)),
        _ => None,
    }
}

// ---- geometry ----------------------------------------------------------------------

/// Ring radii in pixels: dead zone, inner ring, outer ring.
struct Geo {
    r0: f32,
    r1: f32,
    r2: f32,
    r3: f32,
}

/// 0 → 1 over the first `radial.unfold` seconds, easing out.
fn unfold(age: f32) -> f32 {
    let t = (age / crate::tweak::tweaks().radial.unfold).clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

fn geo(sc: &Screen, age: f32) -> Geo {
    let tw = crate::tweak::tweaks();
    let k = &tw.radial;
    let s = sc.s * (k.unfold_from + (1.0 - k.unfold_from) * unfold(age));
    Geo { r0: k.dead_zone * s, r1: k.inner * s, r2: k.inner * s, r3: k.outer * s }
}

/// Centre angle of inner item `i` of `n` (clockwise from the top; screen y
/// runs down).
fn angle(i: usize, n: usize) -> f32 {
    -PI / 2.0 + i as f32 * TAU / n as f32
}

fn kid_angle(parent: f32, j: usize, m: usize) -> f32 {
    parent + (j as f32 - (m as f32 - 1.0) * 0.5) * crate::tweak::tweaks().radial.kid
}

fn wrap(a: f32) -> f32 {
    (a + PI).rem_euclid(TAU) - PI
}

/// Where the pointer is on an open menu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    Centre,
    Inner(usize),
    Outer(usize, usize),
    Outside,
}

pub fn hit(w: &World, sc: &Screen, r: &Radial, p: Vec2) -> Hit {
    let (_, items) = items(w, r.subject);
    let n = items.len().max(1);
    let g = geo(sc, 1.0);
    let d = p - r.at;
    let dist = d.length();
    let a = d.y.atan2(d.x);
    if dist < g.r0 {
        return Hit::Centre;
    }
    if dist < g.r2 {
        let i = ((wrap(a - angle(0, n)) / (TAU / n as f32)).round() as i32).rem_euclid(n as i32) as usize;
        return Hit::Inner(i);
    }
    if let Some(e) = r.expanded.map(|e| e as usize).filter(|&e| e < items.len()) {
        let m = items[e].kids.len();
        if dist < g.r3 + 6.0 * sc.s && m > 0 {
            let off = wrap(a - angle(e, n)) / crate::tweak::tweaks().radial.kid + (m as f32 - 1.0) * 0.5;
            let j = off.round();
            if j >= 0.0 && (j as usize) < m {
                return Hit::Outer(e, j as usize);
            }
        }
    }
    Hit::Outside
}

/// Hovering an item with choices opens its outer ring; hovering one
/// without closes it.
pub fn hover(w: &World, sc: &Screen, p: Vec2) -> Option<Msg> {
    let r = w.view.radial?;
    let (_, items) = items(w, r.subject);
    match hit(w, sc, &r, p) {
        Hit::Inner(i) if !items[i].kids.is_empty() && r.expanded != Some(i as u8) => Some(Msg::RadialExpand(Some(i as u8))),
        Hit::Inner(i) if items[i].kids.is_empty() && r.expanded.is_some() => Some(Msg::RadialExpand(None)),
        // Back into the middle lets go of an open ring too.
        Hit::Centre if r.expanded.is_some() => Some(Msg::RadialExpand(None)),
        _ => None,
    }
}

/// What a plain click (or a double-click) on the subject does.
pub fn click(subject: Subject, double: bool) -> Vec<Msg> {
    match (subject, double) {
        (Subject::Target(t), false) => vec![Msg::SetTarget(t)],
        (Subject::Target(t), true) => vec![Msg::Approach(t)],
        (Subject::Map(sel), false) => vec![Msg::MapSelect(Some(sel))],
        (Subject::Map(sel), true) => vec![Msg::MapSelect(Some(sel)), Msg::MapFocus],
        (Subject::Space(_), _) => vec![],
    }
}

/// A left-button release at `p`: pick the item under it (an item with a
/// ring takes its default), click if it's where the press was (`double` if
/// it's the second click in a row), close otherwise.
pub fn release(w: &World, sc: &Screen, p: Vec2, double: bool) -> Vec<Msg> {
    let Some(r) = w.view.radial else { return vec![] };
    let (_, items) = items(w, r.subject);
    let close = || vec![Msg::RadialClose];
    let pick = |it: &Item| if it.on && !it.msgs.is_empty() { it.msgs.iter().cloned().chain([Msg::RadialClose]).collect() } else { close() };
    match hit(w, sc, &r, p) {
        Hit::Centre => std::iter::once(Msg::RadialClose).chain(click(r.subject, double)).collect(),
        Hit::Inner(i) if !items[i].kids.is_empty() => items[i].kids.get(items[i].default).map_or_else(close, pick),
        Hit::Inner(i) => pick(&items[i]),
        Hit::Outer(i, j) => pick(&items[i].kids[j]),
        _ => close(),
    }
}

// ---- drawing -----------------------------------------------------------------------

/// An annular wedge as a fan of thin quads (drawn as lines would leave
/// seams, so it's `Widget::Arc`).
fn wedge(at: Vec2, r0: f32, r1: f32, a0: f32, a1: f32, inner: Vec4, outer: Vec4) -> Widget {
    Widget::Arc { at, r0, r1, a0, a1, inner, outer }
}

fn arc_line(out: &mut Vec<Widget>, at: Vec2, r: f32, a0: f32, a1: f32, c: Vec4, width: f32) {
    let n = (((a1 - a0).abs() * r / 6.0) as usize).clamp(3, 64);
    for k in 0..n {
        let (b0, b1) = (a0 + (a1 - a0) * k as f32 / n as f32, a0 + (a1 - a0) * (k + 1) as f32 / n as f32);
        out.push(line(at + Vec2::new(b0.cos(), b0.sin()) * r, at + Vec2::new(b1.cos(), b1.sin()) * r, c, width));
    }
}

/// A little line drawing for each command, `u` pixels to a unit.
fn glyph(out: &mut Vec<Widget>, g: Glyph, c: Vec2, u: f32, col: Vec4) {
    let w = u * 0.22;
    let mut seg = |a: (f32, f32), b: (f32, f32)| out.push(line(c + Vec2::new(a.0, a.1) * u, c + Vec2::new(b.0, b.1) * u, col, w));
    match g {
        Glyph::Approach => {
            seg((-0.9, 0.0), (0.5, 0.0));
            seg((0.5, 0.0), (0.1, -0.4));
            seg((0.5, 0.0), (0.1, 0.4));
            seg((0.9, -0.6), (0.9, 0.6));
        }
        Glyph::Fly => {
            seg((-0.8, 0.5), (0.7, -0.5));
            seg((0.7, -0.5), (0.15, -0.5));
            seg((0.7, -0.5), (0.6, 0.05));
        }
        Glyph::Orbit | Glyph::Centre | Glyph::Look | Glyph::Attack | Glyph::Map | Glyph::System | Glyph::Swap => {}
        Glyph::Range => {
            seg((-0.9, -0.5), (-0.9, 0.5));
            seg((0.9, -0.5), (0.9, 0.5));
            seg((-0.6, 0.0), (0.6, 0.0));
            seg((-0.6, 0.0), (-0.3, -0.25));
            seg((-0.6, 0.0), (-0.3, 0.25));
            seg((0.6, 0.0), (0.3, -0.25));
            seg((0.6, 0.0), (0.3, 0.25));
        }
        Glyph::Mine => {
            seg((-0.8, 0.8), (0.2, -0.2));
            seg((0.0, -0.6), (0.6, -0.6));
            seg((0.6, -0.6), (0.6, 0.0));
            seg((0.6, 0.0), (0.0, 0.0));
            seg((0.0, 0.0), (0.0, -0.6));
        }
        Glyph::Dock => {
            seg((-0.3, -0.8), (0.8, -0.8));
            seg((0.8, -0.8), (0.8, 0.8));
            seg((0.8, 0.8), (-0.3, 0.8));
            seg((-0.9, 0.0), (0.3, 0.0));
            seg((0.3, 0.0), (0.0, -0.3));
            seg((0.3, 0.0), (0.0, 0.3));
        }
        Glyph::Jump => {
            seg((-0.9, 0.0), (0.9, 0.0));
            seg((0.9, 0.0), (0.55, -0.35));
            seg((0.9, 0.0), (0.55, 0.35));
        }
        Glyph::Target => {
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                seg((0.8 * sx, 0.8 * sy), (0.35 * sx, 0.8 * sy));
                seg((0.8 * sx, 0.8 * sy), (0.8 * sx, 0.35 * sy));
            }
        }
        Glyph::Stop => {
            for (a, b) in [((-0.6, -0.6), (0.6, -0.6)), ((0.6, -0.6), (0.6, 0.6)), ((0.6, 0.6), (-0.6, 0.6)), ((-0.6, 0.6), (-0.6, -0.6))] {
                seg(a, b);
            }
        }
        Glyph::Warp => {
            for x in [-0.5, 0.1] {
                seg((x, -0.6), (x + 0.5, 0.0));
                seg((x + 0.5, 0.0), (x, 0.6));
            }
        }
        Glyph::Shields => {
            seg((-0.7, -0.6), (0.0, -0.85));
            seg((0.0, -0.85), (0.7, -0.6));
            seg((0.7, -0.6), (0.55, 0.3));
            seg((0.55, 0.3), (0.0, 0.85));
            seg((0.0, 0.85), (-0.55, 0.3));
            seg((-0.55, 0.3), (-0.7, -0.6));
        }
        Glyph::Route => {
            seg((-0.8, 0.6), (-0.1, -0.1));
            seg((-0.1, -0.1), (0.3, 0.3));
            seg((0.3, 0.3), (0.8, -0.6));
        }
    }
    // The round ones.
    match g {
        Glyph::Orbit => {
            arc_line(out, c, u * 0.8, 0.0, TAU, col, w);
            out.push(disc(c + Vec2::new(0.8, 0.0).rotate(Vec2::from_angle(-0.8)) * u, u * 0.22, col, col));
            out.push(disc(c, u * 0.15, col, col));
        }
        Glyph::Centre => {
            arc_line(out, c, u * 0.75, 0.0, TAU, col, w);
            arc_line(out, c, u * 0.3, 0.0, TAU, col, w);
        }
        Glyph::Look => {
            arc_line(out, c + Vec2::new(0.0, 0.7) * u, u * 1.1, -2.2, -0.94, col, w);
            arc_line(out, c - Vec2::new(0.0, 0.7) * u, u * 1.1, 0.94, 2.2, col, w);
            out.push(disc(c, u * 0.25, col, col));
        }
        Glyph::Attack => {
            arc_line(out, c, u * 0.6, 0.0, TAU, col, w);
            for d in [Vec2::X, Vec2::Y, -Vec2::X, -Vec2::Y] {
                out.push(line(c + d * u * 0.3, c + d * u * 0.95, col, w));
            }
        }
        Glyph::Map => {
            arc_line(out, c, u * 0.8, 0.0, TAU, col, w);
            out.push(line(c - Vec2::new(0.8, 0.0) * u, c + Vec2::new(0.8, 0.0) * u, col, w));
            arc_line(out, c + Vec2::new(-0.9, 0.0) * u, u * 1.2, -0.72, 0.72, col, w);
            arc_line(out, c + Vec2::new(0.9, 0.0) * u, u * 1.2, PI - 0.72, PI + 0.72, col, w);
        }
        Glyph::Swap => {
            // Two arrows chasing each other round.
            arc_line(out, c, u * 0.75, PI + 0.35, TAU - 0.35, col, w);
            arc_line(out, c, u * 0.75, 0.35, PI - 0.35, col, w);
            for a in [-0.35f32, PI - 0.35] {
                let tip = c + Vec2::from_angle(a) * u * 0.75;
                let back = Vec2::from_angle(a - 0.5);
                out.push(line(tip, tip - back.perp() * u * 0.4 + back * u * 0.1, col, w));
                out.push(line(tip, tip - Vec2::from_angle(a).perp() * u * 0.1 - Vec2::from_angle(a) * u * 0.35, col, w));
            }
        }
        Glyph::System => {
            out.push(disc(c, u * 0.3, col, col));
            arc_line(out, c, u * 0.85, 0.0, TAU, col.with_w(col.w * 0.7), w);
            out.push(disc(c + Vec2::new(0.85, 0.0).rotate(Vec2::from_angle(0.9)) * u, u * 0.16, col, col));
        }
        _ => {}
    }
}

pub fn view(w: &World, sc: &Screen) -> Vec<Widget> {
    let Some(r) = w.view.radial else { return vec![] };
    let (title, items) = items(w, r.subject);
    let n = items.len().max(1);
    let s = sc.s;
    let tw = crate::tweak::tweaks();
    let wide = tw.radial.kid;
    // A beat before showing, so a quick click doesn't flash a menu.
    let age = (r.age - tw.radial.delay).max(0.0);
    let k = unfold(age);
    let g = geo(sc, age);
    let at = r.at;
    let fade = |c: Vec4| c.with_w(c.w * k);
    let hover = hit(w, sc, &r, sc.mouse);
    let mut v = vec![];
    // A dark halo behind it all, so it reads over anything.
    let reach = if r.expanded.is_some() { g.r3 } else { g.r1 };
    v.push(disc(at, reach + 14.0 * s, fade(Vec4::new(0.0, 0.02, 0.04, 0.55)), Vec4::ZERO));
    let half = PI / n as f32;
    // DECISION radial-seams [deliberate]: The radial menu's wedges meet edge to edge, inner ring against outer ring too, with a hairline seam between neighbours instead of a gap.
    //   why: the player asked for the gaps to go.
    let gap = 0.0;
    let seam = |v: &mut Vec<Widget>, a: f32, r0: f32, r1: f32, c: Vec4| v.push(line(at + Vec2::from_angle(a) * r0, at + Vec2::from_angle(a) * r1, c, s * 0.6));
    for (i, it) in items.iter().enumerate() {
        let a = angle(i, n);
        let hot = matches!(hover, Hit::Inner(h) | Hit::Outer(h, _) if h == i);
        let (ci, co) = match (hot && it.on, it.on) {
            (true, _) => (Vec4::new(0.16, 0.42, 0.52, 0.92), Vec4::new(0.3, 0.7, 0.82, 0.95)),
            (false, true) => (Vec4::new(0.03, 0.08, 0.12, 0.85), Vec4::new(0.07, 0.17, 0.23, 0.9)),
            (false, false) => (Vec4::new(0.03, 0.04, 0.05, 0.7), Vec4::new(0.06, 0.07, 0.08, 0.75)),
        };
        v.push(wedge(at, g.r0, g.r1, a - half + gap, a + half - gap, fade(ci), fade(co)));
        arc_line(&mut v, at, g.r1, a - half + gap, a + half - gap, fade(if hot { ACCENT } else { EDGE }), s * 0.8);
        if n > 1 {
            seam(&mut v, a - half, g.r0, g.r1, fade(EDGE.with_w(EDGE.w * 0.5)));
        }
        if !it.kids.is_empty() {
            // A notch on the rim: there's more out here.
            let tip = at + Vec2::from_angle(a) * (g.r1 + 3.5 * s);
            let side = Vec2::from_angle(a).perp() * 2.5 * s;
            let base = at + Vec2::from_angle(a) * (g.r1 + 1.0 * s);
            v.push(line(base + side, tip, fade(ACCENT), s * 0.8));
            v.push(line(base - side, tip, fade(ACCENT), s * 0.8));
        }
        let mid = at + Vec2::from_angle(a) * (g.r0 + g.r1) * 0.5;
        let col = if !it.on { Vec4::new(0.4, 0.45, 0.5, 0.7) } else if hot { Vec4::ONE } else { TEXT };
        glyph(&mut v, it.glyph, mid, 7.0 * s * (0.55 + 0.45 * k), fade(col));
    }
    // The outer ring of the item that has one.
    if let Some(e) = r.expanded.map(|e| e as usize).filter(|&e| e < items.len()) {
        let kids = &items[e].kids;
        let m = kids.len();
        let pa = angle(e, n);
        for (j, kid) in kids.iter().enumerate() {
            let a = kid_angle(pa, j, m);
            let hot = hover == Hit::Outer(e, j);
            let (ci, co) = if hot { (Vec4::new(0.16, 0.42, 0.52, 0.92), Vec4::new(0.3, 0.7, 0.82, 0.95)) } else { (Vec4::new(0.04, 0.1, 0.14, 0.88), Vec4::new(0.08, 0.2, 0.26, 0.92)) };
            v.push(wedge(at, g.r2, g.r3, a - wide * 0.5 + gap, a + wide * 0.5 - gap, ci, co));
            arc_line(&mut v, at, g.r3, a - wide * 0.5 + gap, a + wide * 0.5 - gap, if hot { ACCENT } else { EDGE }, s * 0.8);
            if j > 0 {
                seam(&mut v, a - wide * 0.5, g.r2, g.r3, EDGE.with_w(EDGE.w * 0.5));
            }
            let mid = at + Vec2::from_angle(a) * (g.r2 + g.r3) * 0.5;
            let tw = sc.text_w(&kid.label, 1.0);
            v.push(text(mid.x - tw * 0.5, mid.y - 4.5 * s, kid.label.clone(), if hot { Vec4::ONE } else { TEXT }));
        }
    }
    // Labels round the outside (the expanded ring takes their place).
    for (i, it) in items.iter().enumerate() {
        if r.expanded.is_some_and(|e| e as usize != i) {
            continue;
        }
        let a = angle(i, n);
        let hot = matches!(hover, Hit::Inner(h) if h == i);
        let rad = if r.expanded == Some(i as u8) { g.r3 + 6.0 * s } else { g.r1 + 7.0 * s };
        let p = at + Vec2::from_angle(a) * rad;
        let tw = sc.text_w(&it.label, 1.0);
        let x = if a.cos() > 0.2 { p.x } else if a.cos() < -0.2 { p.x - tw } else { p.x - tw * 0.5 };
        let y = if a.sin() > 0.5 { p.y } else if a.sin() < -0.5 { p.y - 9.0 * s } else { p.y - 4.5 * s };
        let col = if !it.on { DIM.with_w(0.6) } else if hot { ACCENT } else { TEXT.with_w(0.85) };
        v.push(text(x, y, it.label.clone(), fade(col)));
    }
    // What it's all about, above the ring.
    let top = at.y - if r.expanded.is_some() { g.r3 + 6.0 * s } else { g.r1 + 7.0 * s } - 12.0 * s - sc.line() * 2.0;
    let title = super::view::clip(&title.to_uppercase(), 34);
    let tw = sc.text_w(&title, 1.0);
    v.push(Widget::Fill { r: Rect::new(at.x - tw * 0.5 - 3.0 * s, top - 2.0 * s, tw + 6.0 * s, sc.line()), c: fade(Vec4::new(0.0, 0.03, 0.06, 0.75)) });
    v.push(text(at.x - tw * 0.5, top, title, fade(ACCENT)));
    v
}
