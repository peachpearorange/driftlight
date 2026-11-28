//! Guns, projectiles, mining beams, damage and death.

use super::data::*;
use super::events::{self, fx, Event, Victim};
use super::flight::effective_stats;
use super::world::*;
use crate::fp::{update, Pipe};
use glam::{Quat, Vec3};
use im::Vector;

pub const MINE_RANGE: f32 = 320.0;
/// Overload duration, seconds.
pub const OVERLOAD: f32 = 4.0;
/// Missiles per unit of Munitions.
pub const SALVO_PER_MUNITION: u32 = 4;

/// Muzzle of mount `i` of `n`, in ship-local space, spread across the hull.
fn muzzle(st: &ShipStats, i: usize, n: usize) -> Vec3 {
    let x = if n == 1 { 0.0 } else { (i as f32 / (n - 1) as f32 - 0.5) * st.radius * 1.3 };
    Vec3::new(x, -0.2 * st.radius, -st.radius * 0.9)
}

pub fn bolt_color(f: FactionId, k: WeaponKind) -> Vec3 {
    match k {
        WeaponKind::Autocannon => Vec3::new(1.0, 0.8, 0.45),
        WeaponKind::Railgun => Vec3::new(0.75, 0.85, 1.0),
        WeaponKind::Missiles => Vec3::new(1.0, 0.5, 0.25),
        // Lasers burn in the faction's lamp colour.
        WeaponKind::PulseLaser => f.get().lamp,
    }
}

/// One trigger pull, decided purely: which mounts fire and what they emit.
struct Volley {
    ship: Id,
    shots: Vec<Projectile>,
    fired: Vec<usize>,
    flux: f32,
    munitions: u32,
}

/// The swivel that turns the nose toward the pilot's aim, at most `GIMBAL`.
pub fn gimbal(s: &Ship) -> Quat {
    let fwd = s.body.forward();
    let aim = s.controls.aim.normalize_or_zero();
    if aim == Vec3::ZERO {
        return Quat::IDENTITY;
    }
    let angle = fwd.angle_between(aim);
    if angle < 1e-4 {
        return Quat::IDENTITY;
    }
    Quat::IDENTITY.slerp(Quat::from_rotation_arc(fwd, aim), (GIMBAL / angle).min(1.0))
}

fn volley(w: &World, s: &Ship, g: &mut crate::rng::Gen) -> Option<Volley> {
    let docked = !matches!(w.view.mode, Mode::Flight | Mode::Map) && s.is_player();
    if docked || s.controls.cruise || s.overload > 0.0 || s.venting || s.broken(Subsystem::Weapons) || !(s.controls.fire || s.controls.fire2) {
        return None;
    }
    let st = effective_stats(w, s);
    let n = s.mounts.len();
    let mut flux = s.flux;
    let mut ammo = if s.is_player() { s.cargo.get(&Commodity::Munitions).copied().unwrap_or(0) * SALVO_PER_MUNITION } else { u32::MAX };
    let mut v = Volley { ship: s.id, shots: vec![], fired: vec![], flux: 0.0, munitions: 0 };
    let swivel = gimbal(s);
    for (i, m) in s.mounts.iter().enumerate() {
        let ws = m.stats();
        let trigger = if ws.guided { s.controls.fire2 } else { s.controls.fire };
        if !trigger || m.cooldown > 0.0 || flux + ws.flux > st.flux_cap || (ws.guided && ammo == 0) {
            continue;
        }
        flux += ws.flux;
        if ws.guided {
            ammo -= 1;
            v.munitions += 1;
        }
        let aim = Quat::from_euler(glam::EulerRot::YXZ, g.range(-1.0, 1.0) * ws.spread, g.range(-1.0, 1.0) * ws.spread, 0.0);
        let lucky = m.legend == Some(LegendFx::Lucky) && g.chance(1.0 / 6.0);
        let base_color = if s.is_player() && m.kind == WeaponKind::PulseLaser { Vec3::new(0.4, 1.0, 0.9) } else { bolt_color(s.faction, m.kind) };
        let bolts = if m.legend == Some(LegendFx::Twin) { 2 } else { 1 };
        for b in 0..bolts {
            let aim = if b == 0 { aim } else { aim * Quat::from_rotation_y(0.012) };
            let dir = swivel * s.body.rot * aim * Vec3::NEG_Z;
            let launch = if ws.guided { dir * ws.speed * 0.4 + s.body.up() * 30.0 } else { dir * ws.speed };
            let side = s.body.right() * (b as f32 * 0.8);
            v.shots.push(Projectile {
                system: s.system,
                pos: s.body.pos + s.body.rot * muzzle(&st, i, n) + side,
                vel: s.body.vel + launch,
                ttl: ws.ttl,
                damage: ws.damage * st.gunnery * if lucky { 3.0 } else { 1.0 },
                dtype: ws.dtype,
                owner: s.id,
                color: if m.legend.is_some() { base_color.lerp(Vec3::new(1.0, 0.85, 0.3), 0.5) * if lucky { 2.0 } else { 1.2 } } else { base_color },
                seek: if ws.guided { s.target } else { None },
                fx: m.legend,
            });
        }
        v.fired.push(i);
    }
    v.flux = flux - s.flux;
    (!v.fired.is_empty()).then_some(v)
}

/// Ships with a trigger held and cool mounts emit shots.
pub fn fire(w: World, _dt: f32) -> World {
    let shooters: Vec<Id> = w.ships.values().filter(|s| s.controls.fire || s.controls.fire2).map(|s| s.id).collect();
    shooters.into_iter().fold(w, |w, id| {
        let (seed, w) = w.roll(|g| g.u64());
        match w.ships.get(&id).and_then(|s| volley(&w, s, &mut crate::rng::Gen::seeded(seed))) {
            Some(v) => apply_volley(w, v),
            None => w,
        }
    })
}

fn apply_volley(w: World, v: Volley) -> World {
    let mut ps = w.projectiles.clone();
    ps.extend(v.shots);
    let fired = v.fired;
    let w = World { projectiles: ps, ..w };
    w.with_ship(v.ship, |s| Ship {
        flux: s.flux + v.flux,
        mounts: s.mounts.iter().enumerate().map(|(i, m)| if fired.contains(&i) { Mount { cooldown: m.stats().cooldown, ..*m } } else { *m }).collect(),
        cargo: if v.munitions > 0 && s.is_player() { super::economy::add_cargo(s.cargo, Commodity::Munitions, -((v.munitions as f32 / SALVO_PER_MUNITION as f32).ceil() as i64)) } else { s.cargo },
        ..s
    })
}

/// Segment–sphere test for fast bolts.
fn swept_hit(a: Vec3, b: Vec3, c: Vec3, r: f32) -> bool {
    let ab = b - a;
    let t = ((c - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
    (a + ab * t).distance_squared(c) <= r * r
}

/// Guided munitions turn toward their mark and keep accelerating.
fn guide(w: &World, p: &Projectile, dt: f32) -> Vec3 {
    let Some(t) = p.seek.and_then(|id| w.ships.get(&id)).filter(|t| t.system == p.system) else { return p.vel };
    let speed = (p.vel.length() + 260.0 * dt).min(900.0);
    let lead = t.body.pos + t.body.vel * (t.body.pos.distance(p.pos) / speed.max(1.0)).min(2.0);
    let want = (lead - p.pos).normalize_or_zero();
    let dir = p.vel.normalize_or_zero().lerp(want, (3.0 * dt).min(1.0)).normalize_or_zero();
    dir * speed
}

/// Shields bubble out past the hull.
pub fn shield_radius(st: &ShipStats) -> f32 {
    st.radius * 1.35
}

pub fn projectiles(w: World, dt: f32) -> World {
    let (alive, events): (Vector<Projectile>, Vec<Event>) = w.projectiles.iter().fold((Vector::new(), vec![]), |(mut alive, mut evs), p| {
        let vel = guide(&w, p, dt);
        let next = p.pos + vel * dt;
        let victim = w
            .ships
            .values()
            .filter(|s| s.system == p.system && s.id != p.owner)
            .find(|s| swept_hit(p.pos, next, s.body.pos, if s.shielded() { shield_radius(&s.stats()) } else { s.stats().radius }))
            .map(|s| Victim::Ship(s.id))
            .or_else(|| w.creatures.values().filter(|c| c.system == p.system).find(|c| swept_hit(p.pos, next, c.body.pos, creature_radius(c.kind))).map(|c| Victim::Creature(c.id)))
            .or_else(|| w.asteroids.values().filter(|a| a.system == p.system).find(|a| swept_hit(p.pos, next, a.pos, a.radius)).map(|a| Victim::Asteroid(a.id)))
            .or_else(|| w.facilities.values().filter(|f| f.system == p.system && f.health > 0.0 && w.ships.get(&p.owner).is_some_and(|o| !o.is_player() && !o.wing)).find(|f| swept_hit(p.pos, next, f.pos, 16.0)).map(|f| Victim::Facility(f.id)));
        match victim {
            Some(v) => {
                evs.push(Event::Damage { victim: v, amount: p.damage, dtype: p.dtype, by: p.owner, at: next });
                match p.fx {
                    Some(LegendFx::Explosive) => {
                        evs.push(Event::Damage { victim: v, amount: p.damage * 0.4, dtype: DamageType::Explosive, by: p.owner, at: next });
                        evs.push(fx(p.system, FxKind::Explosion, next, Vec3::ZERO, 0.5, 9.0, Vec3::new(1.0, 0.6, 0.25)));
                    }
                    Some(LegendFx::Vampiric) if matches!(v, Victim::Ship(_)) => evs.push(Event::Heal { ship: p.owner, amount: p.damage * 0.25 }),
                    _ => {}
                }
                let big = p.dtype == DamageType::Explosive;
                evs.push(fx(p.system, if big { FxKind::Flash } else { FxKind::Spark }, next, -vel * 0.02, if big { 0.5 } else { 0.25 }, if big { 14.0 } else { 4.0 }, p.color));
            }
            None if p.ttl > dt => {
                alive.push_back(Projectile { pos: next, vel, ttl: p.ttl - dt, ..*p });
                if p.seek.is_some() && (w.time * 20.0) as i64 % 2 == 0 {
                    evs.push(fx(p.system, FxKind::Smoke, p.pos, Vec3::ZERO, 0.6, 2.5, Vec3::splat(0.5)));
                }
            }
            None => {}
        }
        (alive, evs)
    });
    events::apply_all(World { projectiles: alive, ..w }, events)
}

pub fn creature_radius(k: CreatureKind) -> f32 {
    match k {
        CreatureKind::LumenRay => 22.0,
        CreatureKind::VoidEel => 14.0,
    }
}

/// Does `faction` currently want the player dead?
pub fn hostile_to_player(w: &World, f: FactionId) -> bool {
    let rep = w.player.standing(f);
    rep < -25.0 || (f.is_pirate() && rep < 15.0)
}

pub fn hostile(w: &World, a: &Ship, b: &Ship) -> bool {
    let grudge = |x: &Ship, y: &Ship| x.grudge.is_some_and(|(id, until)| id == y.id && until > w.time);
    if grudge(a, b) || grudge(b, a) {
        return true;
    }
    // Battle lines trump peacetime relations.
    if let (Some((ba, sa)), Some((bb, sb))) = (a.fleet, b.fleet) {
        if ba == bb {
            return sa != sb;
        }
    }
    let side = |s: &Ship| s.is_player() || s.wing;
    match (side(a), side(b)) {
        (true, true) => false,
        (true, false) => hostile_to_player(w, b.faction),
        (false, true) => hostile_to_player(w, a.faction),
        _ => a.faction.relation(b.faction) < -0.5,
    }
}

fn rep_hit(w: World, f: FactionId, amount: f32) -> World {
    let old = w.player.standing(f);
    let new = (old + amount).clamp(-100.0, 100.0);
    let w = w.with_player(|p| Player { rep: p.rep.update(f, new), ..p });
    if old >= -25.0 && new < -25.0 {
        w.note(format!("{} now considers you hostile.", f.name()), Vec3::new(1.0, 0.4, 0.3))
    } else {
        w
    }
}

/// Standing shifts ripple: the victim's friends frown, its enemies smile.
pub fn rep_ripple(w: World, f: FactionId, amount: f32) -> World {
    let factions = w.galaxy.factions.clone();
    factions.into_iter().fold(w, |w, g| {
        let k = if g == f { 1.0 } else { f.relation(g) * 0.4 };
        if k.abs() < 0.05 || g == INDEPENDENT { w } else { rep_hit(w, g, amount * k) }
    })
}

pub fn damage(w: World, victim: Victim, amount: f32, dtype: DamageType, by: Id, at: Vec3) -> World {
    let by_player = by == w.player.ship;
    match victim {
        Victim::Ship(id) => {
            let Some(s) = w.ships.get(&id).cloned() else { return w };
            if s.is_player() && !matches!(w.view.mode, Mode::Flight | Mode::Map) {
                return w;
            }
            let st = s.stats();
            let was_hostile = w.ships.get(&by).is_some_and(|b| hostile(&w, b, &s));
            let amount = amount * if s.broken(Subsystem::Reactor) { 1.5 } else { 1.0 } * if by_player && s.faction.is_pirate() && w.player.perk(Persona::Idealist) { 1.15 } else { 1.0 };
            let s2 = if s.shielded() {
                let flux = s.flux + amount * dtype.vs_shield() * st.shield_eff;
                if flux >= st.flux_cap {
                    Ship { flux: st.flux_cap, overload: OVERLOAD, shield_up: false, ..s.clone() }
                } else {
                    Ship { flux, ..s.clone() }
                }
            } else {
                Ship { hull: s.hull - amount * dtype.vs_hull(), ..s.clone() }
            };
            let overloaded = s2.overload > 0.0 && s.overload <= 0.0;
            // Legendaries shrug off their first brush with death.
            let mutates = s2.legend.is_some_and(|l| !l.mutated) && s2.hull < st.hull * 0.45 && s2.hull > 0.0;
            let s2 = if mutates { Ship { hull: s2.hull + st.hull * 0.3, flux: 0.0, overload: 0.0, venting: false, subsys: [1.0; 4], legend: s2.legend.map(|l| Legend { mutated: true, ..l }), ..s2 } } else { s2 };
            let w = if mutates {
                let w = events::apply(w, fx(s.system, FxKind::Flash, s.body.pos, Vec3::ZERO, 0.9, st.radius * 4.0, Vec3::new(1.0, 0.8, 0.3)));
                w.note(format!("* {} MUTATES! Its hull knits and its shields flare back.", s.name.to_uppercase()), Vec3::new(1.0, 0.8, 0.3))
            } else {
                w
            };
            let hull = s2.hull;
            let s2 = Ship { calm: 0.0, grudge: Some((by, w.time + 40.0)), ..s2 };
            let w = World { ships: w.ships.update(id, s2), ..w }.pipe_if(by_player && !was_hostile && !s.is_player(), |w| rep_ripple(w, s.faction, -1.5));
            let w = if overloaded {
                let w = events::apply(w, fx(s.system, FxKind::Flash, s.body.pos, Vec3::ZERO, 0.6, st.radius * 2.5, Vec3::new(0.7, 0.5, 1.0)));
                w.pipe_if(s.is_player(), |w| w.note("FLUX OVERLOAD - shields down!", Vec3::new(0.85, 0.5, 1.0)))
            } else {
                w
            };
            if hull <= 0.0 { destroy(w, id, by, at) } else { w }
        }
        Victim::Creature(id) => {
            let Some(c) = w.creatures.get(&id).cloned() else { return w };
            let health = c.health - amount;
            if health > 0.0 {
                return World { creatures: w.creatures.update(id, Creature { health, fear: 12.0, ..c }), ..w };
            }
            let w = explode(w, c.system, c.body.pos, 30.0, Vec3::new(0.5, 1.0, 1.0));
            let w = World { creatures: w.creatures.without(&id), ..w };
            if by_player {
                let pid = w.player.ship;
                w.with_ship(pid, |s| {
                    let n = s.free_cargo().min(6) as i64;
                    Ship { cargo: super::economy::add_cargo(s.cargo, Commodity::Biogel, n), ..s }
                })
                .note("The creature comes apart in a cloud of light. You recover biogel.", Vec3::new(0.6, 0.9, 1.0))
            } else {
                w
            }
        }
        Victim::Facility(id) => {
            let Some(f) = w.facilities.get(&id).cloned() else { return w };
            let health = (f.health - amount / FACILITY_HP).max(0.0);
            let w = World { facilities: w.facilities.update(id, Facility { health, ..f.clone() }), ..w };
            if health <= 0.0 && f.health > 0.0 {
                let w = explode(w, f.system, f.pos, 30.0, Vec3::new(1.0, 0.6, 0.25));
                w.note(format!("Your {} has been wrecked. Repair it from the Industry tab.", f.kind.name()), Vec3::new(1.0, 0.4, 0.3))
            } else {
                w
            }
        }
        Victim::Asteroid(id) => {
            let _ = at;
            let asteroids = update(w.asteroids.clone(), &id, |a| Asteroid { amount: (a.amount - amount * 0.2).max(0.0), ..a });
            World { asteroids, ..w }
        }
    }
}

pub fn explode(w: World, sys: SysId, pos: Vec3, size: f32, color: Vec3) -> World {
    let (bits, w) = w.roll(|g| {
        (0..14)
            .map(|i| {
                let kind = if i < 3 { FxKind::Flash } else if i < 10 { FxKind::Explosion } else { FxKind::Smoke };
                fx(sys, kind, pos + g.unit_vec3() * size * 0.3, g.unit_vec3() * g.range(5.0, 30.0) * size * 0.08, g.range(0.6, 1.8), size * g.range(0.5, 1.4), color)
            })
            .collect::<Vec<_>>()
    });
    events::apply_all(w, bits)
}

fn destroy(w: World, id: Id, by: Id, at: Vec3) -> World {
    let Some(s) = w.ships.get(&id).cloned() else { return w };
    let w = explode(w, s.system, s.body.pos, s.stats().radius * 3.0, Vec3::new(1.0, 0.6, 0.25));
    let _ = at;
    if s.is_player() {
        let t = w.time;
        return w.with_view(|v| View { mode: Mode::Dead { since: t }, autopilot: false, ..v });
    }
    let was_hostile = w.ships.get(&by).is_some_and(|b| hostile(&w, b, &s));
    let w = World { ships: w.ships.without(&id), ..w };
    let w = super::salvage::wreck(w, &s);
    let w = super::missions::on_ship_destroyed(w, &s);
    let w = super::fleets::on_ship_lost(w, &s, by);
    if by != w.player.ship {
        return w;
    }
    let w = super::fleets::affinity(w, if s.faction.is_pirate() { "pirate" } else if was_hostile { "enemy" } else { "innocent" });
    let bounty = if s.faction.is_pirate() { (s.stats().price / 40).max(250) * if s.legend.is_some() { 4 } else { 1 } } else { 0 };
    let bounty = if w.player.perk(Persona::Mercenary) { bounty * 5 / 4 } else { bounty };
    let w = World { player: Player { kills: w.player.kills + 1, ..w.player.clone() }, ..w }.pipe(|w| rep_ripple(w, s.faction, -12.0));
    if bounty > 0 {
        w.credit(bounty).note(format!("Destroyed {}. Bounty paid: {} cr.", s.name, bounty), Vec3::new(1.0, 0.85, 0.4))
    } else {
        w.note(format!("Destroyed {} ({}).", s.name, s.faction.name()), Vec3::new(1.0, 0.5, 0.4))
    }
}

/// Mining beams: the nearest well-aligned rock in range feeds the hold.
pub fn mining(w: World, dt: f32) -> World {
    let docked = !matches!(w.view.mode, Mode::Flight | Mode::Map);
    // Only ships that are mining, or just stopped, need touching.
    let beams: Vec<(Id, Option<(Id, f32, Vec3)>)> = w
        .ships
        .values()
        .filter(|s| s.controls.mine || s.beam.is_some())
        .map(|s| {
            if !s.controls.mine || (docked && s.is_player()) {
                return (s.id, None);
            }
            let fwd = gimbal(s) * s.body.forward();
            let rock = w
                .asteroids
                .values()
                .filter(|a| a.system == s.system && a.amount > 0.0)
                .filter(|a| {
                    let d = a.pos - s.body.pos;
                    let dist = d.length() - a.radius;
                    dist < MINE_RANGE && d.normalize_or_zero().dot(fwd) > 0.9
                })
                .min_by(|a, b| a.pos.distance_squared(s.body.pos).total_cmp(&b.pos.distance_squared(s.body.pos)));
            let rate = effective_stats(&w, s).mining * 2.5;
            (s.id, rock.map(|a| (a.id, rate * dt, a.pos + (s.body.pos - a.pos).normalize_or_zero() * a.radius * 0.9)))
        })
        .collect();
    beams.into_iter().fold(w, |w, (id, beam)| match beam {
        None => w.with_ship(id, |s| Ship { beam: None, ..s }),
        Some((rock, amount, hit)) => {
            let Some(a) = w.asteroids.get(&rock).cloned() else { return w };
            let Some(s) = w.ships.get(&id).cloned() else { return w };
            let room = s.free_cargo() as f32;
            let took = amount.min(a.amount).min(room + 0.999 - s.ore_acc).max(0.0);
            let acc = s.ore_acc + took;
            let whole = acc.floor();
            let s = Ship { beam: Some(hit), ore_acc: acc - whole, cargo: super::economy::add_cargo(s.cargo, a.ore, whole as i64), ..s };
            let full = s.free_cargo() == 0;
            let remaining = a.amount - took;
            let shrink = (remaining / (a.radius * a.radius * 0.4)).max(0.0).sqrt().max(0.35);
            let w = World { ships: w.ships.update(id, s), ..w };
            let w = if remaining <= 0.5 {
                let w = explode(w, a.system, a.pos, a.radius, Vec3::new(0.7, 0.6, 0.5));
                World { asteroids: w.asteroids.without(&rock), ..w }
            } else {
                World { asteroids: w.asteroids.update(rock, Asteroid { amount: remaining, radius: a.radius.min(a.radius * shrink + 1.0), ..a }), ..w }
            };
            let is_player = id == w.player.ship;
            let spark = whole > 0.0 && (w.time * 7.0) as i64 % 3 == 0;
            let w = w.pipe_if(spark, |w| events::apply(w, fx(a.system, FxKind::Spark, hit, Vec3::ZERO, 0.4, 3.0, Vec3::new(1.0, 0.8, 0.5))));
            w.pipe_if(full && is_player && whole > 0.0, |w| w.note("Cargo hold full.", Vec3::new(1.0, 0.8, 0.4)))
        }
    })
}
