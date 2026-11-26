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
use crate::sim::{crew, missions, shipyard};
use glam::{Vec2, Vec4};

pub fn view(w: &World, sc: &Screen, cam: &CamMats) -> Vec<Widget> {
    if let Some(i) = w.view.showroom {
        return showroom(w, sc, i);
    }
    let mut out = match w.view.mode {
        Mode::Flight => flight(w, sc, cam),
        Mode::Map => map(w, sc),
        Mode::Docked { station, tab } => docked(w, sc, station, tab),
        Mode::Dead { .. } => dead(w, sc),
    };
    out.extend(notes(w, sc));
    out
}

fn fmt_dist(d: f32) -> String {
    if d >= 10_000.0 { format!("{:.0}km", d / 1000.0) } else if d >= 1000.0 { format!("{:.1}km", d / 1000.0) } else { format!("{:.0}m", d) }
}

fn stance_color(w: &World, me: &Ship, t: Target) -> Vec4 {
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
        Target::Asteroid(_) => Vec4::new(0.8, 0.7, 0.6, 1.0),
    }
}

// ---- flight HUD ------------------------------------------------------------

fn flight(w: &World, sc: &Screen, cam: &CamMats) -> Vec<Widget> {
    let Some(me) = w.player_ship() else { return vec![] };
    let s = sc.s;
    let l = sc.line();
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

    // Crosshair & virtual stick.
    let c = sc.size() * 0.5;
    let k = 6.0 * s;
    v.push(line(c - Vec2::new(k, 0.0), c - Vec2::new(k * 0.4, 0.0), ACCENT, s));
    v.push(line(c + Vec2::new(k, 0.0), c + Vec2::new(k * 0.4, 0.0), ACCENT, s));
    v.push(line(c - Vec2::new(0.0, k), c - Vec2::new(0.0, k * 0.4), ACCENT, s));
    v.push(line(c + Vec2::new(0.0, k), c + Vec2::new(0.0, k * 0.4), ACCENT, s));
    // Nose direction (where the guns point) can drift from the camera centre.
    if let Some(p) = cam.project(me.body.pos + me.body.forward() * 1_000.0, sc.size()) {
        v.push(Widget::Frame { r: Rect::new(p.x - 2.0 * s, p.y - 2.0 * s, 4.0 * s, 4.0 * s), c: GOOD });
    }

    // Markers on contacts.
    let all = contacts(w);
    for &(t, d) in all.iter().take(60) {
        let far = match t {
            Target::Station(_) | Target::Gate(_) => false,
            _ => d > 6_000.0,
        };
        let selected = w.view.target == Some(t);
        if far && !selected {
            continue;
        }
        let Some(pos) = w.target_pos(t) else { continue };
        let col = stance_color(w, me, t);
        match cam.project(pos, sc.size()) {
            Some(p) if p.x > 0.0 && p.y > 0.0 && p.x < sc.w && p.y < sc.h => {
                let size = if selected { 9.0 } else { 5.0 } * s;
                v.extend(bracket(p, size, col, s));
                if selected || d < 1_500.0 || matches!(t, Target::Station(_) | Target::Gate(_)) {
                    let label = format!("{} {}", short_name(w, t), fmt_dist(d));
                    v.push(text(p.x + size + 2.0 * s, p.y - 3.0 * s, label, if selected { col } else { col * Vec4::new(1.0, 1.0, 1.0, 0.7) }));
                }
            }
            _ if selected => {
                // Point toward an off-screen target.
                let dir = (cam.view * (pos - cam.eye).extend(0.0)).truncate();
                let d2 = Vec2::new(dir.x, -dir.y).normalize_or_zero();
                let p = c + d2 * (sc.h * 0.42);
                v.push(line(p, p - d2 * 10.0 * s + d2.perp() * 5.0 * s, col, s));
                v.push(line(p, p - d2 * 10.0 * s - d2.perp() * 5.0 * s, col, s));
            }
            _ => {}
        }
    }

    // Target panel.
    if let Some(t) = w.view.target {
        let r = Rect::new(sc.w - 168.0 * s, 8.0 * s, 160.0 * s, l * 4.0 + 8.0 * s);
        v.extend(panel(r));
        let col = stance_color(w, me, t);
        let d = w.target_pos(t).map_or(0.0, |p| p.distance(me.body.pos));
        v.push(text(r.x + 4.0 * s, r.y + 4.0 * s, clip(&w.target_name(t), 26), col));
        v.push(text(r.x + 4.0 * s, r.y + 4.0 * s + l, format!("RANGE {}", fmt_dist(d)), DIM));
        if let Target::Ship(id) = t {
            if let Some(o) = w.ships.get(&id) {
                let os = o.stats();
                v.push(emblem(r.x + 4.0 * s, r.y + 3.0 * s + 2.0 * l, rgb(o.faction.color())));
                let state = if o.overload > 0.0 { "OVERLOAD" } else if o.venting { "VENTING" } else if o.shield_up { "SHIELDED" } else { "" };
                v.push(text(r.x + 15.0 * s, r.y + 4.0 * s + 2.0 * l, format!("{} {} {}", o.faction.short(), if hostile(w, me, o) { "HOSTILE" } else { "" }, state), col));
                v.extend(bar(Rect::new(r.x + 4.0 * s, r.y + 4.0 * s + 3.0 * l, 70.0 * s, 6.0 * s), o.hull / os.hull, HULL_C));
                v.extend(bar(Rect::new(r.x + 80.0 * s, r.y + 4.0 * s + 3.0 * l, 70.0 * s, 6.0 * s), o.flux_frac(), FLUX_C));
            }
        } else if let Target::Station(id) = t {
            if let Some(stn) = w.stations.get(&id) {
                v.push(text(r.x + 4.0 * s, r.y + 4.0 * s + 2.0 * l, stn.faction.name().to_string(), col));
                v.push(text(r.x + 4.0 * s, r.y + 4.0 * s + 3.0 * l, format!("STANDING {:+.0}", w.player.standing(stn.faction)), DIM));
            }
        }
    }

    // Contacts list (click to target).
    let r = Rect::new(sc.w - 168.0 * s, 8.0 * s + l * 4.0 + 14.0 * s, 160.0 * s, l * 9.0 + 6.0 * s);
    v.extend(panel(r));
    v.push(text(r.x + 4.0 * s, r.y + 3.0 * s, "CONTACTS  [TAB] [T]", DIM));
    for (i, &(t, d)) in all.iter().take(8).enumerate() {
        let row = Rect::new(r.x + 2.0 * s, r.y + 3.0 * s + l * (i + 1) as f32, r.w - 4.0 * s, l - s);
        let label = format!("{:<17}{:>7}", clip(&short_name(w, t), 17), fmt_dist(d));
        v.push(button(row, label, Msg::SetTarget(t), true));
    }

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

    // Context prompts.
    let prompt = nearest_station(w)
        .map(|st| match may_dock(w, st) {
            Ok(()) => (format!("[F] DOCK AT {}", st.name), GOOD),
            Err(e) => (e, BAD),
        })
        .or_else(|| nearest_gate(w).map(|g| (format!("[J] JUMP TO {}", w.sys(g.to).name), Vec4::new(0.8, 0.6, 1.0, 1.0))));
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

    if w.view.help {
        v.extend(help(sc));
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
    match k {
        WeaponKind::PulseLaser => Icon::Laser,
        WeaponKind::Autocannon | WeaponKind::Railgun => Icon::Cannon,
        WeaponKind::Missiles => Icon::Missile,
    }
}

/// Bottom-left ship panel: hull, flux and shields, weapons, motion.
fn status(w: &World, me: &Ship, sc: &Screen) -> Vec<Widget> {
    let (s, l) = (sc.s, sc.line());
    let st = effective_stats(w, me);
    let rows = 5.0 + me.mounts.len() as f32 * 0.0;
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
        ("SHIELDS UP [Z]".to_string(), Vec4::new(0.45, 0.85, 1.0, 1.0))
    } else {
        ("SHIELDS DOWN [Z]".to_string(), DIM)
    };
    v.extend(labelled(x, y + 2.0 * l, s, Icon::Shield, shield_t, shield_c));
    // Weapons: one icon per mount, dimmed while reloading.
    let ammo = held(me, Commodity::Munitions) * crate::sim::combat::SALVO_PER_MUNITION;
    for (i, m) in me.mounts.iter().enumerate() {
        let ready = m.cooldown <= 0.0 && me.overload <= 0.0;
        let tint = if ready { Vec4::ONE } else { Vec4::new(0.5, 0.5, 0.55, 0.8) };
        v.push(Widget::Icon { at: Vec2::new(x + i as f32 * 12.0 * s, y + 3.0 * l - s), icon: weapon_icon(m.kind), tint, scale: 1.0 });
    }
    if me.mounts.iter().any(|m| m.kind.stats().guided) {
        v.push(text(x + me.mounts.len() as f32 * 12.0 * s + 2.0 * s, y + 3.0 * l, format!("MSL {}", ammo), if ammo > 0 { GOLD } else { BAD }));
    }
    let flags = [(w.view.cruise, "CRUISE"), (me.controls.boost, "BOOST"), (w.view.autopilot, "AUTO")].iter().filter(|f| f.0).map(|f| f.1).collect::<Vec<_>>().join(" ");
    v.push(text(x, y + 4.0 * l, format!("{:>4.0} M/S {}", me.body.vel.length(), flags), TEXT));
    v.extend(labelled(x + 100.0 * s, y + 4.0 * l, s, Icon::Cargo, format!("{}/{}", cargo_total(&me.cargo), st.cargo), DIM));
    v
}

fn bracket(p: Vec2, size: f32, c: Vec4, s: f32) -> Vec<Widget> {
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
        _ => w.target_name(t),
    }
}

fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_string() } else { s.chars().take(n - 1).collect::<String>() + "." }
}

fn help(sc: &Screen) -> Vec<Widget> {
    let s = sc.s;
    let l = sc.line();
    let lines = [
        "MOUSE   STEER (V TOGGLES)",
        "W/S     THRUST  A/D STRAFE",
        "SPC/CTL LIFT    Q/E ROLL",
        "ARROWS  PITCH/YAW",
        "SHIFT   BOOST   C CRUISE",
        "LMB     FIRE    RMB MINE",
        "R/MMB   MISSILES  Z SHIELDS",
        "X       VENT FLUX (DEFENCELESS)",
        "TAB/T   TARGET  G AUTOPILOT",
        "F DOCK  J JUMP  M MAP",
        "P PIXELS  WHEEL ZOOM  H HELP",
    ];
    let r = Rect::new(8.0 * s, 8.0 * s + l * 3.0 + 16.0 * s, 160.0 * s, l * lines.len() as f32 + 6.0 * s);
    let mut v: Vec<Widget> = panel(r).into();
    v.extend(lines.iter().enumerate().map(|(i, t)| text(r.x + 4.0 * s, r.y + 3.0 * s + l * i as f32, *t, DIM)));
    v
}

fn notes(w: &World, sc: &Screen) -> Vec<Widget> {
    let s = sc.s;
    let l = sc.line();
    let recent: Vec<&Note> = w.view.notes.iter().filter(|n| w.time - n.t < 14.0).collect();
    let recent = &recent[recent.len().saturating_sub(5)..];
    let base = if matches!(w.view.mode, Mode::Docked { .. } | Mode::Map) { sc.h - l * 6.0 - 26.0 * s } else { 26.0 * s };
    recent
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let age = (w.time - n.t) as f32;
            let alpha = (1.0 - (age - 10.0) / 4.0).clamp(0.0, 1.0);
            let t = n.text.to_uppercase();
            let tw = sc.text_w(&t, 1.0);
            text((sc.w - tw) * 0.5, base + l * i as f32, t, rgb(n.color) * Vec4::new(1.0, 1.0, 1.0, alpha))
        })
        .collect()
}

// ---- galaxy map ------------------------------------------------------------

fn map(w: &World, sc: &Screen) -> Vec<Widget> {
    let s = sc.s;
    let l = sc.line();
    let r = Rect::new(20.0 * s, 20.0 * s, sc.w - 40.0 * s, sc.h - 40.0 * s);
    let mut v: Vec<Widget> = panel(r).into();
    v.push(text(r.x + 6.0 * s, r.y + 5.0 * s, "GALAXY MAP - CLICK A SYSTEM TO PLOT A ROUTE   [M] CLOSE", ACCENT));
    // Leave room at the bottom for the faction legend (two columns).
    let legend_rows = w.galaxy.factions.len().div_ceil(2) as f32;
    let inner = r.inset(30.0 * s);
    let inner = Rect::new(inner.x, inner.y, inner.w, inner.h - legend_rows * l);
    let to_screen = |p: Vec2| Vec2::new(inner.x + p.x / 100.0 * inner.w, inner.y + p.y / 60.0 * inner.h);
    let here = w.here();
    let route: Vec<SysId> = std::iter::once(here).chain(w.view.route.iter().copied()).collect();
    for sys in &w.galaxy.systems {
        for &o in &sys.lanes {
            if o.0 > sys.id.0 {
                let on_route = route.windows(2).any(|p| (p[0] == sys.id && p[1] == o) || (p[1] == sys.id && p[0] == o));
                v.push(line(to_screen(sys.map), to_screen(w.sys(o).map), if on_route { Vec4::new(0.8, 0.6, 1.0, 1.0) } else { Vec4::new(0.3, 0.4, 0.5, 0.8) }, if on_route { 2.0 * s } else { s }));
            }
        }
    }
    let mission_systems: Vec<SysId> = w
        .player
        .missions
        .iter()
        .filter_map(|m| match m.kind {
            MissionKind::Bounty { system, .. } => Some(system),
            MissionKind::Deliver { to, .. } | MissionKind::Procure { to, .. } => w.stations.get(&to).map(|s| s.system),
        })
        .collect();
    for sys in &w.galaxy.systems {
        let p = to_screen(sys.map);
        let col = rgb(sys.owner.color());
        let k = 5.0 * s;
        v.push(Widget::Icon { at: p - Vec2::splat(4.5 * s), icon: Icon::Star, tint: rgb(sys.star.color).lerp(Vec4::ONE, 0.3), scale: 1.0 });
        if sys.id == here {
            v.push(Widget::Frame { r: Rect::new(p.x - k * 1.4, p.y - k * 1.4, k * 2.8, k * 2.8), c: ACCENT });
        }
        if mission_systems.contains(&sys.id) {
            v.push(Widget::Frame { r: Rect::new(p.x - k, p.y - k, k * 2.0, k * 2.0), c: GOLD });
        }
        let stations = w.stations.values().filter(|st| st.system == sys.id).map(|st| st.kind.name().split(' ').next().unwrap_or("")).collect::<Vec<_>>().join(",");
        v.push(button(Rect::new(p.x - 4.0 * s, p.y + k, sc.text_w(&sys.name, 1.0) + 8.0 * s, l), sys.name.to_string(), Msg::PlotRoute(sys.id), sys.id != here));
        v.push(emblem(p.x - 4.0 * s, p.y + k + l - s, col));
        v.push(text(p.x + 7.0 * s, p.y + k + l, format!("{} {}", sys.owner.short(), stations), col * Vec4::new(1.0, 1.0, 1.0, 0.8)));
        if sys.owner.is_pirate() && crate::sim::combat::hostile_to_player(w, sys.owner) {
            v.extend(labelled(p.x - 4.0 * s, p.y + k + 2.0 * l + if sys.fauna.is_some() { l } else { 0.0 }, s, Icon::Skull, "PIRATES", BAD));
        }
        if sys.fauna.is_some() {
            v.push(text(p.x - 2.0 * s, p.y + k + 2.0 * l, "FAUNA", Vec4::new(0.5, 1.0, 1.0, 0.8)));
        }
    }
    for (i, &f) in w.galaxy.factions.iter().enumerate() {
        let y = r.y + r.h - l * (legend_rows - (i / 2) as f32) - 4.0 * s;
        let x = r.x + (i % 2) as f32 * r.w * 0.5;
        let c = f.color();
        v.push(emblem(x + 6.0 * s, y - s, rgb(c)));
        v.push(text(x + 17.0 * s, y, format!("{} {:+.0}  {}", f.name(), w.player.standing(f), f.ethos().name().to_uppercase()), rgb(c)));
    }
    v
}

// ---- docked ------------------------------------------------------------------

fn docked(w: &World, sc: &Screen, station: Id, tab: Tab) -> Vec<Widget> {
    let Some(st) = w.stations.get(&station) else { return vec![] };
    let s = sc.s;
    let l = sc.line();
    let pw = (sc.w - 40.0 * s).min(440.0 * s);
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

    let tabs = [(Tab::Market, "1 MARKET"), (Tab::Shipyard, "2 SHIPS"), (Tab::Missions, "3 JOBS"), (Tab::Crew, "4 CREW"), (Tab::Industry, "5 INDUSTRY"), (Tab::Outfit, "6 OUTFIT")];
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
    });
    v
}

fn market(w: &World, sc: &Screen, st: &Station, b: Rect) -> Vec<Widget> {
    let s = sc.s;
    let l = sc.line();
    let Some(me) = w.player_ship() else { return vec![] };
    let mut v = vec![text(b.x + 11.0 * s, b.y, format!("{:<12}{:>6}{:>6}{:>6}{:>6}", "GOOD", "STOCK", "BUY", "SELL", "HOLD"), DIM)];
    let bx = b.x + 11.0 * s + sc.text_w("x", 1.0) * 37.0;
    for (i, &c) in Commodity::ALL.iter().enumerate() {
        let y = b.y + l * (i + 1) as f32;
        let have = held(me, c);
        let cheap = ask(st, c) as f32 <= c.base_price() * 0.8;
        let dear = bid(st, c) as f32 >= c.base_price() * 1.25;
        let col = if dear { GOLD } else if cheap { GOOD } else { TEXT };
        v.extend(labelled(b.x, y, s, Icon::commodity(c), format!("{:<12}{:>6.0}{:>6}{:>6}{:>6}", c.name(), stock(st, c), ask(st, c), bid(st, c), have), col));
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
    v.push(text(b.x + 15.0 * s, b.y + l, format!("{:<24}{:>8}{:>6}{:>5}{:>5}{:>7}", "MODEL / CLASS", "COST", "HULL", "SPD", "HOLD", "H/M/L"), DIM));
    for (i, &k) in offers.iter().enumerate() {
        let y = b.y + l * (2.2 + i as f32 * 2.55);
        let d = Design::of(k);
        let h = d.hull;
        let (guns, mods) = d.stock_fit();
        let fit = crate::sim::design::fitted(&h, &guns, &mods);
        let q = shipyard::quote(w, st.id, k);
        v.extend(labelled(b.x, y, s, Icon::Ship, format!("{:<24}{:>8}{:>6.0}{:>5.0}{:>5}{:>7}", clip(&d.title(), 23), h.price, fit.hull, fit.speed, fit.cargo, format!("{}/{}/{}", h.high, h.mid, h.low)), TEXT));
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
    let mut v = vec![text(b.x, b.y, format!("STATION BAR - LOOKING FOR WORK.  BUNKS {}/{}", w.player.crew.len(), slots), DIM)];
    for (i, c) in crew::candidates(w, st.id).iter().enumerate() {
        let y = b.y + l * (1.0 + i as f32 * 1.6);
        v.push(text(b.x, y, format!("{:<18} {:<10} SKILL {}  WAGE {}/DAY", c.name, c.role.name(), c.skill, c.wage), TEXT));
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
        v.push(text(b.x, y, format!("{:<18} {:<10} SKILL {}  {}/DAY", c.name, c.role.name(), c.skill, c.wage), TEXT));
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
        v.push(text(b.x, y, format!("{:<16} {:>5.0} {}/MIN  {}{}", k.name(), rate * 60.0, item.name(), cost, need), TEXT));
        v.push(button(Rect::new(b.x + b.w - 50.0 * s, y - s, 50.0 * s, l - s), "BUILD", Msg::Build(k), ok));
    }
    let y0 = b.y + l * 7.6;
    let mine: Vec<&Facility> = w.facilities.values().collect();
    v.push(text(b.x, y0, format!("YOUR HOLDINGS ({})", mine.len()), DIM));
    for (i, f) in mine.iter().take(6).enumerate() {
        let where_ = w.stations.get(&f.station).map_or("?".to_string(), |s| format!("{} / {}", s.name, w.sys(s.system).name));
        v.push(text(b.x, y0 + l * (i + 1) as f32, format!("{:<16} AT {:<22} EARNED {}", f.kind.name(), where_, f.sold_total), TEXT));
    }
    v
}

fn module_icon(k: ModuleKind) -> Icon {
    match k {
        ModuleKind::ShieldBooster => Icon::Shield,
        ModuleKind::FluxCapacitor | ModuleKind::HeatSink | ModuleKind::PowerRelay => Icon::Flux,
        ModuleKind::CargoExpander => Icon::Cargo,
        ModuleKind::MiningLaser => Icon::Ore,
        _ => Icon::Hull,
    }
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
            let (pg, cpu, _) = crate::sim::design::weapon_fit(k);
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
        next.push_back(k);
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
    let hint = "[ ] OR ARROWS: BROWSE   WHEEL: ZOOM   P: PIXEL SIZE   K: BACK TO THE GAME";
    let hw = sc.text_w(hint, 1.0);
    v.push(text((sc.w - hw) * 0.5, sc.h - l - 10.0 * s, hint, DIM));
    v.push(button(Rect::new(14.0 * s, sc.h * 0.5 - l, 22.0 * s, 2.0 * l), "<", Msg::Showroom(-1), true));
    v.push(button(Rect::new(sc.w - 36.0 * s, sc.h * 0.5 - l, 22.0 * s, 2.0 * l), ">", Msg::Showroom(1), true));
    v
}
