//! The world: one immutable value.
//!
//! Collections are persistent (`im`), so "copying" a world is O(1) and every
//! system can take a `World` by value and return the next one, sharing all
//! untouched structure. Static, never-changing data (the galaxy layout) lives
//! behind an `Rc`.

use super::data::*;
use crate::rng::Rng;
use glam::{Quat, Vec2, Vec3};
use im::{OrdMap, OrdSet, Vector};
use std::rc::Rc;

pub type Id = u32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct SysId(pub u8);

// ---- bodies & ships ----------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Body {
    pub pos: Vec3,
    pub vel: Vec3,
    pub rot: Quat,
    /// Angular velocity in local space (pitch, yaw, roll) rad/s.
    pub spin: Vec3,
}

impl Body {
    pub fn at(pos: Vec3, rot: Quat) -> Body {
        Body { pos, rot, ..Body::default() }
    }
    pub fn forward(&self) -> Vec3 {
        self.rot * Vec3::NEG_Z
    }
    pub fn up(&self) -> Vec3 {
        self.rot * Vec3::Y
    }
    pub fn right(&self) -> Vec3 {
        self.rot * Vec3::X
    }
}

/// What a pilot (human or AI) asks of the ship this tick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Controls {
    /// Local thrust request, each axis in [-1, 1] (x strafe, y lift, -z forward).
    pub thrust: Vec3,
    /// Local turn request: (pitch, yaw, roll) in [-1, 1].
    pub turn: Vec3,
    pub fire: bool,
    /// Secondary trigger: guided weapons.
    pub fire2: bool,
    pub mine: bool,
    pub boost: bool,
    pub cruise: bool,
    /// Hold shields up.
    pub shield: bool,
    /// Begin an active vent.
    pub vent: bool,
}

pub type Cargo = OrdMap<Commodity, u32>;

pub fn cargo_total(c: &Cargo) -> u32 {
    c.values().sum()
}

#[derive(Clone, Debug, PartialEq)]
pub enum TradeStage {
    Pick,
    Buy { at: Id, item: Commodity, sell_at: Id },
    Sell { at: Id, item: Commodity },
}

#[derive(Clone, Debug, PartialEq)]
pub enum MineStage {
    Pick,
    Mine { rock: Id },
    Sell { at: Id },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Brain {
    Player,
    Trader(TradeStage),
    Miner(MineStage),
    Patrol { waypoint: Vec3, until: f64 },
    Pirate { lurk: Vec3, until: f64 },
}

#[derive(Clone, Debug)]
pub struct Ship {
    pub id: Id,
    pub name: Rc<str>,
    /// The generated design this hull was built to.
    pub design: DesignKey,
    pub faction: FactionId,
    pub system: SysId,
    pub body: Body,
    pub hull: f32,
    /// Accumulated flux (heat); see `ClassStats`.
    pub flux: f32,
    pub shield_up: bool,
    /// Seconds of overload left: shields down, guns cold.
    pub overload: f32,
    /// Dumping flux fast, defenceless.
    pub venting: bool,
    pub mounts: Vector<Mount>,
    /// Utility modules in the mid and low slots.
    pub modules: Vector<ModuleKind>,
    /// Working numbers of this hull with this fit (see `Ship::refit`).
    pub fit: ShipStats,
    pub cargo: Cargo,
    /// Fractional mining progress before a whole unit lands in the hold.
    pub ore_acc: f32,
    pub credits: i64,
    pub brain: Brain,
    pub controls: Controls,
    /// Seconds since last damage — gates hull repair.
    pub calm: f32,
    pub target: Option<Id>,
    /// Who shot us last and until when we bear the grudge.
    pub grudge: Option<(Id, f64)>,
    /// Asteroid currently under our mining beam (for visuals).
    pub beam: Option<Vec3>,
    /// Bounty mission id if this ship is a wanted mark.
    pub wanted: Option<Id>,
    pub throttle: f32,
}

/// A weapon in a mount, with its own reload clock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mount {
    pub kind: WeaponKind,
    pub cooldown: f32,
}

pub fn mounts(kinds: impl IntoIterator<Item = WeaponKind>) -> Vector<Mount> {
    kinds.into_iter().map(|kind| Mount { kind, cooldown: 0.0 }).collect()
}

impl Ship {
    pub fn stats(&self) -> ShipStats {
        self.fit
    }
    pub fn spec(&self) -> std::rc::Rc<Design> {
        Design::of(self.design)
    }
    /// Recompute fitted stats after the hull, guns or modules change.
    pub fn refit(self) -> Ship {
        let guns: Vec<WeaponKind> = self.mounts.iter().map(|m| m.kind).collect();
        let mods: Vec<ModuleKind> = self.modules.iter().copied().collect();
        let fit = super::design::fitted(&Design::of(self.design).hull, &guns, &mods);
        Ship { fit, ..self }
    }
    /// Shields actually standing between us and harm.
    pub fn shielded(&self) -> bool {
        self.shield_up && self.overload <= 0.0 && !self.venting
    }
    pub fn flux_frac(&self) -> f32 {
        self.flux / self.stats().flux_cap
    }
    pub fn is_player(&self) -> bool {
        matches!(self.brain, Brain::Player)
    }
    pub fn free_cargo(&self) -> u32 {
        self.stats().cargo.saturating_sub(cargo_total(&self.cargo))
    }
}

// ---- places ------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Station {
    pub id: Id,
    pub name: Rc<str>,
    pub kind: StationKind,
    pub faction: FactionId,
    pub system: SysId,
    pub pos: Vec3,
    pub rot: Quat,
    pub stock: OrdMap<Commodity, f32>,
}

pub const STATION_RADIUS: f32 = 110.0;
pub const DOCK_RANGE: f32 = 420.0;
pub const GATE_RANGE: f32 = 260.0;

#[derive(Clone, Debug)]
pub struct Gate {
    pub id: Id,
    pub system: SysId,
    pub pos: Vec3,
    pub rot: Quat,
    pub to: SysId,
}

#[derive(Clone, Debug)]
pub struct Asteroid {
    pub id: Id,
    pub system: SysId,
    pub pos: Vec3,
    pub radius: f32,
    pub ore: Commodity,
    pub amount: f32,
    pub variant: u8,
    pub axis: Vec3,
    pub spin: f32,
    pub field: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CreatureKind {
    LumenRay,
    VoidEel,
}

#[derive(Clone, Debug)]
pub struct Creature {
    pub id: Id,
    pub kind: CreatureKind,
    pub system: SysId,
    pub body: Body,
    pub health: f32,
    /// Animation clock; advances faster when fleeing.
    pub phase: f32,
    pub home: Vec3,
    pub wander: Vec3,
    pub fear: f32,
}

#[derive(Clone, Debug)]
pub struct Facility {
    pub id: Id,
    pub kind: FacilityKind,
    pub system: SysId,
    pub station: Id,
    pub pos: Vec3,
    pub stock: f32,
    pub sold_total: i64,
}

#[derive(Clone, Copy, Debug)]
pub struct Projectile {
    pub system: SysId,
    pub pos: Vec3,
    pub vel: Vec3,
    pub ttl: f32,
    pub damage: f32,
    pub dtype: DamageType,
    pub owner: Id,
    pub color: Vec3,
    /// Guided munitions chase this ship.
    pub seek: Option<Id>,
}

/// A jettisoned cargo pod or wreck salvage, scooped by flying close.
#[derive(Clone, Debug)]
pub struct Pod {
    pub id: Id,
    pub system: SysId,
    pub pos: Vec3,
    pub vel: Vec3,
    pub cargo: Cargo,
    pub credits: i64,
    pub ttl: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FxKind {
    Explosion,
    Spark,
    Flash,
    Smoke,
}

#[derive(Clone, Copy, Debug)]
pub struct Fx {
    pub system: SysId,
    pub kind: FxKind,
    pub pos: Vec3,
    pub vel: Vec3,
    pub age: f32,
    pub ttl: f32,
    pub size: f32,
    pub color: Vec3,
}

// ---- the galaxy (static) --------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PlanetKind {
    Terran,
    Ocean,
    Desert,
    Ice,
    Lava,
    Gas,
    Barren,
    /// Runaway greenhouse under a sulphur cloud deck.
    Toxic,
    /// Cold, methane-blue giant.
    IceGiant,
}

#[derive(Clone, Debug)]
pub struct Planet {
    pub name: Rc<str>,
    pub kind: PlanetKind,
    pub radius: f32,
    pub orbit: f32,
    pub phase: f32,
    /// Radians per second — slow, but the sky does move.
    pub speed: f32,
    pub incline: f32,
    pub seed: u64,
    pub ring: bool,
}

impl Planet {
    /// Planets are on rails: position is a pure function of time.
    pub fn pos(&self, t: f64) -> Vec3 {
        let a = self.phase + (t as f32) * self.speed;
        Quat::from_rotation_x(self.incline) * Vec3::new(a.cos() * self.orbit, 0.0, a.sin() * self.orbit)
    }
}

#[derive(Clone, Debug)]
pub struct Star {
    pub color: Vec3,
    pub radius: f32,
    pub class: &'static str,
}

#[derive(Clone, Copy, Debug)]
pub struct Sky {
    pub a: Vec3,
    pub b: Vec3,
    pub axis: Vec3,
    pub seed: f32,
}

#[derive(Clone, Debug)]
pub struct AsteroidField {
    pub system: SysId,
    pub center: Vec3,
    pub radius: f32,
    pub ores: Vec<(Commodity, f32)>,
    pub count: usize,
}

#[derive(Clone, Debug)]
pub struct StarSystem {
    pub id: SysId,
    pub name: Rc<str>,
    pub map: Vec2,
    pub star: Star,
    pub planets: Vec<Planet>,
    pub lanes: Vec<SysId>,
    pub owner: FactionId,
    pub sky: Sky,
    pub fields: Vec<usize>,
    pub fauna: Option<CreatureKind>,
}

#[derive(Clone, Debug)]
pub struct Galaxy {
    pub systems: Vec<StarSystem>,
    pub fields: Vec<AsteroidField>,
    /// The factions that live here (generated; `INDEPENDENT` not included).
    pub factions: Vec<FactionId>,
}

impl Galaxy {
    /// Factions of a temperament, in order of appearance.
    pub fn with_ethos(&self, e: Ethos) -> impl Iterator<Item = FactionId> + '_ {
        self.factions.iter().copied().filter(move |f| f.ethos() == e)
    }

    /// The raiders who prey on `sys`: whoever owns the nearest den system.
    pub fn pirates_near(&self, sys: SysId) -> FactionId {
        let here = self.sys(sys).map;
        self.systems
            .iter()
            .filter(|s| s.owner.is_pirate())
            .min_by(|a, b| a.map.distance(here).total_cmp(&b.map.distance(here)))
            .map(|s| s.owner)
            .or_else(|| self.with_ethos(Ethos::Pirate).next())
            .unwrap_or(INDEPENDENT)
    }

    pub fn sys(&self, id: SysId) -> &StarSystem {
        &self.systems[id.0 as usize]
    }

    /// Breadth-first route between systems (excluding `from`, including `to`).
    pub fn route(&self, from: SysId, to: SysId) -> Option<Vec<SysId>> {
        if from == to {
            return Some(vec![]);
        }
        let n = self.systems.len();
        let mut prev = vec![None; n];
        let mut frontier = std::collections::VecDeque::from([from]);
        prev[from.0 as usize] = Some(from);
        while let Some(s) = frontier.pop_front() {
            for &nb in &self.sys(s).lanes {
                if prev[nb.0 as usize].is_none() {
                    prev[nb.0 as usize] = Some(s);
                    frontier.push_back(nb);
                }
            }
        }
        prev[to.0 as usize]?;
        let mut v = vec![];
        let mut cur = to;
        while cur != from {
            v.push(cur);
            cur = prev[cur.0 as usize]?;
        }
        v.reverse();
        Some(v)
    }

    pub fn hops(&self, from: SysId, to: SysId) -> usize {
        self.route(from, to).map_or(99, |r| r.len())
    }
}

// ---- the player & their affairs ----------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum MissionKind {
    /// Carry a sealed consignment (already in your hold) to `to`.
    Deliver { to: Id, item: Commodity, qty: u32 },
    /// Source goods yourself and bring them to `to`.
    Procure { to: Id, item: Commodity, qty: u32 },
    /// Destroy the marked ship.
    Bounty { target: Id, system: SysId },
}

#[derive(Clone, Debug)]
pub struct Mission {
    pub id: Id,
    pub faction: FactionId,
    pub giver: Id,
    pub kind: MissionKind,
    pub reward: i64,
    pub rep: f32,
    pub deadline: f64,
    pub title: Rc<str>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CrewMember {
    pub name: Rc<str>,
    pub role: CrewRole,
    pub skill: u8,
    pub wage: i64,
}

#[derive(Clone, Debug)]
pub struct Player {
    pub ship: Id,
    pub credits: i64,
    pub crew: Vector<CrewMember>,
    pub missions: Vector<Mission>,
    pub rep: OrdMap<FactionId, f32>,
    pub kills: u32,
    /// Offers already taken: (station, day, slot). Keeps boards honest.
    pub taken: OrdSet<(Id, u32, u8)>,
    pub home: Id,
    pub earned: i64,
}

impl Player {
    pub fn standing(&self, f: FactionId) -> f32 {
        self.rep.get(&f).copied().unwrap_or(0.0)
    }
    pub fn crew_skill(&self, role: CrewRole) -> f32 {
        self.crew.iter().filter(|c| c.role == role).map(|c| c.skill as f32).sum()
    }
}

// ---- view state (UI is part of the world, too) ------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Market,
    Shipyard,
    Outfit,
    Missions,
    Crew,
    Industry,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Flight,
    Docked { station: Id, tab: Tab },
    Map,
    Dead { since: f64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Target {
    Ship(Id),
    Station(Id),
    Gate(Id),
    Asteroid(Id),
    Creature(Id),
    Facility(Id),
    Pod(Id),
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Camera {
    pub pos: Vec3,
    pub rot: Quat,
    /// Free-look offset (yaw, pitch) while flying, from the mouse.
    pub orbit: Vec2,
}

#[derive(Clone, Debug)]
pub struct Note {
    pub t: f64,
    pub text: Rc<str>,
    pub color: Vec3,
}

#[derive(Clone, Debug)]
pub struct View {
    pub mode: Mode,
    pub cam: Camera,
    pub target: Option<Target>,
    pub autopilot: bool,
    pub route: Vec<SysId>,
    pub notes: Vector<Note>,
    pub help: bool,
    pub cruise: bool,
    /// The player's shield toggle.
    pub shields: bool,
    pub mouse_steer: bool,
    pub pixel: u8,
    pub zoom: f32,
    /// Model viewer: index into `content::gallery`.
    pub showroom: Option<usize>,
}

// ---- the world ---------------------------------------------------------------------

#[derive(Clone)]
pub struct World {
    pub time: f64,
    pub rng: Rng,
    pub next_id: Id,
    pub galaxy: Rc<Galaxy>,
    pub ships: OrdMap<Id, Ship>,
    pub stations: OrdMap<Id, Station>,
    pub gates: OrdMap<Id, Gate>,
    pub asteroids: OrdMap<Id, Asteroid>,
    pub creatures: OrdMap<Id, Creature>,
    pub facilities: OrdMap<Id, Facility>,
    pub projectiles: Vector<Projectile>,
    pub pods: OrdMap<Id, Pod>,
    pub fx: Vector<Fx>,
    pub player: Player,
    pub view: View,
    pub timers: Timers,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Timers {
    pub economy: f32,
    pub spawn: f32,
    pub facility_sale: f32,
    pub day: u32,
}

pub const ECON_TICK: f32 = 3.0;
pub const DAY_LENGTH: f64 = 300.0;

impl World {
    /// Which generation of ship designs the bureaus are on.
    pub fn generation(&self) -> u32 {
        self.day() / super::design::GENERATION_DAYS
    }

    pub fn day(&self) -> u32 {
        (self.time / DAY_LENGTH) as u32
    }

    pub fn player_ship(&self) -> Option<&Ship> {
        self.ships.get(&self.player.ship)
    }

    /// The system the camera is in.
    pub fn here(&self) -> SysId {
        self.player_ship().map_or(SysId(0), |s| s.system)
    }

    pub fn sys(&self, id: SysId) -> &StarSystem {
        self.galaxy.sys(id)
    }

    /// Allocate an id, returning it with the advanced world.
    pub fn fresh_id(self) -> (Id, World) {
        let id = self.next_id;
        (id, World { next_id: id + 1, ..self })
    }

    /// Draw from the world's generator.
    pub fn roll<T>(self, f: impl FnOnce(&mut crate::rng::Gen) -> T) -> (T, World) {
        let (t, rng) = self.rng.run(f);
        (t, World { rng, ..self })
    }

    /// Append a message to the player's log.
    pub fn note(self, text: impl Into<Rc<str>>, color: Vec3) -> World {
        let mut notes = self.view.notes.clone();
        notes.push_back(Note { t: self.time, text: text.into(), color });
        while notes.len() > 40 {
            notes.pop_front();
        }
        World { view: View { notes, ..self.view }, ..self }
    }

    pub fn with_player(self, f: impl FnOnce(Player) -> Player) -> World {
        let player = f(self.player.clone());
        World { player, ..self }
    }

    pub fn with_view(self, f: impl FnOnce(View) -> View) -> World {
        let view = f(self.view.clone());
        World { view, ..self }
    }

    pub fn with_ship(self, id: Id, f: impl FnOnce(Ship) -> Ship) -> World {
        let ships = crate::fp::update(self.ships.clone(), &id, f);
        World { ships, ..self }
    }

    pub fn with_station(self, id: Id, f: impl FnOnce(Station) -> Station) -> World {
        let stations = crate::fp::update(self.stations.clone(), &id, f);
        World { stations, ..self }
    }

    pub fn credit(self, amount: i64) -> World {
        self.with_player(|p| Player { credits: p.credits + amount, earned: p.earned + amount.max(0), ..p })
    }

    pub fn target_pos(&self, t: Target) -> Option<Vec3> {
        match t {
            Target::Ship(id) => self.ships.get(&id).map(|s| s.body.pos),
            Target::Station(id) => self.stations.get(&id).map(|s| s.pos),
            Target::Gate(id) => self.gates.get(&id).map(|g| g.pos),
            Target::Asteroid(id) => self.asteroids.get(&id).map(|a| a.pos),
            Target::Creature(id) => self.creatures.get(&id).map(|c| c.body.pos),
            Target::Facility(id) => self.facilities.get(&id).map(|f| f.pos),
            Target::Pod(id) => self.pods.get(&id).map(|p| p.pos),
        }
    }

    pub fn target_name(&self, t: Target) -> String {
        match t {
            Target::Ship(id) => self.ships.get(&id).map_or("?".into(), |s| format!("{} ({})", s.name, s.spec().class)),
            Target::Station(id) => self.stations.get(&id).map_or("?".into(), |s| format!("{} {}", s.name, s.kind.name())),
            Target::Gate(id) => self.gates.get(&id).map_or("?".into(), |g| format!("Gate to {}", self.sys(g.to).name)),
            Target::Asteroid(id) => self.asteroids.get(&id).map_or("?".into(), |a| format!("Asteroid ({} {:.0})", a.ore.name(), a.amount)),
            Target::Creature(id) => self.creatures.get(&id).map_or("?".into(), |c| match c.kind {
                CreatureKind::LumenRay => "Lumen Ray".into(),
                CreatureKind::VoidEel => "Void Eel".into(),
            }),
            Target::Facility(id) => self.facilities.get(&id).map_or("?".into(), |f| format!("Your {}", f.kind.name())),
            Target::Pod(id) => self.pods.get(&id).map_or("?".into(), |p| format!("Cargo pod ({})", cargo_total(&p.cargo))),
        }
    }

    pub fn target_system(&self, t: Target) -> Option<SysId> {
        match t {
            Target::Ship(id) => self.ships.get(&id).map(|s| s.system),
            Target::Station(id) => self.stations.get(&id).map(|s| s.system),
            Target::Gate(id) => self.gates.get(&id).map(|g| g.system),
            Target::Asteroid(id) => self.asteroids.get(&id).map(|a| a.system),
            Target::Creature(id) => self.creatures.get(&id).map(|c| c.system),
            Target::Facility(id) => self.facilities.get(&id).map(|f| f.system),
            Target::Pod(id) => self.pods.get(&id).map(|p| p.system),
        }
    }

    /// The gate in `from` that leads to `to`.
    pub fn gate_between(&self, from: SysId, to: SysId) -> Option<&Gate> {
        self.gates.values().find(|g| g.system == from && g.to == to)
    }
}
