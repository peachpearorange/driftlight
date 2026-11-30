//! `update : (World, Msg) -> World` — the player's will, applied.

use super::msg::Msg;
use crate::fp::{min_by_f32, Pipe};
use crate::sim::combat::hostile_to_player;
use crate::sim::data::*;
use crate::sim::events::{self, Event};
use crate::sim::world::*;
use crate::sim::{crew, economy, fleets, industry, missions, shipyard, sites, tacs, workshop};
use glam::{Quat, Vec3};

const WARN: Vec3 = Vec3::new(1.0, 0.55, 0.4);
const INFO: Vec3 = Vec3::new(0.7, 0.9, 1.0);

fn docked_at(w: &World) -> Option<Id> {
    match w.view.mode {
        Mode::Docked { station, .. } => Some(station),
        _ => None,
    }
}

// DECISION docking-rights [inferred]: Hostile factions refuse docking. Pirate dens let you in unless your standing with them is below -40.
//   why: pirate dens are reachable by anyone not openly at war with them, so the outlaw path stays open.
pub fn may_dock(w: &World, st: &Station) -> Result<(), String> {
    if st.kind == StationKind::Den {
        return if w.player.standing(st.faction) >= -40.0 { Ok(()) } else { Err("The Den's guns track you. Not today.".into()) };
    }
    if hostile_to_player(w, st.faction) {
        return Err(format!("{} denies docking clearance.", st.faction.name()));
    }
    Ok(())
}

pub fn nearest_station(w: &World) -> Option<&Station> {
    let s = w.player_ship()?;
    min_by_f32(w.stations.values().filter(|st| st.system == s.system && st.pos.distance(s.body.pos) < crate::tweak::tweaks().world.dock_range), |st| st.pos.distance(s.body.pos))
}

pub fn nearest_gate(w: &World) -> Option<&Gate> {
    let s = w.player_ship()?;
    w.gates.values().find(|g| g.system == s.system && g.pos.distance(s.body.pos) < crate::tweak::tweaks().world.gate_range)
}

fn dock(w: World) -> World {
    let Some(st) = nearest_station(&w).cloned() else { return w.note("No station in docking range.", WARN) };
    if let Err(e) = may_dock(&w, &st) {
        return w.note(e, WARN);
    }
    let pid = w.player.ship;
    // DECISION free-repairs [inferred]: Docking is instant within range, and fully repairs your hull, flux and subsystems for free. The last station you docked at becomes your home, where you respawn.
    //   alt: paid repairs, making damage a money sink.
    // Station crews patch you up for free while you're aboard.
    w.with_ship(pid, |s| Ship { body: Body { vel: Vec3::ZERO, spin: Vec3::ZERO, ..s.body }, controls: Controls::default(), hull: s.stats().hull, flux: 0.0, overload: 0.0, venting: false, subsys: [1.0; 4], ..s })
        .with_view(|v| View { mode: Mode::Docked { station: st.id, tab: Tab::Market }, autopilot: false, ..v })
        .with_player(|p| Player { home: st.id, ..p })
        .note(format!("Docked at {} ({}).", st.name, st.kind.name()), INFO)
        .pipe(|w| missions::on_dock(w, st.id))
}

fn undock(w: World) -> World {
    let Some(sid) = docked_at(&w) else { return w };
    let st = w.stations[&sid].clone();
    let pid = w.player.ship;
    let out = st.rot * Vec3::Z;
    let rot = st.rot * Quat::from_rotation_y(std::f32::consts::PI);
    let pos = st.pos + st.rot * Vec3::new(0.0, -6.0, 150.0);
    w.with_ship(pid, |s| Ship { body: Body { pos, rot, vel: out * 30.0, spin: Vec3::ZERO }, ..s })
        .with_view(|v| View { mode: Mode::Flight, cam: Camera { rot, look: Vec3::NEG_Z, rel: Quat::IDENTITY, ..v.cam }, ..v })
}

/// Everything worth pointing at in the current system, nearest first.
pub fn contacts(w: &World) -> Vec<(Target, f32)> {
    let Some(me) = w.player_ship() else { return vec![] };
    let (sys, p) = (me.system, me.body.pos);
    let mut v: Vec<(Target, f32)> = w
        .ships
        .values()
        .filter(|s| s.system == sys && s.id != me.id)
        .map(|s| (Target::Ship(s.id), s.body.pos.distance(p)))
        .chain(w.stations.values().filter(|s| s.system == sys).map(|s| (Target::Station(s.id), s.pos.distance(p))))
        .chain(w.gates.values().filter(|g| g.system == sys).map(|g| (Target::Gate(g.id), g.pos.distance(p))))
        .chain(w.creatures.values().filter(|c| c.system == sys).map(|c| (Target::Creature(c.id), c.body.pos.distance(p))))
        .chain(w.facilities.values().filter(|f| f.system == sys).map(|f| (Target::Facility(f.id), f.pos.distance(p))))
        .chain(w.pods.values().filter(|f| f.system == sys).map(|f| (Target::Pod(f.id), f.pos.distance(p))))
        .chain(w.sites.values().filter(|s| s.system == sys && s.found() && s.cleared == 0).map(|s| (Target::Site(s.id), w.site_waypoint(s).distance(p))))
        .chain(w.caches.values().filter(|c| c.system == sys && c.pos.distance(p) < 20_000.0).map(|c| (Target::Cache(c.id), c.pos.distance(p))))
        .chain(w.sys(sys).planets.iter().enumerate().map(|(i, pl)| (Target::Planet(sys, i as u8), (pl.pos(w.time).distance(p) - pl.radius).max(0.0))))
        .chain(w.sys(sys).fields.iter().map(|&f| (Target::Field(f as u16), (w.galaxy.fields[f].center.distance(p) - w.galaxy.fields[f].radius).max(0.0))))
        .collect();
    v.sort_by(|a, b| a.1.total_cmp(&b.1));
    v
}

fn cycle_target(w: World) -> World {
    let list = contacts(&w);
    if list.is_empty() {
        return w;
    }
    let i = w.view.target.and_then(|t| list.iter().position(|(x, _)| *x == t)).map_or(0, |i| (i + 1) % list.len());
    let t = list[i].0;
    w.with_view(|v| View { target: Some(t), ..v })
}

fn target_ahead(w: World) -> World {
    let Some(me) = w.player_ship() else { return w };
    let fwd = w.view.cam.rot * Vec3::NEG_Z;
    let eye = w.view.cam.pos;
    let rocks = w.asteroids.values().filter(|a| a.system == me.system && a.pos.distance(me.body.pos) < 4_000.0).map(|a| Target::Asteroid(a.id));
    let all = contacts(&w).into_iter().map(|(t, _)| t).chain(rocks);
    let best = min_by_f32(all.filter_map(|t| w.target_pos(t).map(|p| (t, (p - eye).normalize_or_zero().dot(fwd)))).filter(|(_, c)| *c > 0.96), |(_, c)| -c);
    match best {
        Some((t, _)) => w.with_view(|v| View { target: Some(t), ..v }),
        None => w,
    }
}

fn jump(w: World) -> World {
    let pid = w.player.ship;
    if let Some((site, from)) = sites::gate_here(&w) {
        return sites::accelerate(w, &site, from);
    }
    match nearest_gate(&w).map(|g| g.id) {
        Some(gate) => events::apply(w, Event::Jump { ship: pid, gate }),
        None => w.note("No jump gate in range. Fly into a gate ring (or target one and engage autopilot with G).", WARN),
    }
}

// DECISION route-warnings [inferred]: Plotting a route engages the autopilot at once and warns you if it crosses space held by pirates who are hostile to you.
fn plot(w: World, to: SysId) -> World {
    let here = w.here();
    match w.galaxy.route(here, to) {
        Some(r) if !r.is_empty() => {
            let n = r.len();
            let name = w.sys(to).name.clone();
            let raiders = r.iter().map(|s| w.sys(*s).owner).find(|&o| o.is_pirate() && hostile_to_player(&w, o));
            let risky = raiders.is_some();
            w.with_view(|v| View { route: r, autopilot: true, heading: None, keep: None, engage: false, ..v })
                .note(format!("Route to {} plotted: {} jump{}. Autopilot engaged.", name, n, if n == 1 { "" } else { "s" }), INFO)
                .pipe_if(risky, |w| {
                    let who = raiders.map(|f| f.name()).unwrap_or_default();
                    w.note(format!("Warning: the route crosses {who} space. They shoot first."), WARN)
                })
        }
        _ => w.with_view(|v| View { route: vec![], ..v }),
    }
}

/// Target `t` and hand the helm to the autopilot: park by it, or (`fight`)
/// fight it or mine it.
fn approach(w: World, t: Target, fight: bool) -> World {
    if w.player_ship().is_none() || w.target_pos(t).is_none() {
        return w;
    }
    let name = w.target_name(t);
    let verb = match t {
        Target::Ship(_) if fight => "attacking",
        Target::Asteroid(_) if fight => "mining",
        _ => "approaching",
    };
    w.with_view(|v| View {
        target: Some(t),
        autopilot: true,
        engage: fight,
        heading: None,
        keep: None,
        halt: false,
        dock_on_arrival: false,
        route: vec![],
        ..v
    })
    .note(format!("Autopilot: {verb} {name}."), INFO)
}

// DECISION warp-to [deliberate]: Warp-to lands on the near side of the target at the chosen range from its surface (stations never closer than their own radius plus 200 m), and leaves the autopilot off: you arrive and decide.
//   why: EVE's warp-to-within; landing on the near side keeps the path clear of the thing itself.
fn warp_to(w: World, t: Target, range: f32) -> World {
    let Some(me) = w.player_ship().cloned() else { return w };
    let (Some(sys), Some(tp)) = (w.target_system(t), w.target_pos(t)) else { return w };
    if sys != me.system {
        return w.note("Warp: that's in another system. Plot a route on the map.", WARN);
    }
    let r = w.target_radius(t) + if matches!(t, Target::Station(_)) { range.max(200.0) } else { range };
    let to = tp + (me.body.pos - tp).normalize_or(Vec3::Z) * r;
    match crate::sim::flight::start_warp(&w, me.id, to) {
        Ok(s) => {
            let name = w.target_name(t);
            World { ships: crate::fp::MapExt::update(w.ships.clone(), me.id, s), ..w }
                .with_view(|v| View { target: Some(t), autopilot: false, heading: None, engage: false, keep: None, halt: false, dock_on_arrival: false, route: vec![], ..v })
                .note(format!("Aligning to warp: {name}."), INFO)
        }
        Err(e) => w.note(e, WARN),
    }
}

/// Orbit the target, or hold a range off it.
fn keep_on(w: World, t: Target, k: Keep) -> World {
    if w.player_ship().is_none() || w.target_pos(t).is_none() {
        return w;
    }
    let name = w.target_name(t);
    let what = match k {
        Keep::Orbit(r) => format!("orbiting {name} at {}", super::view::fmt_dist(r)),
        Keep::Range(r) => format!("keeping {} from {name}", super::view::fmt_dist(r)),
    };
    w.with_view(|v| View {
        target: Some(t),
        autopilot: true,
        engage: false,
        heading: None,
        keep: Some(k),
        halt: false,
        dock_on_arrival: false,
        route: vec![],
        ..v
    })
    .note(format!("Autopilot: {what}."), INFO)
}

// DECISION mind-swap [deliberate]: Any other ship's radial offers TAKE OVER: you become its pilot, ship, hold, fittings and all, and its old pilot wakes up in yours, flying it as a patroller. Your wingmen switch to the new ship; the ship's own escorts now escort you. Your standing, credits, crew and stash go with you (hostility is judged by standing, so whose flag the hull flies doesn't matter). The camera swoops across from the old ship to the new one.
//   why: the player asked to mind-swap with NPCs they see and become them.
/// Swap bodies with the pilot of ship `id`.
fn mind_swap(w: World, id: Id) -> World {
    let old = w.player.ship;
    let (Some(me), Some(them)) = (w.ships.get(&old).cloned(), w.ships.get(&id).cloned()) else { return w };
    if id == old || !matches!(w.view.mode, Mode::Flight | Mode::Map) {
        return w;
    }
    let from = w.view.cam;
    let dist = from.pos.distance(me.body.pos).max(1.0);
    let blend = crate::sim::world::MapCam::seeing(&from, dist, 0.0);
    let ships = w.ships.clone().into_iter().map(|(k, s)| {
        let s = if k == id {
            Ship { brain: Brain::Player, fleet: None, wing: false, wanted: None, grudge: None, controls: Controls::default(), ..s }
        } else if k == old {
            Ship { brain: Brain::Patrol { waypoint: s.body.pos, until: w.time + 120.0 }, controls: Controls::default(), ..s }
        } else if s.wing && matches!(s.brain, Brain::Escort { leader, .. } if leader == old) {
            let Brain::Escort { slot, .. } = s.brain else { unreachable!() };
            Ship { brain: Brain::Escort { leader: id, slot }, ..s }
        } else {
            s
        };
        (k, s)
    }).collect();
    let view_target = if w.view.target == Some(Target::Ship(id)) { Some(Target::Ship(old)) } else { w.view.target };
    let name = them.name.clone();
    let mode = w.view.mode;
    let w = World { ships, ..w }.with_player(|p| Player { ship: id, ..p });
    let w = w.with_view(|v| View {
        target: view_target,
        autopilot: false,
        heading: None,
        engage: false,
        keep: None,
        halt: false,
        dock_on_arrival: false,
        route: vec![],
        radial: None,
        set_speed: None,
        catchup: false,
        cam: Camera { look: Vec3::NEG_Z, orbit: glam::Vec2::ZERO, ..v.cam },
        map: MapView { closing: (mode == Mode::Flight).then_some((blend, 0.0)), ..v.map },
        ..v
    });
    w.note(format!("You open your eyes aboard the {name}."), Vec3::new(0.8, 0.6, 1.0))
}

/// Direct control on (right button held on space) or off. Leaving starts
/// the command camera where the chase camera is looking now.
fn direct(w: World, on: bool) -> World {
    if on == w.view.mouse_steer {
        return w;
    }
    let ship = w.player_ship().map_or(Quat::IDENTITY, |s| s.body.rot);
    let f = ship.inverse() * (w.view.cam.rot * Vec3::NEG_Z);
    let w = w.with_view(|v| View { mouse_steer: on, catchup: on, cam: Camera { orbit: glam::Vec2::ZERO, look: f, ..v.cam }, ..v });
    if on {
        w.with_view(|v| View { autopilot: false, heading: None, engage: false, keep: None, halt: false, route: vec![], ..v })
    } else {
        w
    }
}


fn trade(w: World, item: Commodity, qty: i64) -> World {
    let Some(sid) = docked_at(&w) else { return w };
    let pid = w.player.ship;
    match economy::trade(w, pid, sid, item, qty) {
        Ok(w) => w,
        Err((w, e)) => w.note(
            match e {
                economy::TradeError::NoFunds => "Not enough credits.",
                economy::TradeError::NoStock => "The station doesn't have that many.",
                economy::TradeError::NoSpace => "Not enough cargo space.",
                economy::TradeError::NotHeld => "You don't have that many.",
            },
            WARN,
        ),
    }
}

pub fn update(w: World, msg: Msg) -> World {
    match msg {
        Msg::Dock => match w.view.mode {
            Mode::Flight | Mode::Map => dock(w),
            _ => w,
        },
        Msg::Undock => undock(w),
        Msg::Jump if w.view.mode == Mode::Flight => jump(w),
        Msg::Jump => w,
        Msg::ToggleMap => match w.view.mode {
            Mode::Flight => super::map::open(w),
            Mode::Map => super::map::close(w),
            _ => w,
        },
        Msg::ToggleHelp => w.with_view(|v| View { help: !v.help, ..v }),
        Msg::Fit(slot, kind) => match docked_at(&w) {
            Some(st) => shipyard::fit(w, st, slot as usize, kind),
            None => w,
        },
        Msg::Strip(slot) => shipyard::strip(w, slot as usize),
        Msg::FitModule(kind) => match docked_at(&w) {
            Some(st) => shipyard::fit_module(w, st, kind),
            None => w,
        },
        Msg::StripModule(i) => shipyard::strip_module(w, i as usize),
        Msg::ToggleAutopilot => {
            let on = !w.view.autopilot && (w.view.target.is_some() || !w.view.route.is_empty());
            let w = w.with_view(|v| View { autopilot: on, heading: None, engage: false, keep: None, halt: false, ..v });
            if on { w.note("Autopilot engaged.", INFO) } else { w.note("Autopilot off. (Select a target or plot a route on the map first.)", INFO) }
        }
        Msg::Direct(on) => direct(w, on),
        Msg::CycleTarget => cycle_target(w),
        Msg::TargetAhead => target_ahead(w),
        Msg::SetTarget(t) => w.with_view(|v| View { target: Some(t), ..v }),
        Msg::Tab(tab) => match w.view.mode {
            Mode::Docked { station, .. } => w.with_view(|v| View { mode: Mode::Docked { station, tab }, ..v }),
            _ => w,
        },
        Msg::Buy(item, n) => trade(w, item, n as i64),
        Msg::Sell(item, n) => trade(w, item, -(n as i64)),
        Msg::BuyShip(key) => match docked_at(&w) {
            Some(st) => shipyard::buy(w, st, key),
            None => w,
        },
        Msg::Accept(slot) => match docked_at(&w) {
            Some(st) => missions::accept(w, st, slot),
            None => w,
        },
        Msg::Abandon(id) => missions::abandon(w, id),
        Msg::Hire(name) => match docked_at(&w) {
            Some(st) => crew::hire(w, st, &name),
            None => w,
        },
        Msg::Dismiss(name) => crew::dismiss(w, &name),
        Msg::Build(kind) => match docked_at(&w) {
            Some(st) => industry::build(w, st, kind),
            None => w,
        },
        Msg::PlotRoute(to) => plot(w, to),
        Msg::Showroom(step) => {
            let n = crate::content::gallery(&w.galaxy, w.here()).len() as i32;
            let next = w.view.showroom.map_or(0, |i| (i as i32 + step).rem_euclid(n)) as usize;
            w.with_view(|v| View { showroom: Some(next), ..v })
        }
        Msg::CloseShowroom => w.with_view(|v| View { showroom: None, ..v }),
        Msg::Zoom(d) => w.with_view(|v| View { zoom: (v.zoom * (1.0 + d)).clamp(0.4, 4.0), ..v }),
        Msg::Interact => match sites::cache_here(&w).map(|c| c.id) {
            Some(c) if w.player.cracking != Some(c) => sites::start_cracking(w, c),
            Some(_) => w,
            None => update(w, Msg::Dock),
        },
        Msg::Tacs => match w.view.tacs {
            Some(_) => tacs::execute(w),
            None if w.view.mode == Mode::Flight => tacs::open(w),
            None => w,
        },
        Msg::TacsQueue(sub) => tacs::queue(w, sub),
        Msg::TacsCancel => tacs::close(w),
        Msg::Order(o) => {
            if w.player.wingmen.is_empty() {
                return w.note("You have no wingmen. Hire some at a station bar (CREW tab).", INFO);
            }
            let text = match o {
                Orders::Engage => "Wingmen: engaging your target.",
                Orders::FormUp => "Wingmen: forming up on you.",
            };
            w.with_player(|p| Player { orders: o, ..p }).note(text, INFO)
        }
        Msg::Craft(slot, t) => match docked_at(&w) {
            Some(_) => workshop::craft(w, slot as usize, t),
            None => w,
        },
        Msg::Equip(i, slot) => match docked_at(&w) {
            Some(_) => workshop::equip(w, i as usize, slot as usize),
            None => w,
        },
        Msg::ScrapItem(i) => workshop::scrap_item(w, i as usize),
        Msg::Unmount(slot) => match docked_at(&w) {
            Some(_) => workshop::unmount(w, slot as usize),
            None => w,
        },
        Msg::RepairFacility(id) => workshop::repair_facility(w, id),
        Msg::Fortify(id) => workshop::fortify(w, id),
        Msg::HireWing(name) => match docked_at(&w) {
            Some(st) => fleets::hire(w, st, &name),
            None => w,
        },
        Msg::DismissWing(name) => fleets::dismiss(w, &name),
        Msg::Approach(t) => approach(w, t, false),
        Msg::Engage(t) => {
            let fight = matches!(t, Target::Ship(_) | Target::Asteroid(_));
            approach(w, t, fight)
        }
        Msg::FlyToward(dir) => {
            let dir = dir.normalize_or_zero();
            if dir == Vec3::ZERO || !matches!(w.view.mode, Mode::Flight) {
                return w;
            }
            w.with_view(|v| View { heading: Some(dir), autopilot: true, engage: false, keep: None, halt: false, dock_on_arrival: false, route: vec![], ..v })
        }
        Msg::Stop => {
            let pid = w.player.ship;
            w.with_view(|v| View { autopilot: false, heading: None, engage: false, keep: None, dock_on_arrival: false, halt: true, route: vec![], radial: None, ..v })
                .with_ship(pid, |s| Ship { controls: Controls { shield: s.controls.shield, brake: true, ..Controls::default() }, warp: s.warp.filter(|wp| wp.stage != WarpStage::Align), ..s })
                .note("All stop.", INFO)
        }
        Msg::Orbit(t, r) => keep_on(w, t, Keep::Orbit(r)),
        Msg::WarpTo(t, r) => warp_to(w, t, r),
        Msg::Activate(n) => {
            let Some(me) = w.player_ship() else { return w };
            match crate::sim::modules::hotbar(me).get(n as usize) {
                Some(&a) => crate::sim::modules::activate(w.clone(), me.id, a, w.view.target),
                None => w,
            }
        }
        Msg::OverviewTab(i) => w.with_view(|v| View { overview: i, ..v }),
        Msg::KeepRange(t, r) => keep_on(w, t, Keep::Range(r)),
        Msg::DockAt(t) => match t {
            Target::Station(id) if nearest_station(&w).is_some_and(|s| s.id == id) => update(w, Msg::Dock),
            Target::Station(_) => approach(w, t, false).with_view(|v| View { dock_on_arrival: true, ..v }),
            _ => w,
        },
        Msg::MindSwap(id) => mind_swap(w, id),
        Msg::LookAt(t) => match (w.target_pos(t), w.view.mode) {
            (Some(p), Mode::Flight) => {
                let ship = w.player_ship().map_or(Quat::IDENTITY, |s| s.body.rot);
                let f = ship.inverse() * (p - w.view.cam.pos).normalize_or(Vec3::NEG_Z);
                w.with_view(|v| View { cam: Camera { look: f, ..v.cam }, target: Some(t), ..v })
            }
            _ => w,
        },
        Msg::ShowOnMap(t) => {
            let w = if w.view.mode == Mode::Map { w } else { super::map::open(w) };
            let sys = w.target_system(t).unwrap_or(w.here());
            let w = super::map::update(w, Msg::MapShow(sys));
            let w = super::map::update(w, Msg::MapSelect(Some(MapSel::Object(t))));
            super::map::focus_close(w)
        }
        Msg::RadialOpen(at, subject) => w.with_view(|v| View { radial: Some(Radial { at, subject, age: 0.0, expanded: None }), ..v }),
        Msg::RadialExpand(i) => w.with_view(|v| View { radial: v.radial.map(|r| Radial { expanded: i, ..r }), ..v }),
        Msg::RadialClose => w.with_view(|v| View { radial: None, ..v }),
        Msg::CamOrbit(d) => {
            w.with_view(|v| View { cam: Camera { look: crate::sim::world::drag_look(v.cam.look, Vec3::Y, v.cam.rel, d), ..v.cam }, ..v })
        }
        Msg::MapScope(_) | Msg::MapSelect(_) | Msg::MapShow(_) | Msg::MapFocus | Msg::MapHome | Msg::MapOrbit(_) | Msg::MapPan(_) | Msg::MapLift(_) | Msg::MapZoom(_) => super::map::update(w, msg),
        Msg::ToggleTweaks => w.with_view(|v| View { tweaks: if v.tweaks.is_some() { None } else { Some(Default::default()) }, ..v }),
        Msg::TweakFold(path) => w.with_view(|v| View {
            tweaks: v.tweaks.map(|mut p| {
                if !p.open.remove(&path) {
                    p.open.insert(path);
                }
                p
            }),
            ..v
        }),
        Msg::TweakScroll(d) => w.with_view(|v| View { tweaks: v.tweaks.map(|p| super::tweaks::TweakPanel { scroll: p.scroll.saturating_add_signed(d as isize).min(super::tweaks::lines(&p).len().saturating_sub(1)), ..p }), ..v }),
        Msg::TweakSet(..) | Msg::TweakReset(_) | Msg::TweakCommit | Msg::Regenerate => w,
        Msg::UiScale(d) => w.with_view(|v| View { ui_scale: (v.ui_scale + d).clamp(-3, 4), ..v }),
    }
}
