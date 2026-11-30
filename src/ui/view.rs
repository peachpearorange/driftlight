//! `view : &World -> Vec<Widget>` — every screen as a pure function.

use super::camera::CamMats;
use super::msg::Msg;
use super::update::{contacts, may_dock, nearest_gate, nearest_station};
use super::widgets::*;
use crate::sim::combat::hostile;
use crate::sim::data::*;
use crate::sim::economy::{ask, bid, held, stock};
use crate::sim::flight::effective_stats;
use crate::sim::world::*;
use crate::sim::{crew, fleets, missions, shipyard, sites, tacs, workshop};
use glam::{Vec2, Vec4};

crate::tweaks! {
    pub struct Tweaks {
        /// How far ahead the path squares reach, seconds of flight.
        path_secs: f32 = 1.5,
        /// One path square every this many seconds of flight.
        path_every: f32 = 0.2,
        /// Path square half-size, in ship radii.
        path_size: f32 = 0.18,
        /// No path squares below this speed, m/s.
        path_min_speed: f32 = 2.0,
        /// Opacity of the nearest path square.
        path_alpha: f32 = 0.75,
        /// Most contacts bracketed at once.
        contacts: usize = 60,
        /// Single asteroids are bracketed within this range, m.
        rock_range: f32 = 2_500.0,
        /// Asteroids are listed and clickable within this range, m.
        rock_list_range: f32 = 15_000.0,
        /// Ships and other small contacts are bracketed within this range, m.
        contact_range: f32 = 6_000.0,
        /// Contacts (but rocks) are labelled within this range, m.
        label_range: f32 = 1_500.0,
        /// Contact bracket half-size, UI units.
        marker: f32 = 5.0,
        /// Selected target's bracket half-size, UI units.
        marker_selected: f32 = 9.0,
        /// An off-screen target's arrow sits this far from the centre, in screen heights.
        arrow_radius: f32 = 0.42,
        /// Models smaller than this on screen aren't click targets, UI units.
        pick_min: f32 = 6.0,
        /// Aim pip radius, UI units.
        aim_pip: f32 = 3.5,
        /// Rows in the overview.
        overview_rows: usize = 14,
        /// Messages on screen at once.
        notes: usize = 5,
        /// A message stays this long, seconds (fading over the end).
        note_life: f32 = 14.0,
        /// A message fades out over its last this many seconds.
        note_fade: f32 = 4.0,
    }
}

pub fn view(w: &World, sc: &Screen, cam: &CamMats) -> Vec<Widget> {
    let mut out = match (w.view.showroom, w.view.mode) {
        (Some(i), _) => showroom(w, sc, i),
        (None, Mode::Flight) => flight(w, sc, cam),
        (None, Mode::Map) => super::map::view(w, sc),
        (None, Mode::Docked { station, tab }) => docked(w, sc, station, tab),
        (None, Mode::Dead { .. }) => dead(w, sc),
    };
    if w.view.showroom.is_none() {
        out.extend(notes(w, sc));
        out.extend(super::radial::view(w, sc));
    }
    out.extend(w.view.tweaks.iter().flat_map(|p| super::tweaks::view(p, sc)));
    out
}

pub(crate) fn fmt_dist(d: f32) -> String {
    if d >= 10_000.0 { format!("{:.0}km", d / 1000.0) } else if d >= 1000.0 { format!("{:.1}km", d / 1000.0) } else { format!("{:.0}m", d) }
}

/// The controls the autopilot would give `s` for what it's doing now, as far
/// as they depend only on the ship (a held heading, an orbit or range, a
/// straight approach in this system); `None` keeps the ship's own.
fn autopilot_steer(w: &World, s: &Ship) -> Option<Controls> {
    use crate::sim::ai;
    if !w.view.autopilot || w.view.engage {
        return None;
    }
    let speed = s.stats().speed;
    if let Some(dir) = w.view.heading {
        let aligned = dir.dot(s.body.forward());
        return Some(Controls { thrust: glam::Vec3::new(0.0, 0.0, -aligned.max(0.0).powi(2)), turn: ai::face(&s.body, dir), ..Controls::default() });
    }
    let t = w.view.target?;
    if w.target_system(t)? != s.system {
        return None;
    }
    let tp = w.target_pos(t)?;
    if let Some(k) = w.view.keep {
        return Some(crate::sim::step::keep_station(s, tp, w.target_radius(t), k, false));
    }
    let (sys, pos, stop) = crate::sim::step::autopilot_goal(w)?;
    (sys == s.system && w.view.route.is_empty()).then(|| ai::arrive(&s.body, speed, pos, stop, false))
}

/// Squares along the path the ship will really fly: its flight model run
/// ahead with the controls it has now (or its autopilot's). Real squares in
/// space, square to the path, so they shrink with distance as the ship does.
fn path_markers(w: &World, me: &Ship, cam: &CamMats, sc: &Screen) -> Vec<Widget> {
    let tw = crate::tweak::tweaks();
    let k = &tw.hud;
    if me.body.vel.length() < k.path_min_speed || me.warp.is_some() {
        return vec![];
    }
    let r = me.stats().radius.max(4.0);
    let half = r * k.path_size;
    // DECISION path-assumptions [deliberate]: Under manual flight the squares assume you're about to let go of W or S (so the helm holds the speed you have now, or the set speed if you've already let go) and that the ship keeps turning exactly as fast as it is turning now on any axis you're still steering (one you've let go of coasts down, as it will). Under the autopilot they follow what the autopilot would do.
    //   why: the player wanted the squares to show where letting go of the throttle takes you, and found they whipped about when a fresh steer (the right button) began, as they modelled the spin-up and the controls of that instant held for the whole lane.
    //   alt: the controls held as they are this instant (the previous behaviour).
    let fixed = (!w.view.autopilot || w.view.engage).then(|| {
        let st = crate::sim::flight::effective_stats(w, me);
        let top = crate::sim::flight::player_top(w, me).max(1.0);
        let set = w.view.set_speed.unwrap_or_else(|| (me.body.vel.dot(me.body.forward()) / top).clamp(0.0, 1.0));
        let set = if set < 0.02 { 0.0 } else { set };
        let rates = glam::Vec3::new(st.turn, st.turn, st.turn * 1.4).max(glam::Vec3::splat(1e-3));
        // Held axes keep their present spin; released ones coast down.
        let held = me.controls.turn.abs().cmpgt(glam::Vec3::ZERO);
        let turn = glam::Vec3::select(held, (me.body.spin / rates).clamp(glam::Vec3::splat(-1.0), glam::Vec3::splat(1.0)), glam::Vec3::ZERO);
        Controls { thrust: glam::Vec3::new(0.0, 0.0, -set), turn, ..me.controls }
    });
    let steer = |s: &Ship| fixed.or_else(|| autopilot_steer(w, s));
    let path = crate::sim::flight::predict(w, me, k.path_secs, k.path_every, &steer);
    let n = path.len();
    let mut out = vec![];
    for (i, b) in path.iter().enumerate() {
        // Skip the ones still inside the hull.
        if b.pos.distance(me.body.pos) < r * 1.2 {
            continue;
        }
        let dir = b.vel.normalize_or(b.forward());
        let up0 = b.rot * glam::Vec3::Y;
        let side = dir.cross(up0).normalize_or(glam::Vec3::X) * half;
        let up = side.cross(dir).normalize_or(glam::Vec3::Y) * half;
        let at = b.pos;
        let corners = [at - side - up, at + side - up, at + side + up, at - side + up];
        let Some(px) = corners.iter().map(|&c| cam.project(c, sc.size())).collect::<Option<Vec<Vec2>>>() else { continue };
        let a = k.path_alpha * (1.0 - i as f32 / (n as f32 + 1.0));
        for c in 0..4 {
            out.push(line(px[c], px[(c + 1) % 4], GOOD.with_w(a), sc.s));
        }
    }
    out
}

/// On-screen discs (centre, radius) for the models you can press on, far
/// first, so nearer ones win.
fn model_picks(w: &World, me: &Ship, cam: &CamMats, sc: &Screen, all: &[(Target, f32)]) -> Vec<(Vec2, f32, Target)> {
    let pick_min = crate::tweak::tweaks().hud.pick_min;
    let mut v: Vec<(Vec2, f32, f32, Target)> = all
        .iter()
        .filter(|(t, _)| !matches!(t, Target::Field(_) | Target::Site(_)))
        .filter_map(|&(t, _)| {
            let pos = w.target_pos(t)?;
            let depth = cam.depth(pos);
            if depth <= 1.0 {
                return None;
            }
            let p = cam.project(pos, sc.size())?;
            let size = match t {
                Target::Station(_) => crate::tweak::tweaks().world.station_radius * 0.75,
                Target::Gate(_) => 90.0,
                Target::Creature(_) => 40.0,
                _ => w.target_radius(t) * 0.9,
            };
            let r = cam.pixels_per_unit(depth, sc.h) * size;
            (r > pick_min * sc.s && p.x > -r && p.y > -r && p.x < sc.w + r && p.y < sc.h + r).then_some((p, r.min(sc.h * 0.45), depth, t))
        })
        .filter(|&(_, _, _, t)| t != Target::Ship(me.id))
        .collect();
    v.sort_by(|a, b| b.2.total_cmp(&a.2));
    v.into_iter().map(|(p, r, _, t)| (p, r, t)).collect()
}

// DECISION stance-colours [inferred]: Contacts are coloured by stance: hostile ships red, others in their faction's colour, gates violet, creatures cyan, your facilities green, pods and caches gold, sites purple.
//   why: friend or foe at a glance.
pub(crate) fn stance_color(w: &World, me: &Ship, t: Target) -> Vec4 {
    match t {
        Target::Ship(id) => match w.ships.get(&id) {
            Some(s) if hostile(w, me, s) => BAD,
            Some(s) => rgb(s.faction.color()),
            None => DIM,
        },
        Target::Station(id) => w.stations.get(&id).map_or(DIM, |s| rgb(s.faction.color())),
        Target::Gate(_) => Vec4::new(0.75, 0.55, 1.0, 1.0),
        Target::Creature(_) => Vec4::new(0.5, 1.0, 1.0, 1.0),
        Target::Facility(_) => GOOD,
        Target::Pod(_) => GOLD,
        Target::Asteroid(_) | Target::Field(_) => Vec4::new(0.8, 0.7, 0.6, 1.0),
        Target::Site(_) => SITE_C,
        Target::Cache(_) => GOLD,
        Target::Planet(s, i) => w.planet(s, i).map_or(DIM, |p| rgb(p.kind.tint()).lerp(Vec4::ONE, 0.4)),
    }
}

const SITE_C: Vec4 = Vec4::new(0.85, 0.6, 1.0, 1.0);
const THR_C: Vec4 = Vec4::new(1.0, 0.78, 0.35, 1.0);
const AP_C: Vec4 = Vec4::new(0.4, 1.0, 0.75, 1.0);

// ---- flight HUD ------------------------------------------------------------

fn flight(w: &World, sc: &Screen, cam: &CamMats) -> Vec<Widget> {
    let Some(me) = w.player_ship() else { return vec![] };
    let s = sc.s;
    let l = sc.line();
    let tw = crate::tweak::tweaks();
    let k = &tw.hud;
    let mut v = vec![];

    // Where we are.
    let sys = w.sys(me.system);
    let r = Rect::new(8.0 * s, 8.0 * s, 150.0 * s, l * 3.0 + 8.0 * s);
    v.extend(panel(r));
    let (x, y) = (r.x + 4.0 * s, r.y + 5.0 * s);
    v.extend(labelled(x, y, s, Icon::Star, format!("{} SYSTEM", sys.name), ACCENT));
    v.push(emblem(x, y + l - s, rgb(sys.owner.color())));
    v.push(text(x + 11.0 * s, y + l, format!("{} - {}", sys.star.class, sys.owner.short()), DIM));
    v.extend(labelled(x, y + 2.0 * l, s, Icon::Credits, format!("{} CR   DAY {}", w.player.credits, w.day() + 1), GOLD));

    // Ship status.
    v.extend(status(w, me, sc));

    // Virtual stick (no crosshair: the screen centre marks nothing in particular).
    let c = sc.size() * 0.5;
    // DECISION path-markers [deliberate]: A lane of small squares, one every 0.2 s of flight, runs out ahead of the moving ship over the next 1.5 s, 7 squares (so it lengthens with speed; tweaks: hud.path_every, hud.path_secs). They come from running the flight model itself forward, on the assumptions in path-assumptions (or with the controls its autopilot would give for a heading, orbit, range or approach), so they follow the path it will really fly. They're real squares in space, a fifth of the ship's size and square to the path, so they shrink into the distance; nothing shows at rest or in warp.
    //   why: the player asked for the squares to match the ship's real future path, closer together, and then for 40% fewer of them (2.5 s cut to 1.5 s, keeping the spacing).
    v.extend(path_markers(w, me, cam, sc));
    let command = !w.view.mouse_steer;
    if !command {
        // The aim pip: the cursor, held within the aim cap round the centre.
        v.extend(ring_2d(crate::ui::input::aim_point(sc.mouse, sc.size()), k.aim_pip * s, Vec4::new(0.5, 1.0, 0.6, 0.8), s));
        // DECISION aim-ring [deliberate]: Under direct control a faint ring round the screen centre marks how far the aim pip can go; the steering dead zone has no mark.
        //   why: the player asked what the old small dead-zone circle meant and suggested it show the pip's range.
        v.extend(ring_2d(c, sc.h * tw.input.aim_cap, Vec4::new(0.45, 0.9, 1.0, 0.16), s));
    }

    // DECISION contact-markers [inferred]: The HUD brackets up to 60 contacts: stations, gates, sites, planets and asteroid fields at any range, single asteroids within 2.5 km (so you can click one to mine it), everything else within 6 km. Labels show only for the selected target, the hovered one, anything but rocks within 1.5 km, and landmarks. (tweaks: hud.contacts, hud.*_range) An arrow at the screen edge points to an off-screen target, and legendaries get a gold star.
    //   why: keeps the screen readable in a busy system.
    // Markers on contacts.
    let all = contacts(w);
    let rocks: Vec<(Target, f32)> = w.asteroids.values().filter(|a| a.system == me.system).map(|a| (Target::Asteroid(a.id), a.pos.distance(me.body.pos))).filter(|r| r.1 < k.rock_list_range).collect();
    // DECISION model-picking [deliberate]: In command mode the models themselves are click targets, not just their markers: a press anywhere on a ship, station, gate, rock, planet or creature (a disc of about its size on screen) opens its menu. Markers win over models, and nearer models over farther ones.
    //   why: the player kept missing the small marker squares while plainly clicking on the ship.
    let picks = if command { model_picks(w, me, cam, sc, &[all.as_slice(), rocks.as_slice()].concat()) } else { vec![] };
    let under = picks.iter().rev().find(|(at, r, _)| sc.mouse.distance(*at) < *r).map(|p| p.2);
    v.extend(picks.iter().map(|&(at, r, t)| Widget::HotRound { at, r, msg: Msg::Approach(t) }));
    let mut hot: Vec<(Rect, f32, Target)> = vec![];
    for &(t, d) in all.iter().take(k.contacts).chain(rocks.iter()) {
        let far = match t {
            Target::Station(_) | Target::Gate(_) | Target::Site(_) | Target::Planet(..) | Target::Field(_) => false,
            Target::Asteroid(_) => d > k.rock_range,
            _ => d > k.contact_range,
        };
        let selected = w.view.target == Some(t);
        if far && !selected {
            continue;
        }
        let Some(pos) = w.target_pos(t) else { continue };
        let col = stance_color(w, me, t);
        match cam.project(pos, sc.size()) {
            Some(p) if p.x > 0.0 && p.y > 0.0 && p.x < sc.w && p.y < sc.h => {
                let size = if selected { k.marker_selected } else { k.marker } * s;
                let hover = command && ((sc.mouse - p).abs().max_element() < size + 4.0 * s || under == Some(t));
                v.extend(bracket(p, if hover { size + 2.0 * s } else { size }, if hover { col.lerp(Vec4::ONE, 0.4) } else { col }, s));
                if command {
                    hot.push((Rect::new(p.x - size - 4.0 * s, p.y - size - 4.0 * s, 2.0 * size + 8.0 * s, 2.0 * size + 8.0 * s), d, t));
                }
                if let Target::Ship(id) = t {
                    if w.ships.get(&id).is_some_and(|o| o.legend.is_some()) {
                        v.push(text(p.x - 3.0 * s, p.y - size - 10.0 * s, "*", GOLD));
                    }
                }
                if selected || hover || (d < k.label_range && !matches!(t, Target::Asteroid(_))) || matches!(t, Target::Station(_) | Target::Gate(_) | Target::Site(_) | Target::Planet(..) | Target::Field(_)) {
                    let label = format!("{} {}", short_name(w, t), fmt_dist(d));
                    v.push(text(p.x + size + 2.0 * s, p.y - 3.0 * s, label, if selected { col } else { col * Vec4::new(1.0, 1.0, 1.0, 0.7) }));
                }
            }
            _ if selected => {
                // Point toward an off-screen target.
                let dir = (cam.view * (pos - cam.eye).extend(0.0)).truncate();
                let d2 = Vec2::new(dir.x, -dir.y).normalize_or_zero();
                let p = c + d2 * (sc.h * k.arrow_radius);
                v.push(line(p, p - d2 * 10.0 * s + d2.perp() * 5.0 * s, col, s));
                v.push(line(p, p - d2 * 10.0 * s - d2.perp() * 5.0 * s, col, s));
            }
            _ => {}
        }
    }

    // Command mode: click a marker to fly to it (nearest marker wins).
    hot.sort_by(|a, b| b.1.total_cmp(&a.1));
    v.extend(hot.into_iter().map(|(r, _, t)| Widget::Hot { r, msg: Msg::Approach(t) }));

    // Target panel.
    if let Some(t) = w.view.target {
        let boarding = match t {
            Target::Ship(id) => w.boardings.get(&id),
            _ => None,
        };
        let rows = if matches!(t, Target::Ship(_)) { if boarding.is_some() { 6.0 } else { 5.0 } } else { 4.0 };
        let r = Rect::new(sc.w - 168.0 * s, 8.0 * s, 160.0 * s, l * rows + 8.0 * s);
        v.extend(panel(r));
        let col = stance_color(w, me, t);
        let d = w.target_pos(t).map_or(0.0, |p| p.distance(me.body.pos));
        v.push(text(r.x + 4.0 * s, r.y + 4.0 * s, clip(&w.target_name(t), 26), col));
        v.push(text(r.x + 4.0 * s, r.y + 4.0 * s + l, format!("RANGE {}", fmt_dist(d)), DIM));
        if let Target::Ship(id) = t {
            if let Some(o) = w.ships.get(&id) {
                let os = o.stats();
                v.push(emblem(r.x + 4.0 * s, r.y + 3.0 * s + 2.0 * l, rgb(o.faction.color())));
                let state = if o.is_derelict() { "DERELICT" } else if o.overload > 0.0 { "OVERLOAD" } else if o.venting { "VENTING" } else if o.shield_up { "SHIELDED" } else { "" };
                v.push(text(r.x + 15.0 * s, r.y + 4.0 * s + 2.0 * l, format!("{} {} {}", o.faction.short(), if !o.is_derelict() && hostile(w, me, o) { "HOSTILE" } else { "" }, state), col));
                v.extend(bar(Rect::new(r.x + 4.0 * s, r.y + 4.0 * s + 3.0 * l, 70.0 * s, 6.0 * s), o.hull / os.hull, HULL_C));
                v.extend(bar(Rect::new(r.x + 80.0 * s, r.y + 4.0 * s + 3.0 * l, 70.0 * s, 6.0 * s), o.flux_frac(), FLUX_C));
                // Subsystem pips: engines, weapons, shields, reactor.
                for (i, sub) in Subsystem::ALL.iter().enumerate() {
                    let k = o.subsys[i];
                    let c = if k <= 0.0 { BAD } else if k < 0.5 { GOLD } else { DIM };
                    v.push(text(r.x + 4.0 * s + i as f32 * 38.0 * s, r.y + 4.0 * s + 4.0 * l, &sub.name()[..3], c));
                }
                if let Some(b) = boarding {
                    v.push(text(r.x + 4.0 * s, r.y + 4.0 * s + 5.0 * l, format!("BOARD [{}]: {}v{}+{}T", &b.zone.name()[..3].to_uppercase(), b.bots, b.defenders, b.turrets), GOOD));
                }
            }
        } else if let Target::Station(id) = t {
            if let Some(stn) = w.stations.get(&id) {
                v.push(text(r.x + 4.0 * s, r.y + 4.0 * s + 2.0 * l, stn.faction.name().to_string(), col));
                v.push(text(r.x + 4.0 * s, r.y + 4.0 * s + 3.0 * l, format!("STANDING {:+.0}", w.player.standing(stn.faction)), DIM));
            }
        }
    }

    // What you can do with the target, one click each.
    let actions_y = 8.0 * s + l * 5.0 + 14.0 * s;
    let mut acts: Vec<(String, Msg, bool)> = vec![];
    if let Some(t) = w.view.target {
        let fight = match t {
            Target::Ship(id) => w.ships.get(&id).is_some_and(|o| hostile(w, me, o)),
            Target::Asteroid(_) => true,
            _ => false,
        };
        let busy = w.view.autopilot && w.view.heading.is_none();
        acts.push(("APPROACH".into(), Msg::Approach(t), !(busy && !w.view.engage)));
        if fight {
            let verb = if matches!(t, Target::Asteroid(_)) { "MINE" } else { "ATTACK" };
            acts.push((verb.into(), Msg::Engage(t), !(busy && w.view.engage)));
        }
        if matches!(t, Target::Station(_)) && nearest_station(w).is_some() {
            acts.push(("DOCK".into(), Msg::Interact, true));
        }
        if matches!(t, Target::Gate(_)) && nearest_gate(w).is_some() {
            acts.push(("JUMP".into(), Msg::Jump, true));
        }
        let far = w.target_system(t) == Some(me.system) && w.target_pos(t).is_some_and(|p| p.distance(me.body.pos) - w.target_radius(t) > crate::tweak::tweaks().world.warp_min);
        if far {
            acts.push(("WARP".into(), Msg::WarpTo(t, 0.0), me.warp.is_none()));
        }
    }
    let ar = Rect::new(sc.w - 168.0 * s, actions_y, 160.0 * s, l + 2.0 * s);
    let n = acts.len().max(1) as f32;
    let bw = (ar.w - 2.0 * s * (n - 1.0)) / n;
    let acted = !acts.is_empty();
    for (i, (label, msg, on)) in acts.into_iter().enumerate() {
        v.push(button(Rect::new(ar.x + i as f32 * (bw + 2.0 * s), ar.y, bw, ar.h), label, msg, on));
    }
    let list_y = if acted { actions_y + l + 6.0 * s } else { actions_y };

    v.extend(overview(w, me, sc, list_y));

    // Contracts.
    if !w.player.missions.is_empty() {
        let n = w.player.missions.len();
        let r = Rect::new(sc.w - 228.0 * s, sc.h - 8.0 * s - l * (n as f32 + 1.0) - 6.0 * s, 220.0 * s, l * (n as f32 + 1.0) + 6.0 * s);
        v.extend(panel(r));
        v.push(text(r.x + 4.0 * s, r.y + 3.0 * s, "CONTRACTS", DIM));
        for (i, m) in w.player.missions.iter().enumerate() {
            let y = r.y + 3.0 * s + l * (i + 1) as f32;
            v.extend(labelled(r.x + 4.0 * s, y, s, mission_icon(&m.kind), clip(&m.title, 33), TEXT));
        }
    }

    // DECISION context-prompts [inferred]: One prompt under the crosshair says what you can do right here, in priority order: an acceleration gate (or why it's locked), a cache to crack, a station to dock at (or why you can't), a jump gate.
    //   why: the next action is always on screen, so few keys need memorising.
    // Context prompts.
    let accel = sites::gate_here(w).map(|(site, from)| match from {
        Some(k) if !sites::room_clear(w, &site, k) => ("ACCELERATION GATE LOCKED - CLEAR THE POCKET".to_string(), BAD),
        Some(k) if k + 1 == site.kind.rooms() => ("[J] ACCELERATION GATE: BACK TO NORMAL SPACE".to_string(), SITE_C),
        _ => (format!("[J] ACTIVATE ACCELERATION GATE ({})", site.name), SITE_C),
    });
    let cache = sites::cache_here(w).map(|c| {
        if w.player.cracking == Some(c.id) {
            (format!("CRACKING {} {:.0}%  INTEGRITY {:.0}%", c.kind.name(), c.progress * 100.0, c.integrity * 100.0), GOLD)
        } else {
            (format!("[F] OPEN THE {} (HOLD STILL)", c.kind.name()), GOLD)
        }
    });
    let prompt = accel
        .or(cache)
        .or_else(|| {
            nearest_station(w).map(|st| match may_dock(w, st) {
                Ok(()) => (format!("[F] DOCK AT {}", st.name), GOOD),
                Err(e) => (e, BAD),
            })
        })
        .or_else(|| nearest_gate(w).map(|g| (format!("[J] JUMP TO {}", w.sys(g.to).name), Vec4::new(0.8, 0.6, 1.0, 1.0))));
    if let Some(c) = w.player.cracking.and_then(|id| w.caches.get(&id)) {
        let br = Rect::new(sc.w * 0.5 - 60.0 * s, sc.h * 0.5 + 54.0 * s, 120.0 * s, 5.0 * s);
        v.extend(bar(br, c.progress, GOLD));
        v.extend(bar(Rect::new(br.x, br.y + 8.0 * s, br.w, 3.0 * s), c.integrity, ACCENT));
    }
    if let Some((p, col)) = prompt {
        let tw = sc.text_w(&p, 1.0);
        v.push(text(c.x - tw * 0.5, c.y + 40.0 * s, p, col));
    }
    if !w.view.route.is_empty() {
        let names: Vec<String> = w.view.route.iter().map(|r| w.sys(*r).name.to_string()).collect();
        let p = format!("ROUTE: {}", names.join(" > "));
        let tw = sc.text_w(&p, 1.0);
        v.push(text(c.x - tw * 0.5, 10.0 * s, p, Vec4::new(0.8, 0.6, 1.0, 1.0)));
    }

    if let Some(b) = w.boardings.get(&me.id) {
        let p = format!("BOARDERS IN {}: {} BOTS vs {} CREW, {} TURRETS", b.zone.name().to_uppercase(), b.bots, b.defenders, b.turrets);
        let tw = sc.text_w(&p, 1.0);
        v.push(text(c.x - tw * 0.5, 26.0 * s, p, BAD));
    }

    v.extend(action_bar(w, sc));
    v.extend(battle_banner(w, sc));
    v.extend(wing_panel(w, sc));
    if w.view.scanning || w.sites.values().any(|x| x.system == me.system && !x.found() && x.scan > 0.0) {
        v.extend(scanner(w, me, sc, cam));
    }
    if let Some(t) = &w.view.tacs {
        v.extend(tacs_panel(w, me, t, sc, cam));
    }
    if w.view.help {
        v.extend(help(sc));
    }
    v
}

/// Bottom-centre controls: everything a mouse-only pilot needs without
/// touching the keyboard.
fn action_bar(w: &World, sc: &Screen) -> Vec<Widget> {
    let s = sc.s;
    let l = sc.line();
    let command = !w.view.mouse_steer;
    let moving = w.view.autopilot || w.player_ship().is_some_and(|s| s.body.vel.length() > 1.0);
    let items: Vec<(String, Msg, bool)> = vec![
        ("M MAP".into(), Msg::ToggleMap, true),
        ("STOP".into(), Msg::Stop, moving),
    ];
    let Some(me) = w.player_ship() else { return vec![] };
    let bar = crate::sim::modules::hotbar(me);
    let (sw, sh, gap) = (36.0 * s, 44.0 * s, 4.0 * s);
    let widths: Vec<f32> = items.iter().map(|(t, _, _)| sc.text_w(t, 1.0) + 8.0 * s).collect();
    let utils: f32 = widths.iter().sum::<f32>() + gap * (items.len() - 1) as f32;
    let slots = bar.len() as f32 * (sw + gap);
    let total = slots + 8.0 * s + utils;
    let x0 = (sc.w - total) * 0.5;
    let y = sc.h - sh - 8.0 * s;
    let mut v = vec![];
    v.extend(hotbar(w, me, sc, &bar, Vec2::new(x0, y), Vec2::new(sw, sh), gap));
    let mut x = x0 + slots + 8.0 * s;
    for ((label, msg, on), bw) in items.into_iter().zip(widths) {
        v.push(button(Rect::new(x, y + sw * 0.5 - 1.0 * s - (l + s) * 0.5, bw, l + s), label, msg, on));
        x += bw + gap;
    }
    let hint = if command { "CLICK: TARGET   DOUBLE-CLICK: FLY THERE   PRESS: COMMANDS   DRAG: LOOK   HOLD RMB: FLY THE SHIP   H: HELP" } else { "DIRECT CONTROL: THE CURSOR STEERS AND AIMS. LMB FIRE, SPACE MINE" };
    let tw = sc.text_w(hint, 1.0);
    v.push(text((sc.w - tw) * 0.5, y - l - 4.0 * s, hint, Vec4::new(0.5, 0.6, 0.65, 0.6)));
    v
}

// DECISION hotbar [deliberate]: The bottom of the flight screen is a numbered hotbar: the gun group, missiles, the mining beam, then each active module. Slots are round, each with its weapon's or module's icon; a slot lights while on, names its target, shows its cooldown, and turns red when the current target is out of its range. Keys 1-9 or a click press it.
//   why: the player asked for EVE-style module activation from a numbered bar.
fn hotbar(w: &World, me: &Ship, sc: &Screen, bar: &[Ability], at: Vec2, size: Vec2, gap: f32) -> Vec<Widget> {
    use crate::sim::design::Activation;
    use crate::sim::modules::*;
    use std::f32::consts::{FRAC_PI_2, TAU};
    let s = sc.s;
    let rad = size.x * 0.5 - 2.0 * s;
    let mut v = vec![];
    for (i, &a) in bar.iter().enumerate() {
        let r = Rect::new(at.x + i as f32 * (size.x + gap), at.y, size.x, size.y);
        let c = Vec2::new(r.x + r.w * 0.5, r.y + rad + 1.0 * s);
        let on = is_on(me, a);
        let cd = cooldown(me, a);
        let kind = activation(me, a);
        let reach = w.view.target.and_then(|t| crate::sim::modules::reach(w, me, t));
        let out = match kind {
            Activation::Targeted { range, .. } if !on => reach.is_some_and(|d| d > range),
            _ => false,
        };
        let hover = sc.mouse.distance(c) < rad;
        v.push(Widget::Blocker { r });
        v.push(Widget::HotRound { at: c, r: rad, msg: Msg::Activate(i as u8) });
        // The slot: a dark disc with a ring round it, lit while it's on.
        let (inner, outer) = if on { (Vec4::new(0.12, 0.42, 0.52, 0.9), Vec4::new(0.04, 0.16, 0.22, 0.9)) } else if hover { (Vec4::new(0.1, 0.22, 0.28, 0.9), Vec4::new(0.04, 0.1, 0.14, 0.9)) } else { (Vec4::new(0.06, 0.12, 0.16, 0.86), Vec4::new(0.02, 0.05, 0.08, 0.86)) };
        if on {
            v.push(glow(c, rad * 1.5, Vec4::new(0.3, 0.85, 1.0, 0.3)));
        }
        v.push(disc(c, rad, inner, outer));
        let ring = if out { BAD } else if on { ACCENT } else if hover { Vec4::new(0.5, 0.85, 0.95, 0.9) } else { EDGE };
        let rw = if on { 1.6 * s } else { 1.0 * s };
        v.push(Widget::Arc { at: c, r0: rad - rw, r1: rad, a0: 0.0, a1: TAU, inner: ring, outer: ring });
        let k = 2.0;
        let half = crate::render::icons::SIZE * k * s * 0.5;
        let icon = match a {
            Ability::Guns => me.mounts.iter().find(|m| !m.stats().guided()).map_or(Icon::Cannon, |m| weapon_icon(m.kind)),
            Ability::Missiles => Icon::Missile,
            Ability::Mining => Icon::Mining,
            Ability::Module(_) => module_of(me, a).map_or(Icon::Warning, module_icon),
        };
        let tint = if out { Vec4::new(1.0, 0.5, 0.45, 1.0) } else if on || hover { Vec4::ONE } else { Vec4::new(0.8, 0.8, 0.8, 0.9) };
        v.push(Widget::Icon { at: c - Vec2::splat(half), icon, tint, scale: k });
        if cd > 0.0 {
            // Cooldown: a shadow sweeping round, with the seconds left.
            let full = match kind {
                Activation::Pulse { cooldown, .. } => cooldown,
                _ => 1.0,
            };
            let f = (cd / full).clamp(0.0, 1.0);
            let shade = Vec4::new(0.0, 0.0, 0.0, 0.65);
            v.push(Widget::Arc { at: c, r0: 0.0, r1: rad - rw, a0: -FRAC_PI_2, a1: -FRAC_PI_2 + TAU * f, inner: shade, outer: shade });
            let t = format!("{:.0}", cd.ceil());
            v.push(text(c.x - sc.text_w(&t, 1.0) * 0.5, c.y - 3.5 * s, t, GOLD));
        }
        v.push(text(r.x + 1.0 * s, r.y - 1.0 * s, format!("{}", i + 1), DIM));
        let label = label(me, a);
        let col = if out { BAD } else if on { Vec4::ONE } else { DIM };
        let tw = sc.text_w(label, 0.8);
        v.push(big(c.x - tw * 0.5, r.y + 2.0 * rad + 4.0 * s, label, col, 0.8));
        if let Some(t) = target_of(me, a) {
            let name = clip(&short_name(w, t).to_uppercase(), 9);
            let tw = sc.text_w(&name, 0.8);
            v.push(big(c.x - tw * 0.5, r.y - 9.0 * s, name, ACCENT, 0.8));
        }
    }
    v
}

// DECISION overview [deliberate]: The right-hand overview lists everything nearby, nearest first, under five tabs (all, ships, structures, celestials, rocks), with a kind tag and range. Hostiles are red, the selection is highlighted. Click a row to target it, double-click to fly there, press on it for its radial menu.
//   why: EVE's overview: the way to find and pick things without hunting for them in space.
const OVERVIEW_TABS: [&str; 5] = ["ALL", "SHIPS", "STRUCT", "SPACE", "ROCKS"];

fn overview_tab(t: Target) -> u8 {
    match t {
        Target::Ship(_) | Target::Creature(_) => 1,
        Target::Station(_) | Target::Gate(_) | Target::Facility(_) => 2,
        Target::Planet(..) | Target::Site(_) | Target::Cache(_) | Target::Pod(_) | Target::Field(_) => 3,
        Target::Asteroid(_) => 4,
    }
}

fn kind_tag(t: Target) -> &'static str {
    match t {
        Target::Ship(_) => "SHP",
        Target::Station(_) => "STN",
        Target::Gate(_) => "GTE",
        Target::Asteroid(_) => "AST",
        Target::Creature(_) => "BIO",
        Target::Facility(_) => "FAC",
        Target::Pod(_) => "POD",
        Target::Site(_) => "SIG",
        Target::Cache(_) => "CCH",
        Target::Planet(..) => "PLN",
        Target::Field(_) => "BLT",
    }
}

fn overview(w: &World, me: &Ship, sc: &Screen, top: f32) -> Vec<Widget> {
    let s = sc.s;
    let l = sc.line();
    let tw = crate::tweak::tweaks();
    let tab = w.view.overview.min(4);
    let mut all = contacts(w);
    // Rocks aren't contacts (there are too many); list the nearer ones.
    all.extend(w.asteroids.values().filter(|a| a.system == me.system).map(|a| (Target::Asteroid(a.id), (a.pos.distance(me.body.pos) - a.radius).max(0.0))).filter(|x| x.1 < tw.hud.rock_list_range));
    all.sort_by(|a, b| a.1.total_cmp(&b.1));
    let rows: Vec<(Target, f32)> = all.into_iter().filter(|(t, _)| tab == 0 && !matches!(t, Target::Asteroid(_)) || overview_tab(*t) == tab).collect();
    let n = tw.hud.overview_rows;
    let r = Rect::new(sc.w - 168.0 * s, top, 160.0 * s, l * (n as f32 + 2.0) + 8.0 * s + if rows.len() > n { l } else { 0.0 });
    let mut v = vec![];
    v.extend(panel(r));
    v.push(Widget::Blocker { r });
    v.push(text(r.x + 4.0 * s, r.y + 3.0 * s, "OVERVIEW", DIM));
    let count = format!("{}", rows.len());
    v.push(text(r.x + r.w - 4.0 * s - sc.text_w(&count, 1.0), r.y + 3.0 * s, count, DIM));
    // Tabs.
    let tw = (r.w - 4.0 * s) / OVERVIEW_TABS.len() as f32;
    for (i, name) in OVERVIEW_TABS.iter().enumerate() {
        let b = Rect::new(r.x + 2.0 * s + i as f32 * tw, r.y + 3.0 * s + l, tw - s, l);
        v.push(button(b, "", Msg::OverviewTab(i as u8), true));
        if i as u8 == tab {
            v.push(Widget::Grad { r: b.inset(s * 0.5), top: Vec4::new(0.25, 0.75, 0.9, 0.5), bottom: Vec4::new(0.05, 0.3, 0.4, 0.5) });
        }
        let k = 0.8;
        v.push(big(b.x + (b.w - sc.text_w(name, k)) * 0.5, b.y + (b.h - 9.0 * s * k) * 0.5, *name, if i as u8 == tab { Vec4::ONE } else { DIM }, k));
    }
    for (i, &(t, d)) in rows.iter().take(n).enumerate() {
        let row = Rect::new(r.x + 2.0 * s, r.y + 5.0 * s + l * (i + 2) as f32, r.w - 4.0 * s, l - s);
        let selected = w.view.target == Some(t);
        let hover = row.contains(sc.mouse);
        if selected {
            v.push(Widget::Fill { r: row, c: Vec4::new(0.2, 0.55, 0.7, 0.35) });
        } else if hover {
            v.push(Widget::Fill { r: row, c: Vec4::new(0.2, 0.45, 0.55, 0.2) });
        }
        let col = stance_color(w, me, t);
        v.push(big(row.x + 2.0 * s, row.y + 1.5 * s, kind_tag(t), col.with_w(0.75), 0.8));
        v.push(text(row.x + 22.0 * s, row.y + s, clip(&short_name(w, t).to_uppercase(), 18), if selected { Vec4::ONE } else { col }));
        let dist = fmt_dist(d).to_uppercase();
        v.push(text(row.x + row.w - 2.0 * s - sc.text_w(&dist, 1.0), row.y + s, dist, DIM));
        v.push(Widget::Hot { r: row, msg: Msg::Approach(t) });
    }
    if rows.len() > n {
        v.push(text(r.x + 4.0 * s, r.y + r.h - l, format!("+{} MORE", rows.len() - n), DIM));
    }
    v
}

/// A circle of `n` segments on screen.
fn ring_2d(c: Vec2, r: f32, col: Vec4, s: f32) -> Vec<Widget> {
    let n = 28;
    (0..n)
        .filter(|i| i % 2 == 0)
        .map(|i| {
            let a0 = i as f32 / n as f32 * std::f32::consts::TAU;
            let a1 = (i + 1) as f32 / n as f32 * std::f32::consts::TAU;
            line(c + Vec2::new(a0.cos(), a0.sin()) * r, c + Vec2::new(a1.cos(), a1.sin()) * r, col, s)
        })
        .collect()
}

/// Unresolved signatures: fuzzy circles where the scanner thinks they are,
/// and a list of how far along each one is.
fn scanner(w: &World, me: &Ship, sc: &Screen, cam: &CamMats) -> Vec<Widget> {
    let (s, l) = (sc.s, sc.line());
    let sigs: Vec<&Site> = w.sites.values().filter(|x| x.system == me.system && !x.found()).collect();
    let mut v = vec![];
    for site in &sigs {
        let (centre, doubt) = sites::estimate(site);
        let Some(p) = cam.project(centre, sc.size()) else { continue };
        let d = centre.distance(cam.eye);
        let r = (doubt * cam.pixels_per_unit(d, sc.h)).clamp(6.0 * s, sc.h * 0.45);
        let col = SITE_C * Vec4::new(1.0, 1.0, 1.0, 0.35 + 0.5 * site.scan);
        v.extend(ring_2d(p, r, col, s));
        v.push(text(p.x + 4.0 * s, p.y - 4.0 * s, format!("SIG {:.0}%", site.scan * 100.0), col));
    }
    let k = crate::sim::flight::effective_stats(w, me).scan;
    let r = Rect::new(sc.w * 0.5 - 90.0 * s, sc.h - 8.0 * s - l * (sigs.len().max(1) as f32 + 1.0) - 8.0 * s, 180.0 * s, l * (sigs.len().max(1) as f32 + 1.0) + 8.0 * s);
    v.extend(panel(r));
    let head = if w.view.scanning { format!("SCANNING  STRENGTH X{:.1}", k) } else { "SCANNER [HOLD B]".to_string() };
    v.push(text(r.x + 4.0 * s, r.y + 4.0 * s, head, SITE_C));
    if sigs.is_empty() {
        v.push(text(r.x + 4.0 * s, r.y + 4.0 * s + l, "NO UNRESOLVED SIGNATURES", DIM));
    }
    for (i, site) in sigs.iter().enumerate() {
        let y = r.y + 4.0 * s + l * (i + 1) as f32;
        v.push(text(r.x + 4.0 * s, y, format!("SIG-{:03}", site.id % 1000), DIM));
        v.extend(bar(Rect::new(r.x + 54.0 * s, y + s, r.w - 60.0 * s, 6.0 * s), site.scan, SITE_C));
    }
    v
}

/// The TACS overlay: hit chances and integrity per subsystem, the queue,
/// action points.
fn tacs_panel(w: &World, me: &Ship, t: &Tacs, sc: &Screen, cam: &CamMats) -> Vec<Widget> {
    let (s, l) = (sc.s, sc.line());
    let Some(o) = w.ships.get(&t.target) else { return vec![] };
    let mut v = vec![Widget::Fill { r: Rect::new(0.0, 0.0, sc.w, sc.h), c: Vec4::new(0.0, 0.12, 0.08, 0.18) }];
    let anchor = cam.project(o.body.pos, sc.size()).unwrap_or(sc.size() * 0.5);
    v.extend(bracket(anchor, 14.0 * s, AP_C, s));
    // Beside the target, on whichever side keeps clear of the contact list.
    let x = if anchor.x > sc.w * 0.45 { anchor.x - 204.0 * s } else { anchor.x + 24.0 * s };
    let r = Rect::new(x.clamp(186.0 * s, sc.w - 360.0 * s), (anchor.y - 40.0 * s).clamp(10.0 * s, sc.h - 140.0 * s), 180.0 * s, l * 7.0 + 8.0 * s);
    v.extend(panel(r));
    v.push(fancy(r.x + 4.0 * s, r.y + 4.0 * s, "T.A.C.S.", Vec4::new(0.8, 1.0, 0.9, 1.0), AP_C, 1.0));
    v.push(text(r.x + 60.0 * s, r.y + 4.0 * s, clip(&o.name, 18), TEXT));
    for (i, &sub) in Subsystem::ALL.iter().enumerate() {
        let y = r.y + 4.0 * s + l * (i + 1) as f32;
        let p = tacs::chance(w, me, o, sub);
        let queued = t.queue.iter().filter(|&&q| q == sub).count();
        let label = format!("{} {:<8}{:>3.0}%{}", i + 1, sub.name(), p * 100.0, if queued > 0 { format!(" X{}", queued) } else { String::new() });
        v.push(button(Rect::new(r.x + 3.0 * s, y - s, 112.0 * s, l - s), label, Msg::TacsQueue(sub), w.player.ap >= crate::tweak::tweaks().tacs.cost * (t.queue.len() + 1) as f32));
        v.extend(bar(Rect::new(r.x + 120.0 * s, y + s, 54.0 * s, 6.0 * s), o.subsys[i], if o.subsys[i] <= 0.0 { BAD } else { HULL_C }));
    }
    let y = r.y + 4.0 * s + l * 5.0;
    let left = w.player.ap - crate::tweak::tweaks().tacs.cost * t.queue.len() as f32;
    v.push(text(r.x + 4.0 * s, y, format!("AP {:.0}  QUEUED {}", left.max(0.0), t.queue.len()), AP_C));
    v.extend(bar(Rect::new(r.x + 100.0 * s, y + s, 74.0 * s, 6.0 * s), left.max(0.0) / 100.0, AP_C));
    v.push(button(Rect::new(r.x + 3.0 * s, y + l - s, 84.0 * s, l - s), "[V] EXECUTE", Msg::Tacs, !t.queue.is_empty()));
    v.push(button(Rect::new(r.x + 92.0 * s, y + l - s, 84.0 * s, l - s), "[ESC] CANCEL", Msg::TacsCancel, true));
    v
}

/// A fleet action in this system: who's fighting and how it's going.
fn battle_banner(w: &World, sc: &Screen) -> Vec<Widget> {
    let s = sc.s;
    let here = w.here();
    let Some(b) = w.battles.values().find(|b| b.system == here) else { return vec![] };
    let count = |side: u8| w.ships.values().filter(|x| x.fleet == Some((b.id, side))).count();
    let t = format!("FLEET ACTION: {} ({})  VS  {} ({})", b.sides[0].short(), count(0), b.sides[1].short(), count(1));
    let tw = sc.text_w(&t, 1.0);
    let y = 10.0 * s + if w.view.route.is_empty() { 0.0 } else { sc.line() };
    vec![
        emblem((sc.w - tw) * 0.5 - 12.0 * s, y - s, rgb(b.sides[0].color())),
        text((sc.w - tw) * 0.5, y, t, Vec4::new(1.0, 0.75, 0.45, 1.0)),
        emblem((sc.w + tw) * 0.5 + 3.0 * s, y - s, rgb(b.sides[1].color())),
    ]
}

/// Your wing: hull, affinity, orders.
fn wing_panel(w: &World, sc: &Screen) -> Vec<Widget> {
    let (s, l) = (sc.s, sc.line());
    if w.player.wingmen.is_empty() {
        return vec![];
    }
    let n = w.player.wingmen.len() as f32;
    let r = Rect::new(8.0 * s, sc.h - 8.0 * s - l * 6.0 - 8.0 * s - l * (n + 1.0) - 14.0 * s, 170.0 * s, l * (n + 1.0) + 8.0 * s);
    let mut v: Vec<Widget> = panel(r).into();
    let orders = match w.player.orders {
        Orders::Engage => "ENGAGING [Y/U]",
        Orders::FormUp => "FORMED UP [Y/U]",
    };
    v.push(text(r.x + 4.0 * s, r.y + 4.0 * s, format!("WING  {}", orders), ACCENT));
    for (i, m) in w.player.wingmen.iter().enumerate() {
        let y = r.y + 4.0 * s + l * (i + 1) as f32;
        let ship = m.ship.and_then(|id| w.ships.get(&id));
        let c = if m.affinity >= 100.0 { GOLD } else { TEXT };
        v.push(text(r.x + 4.0 * s, y, clip(&m.name, 14), c));
        match ship {
            Some(sh) => v.extend(bar(Rect::new(r.x + 90.0 * s, y + s, 74.0 * s, 6.0 * s), sh.hull / sh.stats().hull, HULL_C)),
            None => v.push(text(r.x + 90.0 * s, y, "BAILED OUT", DIM)),
        }
    }
    v
}

pub const HULL_C: Vec4 = Vec4::new(1.0, 0.6, 0.3, 1.0);
pub const FLUX_C: Vec4 = Vec4::new(0.72, 0.45, 1.0, 1.0);

fn mission_icon(k: &MissionKind) -> Icon {
    match k {
        MissionKind::Deliver { .. } => Icon::Cargo,
        MissionKind::Procure { item, .. } => Icon::commodity(*item),
        MissionKind::Bounty { .. } => Icon::Skull,
    }
}

fn weapon_icon(k: WeaponKind) -> Icon {
    match k.stats().family {
        Family::Laser => Icon::Laser,
        Family::Cannon => Icon::Cannon,
        Family::Missile => Icon::Missile,
        Family::Boarding => Icon::Boarding,
    }
}

/// Bottom-left ship panel: hull, flux and shields, weapons, motion.
fn status(w: &World, me: &Ship, sc: &Screen) -> Vec<Widget> {
    let (s, l) = (sc.s, sc.line());
    let st = effective_stats(w, me);
    let rows = 7.0;
    let r = Rect::new(8.0 * s, sc.h - 8.0 * s - l * rows - 8.0 * s, 170.0 * s, l * rows + 8.0 * s);
    let mut v: Vec<Widget> = panel(r).into();
    let (x, y) = (r.x + 4.0 * s, r.y + 5.0 * s);
    let bw = r.w - 60.0 * s;
    v.push(icon(x, y - s, Icon::Hull));
    v.extend(bar(Rect::new(x + 12.0 * s, y, bw, 6.0 * s), me.hull / st.hull, HULL_C));
    v.push(text(x + 16.0 * s + bw, y, format!("{:.0}", me.hull), HULL_C));
    v.push(icon(x, y + l - s, Icon::Flux));
    v.extend(bar(Rect::new(x + 12.0 * s, y + l, bw, 6.0 * s), me.flux_frac(), if me.overload > 0.0 { BAD } else { FLUX_C }));
    v.push(text(x + 16.0 * s + bw, y + l, format!("{:.0}%", me.flux_frac() * 100.0), FLUX_C));
    let (shield_t, shield_c) = if me.overload > 0.0 {
        (format!("OVERLOAD {:.1}S", me.overload), BAD)
    } else if me.venting {
        ("VENTING".to_string(), FLUX_C)
    } else if me.shield_up {
        ("SHIELDS UP".to_string(), Vec4::new(0.45, 0.85, 1.0, 1.0))
    } else {
        ("SHIELDS DOWN".to_string(), DIM)
    };
    v.extend(labelled(x, y + 2.0 * l, s, Icon::Shield, shield_t, shield_c));
    // Weapons: one icon per mount, dimmed while reloading.
    let ammo = held(me, Commodity::Munitions) * crate::tweak::tweaks().combat.salvo_per_munition;
    for (i, m) in me.mounts.iter().enumerate() {
        let ready = m.cooldown <= 0.0 && me.overload <= 0.0;
        let tint = if ready { Vec4::ONE } else { Vec4::new(0.5, 0.5, 0.55, 0.8) };
        v.push(Widget::Icon { at: Vec2::new(x + i as f32 * 12.0 * s, y + 3.0 * l - s), icon: weapon_icon(m.kind), tint, scale: 1.0 });
    }
    if me.mounts.iter().any(|m| m.kind.stats().guided()) {
        v.push(text(x + me.mounts.len() as f32 * 12.0 * s + 2.0 * s, y + 3.0 * l, format!("MSL {}", ammo), if ammo > 0 { GOLD } else { BAD }));
    }
    let warp = match me.warp {
        Some(Warp { stage: WarpStage::Warp { .. }, .. }) => "WARP",
        Some(_) => "ALIGNING",
        None => "",
    };
    let flags = [(!warp.is_empty(), warp), (crate::sim::flight::burning(me), "BURNER"), (w.view.autopilot, "AUTO"), (me.webbed < 1.0, "WEBBED"), (me.pinned, "PINNED")].iter().filter(|f| f.0).map(|f| f.1).collect::<Vec<_>>().join(" ");
    // DECISION throttle-gauge [deliberate]: The ship panel shows the throttle as its own bar (THR, the share of top speed the helm is asked for) with a white tick at the speed you're actually making, beside the percentage. Under the autopilot it shows the autopilot's throttle.
    //   why: the player could see their speed but not where the throttle was set.
    let top = crate::sim::flight::player_top(w, me).max(1.0);
    let helm = (-me.controls.thrust.z).clamp(0.0, 1.0);
    let thr = if me.controls.brake { 0.0 } else if w.view.autopilot { helm } else { w.view.set_speed.unwrap_or(helm) };
    let made = (me.body.vel.dot(me.body.forward()) / top).clamp(0.0, 1.0);
    let ty = y + 4.0 * l;
    v.push(text(x, ty, "THR", THR_C));
    let tb = Rect::new(x + 22.0 * s, ty + s, bw - 10.0 * s, 6.0 * s);
    v.extend(bar(tb, thr, THR_C));
    let tick = tb.x + tb.w * made;
    v.push(line(Vec2::new(tick, tb.y - 1.5 * s), Vec2::new(tick, tb.y + tb.h + 1.5 * s), Vec4::new(1.0, 1.0, 1.0, 0.9), 1.5 * s));
    v.push(text(x + 16.0 * s + bw, ty, format!("{:.0}%", thr * 100.0), THR_C));
    v.push(text(x, y + 5.0 * l, format!("{:>4.0} M/S {}", me.body.vel.length(), flags), TEXT));
    v.extend(labelled(x + 100.0 * s, y + 5.0 * l, s, Icon::Cargo, format!("{}/{}", cargo_total(&me.cargo), st.cargo), DIM));
    let broken: Vec<&str> = Subsystem::ALL.iter().enumerate().filter(|(i, _)| me.subsys[*i] <= 0.0).map(|(_, s)| s.name()).collect();
    v.push(text(x, y + 6.0 * l, "AP", AP_C));
    v.extend(bar(Rect::new(x + 14.0 * s, y + 6.0 * l + s, 50.0 * s, 6.0 * s), w.player.ap / 100.0, AP_C));
    v.push(text(x + 70.0 * s, y + 6.0 * l, if broken.is_empty() { "[V] TACS".to_string() } else { format!("{} OUT", broken.join(" ")) }, if broken.is_empty() { DIM } else { BAD }));
    v
}

pub(crate) fn bracket(p: Vec2, size: f32, c: Vec4, s: f32) -> Vec<Widget> {
    let k = size * 0.5;
    [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
        .iter()
        .flat_map(|&(sx, sy)| {
            let corner = p + Vec2::new(sx * size, sy * size);
            [line(corner, corner - Vec2::new(sx * k, 0.0), c, s), line(corner, corner - Vec2::new(0.0, sy * k), c, s)]
        })
        .collect()
}

fn short_name(w: &World, t: Target) -> String {
    match t {
        Target::Ship(id) => w.ships.get(&id).map_or("?".into(), |s| {
            let tag = if s.wanted.is_some() { "WANTED " } else { "" };
            format!("{}{}", tag, s.name)
        }),
        Target::Station(id) => w.stations.get(&id).map_or("?".into(), |s| s.name.to_string()),
        Target::Gate(id) => w.gates.get(&id).map_or("?".into(), |g| format!("GATE {}", w.sys(g.to).name)),
        Target::Field(_) => w.target_name(t).split(" (").next().unwrap_or("?").to_string(),
        _ => w.target_name(t),
    }
}

pub(crate) fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_string() } else { s.chars().take(n - 1).collect::<String>() + "." }
}

fn help(sc: &Screen) -> Vec<Widget> {
    let s = sc.s;
    let l = sc.line();
    let lines = [
        "CLICK   TARGET IT (SPACE: HEAD THERE)",
        "DOUBLE-CLICK  FLY TO IT",
        "PRESS   RADIAL MENU: DRAG, LET GO",
        "DRAG    LOOK AROUND",
        "RMB     HOLD: FLY THE SHIP DIRECTLY",
        "  +LMB  FIRE  (CURSOR STEERS + AIMS)",
        "1-9     HOTBAR: GUNS, MINING, MODULES",
        "W/S     THROTTLE / BRAKE",
        "A/D     YAW     Q/E ROLL",
        "ARROWS  PITCH/YAW",
        "SPACE   MINING BEAM (AHEAD)",
        "R/MMB   MISSILES",
        "X       VENT FLUX (DEFENCELESS)",
        "TAB/T   TARGET  G AUTOPILOT",
        "F DOCK/OPEN  J JUMP  M MAP",
        "B (HOLD) SCAN FOR SIGNATURES",
        "V       TACS: AIM AT SUBSYSTEMS",
        "Y/U     WING: ENGAGE / FORM UP",
        "ESC STOP  - = UI SIZE  H HELP",
    ];
    let wide = lines.iter().map(|t| sc.text_w(t, 1.0)).fold(0.0, f32::max);
    let r = Rect::new(8.0 * s, 8.0 * s + l * 3.0 + 16.0 * s, wide + 8.0 * s, l * lines.len() as f32 + 6.0 * s);
    let mut v: Vec<Widget> = panel(r).into();
    v.extend(lines.iter().enumerate().map(|(i, t)| text(r.x + 4.0 * s, r.y + 3.0 * s + l * i as f32, *t, DIM)));
    v
}

fn notes(w: &World, sc: &Screen) -> Vec<Widget> {
    let s = sc.s;
    let l = sc.line();
    // DECISION transient-notes [inferred]: Messages show centred on screen, the last five at most, fading out after 10 to 14 s. (tweaks: hud.notes, hud.note_life, hud.note_fade)
    let tw = crate::tweak::tweaks();
    let k = &tw.hud;
    let recent: Vec<&Note> = w.view.notes.iter().filter(|n| w.time - n.t < k.note_life as f64).collect();
    let recent = &recent[recent.len().saturating_sub(k.notes)..];
    let docked = matches!(w.view.mode, Mode::Docked { .. } | Mode::Map);
    let base = if docked { sc.h - l * 6.0 - 26.0 * s } else { 26.0 * s };
    // In flight, centre in the band right of the system panel so long lines don't run under it.
    let (x0, x1) = if docked { (0.0, sc.w) } else { (166.0 * s, sc.w - 8.0 * s) };
    recent
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let age = (w.time - n.t) as f32;
            let alpha = (1.0 - (age - (k.note_life - k.note_fade)) / k.note_fade).clamp(0.0, 1.0);
            // Sentence case reads better than capitals in the proportional face.
            let t = n.text.to_string();
            let tw = sc.text_w(&t, 1.0);
            text((x0 + (x1 - x0 - tw) * 0.5).max(x0), base + l * i as f32, t, rgb(n.color) * Vec4::new(1.0, 1.0, 1.0, alpha))
        })
        .collect()
}

// ---- docked ------------------------------------------------------------------

fn docked(w: &World, sc: &Screen, station: Id, tab: Tab) -> Vec<Widget> {
    let Some(st) = w.stations.get(&station) else { return vec![] };
    let s = sc.s;
    let l = sc.line();
    let pw = (sc.w - 40.0 * s).min(480.0 * s);
    let ph = (sc.h - 40.0 * s).min(300.0 * s);
    let r = Rect::new((sc.w - pw) * 0.5, (sc.h - ph) * 0.5, pw, ph);
    let mut v: Vec<Widget> = panel(r).into();
    let x = r.x + 6.0 * s;
    v.push(icon(x, r.y + 4.0 * s, Icon::Station));
    v.push(fancy(x + 12.0 * s, r.y + 5.0 * s, format!("{} {}", st.name, st.kind.name()), Vec4::new(0.85, 1.0, 1.0, 1.0), Vec4::new(0.25, 0.7, 0.95, 1.0), 1.0));
    v.push(emblem(x, r.y + 4.0 * s + l, rgb(st.faction.color())));
    v.push(text(x + 12.0 * s, r.y + 5.0 * s + l, format!("{}  STANDING {:+.0}", st.faction.name(), w.player.standing(st.faction)), DIM));
    let cr = format!("{} CR", w.player.credits);
    v.extend(labelled(r.x + r.w - 76.0 * s - sc.text_w(&cr, 1.0), r.y + 5.0 * s, s, Icon::Credits, cr, GOLD));
    v.push(button(Rect::new(r.x + r.w - 62.0 * s, r.y + 5.0 * s, 56.0 * s, l), "UNDOCK", Msg::Undock, true));

    let tabs = [(Tab::Market, "1 MARKET"), (Tab::Shipyard, "2 SHIPS"), (Tab::Missions, "3 JOBS"), (Tab::Crew, "4 CREW"), (Tab::Industry, "5 ASSETS"), (Tab::Outfit, "6 OUTFIT"), (Tab::Workshop, "7 WORKSHOP")];
    let tw = (r.w - 12.0 * s) / tabs.len() as f32;
    for (i, (t, name)) in tabs.iter().enumerate() {
        let tr = Rect::new(x + tw * i as f32, r.y + 5.0 * s + 2.5 * l, tw - 3.0 * s, l + 2.0 * s);
        if *t == tab {
            v.push(Widget::Fill { r: tr, c: Vec4::new(0.2, 0.5, 0.6, 0.6) });
        }
        v.push(button(tr, *name, Msg::Tab(*t), *t != tab));
    }
    let body = Rect::new(x, r.y + 5.0 * s + 4.5 * l, r.w - 12.0 * s, r.h - 4.5 * l - 10.0 * s);
    v.extend(match tab {
        Tab::Market => market(w, sc, st, body),
        Tab::Shipyard => shipyard_tab(w, sc, st, body),
        Tab::Missions => jobs(w, sc, st, body),
        Tab::Crew => crew_tab(w, sc, st, body),
        Tab::Industry => industry_tab(w, sc, st, body),
        Tab::Outfit => outfit_tab(w, sc, st, body),
        Tab::Workshop => workshop_tab(w, sc, body),
    });
    v
}

const CREW_COLS: [(f32, bool); 4] = [(17.0, false), (11.0, false), (5.0, false), (6.0, false)];

fn market(w: &World, sc: &Screen, st: &Station, b: Rect) -> Vec<Widget> {
    let s = sc.s;
    let l = sc.line();
    let Some(me) = w.player_ship() else { return vec![] };
    const COLS: [(f32, bool); 5] = [(12.0, false), (6.0, true), (6.0, true), (6.0, true), (6.0, true)];
    let mut v = row(sc, b.x + 11.0 * s, b.y, &COLS, &["GOOD", "STOCK", "BUY", "SELL", "HOLD"].map(String::from), DIM);
    let bx = b.x + 11.0 * s + CELL * s * 37.0;
    for (i, &c) in Commodity::ALL.iter().enumerate() {
        let y = b.y + l * (i + 1) as f32;
        let have = held(me, c);
        let cheap = ask(st, c) as f32 <= c.base_price() * 0.8;
        let dear = bid(st, c) as f32 >= c.base_price() * 1.25;
        let col = if dear { GOLD } else if cheap { GOOD } else { TEXT };
        v.push(icon(b.x, y - s, Icon::commodity(c)));
        v.extend(row(sc, b.x + 11.0 * s, y, &COLS, &[c.name().to_string(), format!("{:.0}", stock(st, c)), ask(st, c).to_string(), bid(st, c).to_string(), have.to_string()], col));
        let bw = 26.0 * s;
        v.push(button(Rect::new(bx, y - s, bw, l - s), "+1", Msg::Buy(c, 1), true));
        v.push(button(Rect::new(bx + bw + 2.0 * s, y - s, bw, l - s), "+10", Msg::Buy(c, 10), true));
        v.push(button(Rect::new(bx + 2.0 * (bw + 2.0 * s), y - s, bw, l - s), "-1", Msg::Sell(c, 1), have > 0));
        v.push(button(Rect::new(bx + 3.0 * (bw + 2.0 * s), y - s, bw + 6.0 * s, l - s), "-ALL", Msg::Sell(c, have), have > 0));
    }
    let y = b.y + l * 11.0;
    v.push(text(b.x, y, format!("HOLD {}/{}   GREEN = CHEAP HERE, GOLD = THEY PAY WELL", cargo_total(&me.cargo), me.stats().cargo), DIM));
    v
}

fn shipyard_tab(w: &World, sc: &Screen, st: &Station, b: Rect) -> Vec<Widget> {
    let l = sc.line();
    let s = sc.s;
    let Some(me) = w.player_ship() else { return vec![] };
    let mine = me.spec();
    let mut v = vec![text(b.x, b.y, format!("YOU FLY A {}. TRADE-IN {} CR. REPAIRS FREE WHILE DOCKED.", clip(&mine.title(), 30).to_uppercase(), shipyard::trade_in(me)), DIM)];
    let offers = shipyard::offers(w, st.id);
    if offers.is_empty() {
        v.push(text(b.x, b.y + l * 2.0, "NO SHIPYARD HERE. TRY A SHIPYARD, HUB, FOUNDRY OR OUTPOST.", TEXT));
        return v;
    }
    const COLS: [(f32, bool); 6] = [(24.0, false), (8.0, true), (6.0, true), (5.0, true), (5.0, true), (7.0, true)];
    v.extend(row(sc, b.x + 11.0 * s, b.y + l, &COLS, &["MODEL / CLASS", "COST", "HULL", "SPD", "HOLD", "H/M/L"].map(String::from), DIM));
    for (i, &k) in offers.iter().enumerate() {
        let y = b.y + l * (2.2 + i as f32 * 2.55);
        let d = Design::of(k);
        let h = d.hull;
        let (guns, mods) = d.stock_fit();
        let fit = crate::sim::design::fitted(&h, &guns, &mods);
        let q = shipyard::quote(w, st.id, k);
        v.push(icon(b.x, y - s, Icon::Ship));
        v.extend(row(sc, b.x + 11.0 * s, y, &COLS, &[clip(&d.title(), 26), h.price.to_string(), format!("{:.0}", fit.hull), format!("{:.0}", fit.speed), fit.cargo.to_string(), format!("{}/{}/{}", h.high, h.mid, h.low)], TEXT));
        let motifs = d.motifs.iter().map(|m| m.name()).collect::<Vec<_>>().join(", ");
        v.push(text(b.x + 15.0 * s, y + l * 0.85, clip(&format!("PG {:.0}  CPU {:.0}  {} HULL: {}", h.power, h.cpu, d.form.name(), motifs), 64).to_uppercase(), DIM));
        let (label, ok) = match q {
            Ok(cost) => (format!("BUY {}", cost), cost <= w.player.credits),
            Err(_) if w.player.standing(st.faction) < h.rep_req => (format!("NEED {:+.0} REP", h.rep_req), false),
            Err(e) => (clip(&e, 16), false),
        };
        let bw = sc.text_w(&label, 1.0) + 8.0 * s;
        v.push(button(Rect::new(b.x + b.w - bw, y - s, bw, l - s), label, Msg::BuyShip(k), ok));
    }
    v
}
fn jobs(w: &World, sc: &Screen, st: &Station, b: Rect) -> Vec<Widget> {
    let l = sc.line();
    let s = sc.s;
    let offers = missions::offers(w, st.id);
    let mut v = vec![text(b.x, b.y, format!("JOB BOARD - {} (NEW POSTINGS EACH DAY)", st.faction.name()), DIM)];
    if offers.is_empty() {
        v.push(text(b.x, b.y + l, "NOTHING POSTED. COME BACK TOMORROW.", TEXT));
    }
    for (i, o) in offers.iter().enumerate() {
        let y = b.y + l * (1.0 + i as f32 * 1.6);
        v.extend(labelled(b.x, y, s, mission_icon(&o.mission.kind), clip(&o.mission.title, 46), TEXT));
        v.push(text(b.x + 15.0 * s, y + l * 0.75, format!("PAYS {} CR, +{:.0} STANDING", o.mission.reward, o.mission.rep), GOLD * Vec4::new(1.0, 1.0, 1.0, 0.8)));
        v.push(button(Rect::new(b.x + b.w - 50.0 * s, y - s, 50.0 * s, l - s), "ACCEPT", Msg::Accept(o.slot), true));
    }
    let y0 = b.y + l * 7.5;
    v.push(text(b.x, y0, "YOUR CONTRACTS", DIM));
    for (i, m) in w.player.missions.iter().enumerate() {
        let y = y0 + l * (i + 1) as f32;
        let left = ((m.deadline - w.time) / 60.0).max(0.0);
        v.push(text(b.x, y, format!("{} ({:.0} MIN)", clip(&m.title, 40), left), TEXT));
        v.push(button(Rect::new(b.x + b.w - 50.0 * s, y - s, 50.0 * s, l - s), "DROP", Msg::Abandon(m.id), true));
    }
    v
}

fn crew_tab(w: &World, sc: &Screen, st: &Station, b: Rect) -> Vec<Widget> {
    let l = sc.line();
    let s = sc.s;
    let slots = w.player_ship().map_or(0, |s| s.stats().crew);
    let mut v = wing_column(w, sc, st, Rect::new(b.x + b.w * 0.56, b.y, b.w * 0.44, b.h));
    let b = Rect::new(b.x, b.y, b.w * 0.54, b.h);
    v.push(text(b.x, b.y, format!("STATION BAR - BUNKS {}/{}", w.player.crew.len(), slots), DIM));
    for (i, c) in crew::candidates(w, st.id).iter().enumerate() {
        let y = b.y + l * (1.0 + i as f32 * 1.6);
        v.extend(row(sc, b.x, y, &CREW_COLS, &[clip(&c.name, 18), c.role.name().to_string(), format!("SK{}", c.skill), format!("{}/D", c.wage)], TEXT));
        v.push(text(b.x + 4.0 * s, y + l * 0.75, c.role.perk(), DIM));
        let fee = crew::signing_fee(c);
        let label = format!("HIRE {}", fee);
        let bw = sc.text_w(&label, 1.0) + 8.0 * s;
        v.push(button(Rect::new(b.x + b.w - bw, y - s, bw, l - s), label, Msg::Hire(c.name.clone()), fee <= w.player.credits && (w.player.crew.len() as u32) < slots));
    }
    let y0 = b.y + l * 6.5;
    v.push(text(b.x, y0, "YOUR CREW", DIM));
    for (i, c) in w.player.crew.iter().enumerate() {
        let y = y0 + l * (i + 1) as f32;
        v.extend(row(sc, b.x, y, &CREW_COLS, &[clip(&c.name, 18), c.role.name().to_string(), format!("SK{}", c.skill), format!("{}/D", c.wage)], TEXT));
        v.push(button(Rect::new(b.x + b.w - 50.0 * s, y - s, 50.0 * s, l - s), "DISMISS", Msg::Dismiss(c.name.clone()), true));
    }
    v
}

fn industry_tab(w: &World, sc: &Screen, st: &Station, b: Rect) -> Vec<Widget> {
    let l = sc.line();
    let s = sc.s;
    let mut v = vec![text(b.x, b.y, "BUILD A FACILITY: IT SELLS ITS OUTPUT HERE EVERY MINUTE.", DIM)];
    for (i, &k) in FacilityKind::ALL.iter().enumerate() {
        let (item, rate, cost, rep) = k.spec();
        let y = b.y + l * (1.2 + i as f32 * 1.2);
        let ok = w.player.credits >= cost && w.player.standing(st.faction) >= rep;
        let need = if rep > -100.0 { format!(" REQ {:+.0}", rep) } else { String::new() };
        v.extend(row(sc, b.x, y, &[(16.0, false), (6.0, true), (14.0, false), (14.0, false)], &[k.name().to_string(), format!("{:.0}", rate * 60.0), format!("{}/MIN", item.name()), format!("{}{}", cost, need)], TEXT));
        v.push(button(Rect::new(b.x + b.w - 50.0 * s, y - s, 50.0 * s, l - s), "BUILD", Msg::Build(k), ok));
    }
    let y0 = b.y + l * 7.6;
    let mine: Vec<&Facility> = w.facilities.values().collect();
    v.push(text(b.x, y0, format!("YOUR HOLDINGS ({}) - RAIDERS COME FOR THEM. TURRETS: 8 STEEL 4 CIRC 2 OPT 2000CR", mine.len()), DIM));
    for (i, f) in mine.iter().take(8).enumerate() {
        let y = y0 + l * (i + 1) as f32;
        let where_ = w.stations.get(&f.station).map_or("?".to_string(), |s| format!("{}/{}", s.name, w.sys(s.system).name));
        let state = if f.health <= 0.0 { "WRECKED".to_string() } else { format!("{:.0}%", f.health * 100.0) };
        v.extend(row(sc, b.x, y, &[(15.0, false), (22.0, false), (8.0, true), (4.0, true), (8.0, true)], &[clip(f.kind.name(), 16), clip(&where_, 24), state, format!("T{}", f.defense), f.sold_total.to_string()], if f.health <= 0.0 { BAD } else { TEXT }));
        v.push(button(Rect::new(b.x + b.w - 98.0 * s, y - s, 46.0 * s, l - s), "REPAIR", Msg::RepairFacility(f.id), f.health < 1.0));
        v.push(button(Rect::new(b.x + b.w - 50.0 * s, y - s, 50.0 * s, l - s), "FORTIFY", Msg::Fortify(f.id), f.defense < crate::tweak::tweaks().workshop.facility.max_turrets && workshop::can_afford(&w.player, &workshop::fortify_recipe())));
    }
    v
}

/// Wingmen for hire, and your wing.
fn wing_column(w: &World, sc: &Screen, st: &Station, b: Rect) -> Vec<Widget> {
    let (s, l) = (sc.s, sc.line());
    let mut v = vec![text(b.x, b.y, format!("PILOTS FOR HIRE (WING {}/{})", w.player.wingmen.len(), crate::tweak::tweaks().fleets.wing.max), DIM)];
    for (i, m) in fleets::candidates(w, st.id).iter().enumerate() {
        let y = b.y + l * (1.0 + i as f32 * 2.6);
        let d = Design::of(m.design);
        v.push(text(b.x, y, format!("{} - {}", clip(&m.name, 18), m.persona.name()), TEXT));
        v.push(text(b.x + 4.0 * s, y + l * 0.8, clip(&format!("{}  {}/DAY", d.title(), m.wage), 36), DIM));
        v.push(text(b.x + 4.0 * s, y + l * 1.6, clip(m.persona.perk(), 38), GOLD * Vec4::new(1.0, 1.0, 1.0, 0.7)));
        let fee = fleets::hiring_fee(m);
        let label = format!("HIRE {}", fee);
        let bw = sc.text_w(&label, 1.0) + 8.0 * s;
        v.push(button(Rect::new(b.x + b.w - bw, y - s, bw, l - s), label, Msg::HireWing(m.name.clone()), fee <= w.player.credits && w.player.wingmen.len() < crate::tweak::tweaks().fleets.wing.max));
    }
    let y0 = b.y + l * 6.6;
    v.push(text(b.x, y0, "YOUR WING - AFFINITY", DIM));
    for (i, m) in w.player.wingmen.iter().enumerate() {
        let y = y0 + l * (1.0 + i as f32 * 1.8);
        v.push(text(b.x, y, format!("{} ({})", clip(&m.name, 16), m.persona.name()), if m.affinity >= 100.0 { GOLD } else { TEXT }));
        v.extend(bar(Rect::new(b.x + 4.0 * s, y + l * 0.85, 80.0 * s, 5.0 * s), (m.affinity + 100.0) / 200.0, if m.affinity >= 100.0 { GOLD } else if m.affinity < 0.0 { BAD } else { GOOD }));
        v.push(text(b.x + 90.0 * s, y + l * 0.7, format!("{:+.0}", m.affinity), DIM));
        v.push(button(Rect::new(b.x + b.w - 50.0 * s, y - s, 50.0 * s, l - s), "DISMISS", Msg::DismissWing(m.name.clone()), true));
    }
    v
}

/// Components, weapon tunes and the stash.
fn workshop_tab(w: &World, sc: &Screen, b: Rect) -> Vec<Widget> {
    let (s, l) = (sc.s, sc.line());
    let Some(me) = w.player_ship() else { return vec![] };
    let have = Scrap::ALL.iter().map(|&k| format!("{} {}", k.name().to_uppercase(), w.player.scrap_of(k))).collect::<Vec<_>>().join("  ");
    let mut v = vec![text(b.x, b.y, format!("COMPONENTS: {}", have), GOLD)];
    v.push(text(b.x, b.y + l * 1.1, "TUNE A WEAPON (ONE PER MOUNT). COMPONENTS COME FROM WRECKS, HULKS AND CACHES.", DIM));
    // Mount rows with a button per tune.
    let cw = (b.w - 150.0 * s) / Tune::ALL.len() as f32;
    for (i, m) in me.mounts.iter().enumerate() {
        let y = b.y + l * (2.3 + i as f32);
        let mut name = m.kind.stats().name.to_uppercase();
        if let Some(lf) = m.legend {
            name = format!("*{} {}", lf.name().to_uppercase(), name);
        }
        v.push(text(b.x, y, clip(&format!("{} {}", i + 1, name), 24), if m.legend.is_some() { GOLD } else { TEXT }));
        for (j, &t) in Tune::ALL.iter().enumerate() {
            let on = m.tune == Some(t);
            let ok = !on && workshop::can_afford(&w.player, t.recipe());
            let label = if on { format!(">{}", t.name().to_uppercase()) } else { t.name().to_uppercase() };
            v.push(button(Rect::new(b.x + 150.0 * s + j as f32 * cw, y - s, cw - 3.0 * s, l - s), clip(&label, ((cw - 8.0 * s) / (GLYPH_W * s)) as usize), Msg::Craft(i as u8, t), ok));
        }
    }
    // Recipes.
    let y1 = b.y + l * (2.6 + me.mounts.len() as f32);
    for (j, &t) in Tune::ALL.iter().enumerate() {
        let recipe = t.recipe().iter().map(|(k, n)| format!("{}{}", n, &k.name()[..3].to_uppercase())).collect::<Vec<_>>().join(" ");
        v.push(text(b.x + (j % 2) as f32 * b.w * 0.5, y1 + l * 0.8 * (j / 2) as f32, clip(&format!("{}: {} ({})", t.name(), t.blurb(), recipe), 62).to_uppercase(), DIM));
    }
    // The stash.
    let y2 = y1 + l * 2.8;
    v.push(text(b.x, y2, format!("STASH ({}) - LOOTED WEAPONS. FIT TO A MOUNT OR BREAK DOWN.", w.player.stash.len()), DIM));
    let slots = me.stats().slots as usize;
    for (i, item) in w.player.stash.iter().enumerate().take(6) {
        let y = y2 + l * (1.0 + i as f32);
        let Loot::Weapon { legend, .. } = item;
        let desc = match legend {
            Some(lf) => format!("{} - {}", item.name(), lf.blurb()),
            None => item.name(),
        };
        v.push(text(b.x, y, clip(&desc.to_uppercase(), 48), if legend.is_some() { GOLD } else { TEXT }));
        for k in 0..slots.min(5) {
            v.push(button(Rect::new(b.x + b.w - 150.0 * s + k as f32 * 22.0 * s, y - s, 20.0 * s, l - s), format!("M{}", k + 1), Msg::Equip(i as u8, k as u8), true));
        }
        v.push(button(Rect::new(b.x + b.w - 38.0 * s, y - s, 38.0 * s, l - s), "SCRAP", Msg::ScrapItem(i as u8), true));
    }
    if w.player.stash.is_empty() {
        v.push(text(b.x, y2 + l, "EMPTY. LEGENDARY (*) ENEMIES DROP THEIR WEAPONS; RELIC CACHES HIDE MORE.", DIM));
    }
    v
}

fn outfit_tab(w: &World, sc: &Screen, st: &Station, b: Rect) -> Vec<Widget> {
    let l = sc.line();
    let s = sc.s;
    let Some(me) = w.player_ship() else { return vec![] };
    let d = me.spec();
    let rep = shipyard::report(me);
    let stats = me.stats();
    let rack = st.kind.sells_weapons();
    let mod_rack = st.kind.sells_modules();
    let slots = stats.slots as usize;
    let mut v = vec![text(b.x, b.y, format!("{}  HOLD {}  SLOTS H{}/{} M{}/{} L{}/{}", clip(&d.title(), 28).to_uppercase(), stats.cargo, rep.high.0, rep.high.1, rep.mid.0, rep.mid.1, rep.low.0, rep.low.1), DIM)];
    // Powergrid and CPU gauges.
    let gauge = |v: &mut Vec<Widget>, x: f32, label: &str, used: f32, max: f32, c: Vec4| {
        let over = used > max + 1e-3;
        v.push(text(x, b.y + l, format!("{} {:.0}/{:.0}", label, used, max), if over { BAD } else { c }));
        v.extend(bar(Rect::new(x + 82.0 * s, b.y + l + s, 70.0 * s, 6.0 * s), (used / max.max(1.0)).min(1.0), if over { BAD } else { c }));
    };
    gauge(&mut v, b.x, "PG MW", rep.power, rep.power_max, GOLD);
    gauge(&mut v, b.x + 170.0 * s, "CPU TF", rep.cpu, rep.cpu_max, ACCENT);
    v.push(text(b.x + 340.0 * s, b.y + l, "RESALE 1/2", DIM));

    // High slots: weapons, with the rack's options on each row.
    let y0 = b.y + l * 2.3;
    v.push(text(b.x, y0, "HIGH SLOTS", DIM));
    for i in 0..slots {
        let y = y0 + l * (1.0 + i as f32);
        let m = me.mounts.get(i);
        let label = m.map_or("- EMPTY -".to_string(), |m| m.kind.stats().name.to_uppercase());
        v.push(text(b.x, y, format!("{}", i + 1), DIM));
        v.extend(labelled(b.x + 8.0 * s, y, s, m.map_or(Icon::Hull, |m| weapon_icon(m.kind)), label, if m.is_some() { TEXT } else { DIM }));
        if m.is_some() {
            v.push(button(Rect::new(b.x + 100.0 * s, y - s, 34.0 * s, l - s), "SELL", Msg::Strip(i as u8), true));
        }
        for (j, &k) in rack.iter().enumerate() {
            let price = k.stats().price - m.map_or(0, |m| shipyard::resale(m.kind));
            let bx = b.x + 140.0 * s + j as f32 * 38.0 * s;
            let same = m.is_some_and(|m| m.kind == k);
            v.push(Widget::Icon { at: Vec2::new(bx, y - s), icon: weapon_icon(k), tint: if same { Vec4::splat(0.5) } else { Vec4::ONE }, scale: 1.0 });
            v.push(button(Rect::new(bx + 10.0 * s, y - s, 26.0 * s, l - s), format!("{}K", (price.max(0) + 500) / 1000), Msg::Fit(i as u8, k), !same && price <= w.player.credits));
        }
    }
    if !rack.is_empty() && slots > 0 {
        let rx = b.x + 140.0 * s + rack.len() as f32 * 38.0 * s + 4.0 * s;
        for (j, &k) in rack.iter().enumerate() {
            let ws = k.stats();
            let (pg, cpu, _) = ws.fit;
            v.push(text(rx, y0 + l * (1.0 + j as f32), clip(&format!("{} {:.0}{} PG{:.0} CPU{:.0}", ws.name, ws.damage, ws.dtype.name(), pg, cpu), 30).to_uppercase(), DIM));
        }
    }

    // Mid and low slots: fitted modules, two to a row.
    let y1 = y0 + l * (1.4 + slots.max(rack.len().min(4)) as f32);
    v.push(text(b.x, y1, format!("MID {}/{}  LOW {}/{}", rep.mid.0, rep.mid.1, rep.low.0, rep.low.1), DIM));
    let half = b.w * 0.5;
    for (i, &k) in me.modules.iter().enumerate() {
        let (x, y) = (b.x + (i % 2) as f32 * half, y1 + l * (1.0 + (i / 2) as f32));
        let ms = k.stats();
        v.extend(labelled(x, y, s, module_icon(k), format!("{} {}", if ms.slot == Slot::Mid { "M" } else { "L" }, ms.name.to_uppercase()), TEXT));
        v.push(button(Rect::new(x + half - 44.0 * s, y - s, 34.0 * s, l - s), "SELL", Msg::StripModule(i as u8), true));
    }
    let y2 = y1 + l * (1.4 + me.modules.len().div_ceil(2).max(1) as f32);
    if mod_rack.is_empty() {
        v.push(text(b.x, y2, "NO MODULE RACK HERE. SHIPYARDS AND FOUNDRIES STOCK EVERYTHING.", DIM));
        return v;
    }
    v.push(text(b.x, y2, "MODULE RACK (CLICK TO FIT)", DIM));
    let third = b.w / 3.0;
    for (j, &k) in mod_rack.iter().enumerate() {
        let ms = k.stats();
        let (x, y) = (b.x + (j % 3) as f32 * third, y2 + l * (1.0 + (j / 3) as f32));
        let mut next = me.modules.clone();
        next.push(k);
        let ok = shipyard::report(&Ship { modules: next, ..me.clone() }).ok() && ms.price <= w.player.credits;
        let label = format!("{} {}K", clip(&ms.name.to_uppercase(), 15), (ms.price + 500) / 1000);
        v.push(button(Rect::new(x, y - s, third - 4.0 * s, l - s), label, Msg::FitModule(k), ok));
    }
    // What each rack item does, two to a line, while there's room.
    let y3 = y2 + l * (1.2 + mod_rack.len().div_ceil(3) as f32);
    let cols = ((half - 6.0 * s) / (GLYPH_W * s)) as usize;
    for (j, &k) in mod_rack.iter().enumerate() {
        let y = y3 + l * 0.8 * (j / 2) as f32;
        if y + l > b.y + b.h {
            break;
        }
        let ms = k.stats();
        v.push(text(b.x + (j % 2) as f32 * half, y, clip(&format!("{}: {}", ms.name, ms.blurb), cols).to_uppercase(), DIM * Vec4::new(1.0, 1.0, 1.0, 0.8)));
    }
    v
}
fn dead(w: &World, sc: &Screen) -> Vec<Widget> {
    let t = "HULL BREACH - SHIP LOST";
    let tw = sc.text_w(t, 2.0);
    let _ = w;
    vec![fancy((sc.w - tw) * 0.5, sc.h * 0.4, t, Vec4::new(1.0, 0.85, 0.4, 1.0), Vec4::new(0.9, 0.15, 0.1, 1.0), 2.0)]
}

fn showroom(w: &World, sc: &Screen, i: usize) -> Vec<Widget> {
    let s = sc.s;
    let l = sc.line();
    let list = crate::content::gallery(&w.galaxy, w.here());
    let name = list.get(i).map_or("", |(_, n)| n.as_str());
    let mut v: Vec<Widget> = vec![];
    let title = format!("SHOWROOM {}/{}: {}", i + 1, list.len(), name);
    let tw = sc.text_w(&title, 1.5);
    v.push(fancy((sc.w - tw) * 0.5, 14.0 * s, title, Vec4::new(0.9, 1.0, 1.0, 1.0), Vec4::new(0.3, 0.65, 1.0, 1.0), 1.5));
    let hint = "[ ] OR ARROWS: BROWSE   WHEEL: ZOOM   K: BACK TO THE GAME";
    let hw = sc.text_w(hint, 1.0);
    v.push(text((sc.w - hw) * 0.5, sc.h - l - 10.0 * s, hint, DIM));
    v.push(button(Rect::new(14.0 * s, sc.h * 0.5 - l, 22.0 * s, 2.0 * l), "<", Msg::Showroom(-1), true));
    v.push(button(Rect::new(sc.w - 36.0 * s, sc.h * 0.5 - l, 22.0 * s, 2.0 * l), ">", Msg::Showroom(1), true));
    v
}
