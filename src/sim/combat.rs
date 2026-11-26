//! Guns, projectiles, mining beams, damage and death.

use super::data::*;
use super::events::{self, fx, Event, Victim};
use super::flight::effective_stats;
use super::world::*;
use crate::fp::{update, Pipe};
use glam::Vec3;
use im::Vector;

pub const BOLT_SPEED: f32 = 1100.0;
pub const BOLT_TTL: f32 = 1.1;
pub const MINE_RANGE: f32 = 320.0;

/// Gun muzzle offsets in ship-local space, spread across the hull.
fn muzzles(s: &Ship) -> Vec<Vec3> {
    let st = s.stats();
    let n = st.guns as usize;
    (0..n)
        .map(|i| {
            let x = if n == 1 { 0.0 } else { (i as f32 / (n - 1) as f32 - 0.5) * st.radius * 1.3 };
            Vec3::new(x, -0.2 * st.radius, -st.radius * 0.9)
        })
        .collect()
}

pub fn bolt_color(f: FactionId) -> Vec3 {
    match f {
        DRIFT => Vec3::new(1.0, 0.25, 0.2),
        NAVY => Vec3::new(0.4, 0.7, 1.0),
        INDEPENDENT => Vec3::new(0.5, 1.0, 0.6),
        _ => Vec3::new(1.0, 0.85, 0.35),
    }
}

/// Ships with a trigger held and a cool gun emit bolts.
pub fn fire(w: World, _dt: f32) -> World {
    let docked = !matches!(w.view.mode, Mode::Flight | Mode::Map);
    let volleys: Vec<(Id, Vec<Projectile>)> = w
        .ships
        .values()
        .filter(|s| s.controls.fire && s.cooldown <= 0.0 && !(docked && s.is_player()) && !s.controls.cruise)
        .map(|s| {
            let st = effective_stats(&w, s);
            let bolts = muzzles(s)
                .into_iter()
                .map(|m| Projectile {
                    system: s.system,
                    pos: s.body.pos + s.body.rot * m,
                    vel: s.body.vel + s.body.forward() * BOLT_SPEED,
                    ttl: BOLT_TTL,
                    damage: st.damage,
                    owner: s.id,
                    color: if s.is_player() { Vec3::new(0.4, 1.0, 0.9) } else { bolt_color(s.faction) },
                })
                .collect();
            (s.id, bolts)
        })
        .collect();
    volleys.into_iter().fold(w, |w, (id, bolts)| {
        let mut ps = w.projectiles.clone();
        ps.extend(bolts);
        World { projectiles: ps, ..w }.with_ship(id, |s| Ship { cooldown: 0.2, ..s })
    })
}

/// Segment–sphere test for fast bolts.
fn swept_hit(a: Vec3, b: Vec3, c: Vec3, r: f32) -> bool {
    let ab = b - a;
    let t = ((c - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
    (a + ab * t).distance_squared(c) <= r * r
}

pub fn projectiles(w: World, dt: f32) -> World {
    let (alive, events): (Vector<Projectile>, Vec<Event>) = w.projectiles.iter().fold((Vector::new(), vec![]), |(mut alive, mut evs), p| {
        let next = p.pos + p.vel * dt;
        let victim = w
            .ships
            .values()
            .filter(|s| s.system == p.system && s.id != p.owner)
            .find(|s| swept_hit(p.pos, next, s.body.pos, s.stats().radius))
            .map(|s| Victim::Ship(s.id))
            .or_else(|| w.creatures.values().filter(|c| c.system == p.system).find(|c| swept_hit(p.pos, next, c.body.pos, creature_radius(c.kind))).map(|c| Victim::Creature(c.id)))
            .or_else(|| w.asteroids.values().filter(|a| a.system == p.system).find(|a| swept_hit(p.pos, next, a.pos, a.radius)).map(|a| Victim::Asteroid(a.id)));
        match victim {
            Some(v) => {
                evs.push(Event::Damage { victim: v, amount: p.damage, by: p.owner, at: next });
                evs.push(fx(p.system, FxKind::Spark, next, -p.vel * 0.02, 0.25, 4.0, p.color));
            }
            None if p.ttl > dt => alive.push_back(Projectile { pos: next, ttl: p.ttl - dt, ..*p }),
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
    rep < -25.0 || (f == DRIFT && rep < 15.0)
}

pub fn hostile(w: &World, a: &Ship, b: &Ship) -> bool {
    let grudge = |x: &Ship, y: &Ship| x.grudge.is_some_and(|(id, until)| id == y.id && until > w.time);
    if grudge(a, b) || grudge(b, a) {
        return true;
    }
    match (a.is_player(), b.is_player()) {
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
    FACTIONS.iter().fold(w, |w, &g| {
        let k = if g == f { 1.0 } else { f.relation(g) * 0.4 };
        if k.abs() < 0.05 || g == INDEPENDENT { w } else { rep_hit(w, g, amount * k) }
    })
}

pub fn damage(w: World, victim: Victim, amount: f32, by: Id, at: Vec3) -> World {
    let by_player = by == w.player.ship;
    match victim {
        Victim::Ship(id) => {
            let Some(s) = w.ships.get(&id).cloned() else { return w };
            if s.is_player() && !matches!(w.view.mode, Mode::Flight | Mode::Map) {
                return w;
            }
            let absorbed = amount.min(s.shield);
            let hull = s.hull - (amount - absorbed);
            let was_hostile = w.ships.get(&by).is_some_and(|b| hostile(&w, b, &s));
            let s2 = Ship { shield: s.shield - absorbed, hull, calm: 0.0, grudge: Some((by, w.time + 40.0)), ..s.clone() };
            let w = World { ships: w.ships.update(id, s2), ..w }.pipe_if(by_player && !was_hostile && !s.is_player(), |w| rep_ripple(w, s.faction, -1.5));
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
    let w = World { ships: w.ships.without(&id), ..w };
    let w = super::missions::on_ship_destroyed(w, &s);
    if by != w.player.ship {
        return w;
    }
    let bounty = if s.faction == DRIFT { (s.stats().price / 40).max(250) } else { 0 };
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
    let beams: Vec<(Id, Option<(Id, f32, Vec3)>)> = w
        .ships
        .values()
        .map(|s| {
            if !s.controls.mine || (docked && s.is_player()) {
                return (s.id, None);
            }
            let fwd = s.body.forward();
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
