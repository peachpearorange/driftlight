//! Guns, projectiles, mining beams, damage and death.

use super::data::*;
use super::events::{self, fx, Event, Victim};
use super::flight::effective_stats;
use super::world::*;
use crate::fp::{update, Pipe};
use glam::{Quat, Vec3};
use crate::fp::MapExt;

crate::tweaks! {
    /// Legendary effects that act when a shot fires or lands.
    pub struct LegendTweaks {
        /// Lucky: chance a shot deals extra.
        lucky_chance: f32 = 1.0 / 6.0,
        /// Lucky: damage multiplier.
        lucky_damage: f32 = 3.0,
        /// Twinned beams: damage multiplier (two beams landing together).
        twin_beam: f32 = 2.0,
        /// Twinned bolts: angle between the two bolts, radians.
        twin_angle: f32 = 0.012,
        /// Twinned bolts: sideways gap between the two bolts, metres.
        twin_gap: f32 = 0.8,
        /// Explosive: extra explosive damage, share of the hit.
        explosive: f32 = 0.4,
        /// Vampiric: hull healed, share of damage dealt to ships.
        vampiric: f32 = 0.25,
        /// A legendary ship mutates on first dropping below this share of hull.
        mutate_below: f32 = 0.45,
        /// Hull it regains on mutating, share of its maximum.
        mutate_heal: f32 = 0.3,
    }
}

crate::tweaks! {
    /// Guided munitions.
    pub struct MissileTweaks {
        /// Launch speed, share of the weapon's speed.
        launch: f32 = 0.4,
        /// Upward kick at launch, m/s.
        kick: f32 = 30.0,
        /// Lead speed assumed when locking missiles from the hotbar, m/s.
        lock_speed: f32 = 600.0,
        /// Missile acceleration, m/s².
        accel: f32 = 260.0,
        /// Missile top speed, m/s.
        top: f32 = 900.0,
        /// Boarding pod acceleration, m/s².
        pod_accel: f32 = 180.0,
        /// Boarding pod top speed, m/s.
        pod_top: f32 = 480.0,
        /// Longest lead on the target, seconds.
        lead_max: f32 = 2.0,
        /// How fast they turn onto the lead, per second.
        turn: f32 = 3.0,
    }
}

crate::tweaks! {
    /// Standing, grudges and who fights whom.
    pub struct RepTweaks {
        /// A faction turns on the player below this standing.
        hostile_below: f32 = -25.0,
        /// Pirates leave the player alone only from this standing up.
        pirate_friendly: f32 = 15.0,
        /// NPC factions fight below this relation.
        enemy_relation: f32 = -0.5,
        /// Share of a standing change that ripples per point of relation.
        ripple: f32 = 0.4,
        /// Ripples weaker than this (share) are dropped.
        ripple_min: f32 = 0.05,
        /// Standing lost for opening fire on a ship that wasn't hostile.
        attack_cost: f32 = 1.5,
        /// Standing lost per kill.
        kill_cost: f32 = 12.0,
        /// Seconds a hit ship stays hostile to its shooter.
        grudge: f32 = 40.0,
    }
}

crate::tweaks! {
    /// Bounties on pirates.
    pub struct BountyTweaks {
        /// Bounty is the ship's price over this.
        price_divisor: u32 = 40,
        /// Least bounty paid, credits.
        min: u32 = 250,
        /// Multiplier for legendaries.
        legend: u32 = 4,
        /// The Mercenary's perk: bounties paid, percent.
        mercenary_pct: u32 = 125,
    }
}

crate::tweaks! {
    /// Mining beams and the rocks they work.
    pub struct MiningTweaks {
        /// A hotbar lock holds out to this many times the range.
        lock_slack: f32 = 1.1,
        /// The trigger beam takes rocks this well lined up (cosine).
        cone: f32 = 0.9,
        /// Ore per second, per point of the ship's mining stat.
        rate: f32 = 2.5,
        /// Ore a rock holds per square metre of radius, at full size.
        ore_per_area: f32 = 0.4,
        /// A rock shrinks no smaller than this share of its size.
        min_size: f32 = 0.35,
        /// A rock bursts with less ore than this left.
        burst_below: f32 = 0.5,
        /// Ore destroyed by shooting a rock, per point of damage.
        shot_loss: f32 = 0.2,
    }
}

crate::tweaks! {
    /// How things blow up.
    pub struct BlastTweaks {
        /// Small explosions: flashes.
        puff_flashes: usize = 3,
        /// Small explosions: fireballs.
        puff_fireballs: usize = 7,
        /// Small explosions: smoke clouds.
        puff_smokes: usize = 4,
        /// A ship's blast: flash size, in ship radii.
        flash_size: f32 = 5.0,
        /// A ship's blast: shock ring size, in ship radii.
        shock_size: f32 = 11.0,
        /// A ship's blast: shock ring life, seconds.
        shock_time: f32 = 1.1,
        /// A ship's blast: fireballs.
        fireballs: usize = 12,
        /// A ship's blast: embers.
        embers: usize = 26,
        /// A ship's blast: smoke clouds.
        smokes: usize = 8,
        /// A ship's blast: hull chunks for the smallest ship...
        chunks: f32 = 5.0,
        /// ...plus one per this many metres of radius...
        chunk_radius: f32 = 8.0,
        /// ...up to this many.
        chunks_max: f32 = 12.0,
        /// A dying hulk burns for this many seconds...
        husk_time: f32 = 0.7,
        /// ...plus one per this many metres of radius...
        husk_radius: f32 = 50.0,
        /// ...at least this long...
        husk_min: f32 = 0.8,
        /// ...and at most this long.
        husk_max: f32 = 2.4,
        /// Small blasts popping across a burning hulk, per second.
        husk_pops: f32 = 9.0,
        /// Size of a dying creature's or facility's blast, metres.
        small_blast: f32 = 30.0,
    }
}

crate::tweaks! {
    pub struct Tweaks {
        /// Seconds of overload after the flux bar fills behind shields.
        overload: f32 = 4.0,
        /// Missiles per unit of Munitions.
        salvo_per_munition: u32 = 4,
        /// Raised shields' bubble, in hull radii.
        shield_bubble: f32 = 1.35,
        /// A facility's size to shots, metres.
        facility_hit_radius: f32 = 16.0,
        /// A lumen ray's size to shots, metres.
        lumen_ray_radius: f32 = 22.0,
        /// A void eel's size to shots, metres.
        void_eel_radius: f32 = 14.0,
        /// How long a beam laser shows after firing, seconds.
        laser_time: f32 = 0.16,
        /// Damage taken with a broken reactor, multiplier.
        broken_reactor: f32 = 1.5,
        /// The Idealist's perk: damage to pirates, multiplier.
        idealist_damage: f32 = 1.15,
        /// Seconds a hurt creature flees.
        creature_fear: f32 = 12.0,
        /// Most biogel a killed creature yields, units.
        biogel: u32 = 6,
        /// Reach of the mining beam from the rock's surface, metres.
        mine_range: f32 = 320.0,
        legend: LegendTweaks,
        missile: MissileTweaks,
        rep: RepTweaks,
        bounty: BountyTweaks,
        mining: MiningTweaks,
        blast: BlastTweaks,
    }
}

// DECISION mining-beam [inferred]: The mining beam locks onto the nearest asteroid within 320 m of its surface and within about 25 degrees of the nose. Ore arrives in whole units at 2.5x the ship's mining stat per second and stops when the hold is full (tweaks: combat.mine_range, combat.mining).
//   why: you have to point at a rock and get close, so mining is a bit of flying, not a menu action.
// DECISION overload [inferred]: Filling the flux bar with shields up drops the shields and locks out firing for 4 s (tweak: combat.overload).
//   why: a hard, readable punishment for tanking too long, and a window for the attacker.
//   alt: a shorter or longer lockout; drop shields but keep guns; scale it by how far past the cap the hit went.
// DECISION munitions-ammo [inferred]: Missiles are the only ammo-limited weapon. The player spends one Munitions cargo unit per 4 missiles (tweak: combat.salvo_per_munition); NPCs never run out.
//   why: missiles cost money and hold space, so they're a choice; tracking NPC ammo is bookkeeping nobody sees.
//   alt: NPCs carry ammo too and can run dry in long fights; missiles use flux like everything else.

/// Muzzle of mount `i` of `n`, in ship-local space, spread across the hull.
pub fn muzzle(st: &ShipStats, i: usize, n: usize) -> Vec3 {
    let x = if n == 1 { 0.0 } else { (i as f32 / (n - 1) as f32 - 0.5) * st.radius * 1.3 };
    Vec3::new(x, -0.2 * st.radius, -st.radius * 0.9)
}

/// What colour a weapon's shots burn when this faction fires it.
pub fn bolt_color(f: FactionId, k: WeaponKind) -> Vec3 {
    match k.stats().color {
        ShotColor::Fixed(c) => c,
        ShotColor::Lamp => f.get().lamp,
    }
}

/// One trigger pull, decided purely: which mounts fire and what they emit.
struct Volley {
    ship: Id,
    shots: Vec<Projectile>,
    fired: Vec<usize>,
    flux: f32,
    munitions: u32,
    lasers: Vec<Laser>,
    /// What the beams did, the instant they fired.
    hits: Vec<Event>,
}

/// The nearest thing a ray from `from` along `dir` (unit) touches within
/// `range`, and how far along. The shooter itself is skipped; facilities
/// only stop NPC fire (see facilities-no-friendly-fire).
fn ray_hit(w: &World, s: &Ship, from: Vec3, dir: Vec3, range: f32) -> Option<(Victim, f32)> {
    let cast = |c: Vec3, r: f32| -> Option<f32> {
        let to = c - from;
        let along = to.dot(dir);
        let miss = to.length_squared() - along * along;
        if miss > r * r || along < -r {
            return None;
        }
        let t = (along - (r * r - miss).sqrt()).max(0.0);
        (t <= range).then_some(t)
    };
    let sys = s.system;
    let npc = !s.is_player() && !s.wing;
    let tw = crate::tweak::tweaks();
    let k = &tw.combat;
    let ships = w.ships.values().filter(|o| o.system == sys && o.id != s.id).filter_map(|o| cast(o.body.pos, if o.shielded() { shield_radius(k, &o.stats()) } else { o.stats().radius }).map(|t| (Victim::Ship(o.id), t)));
    let beasts = w.creatures.values().filter(|c| c.system == sys).filter_map(|c| cast(c.body.pos, creature_radius(k, c.kind)).map(|t| (Victim::Creature(c.id), t)));
    let rocks = w.asteroids.values().filter(|a| a.system == sys).filter_map(|a| cast(a.pos, a.radius).map(|t| (Victim::Asteroid(a.id), t)));
    let works = w.facilities.values().filter(|f| npc && f.system == sys && f.health > 0.0).filter_map(|f| cast(f.pos, k.facility_hit_radius).map(|t| (Victim::Facility(f.id), t)));
    ships.chain(beasts).chain(rocks).chain(works).min_by(|a, b| a.1.total_cmp(&b.1))
}

/// The swivel that turns the nose toward the pilot's aim, at most the `world.gimbal` tweak.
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
    Quat::IDENTITY.slerp(Quat::from_rotation_arc(fwd, aim), (crate::tweak::tweaks().world.gimbal / angle).min(1.0))
}

/// A hotbar lock: the ship it's on, and the lead direction to it if it's
/// within `cone` of the nose and in range.
fn locked(w: &World, s: &Ship, a: Ability, speed: f32, cone: f32) -> Option<(Id, Option<Vec3>)> {
    use super::modules::{activation, target_of};
    let id = match target_of(s, a)? {
        Target::Ship(id) => id,
        _ => return None,
    };
    let t = w.ships.get(&id).filter(|t| t.system == s.system)?;
    let range = match activation(s, a) {
        super::design::Activation::Targeted { range, .. } => range,
        _ => 0.0,
    };
    let d = t.body.pos.distance(s.body.pos);
    let lead = t.body.pos + (t.body.vel - s.body.vel) * (d / speed.max(1.0));
    let dir = (lead - s.body.pos).normalize_or_zero();
    let ok = d <= range && dir.dot(s.body.forward()) > cone.cos();
    Some((id, ok.then_some(dir)))
}

fn volley(w: &World, s: &Ship, g: &mut crate::rng::Gen) -> Option<Volley> {
    let docked = !w.player_in_flight() && s.is_player();
    let in_warp = s.in_warp();
    let tw = crate::tweak::tweaks();
    let k = &tw.combat;
    let gun_speed = s.mounts.iter().map(|m| m.stats()).find(|w| !w.guided()).map_or(1200.0, |w| w.speed);
    let guns_lock = locked(w, s, Ability::Guns, gun_speed, tw.modules.track);
    // Missiles steer themselves: any bearing will do.
    let missile_lock = locked(w, s, Ability::Missiles, k.missile.lock_speed, std::f32::consts::PI);
    let auto = guns_lock.is_some_and(|l| l.1.is_some());
    let auto2 = missile_lock.is_some_and(|l| l.1.is_some());
    if in_warp || !(s.controls.fire || s.controls.fire2 || auto || auto2) {
        return None;
    }
    // DECISION no-fire-when [inferred]: Guns are locked while cruising, overloaded, venting, with the weapons subsystem broken, or (for the player) while in any menu.
    //   why: cruise is for travel, not fighting; venting and overload are the price of running out of flux.
    if docked || s.controls.cruise || s.overload > 0.0 || s.venting || s.broken(Subsystem::Weapons) {
        return None;
    }
    let st = effective_stats(w, s);
    let n = s.mounts.len();
    let mut flux = s.flux;
    let mut ammo = if s.is_player() { s.cargo.get(&Commodity::Munitions).copied().unwrap_or(0) * k.salvo_per_munition } else { u32::MAX };
    let mut v = Volley { ship: s.id, shots: vec![], fired: vec![], flux: 0.0, munitions: 0, lasers: vec![], hits: vec![] };
    let swivel = gimbal(s);
    for (i, m) in s.mounts.iter().enumerate() {
        let ws = m.stats();
        // DECISION guided-on-fire2 [default]: Guided weapons fire on the secondary trigger, everything else on the primary.
        let trigger = if ws.guided() { s.controls.fire2 || auto2 } else { s.controls.fire || auto };
        // DECISION shared-flux [inferred]: Firing and shield hits fill the same flux bar. A mount won't fire if its shot would overflow it.
        //   why: one resource makes attack and defence trade off against each other.
        //   alt: separate capacitors for guns and shields.
        if !trigger || m.cooldown > 0.0 || flux + ws.flux > st.flux_cap || (ws.guided() && ammo == 0) {
            continue;
        }
        flux += ws.flux;
        if ws.guided() {
            ammo -= 1;
            v.munitions += 1;
        }
        let aim = Quat::from_euler(glam::EulerRot::YXZ, g.range(-1.0, 1.0) * ws.spread, g.range(-1.0, 1.0) * ws.spread, 0.0);
        // DECISION legendary-weapon-fx [inferred]: A legendary mount carries one effect: Lucky (1 shot in 6 does triple damage), Twin (two bolts per shot), Explosive (an extra 40% as explosive damage on hit), Vampiric (heals the shooter by 25% of damage dealt to ships) (tweak: combat.legend). The last two apply in `projectiles`.
        //   why: simple effects you can feel and read, without new systems.
        let lucky = m.legend == Some(LegendFx::Lucky) && g.chance(k.legend.lucky_chance);
        let base_color = if s.is_player() && ws.color == ShotColor::Lamp { Vec3::new(0.4, 1.0, 0.9) } else { bolt_color(s.faction, m.kind) };
        if ws.beam() {
            let swivel = match guns_lock {
                Some((_, Some(dir))) if !s.controls.fire => Quat::from_rotation_arc(s.body.forward(), dir),
                _ => swivel,
            };
            let from = s.body.pos + s.body.rot * muzzle(&st, i, n);
            let dir = (swivel * s.body.forward()).normalize_or(s.body.forward());
            let range = ws.speed * ws.ttl;
            let hit = ray_hit(w, s, from, dir, range);
            // Twin beams lie side by side and land together.
            let damage = ws.damage * st.gunnery * if lucky { k.legend.lucky_damage } else { 1.0 } * if m.legend == Some(LegendFx::Twin) { k.legend.twin_beam } else { 1.0 };
            if let Some((victim, t)) = hit {
                let at = from + dir * t;
                v.hits.push(Event::Damage { victim, amount: damage, dtype: ws.dtype, by: s.id, at });
                match m.legend {
                    Some(LegendFx::Explosive) => v.hits.push(Event::Damage { victim, amount: damage * k.legend.explosive, dtype: DamageType::Explosive, by: s.id, at }),
                    Some(LegendFx::Vampiric) if matches!(victim, Victim::Ship(_)) => v.hits.push(Event::Heal { ship: s.id, amount: damage * k.legend.vampiric }),
                    _ => {}
                }
                if g.chance(0.5) {
                    v.hits.push(fx(s.system, FxKind::Spark, at - dir * 0.5, -dir * 30.0 + g.unit_vec3() * 25.0, 0.3, 3.5, base_color));
                }
            }
            let color = if m.legend.is_some() { base_color.lerp(Vec3::new(1.0, 0.85, 0.3), 0.5) * 1.2 } else { base_color };
            v.lasers.push(Laser { system: s.system, owner: s.id, mount: i as u8, dir: s.body.rot.inverse() * dir, len: hit.map_or(range, |h| h.1), hit: hit.is_some(), ttl: k.laser_time, color });
            v.fired.push(i);
            continue;
        }
        let bolts = if m.legend == Some(LegendFx::Twin) { 2 } else { 1 };
        for b in 0..bolts {
            let aim = if b == 0 { aim } else { aim * Quat::from_rotation_y(k.legend.twin_angle) };
            // Hotbar guns track their lock; the trigger aims by the gimbal.
            let swivel = match guns_lock {
                Some((_, Some(dir))) if !ws.guided() && !s.controls.fire => Quat::from_rotation_arc(s.body.forward(), dir),
                _ => swivel,
            };
            let dir = swivel * s.body.rot * aim * Vec3::NEG_Z;
            let launch = if ws.guided() { dir * ws.speed * k.missile.launch + s.body.up() * k.missile.kick } else { dir * ws.speed };
            let side = s.body.right() * (b as f32 * k.legend.twin_gap);
            let kind = if ws.boarding() {
                ProjectileKind::BoardingPod
            } else if ws.guided() {
                ProjectileKind::Missile
            } else {
                ProjectileKind::Bolt
            };
            v.shots.push(Projectile {
                system: s.system,
                pos: s.body.pos + s.body.rot * muzzle(&st, i, n) + side,
                vel: s.body.vel + launch,
                ttl: ws.ttl,
                damage: ws.damage * st.gunnery * if lucky { k.legend.lucky_damage } else { 1.0 },
                dtype: ws.dtype,
                owner: s.id,
                color: if m.legend.is_some() { base_color.lerp(Vec3::new(1.0, 0.85, 0.3), 0.5) * if lucky { 2.0 } else { 1.2 } } else { base_color },
                kind,
                seek: if ws.guided() { missile_lock.map(|l| l.0).or(s.target) } else { None },
                fx: m.legend,
            });
        }
        v.fired.push(i);
    }
    v.flux = flux - s.flux;
    (!v.fired.is_empty()).then_some(v)
}

/// Ships with a trigger held and cool mounts emit shots.
pub fn fire(w: World, dt: f32) -> World {
    let lasers = w.lasers.iter().filter(|l| l.ttl > dt).map(|l| Laser { ttl: l.ttl - dt, ..*l }).collect();
    let w = World { lasers, ..w };
    let shooters: Vec<Id> = w.ships.values().filter(|s| s.controls.fire || s.controls.fire2 || s.active.iter().any(|a| matches!(a.0, Ability::Guns | Ability::Missiles))).map(|s| s.id).collect();
    shooters.into_iter().fold(w, |w, id| {
        let (seed, w) = w.roll(|g| g.u64());
        match w.ships.get(&id).and_then(|s| volley(&w, s, &mut crate::rng::Gen::seeded(seed))) {
            Some(v) => apply_volley(w, v),
            None => w,
        }
    })
}

fn apply_volley(w: World, v: Volley) -> World {
    let mut w = w;
    w.projectiles.extend(v.shots);
    w.lasers.retain(|l| !(l.owner == v.ship && v.lasers.iter().any(|n| n.mount == l.mount)));
    w.lasers.extend(v.lasers);
    let fired = v.fired;
    let hits = v.hits;
    let w = w.with_ship(v.ship, |s| Ship {
        flux: s.flux + v.flux,
        mounts: s.mounts.iter().enumerate().map(|(i, m)| if fired.contains(&i) { Mount { cooldown: m.stats().cooldown, ..*m } } else { *m }).collect(),
        cargo: if v.munitions > 0 && s.is_player() { super::economy::add_cargo(s.cargo, Commodity::Munitions, -((v.munitions as f32 / crate::tweak::tweaks().combat.salvo_per_munition as f32).ceil() as i64)) } else { s.cargo },
        ..s
    });
    events::apply_all(w, hits)
}

/// Segment–sphere test for fast bolts.
fn swept_hit(a: Vec3, b: Vec3, c: Vec3, r: f32) -> bool {
    let ab = b - a;
    let t = ((c - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
    (a + ab * t).distance_squared(c) <= r * r
}

// DECISION missile-flight [default]: Missiles launch at 40% speed with an upward kick (see `volley`), then accelerate at 260 m/s^2 up to 900 m/s, lead the target by up to 2 s and turn smoothly (tweak: combat.missile). They lose lock if the target leaves the system.
//   why: the slow launch and climb read as a missile rather than a bolt; leading makes them hard to outrun in a straight line.
/// Guided munitions turn toward their mark and keep accelerating.
fn guide(k: &MissileTweaks, w: &World, p: &Projectile, dt: f32) -> Vec3 {
    let Some(t) = p.seek.and_then(|id| w.ships.get(&id)).filter(|t| t.system == p.system) else { return p.vel };
    let (accel, top) = if p.kind == ProjectileKind::BoardingPod { (k.pod_accel, k.pod_top) } else { (k.accel, k.top) };
    let speed = (p.vel.length() + accel * dt).min(top);
    let lead = t.body.pos + t.body.vel * (t.body.pos.distance(p.pos) / speed.max(1.0)).min(k.lead_max);
    let want = (lead - p.pos).normalize_or_zero();
    let dir = p.vel.normalize_or_zero().lerp(want, (k.turn * dt).min(1.0)).normalize_or_zero();
    dir * speed
}

// DECISION shield-bubble [inferred]: Raised shields are a sphere 1.35x the hull radius (tweak: combat.shield_bubble), and shots hit the sphere, so a shielded ship is a bigger target.
//   why: shots visibly hit the bubble; the bigger hitbox is a small cost of keeping shields up.
//   alt: always hit-test the hull and only draw the bubble.
/// Shields bubble out past the hull.
pub fn shield_radius(k: &Tweaks, st: &ShipStats) -> f32 {
    st.radius * k.shield_bubble
}

pub fn projectiles(w: World, dt: f32) -> World {
    let tw = crate::tweak::tweaks();
    let k = &tw.combat;
    let (alive, events): (Vec<Projectile>, Vec<Event>) = w.projectiles.iter().fold((Vec::new(), vec![]), |(mut alive, mut evs), p| {
        let vel = guide(&k.missile, &w, p, dt);
        let next = p.pos + vel * dt;
        // DECISION shot-hits-first-found [default]: A shot hits the first thing it touches, checked in this order: ships, creatures, asteroids, facilities. It is not necessarily the nearest along its path. Shots pass through the ship that fired them.
        //   why: none recorded; it's cheap, and it rarely matters with short steps.
        let victim = w
            .ships
            .values()
            .filter(|s| s.system == p.system && s.id != p.owner)
            .find(|s| swept_hit(p.pos, next, s.body.pos, if s.shielded() { shield_radius(k, &s.stats()) } else { s.stats().radius }))
            .map(|s| Victim::Ship(s.id))
            .or_else(|| w.creatures.values().filter(|c| c.system == p.system).find(|c| swept_hit(p.pos, next, c.body.pos, creature_radius(k, c.kind))).map(|c| Victim::Creature(c.id)))
            .or_else(|| w.asteroids.values().filter(|a| a.system == p.system).find(|a| swept_hit(p.pos, next, a.pos, a.radius)).map(|a| Victim::Asteroid(a.id)))
            // DECISION facilities-no-friendly-fire [inferred]: Only NPC shots can damage facilities; the player's and wingmen's shots pass through.
            //   why: facilities are all the player's own, so you can't wreck one by accident.
            .or_else(|| w.facilities.values().filter(|f| f.system == p.system && f.health > 0.0 && w.ships.get(&p.owner).is_some_and(|o| !o.is_player() && !o.wing)).find(|f| swept_hit(p.pos, next, f.pos, k.facility_hit_radius)).map(|f| Victim::Facility(f.id)));
        match victim {
            Some(Victim::Ship(id)) if p.kind == ProjectileKind::BoardingPod => {
                evs.push(Event::Board { target: id, by: p.owner, at: next });
                evs.push(fx(p.system, FxKind::Flash, next, -vel * 0.02, 0.4, 10.0, p.color));
            }
            Some(v) => {
                evs.push(Event::Damage { victim: v, amount: p.damage, dtype: p.dtype, by: p.owner, at: next });
                match p.fx {
                    Some(LegendFx::Explosive) => {
                        evs.push(Event::Damage { victim: v, amount: p.damage * k.legend.explosive, dtype: DamageType::Explosive, by: p.owner, at: next });
                        evs.push(fx(p.system, FxKind::Explosion, next, Vec3::ZERO, 0.5, 9.0, Vec3::new(1.0, 0.6, 0.25)));
                    }
                    Some(LegendFx::Vampiric) if matches!(v, Victim::Ship(_)) => evs.push(Event::Heal { ship: p.owner, amount: p.damage * k.legend.vampiric }),
                    _ => {}
                }
                let big = p.dtype == DamageType::Explosive;
                evs.push(fx(p.system, if big { FxKind::Flash } else { FxKind::Spark }, next, -vel * 0.02, if big { 0.5 } else { 0.25 }, if big { 14.0 } else { 4.0 }, p.color));
            }
            None if p.ttl > dt => {
                alive.push(Projectile { pos: next, vel, ttl: p.ttl - dt, ..*p });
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

pub fn creature_radius(k: &Tweaks, c: CreatureKind) -> f32 {
    match c {
        CreatureKind::LumenRay => k.lumen_ray_radius,
        CreatureKind::VoidEel => k.void_eel_radius,
    }
}

// DECISION hostility-thresholds [inferred]: A faction attacks the player below -25 standing. Pirates attack unless standing is at least 15 (tweak: combat.rep).
//   why: pirates are hostile by default but can be won over; ordinary factions need a real offence.
/// Does `faction` currently want the player dead?
pub fn hostile_to_player(w: &World, f: FactionId) -> bool {
    let rep = w.player.standing(f);
    let RepTweaks { hostile_below, pirate_friendly, .. } = crate::tweak::tweaks().combat.rep;
    rep < hostile_below || (f.is_pirate() && rep < pirate_friendly)
}

// DECISION hostility-precedence [inferred]: Who fights whom, in priority order: anyone holding a grudge (see `grudge`); opposite sides of the same fleet battle, even if their factions are friends; the player and wingmen as one side, judged by standing; otherwise factions whose relation is below -0.5.
//   why: battle lines have to hold for fleet fights to read as two sides.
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
        _ => a.faction.relation(b.faction) < crate::tweak::tweaks().combat.rep.enemy_relation,
    }
}

fn rep_hit(w: World, f: FactionId, amount: f32) -> World {
    let old = w.player.standing(f);
    let new = (old + amount).clamp(-100.0, 100.0);
    let w = w.with_player(|p| Player { rep: p.rep.update(f, new), ..p });
    let hostile_below = crate::tweak::tweaks().combat.rep.hostile_below;
    if old >= hostile_below && new < hostile_below {
        w.note(format!("{} now considers you hostile.", f.name()), Vec3::new(1.0, 0.4, 0.3))
    } else {
        w
    }
}

// DECISION rep-ripple [inferred]: A standing change spreads to other factions in proportion to their relation with the affected one (times 0.4, tweak: combat.rep.ripple): its friends like you less, its enemies more. Independents and near-neutral factions are untouched.
//   why: picking sides should matter beyond one faction.
/// Standing shifts ripple: the victim's friends frown, its enemies smile.
pub fn rep_ripple(w: World, f: FactionId, amount: f32) -> World {
    let factions = w.galaxy.factions.clone();
    let RepTweaks { ripple, ripple_min, .. } = crate::tweak::tweaks().combat.rep;
    factions.into_iter().fold(w, |w, g| {
        let k = if g == f { 1.0 } else { f.relation(g) * ripple };
        if k.abs() < ripple_min || g == INDEPENDENT { w } else { rep_hit(w, g, amount * k) }
    })
}

pub fn damage(w: World, victim: Victim, amount: f32, dtype: DamageType, by: Id, at: Vec3) -> World {
    let by_player = by == w.player.ship;
    let tw = crate::tweak::tweaks();
    let k = &tw.combat;
    match victim {
        Victim::Ship(id) => {
            let Some(s) = w.ships.get(&id).cloned() else { return w };
            // DECISION safe-in-menus [inferred]: The player can't be damaged while in a menu (docked tabs and the like), only in flight or on the galaxy map. The map is not a safe place to pause.
            if s.is_player() && !matches!(w.view.mode, Mode::Flight | Mode::Map) {
                return w;
            }
            let st = s.stats();
            let was_hostile = w.ships.get(&by).is_some_and(|b| hostile(&w, b, &s));
            // DECISION broken-reactor-vulnerable [default]: A ship with a broken reactor takes 1.5x damage (tweak: combat.broken_reactor).
            // DECISION persona-combat-perks [default]: The Idealist persona deals 15% more damage to pirates; the Mercenary earns 25% more bounty (in `destroy`) (tweaks: combat.idealist_damage, combat.bounty.mercenary_pct).
            let amount = amount * if s.broken(Subsystem::Reactor) { k.broken_reactor } else { 1.0 } * if by_player && s.faction.is_pirate() && w.player.perk(Persona::Idealist) { k.idealist_damage } else { 1.0 };
            // DECISION shields-absorb-all [inferred]: While shields are up the hull takes nothing: damage goes into flux instead, scaled by damage type and shield efficiency. The hit that overloads the shields is absorbed in full.
            //   why: shields are a resource bar rather than damage reduction, which pairs with overload.
            //   alt: shields soak a percentage; damage bleeds through at high flux.
            let s2 = if s.shielded() {
                let flux = s.flux + amount * dtype.vs_shield() * st.shield_eff;
                if flux >= st.flux_cap {
                    Ship { flux: st.flux_cap, overload: k.overload, shield_up: false, ..s.clone() }
                } else {
                    Ship { flux, ..s.clone() }
                }
            } else {
                Ship { hull: s.hull - amount * dtype.vs_hull(), ..s.clone() }
            };
            let overloaded = s2.overload > 0.0 && s.overload <= 0.0;
            // DECISION legendary-mutation [deliberate]: The first time a legendary ship drops below 45% hull it mutates: +30% hull, flux and overload cleared, subsystems repaired (tweaks: combat.legend.mutate_below, combat.legend.mutate_heal).
            //   why: a second phase makes legendary fights feel like boss fights.
            // Legendaries shrug off their first brush with death.
            let mutates = s2.legend.is_some_and(|l| !l.mutated) && s2.hull < st.hull * k.legend.mutate_below && s2.hull > 0.0;
            let s2 = if mutates { Ship { hull: s2.hull + st.hull * k.legend.mutate_heal, flux: 0.0, overload: 0.0, venting: false, subsys: [1.0; 4], legend: s2.legend.map(|l| Legend { mutated: true, ..l }), ..s2 } } else { s2 };
            let w = if mutates {
                let w = events::apply(w, fx(s.system, FxKind::Flash, s.body.pos, Vec3::ZERO, 0.9, st.radius * 4.0, Vec3::new(1.0, 0.8, 0.3)));
                w.note(format!("* {} MUTATES! Its hull knits and its shields flare back.", s.name.to_uppercase()), Vec3::new(1.0, 0.8, 0.3))
            } else {
                w
            };
            let hull = s2.hull;
            // DECISION grudge [inferred]: Any hit makes the victim hostile to the shooter for 40 s (tweak: combat.rep.grudge), whatever their factions think of each other.
            //   why: ships fight back, so stray fire has consequences.
            // DECISION rep-cost-of-attack [inferred]: Opening fire on a ship that wasn't hostile costs 1.5 standing with its faction (rippled) (tweak: combat.rep.attack_cost). The hit gives it a grudge, so further hits within 40 s cost nothing more.
            //   alt: a cost on every hit; no cost until the kill.
            let s2 = Ship { calm: 0.0, grudge: Some((by, w.time + k.rep.grudge as f64)), ..s2 };
            let w = World { ships: w.ships.update(id, s2), ..w }.pipe_if(by_player && !was_hostile && !s.is_player(), |w| rep_ripple(w, s.faction, -k.rep.attack_cost));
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
                // DECISION creature-loot [inferred]: Hurt creatures flee. Killing one gives the player up to 6 biogel, limited by free cargo (tweaks: combat.creature_fear, combat.biogel).
                return World { creatures: w.creatures.update(id, Creature { health, fear: k.creature_fear, ..c }), ..w };
            }
            let w = explode(w, c.system, c.body.pos, k.blast.small_blast, Vec3::new(0.5, 1.0, 1.0));
            let w = World { creatures: w.creatures.without(&id), ..w };
            if by_player {
                let pid = w.player.ship;
                w.with_ship(pid, |s| {
                    let n = s.free_cargo().min(k.biogel) as i64;
                    Ship { cargo: super::economy::add_cargo(s.cargo, Commodity::Biogel, n), ..s }
                })
                .note("The creature comes apart in a cloud of light. You recover biogel.", Vec3::new(0.6, 0.9, 1.0))
            } else {
                w
            }
        }
        Victim::Facility(id) => {
            let Some(f) = w.facilities.get(&id).cloned() else { return w };
            let health = (f.health - amount / tw.world.facility_hp).max(0.0);
            let w = World { facilities: w.facilities.update(id, Facility { health, ..f.clone() }), ..w };
            if health <= 0.0 && f.health > 0.0 {
                let w = explode(w, f.system, f.pos, k.blast.small_blast, Vec3::new(1.0, 0.6, 0.25));
                w.note(format!("Your {} has been wrecked. Repair it from the Industry tab.", f.kind.name()), Vec3::new(1.0, 0.4, 0.3))
            } else {
                w
            }
        }
        Victim::Asteroid(id) => {
            let _ = at;
            // DECISION shooting-rocks [inferred]: Shooting an asteroid destroys ore (20% of the damage, tweak: combat.mining.shot_loss) without collecting any; only the mining beam yields ore.
            //   why: guns shouldn't be a faster way to mine.
            let loss = k.mining.shot_loss;
            let asteroids = update(w.asteroids, &id, |a| Asteroid { amount: (a.amount - amount * loss).max(0.0), ..a });
            World { asteroids, ..w }
        }
    }
}

pub fn explode(w: World, sys: SysId, pos: Vec3, size: f32, color: Vec3) -> World {
    let BlastTweaks { puff_flashes, puff_fireballs, puff_smokes, .. } = crate::tweak::tweaks().combat.blast;
    let (bits, w) = w.roll(|g| {
        (0..puff_flashes + puff_fireballs + puff_smokes)
            .map(|i| {
                let kind = if i < puff_flashes { FxKind::Flash } else if i < puff_flashes + puff_fireballs { FxKind::Explosion } else { FxKind::Smoke };
                fx(sys, kind, pos + g.unit_vec3() * size * 0.3, g.unit_vec3() * g.range(5.0, 30.0) * size * 0.08, g.range(0.6, 1.8), size * g.range(0.5, 1.4), color)
            })
            .collect::<Vec<_>>()
    });
    events::apply_all(w, bits)
}

// DECISION ship-death [deliberate]: A destroyed ship doesn't vanish: its hulk tumbles on along its course for about a second (longer for big ships), small blasts popping across it, then it blows apart: a white flash, a fireball, a shock ring racing outwards, burning embers that cool from white to red as they fly, smoke, and pieces of hull tumbling away. The player's own ship blows apart at once.
//   why: the player asked for destroyed ships to explode; before, a ship just disappeared behind a puff of glow.
//   alt: blow apart at once; break the ship's own model into pieces.
fn husk_time(k: &BlastTweaks, radius: f32) -> f32 {
    (k.husk_time + radius / k.husk_radius).clamp(k.husk_min, k.husk_max)
}

/// A ship blowing apart at `pos`, moving at `vel`, `r` across.
pub fn blast(w: World, sys: SysId, pos: Vec3, vel: Vec3, r: f32) -> World {
    let r = r.max(4.0);
    let k = crate::tweak::tweaks().combat.blast.clone();
    let (bits, w) = w.roll(|g| {
        let mut v = vec![
            fx(sys, FxKind::Flash, pos, vel, 0.45, r * k.flash_size, Vec3::new(1.0, 0.85, 0.6)),
            fx(sys, FxKind::Flash, pos, vel, 0.22, r * 2.2, Vec3::new(1.0, 0.95, 0.9) * 1.6),
            fx(sys, FxKind::Shock, pos, vel, k.shock_time, r * k.shock_size, Vec3::new(1.0, 0.75, 0.5)),
        ];
        v.extend((0..k.fireballs).map(|_| fx(sys, FxKind::Explosion, pos + g.unit_vec3() * r * 0.3, vel + g.unit_vec3() * g.range(0.3, 1.3) * r * 1.4, g.range(0.8, 1.8), r * g.range(0.6, 1.3), Vec3::new(1.0, 0.55, 0.2))));
        v.extend((0..k.embers).map(|_| fx(sys, FxKind::Ember, pos + g.unit_vec3() * r * 0.2, vel + g.unit_vec3() * g.range(1.0, 4.5) * r * 2.2, g.range(1.2, 3.2), 0.6 + r * g.range(0.05, 0.1), Vec3::new(1.0, 0.8, 0.5))));
        v.extend((0..k.smokes).map(|_| fx(sys, FxKind::Smoke, pos + g.unit_vec3() * r * 0.4, vel + g.unit_vec3() * g.range(0.1, 0.5) * r, g.range(2.5, 4.5), r * g.range(1.0, 2.0), Vec3::splat(0.5))));
        let chunks = (k.chunks + r / k.chunk_radius).min(k.chunks_max) as u32;
        v.extend((0..chunks).map(|i| match fx(sys, FxKind::Chunk((i % 4) as u8), pos + g.unit_vec3() * r * 0.3, vel + g.unit_vec3() * g.range(0.5, 2.0) * r * 1.2, g.range(6.0, 10.0), r * g.range(0.12, 0.3), Vec3::ONE) {
            Event::Fx(f) => Event::Fx(Fx { spin: g.unit_vec3() * g.range(0.8, 4.0), ..f }),
            e => e,
        }));
        v
    });
    events::apply_all(w, bits)
}

/// Burning hulks drift, tumble and pop, then blow apart.
pub fn husks(w: World, dt: f32) -> World {
    if w.husks.is_empty() {
        return w;
    }
    let husks = w.husks.clone();
    let pops_rate = crate::tweak::tweaks().combat.blast.husk_pops;
    let (pops, w) = w.roll(|g| {
        husks
            .iter()
            .flat_map(|h| {
                if !g.chance(dt * pops_rate) {
                    return vec![];
                }
                let at = h.pos + h.rot * (g.unit_vec3() * h.radius * 0.6);
                vec![
                    fx(h.system, FxKind::Explosion, at, h.vel, g.range(0.4, 0.8), h.radius * g.range(0.35, 0.7), Vec3::new(1.0, 0.55, 0.2)),
                    fx(h.system, FxKind::Ember, at, h.vel + g.unit_vec3() * h.radius * g.range(1.0, 3.0), g.range(0.6, 1.4), 0.5 + h.radius * 0.05, Vec3::new(1.0, 0.8, 0.5)),
                ]
            })
            .collect::<Vec<_>>()
    });
    let w = events::apply_all(w, pops);
    let (done, going): (Vec<Husk>, Vec<Husk>) = w
        .husks
        .iter()
        .map(|h| Husk { pos: h.pos + h.vel * dt, rot: (Quat::from_scaled_axis(h.spin * dt) * h.rot).normalize(), age: h.age + dt, ..*h })
        .partition(|h| h.age >= h.ttl);
    let w = World { husks: going, ..w };
    done.into_iter().fold(w, |w, h| blast(w, h.system, h.pos, h.vel, h.radius))
}

fn destroy(w: World, id: Id, by: Id, at: Vec3) -> World {
    let Some(s) = w.ships.get(&id).cloned() else { return w };
    let _ = at;
    let r = s.stats().radius;
    let tw = crate::tweak::tweaks();
    let k = &tw.combat;
    if s.is_player() {
        let w = blast(w, s.system, s.body.pos, s.body.vel, r);
        let t = w.time;
        return w.with_view(|v| View { mode: Mode::Dead { since: t }, autopilot: false, ..v });
    }
    let (tumble, w) = w.roll(|g| g.unit_vec3() * g.range(0.4, 1.2));
    let husk = Husk { system: s.system, design: s.design, pos: s.body.pos, vel: s.body.vel, rot: s.body.rot, spin: s.body.rot * s.body.spin + tumble, age: 0.0, ttl: husk_time(&k.blast, r), radius: r };
    let w = explode(w, s.system, s.body.pos, r * 1.2, Vec3::new(1.0, 0.6, 0.25));
    let mut w = w;
    w.husks.push(husk);
    let was_hostile = w.ships.get(&by).is_some_and(|b| hostile(&w, b, &s));
    let w = World { ships: w.ships.without(&id), boardings: w.boardings.without(&id), ..w };
    let w = super::salvage::wreck(w, &s);
    let w = super::missions::on_ship_destroyed(w, &s);
    let w = super::fleets::on_ship_lost(w, &s, by);
    if by != w.player.ship {
        return w;
    }
    let w = super::fleets::affinity(w, if s.faction.is_pirate() { "pirate" } else if was_hostile { "enemy" } else { "innocent" });
    // DECISION bounties [inferred]: Only pirates carry bounties: 1/40 of the ship's price, at least 250 cr, times 4 for legendaries (tweak: combat.bounty).
    //   why: pirate hunting is the sanctioned way to make money from combat.
    // DECISION kill-standing [default]: Every player kill costs 12 standing with the victim's faction (rippled), pirates and ships already hostile included (tweak: combat.rep.kill_cost).
    //   alt: no penalty for killing ships that were already hostile.
    let BountyTweaks { price_divisor, min, legend, mercenary_pct } = k.bounty;
    let bounty = if s.faction.is_pirate() { (s.stats().price / price_divisor as i64).max(min as i64) * if s.legend.is_some() { legend as i64 } else { 1 } } else { 0 };
    let bounty = if w.player.perk(Persona::Mercenary) { bounty * mercenary_pct as i64 / 100 } else { bounty };
    let w = World { player: Player { kills: w.player.kills + 1, ..w.player.clone() }, ..w }.pipe(|w| rep_ripple(w, s.faction, -k.rep.kill_cost));
    if bounty > 0 {
        w.credit(bounty).note(format!("Destroyed {}. Bounty paid: {} cr.", s.name, bounty), Vec3::new(1.0, 0.85, 0.4))
    } else {
        w.note(format!("Destroyed {} ({}).", s.name, s.faction.name()), Vec3::new(1.0, 0.5, 0.4))
    }
}

/// Mining beams: the nearest well-aligned rock in range feeds the hold.
pub fn mining(w: World, dt: f32) -> World {
    let docked = !matches!(w.view.mode, Mode::Flight | Mode::Map);
    let tw = crate::tweak::tweaks();
    let (range, k) = (tw.combat.mine_range, &tw.combat.mining);
    // Only ships that are mining, or just stopped, need touching.
    let beams: Vec<(Id, Option<(Id, f32, Vec3)>)> = w
        .ships
        .values()
        .filter(|s| s.controls.mine || s.beam.is_some() || super::modules::is_on(s, Ability::Mining))
        .map(|s| {
            // The hotbar beam holds its own rock, wherever the nose points.
            let lock = match super::modules::target_of(s, Ability::Mining) {
                Some(Target::Asteroid(id)) => w.asteroids.get(&id).filter(|a| a.system == s.system && a.amount > 0.0 && a.pos.distance(s.body.pos) - a.radius < range * k.lock_slack),
                _ => None,
            };
            let in_warp = s.warp.is_some_and(|wp| matches!(wp.stage, WarpStage::Warp { .. }));
            if (!s.controls.mine && lock.is_none()) || (docked && s.is_player()) || in_warp {
                return (s.id, None);
            }
            let fwd = gimbal(s) * s.body.forward();
            let rock = lock.or_else(|| {
                w.asteroids
                    .values()
                    .filter(|a| a.system == s.system && a.amount > 0.0)
                    .filter(|a| {
                        let d = a.pos - s.body.pos;
                        let dist = d.length() - a.radius;
                        dist < range && d.normalize_or_zero().dot(fwd) > k.cone
                    })
                    .min_by(|a, b| a.pos.distance_squared(s.body.pos).total_cmp(&b.pos.distance_squared(s.body.pos)))
            });
            let rate = effective_stats(&w, s).mining * k.rate;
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
            // DECISION asteroid-depletion [inferred]: Mined asteroids shrink as they empty, to no less than 35% of their size, and burst when less than half a unit is left (tweak: combat.mining).
            //   why: visible progress; a worked-out field looks worked out.
            let shrink = (remaining / (a.radius * a.radius * k.ore_per_area)).max(0.0).sqrt().max(k.min_size);
            let w = World { ships: w.ships.update(id, s), ..w };
            let w = if remaining <= k.burst_below {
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
