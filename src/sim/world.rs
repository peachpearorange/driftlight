//! The world: one value, passed by ownership.
//!
//! Every system takes a `World` by value and returns the next one. Owning it,
//! a system may change it in place; nothing else can see it meanwhile. The
//! collections are plain std ones (`BTreeMap` for deterministic order), and
//! `fp` adds consuming edits (`update`, `without`, `upsert`) so changes chain.
//! Static, never-changing data (the galaxy layout) lives behind an `Rc`.

use super::data::*;
use crate::rng::Rng;
use enum_assoc::Assoc;
use glam::{Quat, Vec2, Vec3};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

crate::tweaks! {
    /// How hard each subsystem is to hit in TACS (multiplies the base chance).
    pub struct ExposureTweaks {
        /// Engines' share of the base hit chance.
        engines: f32 = 0.85,
        /// Weapons' share of the base hit chance.
        weapons: f32 = 0.7,
        /// Shields' share of the base hit chance.
        shields: f32 = 0.9,
        /// The reactor's share of the base hit chance.
        reactor: f32 = 0.5,
    }
}

crate::tweaks! {
    /// What each workshop tune does to a weapon (multipliers).
    pub struct TuneTweaks {
        /// Long barrel: range (shot lifetime) multiplier.
        long_barrel_range: f32 = 1.4,
        /// Capacitor coils: damage multiplier.
        capacitor_damage: f32 = 1.2,
        /// Coolant jacket: flux-per-shot multiplier.
        coolant_flux: f32 = 0.65,
        /// Rapid loader: cycle-time multiplier.
        loader_cooldown: f32 = 0.75,
        /// Gyro mount: spread multiplier.
        gyro_spread: f32 = 0.1,
        /// Gyro mount: damage multiplier.
        gyro_damage: f32 = 1.1,
    }
}

crate::tweaks! {
    /// Legendary effects that change the weapon's own numbers.
    pub struct LegendTweaks {
        /// Overcharged: damage multiplier.
        overcharged_damage: f32 = 1.35,
        /// Overcharged: flux-per-shot multiplier.
        overcharged_flux: f32 = 1.3,
        /// Rapid: cycle-time multiplier.
        rapid_cooldown: f32 = 0.7,
    }
}

crate::tweaks! {
    /// Scenery rubble scattered through asteroid fields.
    pub struct RubbleTweaks {
        /// Rubble clusters per asteroid field.
        per_field: usize = 40,
        /// Vertical squash of the cluster cloud (1 = as tall as wide).
        flatten: f32 = 0.3,
        /// How far out clusters reach, in field radii.
        spread: f32 = 1.15,
        /// Fastest tumble of a cluster, radians per second.
        spin: f32 = 0.004,
        /// Largest random starting turn of a cluster, radians.
        yaw: f32 = 3.0,
    }
}

crate::tweaks! {
    /// Where the system map's camera starts.
    pub struct MapCamTweaks {
        /// Starting yaw, radians.
        yaw: f32 = 0.4,
        /// Starting pitch, radians.
        pitch: f32 = 0.65,
        /// Starting distance, metres.
        dist: f32 = 110_000.0,
    }
}

crate::tweaks! {
    pub struct Tweaks {
        /// How far gun mounts swivel off the nose toward the aim, radians.
        gimbal: f32 = 0.14,
        /// A station's bulk, metres (keep-range and collision size).
        station_radius: f32 = 110.0,
        /// Shortest distance you can warp, metres.
        warp_min: f32 = 2_500.0,
        /// Docking reach from a station, metres.
        dock_range: f32 = 420.0,
        /// Jump reach from a gate, metres.
        gate_range: f32 = 260.0,
        /// A gate's bulk for keeping range, metres.
        gate_radius: f32 = 90.0,
        /// A facility's bulk for keeping range, metres.
        facility_radius: f32 = 30.0,
        /// Damage that wrecks a facility from full health.
        facility_hp: f32 = 400.0,
        /// Spacing between a site's deadspace pockets, metres.
        pocket_gap: f32 = 30_000.0,
        /// Reach of an acceleration gate, metres.
        accel_range: f32 = 220.0,
        /// How far ahead of a pocket's centre its exit gate sits, metres.
        exit_gate_dist: f32 = 2_400.0,
        /// How near a pocket's centre counts as inside it, metres.
        room_radius: f32 = 12_000.0,
        /// Reach for cracking a cache, metres (plus the ship's radius).
        cache_range: f32 = 260.0,
        /// Space beyond the star a system's extent always includes, metres.
        extent_margin: f32 = 12_000.0,
        /// Largest lift of a system off the galactic plane on the 3D map, map units.
        map_lift: f32 = 7.0,
        /// Command-camera turn per pixel dragged, radians.
        look_drag: f32 = 0.005,
        /// Seconds between economy ticks.
        econ_tick: f32 = 3.0,
        /// Length of a game day, seconds.
        day_length: f32 = 300.0,
        /// Notes the message log keeps.
        log_length: usize = 40,
        exposure: ExposureTweaks,
        tune: TuneTweaks,
        legend: LegendTweaks,
        rubble: RubbleTweaks,
        map_cam: MapCamTweaks,
    }
}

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
    /// Local thrust request, each axis in [-1, 1] (x strafe, y lift, -z
    /// forward). Only z drives the ship: hulls thrust along their keel.
    pub thrust: Vec3,
    /// Retros: shed all speed (with no thrust and no brake the ship coasts).
    pub brake: bool,
    /// Local turn request: (pitch, yaw, roll) in [-1, 1].
    pub turn: Vec3,
    pub fire: bool,
    /// Secondary trigger: guided weapons.
    pub fire2: bool,
    pub mine: bool,
    pub boost: bool,
    /// Manual flight: an axis let go of coasts, its spin dying away slowly,
    /// rather than the helm stopping it.
    pub coast: bool,
    /// Hold shields up.
    pub shield: bool,
    /// Begin an active vent.
    pub vent: bool,
    /// Where the pilot wants the guns (world direction); zero = boresight.
    /// Mounts gimbal toward it within the `world.gimbal` tweak.
    pub aim: Vec3,
}

// DECISION gimbal-8-degrees [deliberate]: Gun mounts and the mining beam swivel up to 0.14 rad (8 degrees) off the nose toward `Controls::aim` (tweak: world.gimbal). Only the player sets an aim, from the cursor in pilot mode.
//   why: the hit lands where the cursor is rather than where the lagging nose is; 8 degrees is enough for that without making turning pointless.
//   alt: gimbal NPC guns too (would change the combat balance).

pub type Cargo = BTreeMap<Commodity, u32>;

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

// DECISION brains-are-data [deliberate]: An NPC's whole mind is a plain value stored in its ship: trader, miner, patrol, pirate, escort, guard, assault flagship or raider, each with its current stage.
//   why: AI state can be inspected, saved and tested like anything else.
#[derive(Clone, Debug, PartialEq)]
pub enum Brain {
    Player,
    Trader(TradeStage),
    Miner(MineStage),
    Patrol { waypoint: Vec3, until: f64 },
    Pirate { lurk: Vec3, until: f64 },
    /// Fly in formation `slot` (leader-local) off `leader`; fight what it fights.
    Escort { leader: Id, slot: Vec3 },
    /// Hold `post` in a site's pocket; shoot intruders.
    Guard { site: Id, post: Vec3 },
    /// A battle fleet's flagship: drive at `goal` and engage everything hostile.
    Assault { goal: Vec3 },
    /// Raiders sent against one of the player's facilities.
    Raider { facility: Id },
    /// Crew wiped out by boarders: drifts dead in space until looted or finished off.
    Derelict,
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
    pub mounts: Vec<Mount>,
    /// Utility modules in the mid and low slots.
    pub modules: Vec<ModuleKind>,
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
    /// Subsystem integrity, 0..1: engines, weapons, shields, reactor.
    pub subsys: [f32; 4],
    /// A legendary: tougher, mutates once when hurt, drops a legendary weapon.
    pub legend: Option<Legend>,
    /// Fleet-battle membership: (battle, side).
    pub fleet: Option<(Id, u8)>,
    /// One of the player's wingmen.
    pub wing: bool,
    /// Aligning for, or in, warp.
    pub warp: Option<Warp>,
    /// Abilities switched on (toggles and targeted ones), with their targets.
    pub active: Vec<(Ability, Option<Target>)>,
    /// Abilities cooling down, seconds left.
    pub cooldowns: Vec<(Ability, f32)>,
    /// Top-speed factor from stasis webs on this ship (1 = free).
    pub webbed: f32,
    /// A warp disruptor holds this ship: no warp, no micro jump.
    pub pinned: bool,
}

/// Something on a ship's hotbar: a weapon group, the mining beam, or the
/// fitted module at this index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Ability {
    Guns,
    Missiles,
    Mining,
    Module(u8),
}

/// EVE-style warp: turn and build speed toward the destination, then cross
/// to it in seconds along an eased path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Warp {
    pub to: Vec3,
    pub stage: WarpStage,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WarpStage {
    Align,
    Warp { from: Vec3, t: f32, dur: f32 },
}

// DECISION subsystem-exposure [inferred]: In TACS, engines are the easiest subsystem to hit after shields, weapons are harder, and the reactor hardest, at half the base chance (tweak: world.exposure).
//   why: the reactor is the high-value shot (1.5x damage taken), so it should be the hard one.
/// Subsystems a targeting computer can single out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Assoc)]
#[func(pub fn name(self) -> &'static str)]
pub enum Subsystem {
    #[assoc(name = "ENGINES")]
    Engines,
    #[assoc(name = "WEAPONS")]
    Weapons,
    #[assoc(name = "SHIELDS")]
    Shields,
    #[assoc(name = "REACTOR")]
    Reactor,
}

impl Subsystem {
    pub const ALL: [Subsystem; 4] = [Subsystem::Engines, Subsystem::Weapons, Subsystem::Shields, Subsystem::Reactor];
    /// How hard it is to hit (multiplies the base chance).
    pub fn exposure(self) -> f32 {
        let ExposureTweaks { engines, weapons, shields, reactor } = crate::tweak::tweaks().world.exposure;
        match self {
            Subsystem::Engines => engines,
            Subsystem::Weapons => weapons,
            Subsystem::Shields => shields,
            Subsystem::Reactor => reactor,
        }
    }
}

// DECISION legendary-effect-pool [inferred]: Six legendary effects: Twinned, Vampiric, Explosive, Overcharged (+35% damage, +30% flux), Rapid (30% faster) and Lucky (tweaks: world.legend, combat.legend).
/// What makes a legendary weapon legendary.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Assoc)]
#[func(pub fn name(self) -> &'static str)]
#[func(pub fn blurb(self) -> &'static str)]
pub enum LegendFx {
    /// Every trigger pull throws a second bolt.
    #[assoc(name = "Twinned", blurb = "fires two bolts")]
    Twin,
    /// Hits patch your own hull.
    #[assoc(name = "Vampiric", blurb = "hits repair your hull")]
    Vampiric,
    /// Bolts burst for extra explosive damage.
    #[assoc(name = "Explosive", blurb = "bolts burst on impact")]
    Explosive,
    /// +35% damage, +30% flux.
    #[assoc(name = "Overcharged", blurb = "+35% damage, +30% flux")]
    Overcharged,
    /// Cycles 30% faster.
    #[assoc(name = "Rapid", blurb = "cycles 30% faster")]
    Rapid,
    /// One shot in six lands for triple damage.
    #[assoc(name = "Lucky", blurb = "1 in 6 shots deals triple")]
    Lucky,
}

impl LegendFx {
    pub const ALL: [LegendFx; 6] = [LegendFx::Twin, LegendFx::Vampiric, LegendFx::Explosive, LegendFx::Overcharged, LegendFx::Rapid, LegendFx::Lucky];
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Legend {
    pub fx: LegendFx,
    /// Already shrugged off its first brush with death.
    pub mutated: bool,
}

// DECISION weapon-tunes [inferred]: Each weapon takes one workshop tune: long barrel (+40% range), capacitor (+20% damage), coolant (-35% flux), loader (-25% cycle) or gyro (no spread, +10% damage), each built from salvaged components (tweak: world.tune).
//   why: one tune per gun keeps choices meaningful and stats readable.
/// Workshop modifications, one per weapon.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Assoc)]
#[func(pub fn name(self) -> &'static str)]
#[func(pub fn blurb(self) -> &'static str)]
/// Components to build it.
#[func(pub fn recipe(self) -> &'static [(Scrap, u32)])]
pub enum Tune {
    /// +40% range.
    #[assoc(name = "Long Barrel", blurb = "+40% range", recipe = &[(Scrap::Steel, 6), (Scrap::Optics, 2)])]
    LongBarrel,
    /// +20% damage.
    #[assoc(name = "Capacitor Coils", blurb = "+20% damage", recipe = &[(Scrap::Circuits, 4), (Scrap::Plasma, 3)])]
    Capacitor,
    /// -35% flux per shot.
    #[assoc(name = "Coolant Jacket", blurb = "-35% flux per shot", recipe = &[(Scrap::Steel, 3), (Scrap::Polymer, 4)])]
    Coolant,
    /// -25% cycle time.
    #[assoc(name = "Rapid Loader", blurb = "-25% cycle time", recipe = &[(Scrap::Steel, 4), (Scrap::Circuits, 3)])]
    Loader,
    /// Near-zero spread, +10% damage.
    #[assoc(name = "Gyro Mount", blurb = "no spread, +10% dmg", recipe = &[(Scrap::Optics, 3), (Scrap::Circuits, 2), (Scrap::Exotics, 1)])]
    Gyro,
}

impl Tune {
    pub const ALL: [Tune; 5] = [Tune::LongBarrel, Tune::Capacitor, Tune::Coolant, Tune::Loader, Tune::Gyro];
}

// DECISION components-weightless [inferred]: Salvaged components are kept in the workshop's lockers and weigh nothing; they never compete with cargo for hold space.
//   why: salvage shouldn't punish traders, and component counts are small.
/// Salvaged components: what wrecks, caches and junk break down into.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Scrap {
    Steel,
    Circuits,
    Optics,
    Plasma,
    Polymer,
    Exotics,
}

impl Scrap {
    pub const ALL: [Scrap; 6] = [Scrap::Steel, Scrap::Circuits, Scrap::Optics, Scrap::Plasma, Scrap::Polymer, Scrap::Exotics];
    pub fn name(self) -> &'static str {
        match self {
            Scrap::Steel => "Steel",
            Scrap::Circuits => "Circuits",
            Scrap::Optics => "Optics",
            Scrap::Plasma => "Plasma",
            Scrap::Polymer => "Polymer",
            Scrap::Exotics => "Exotics",
        }
    }
}

pub type Parts = BTreeMap<Scrap, u32>;

/// An item in the player's stash.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Loot {
    Weapon { kind: WeaponKind, legend: Option<LegendFx>, tune: Option<Tune> },
}

impl Loot {
    pub fn name(&self) -> String {
        match self {
            Loot::Weapon { kind, legend, tune } => {
                let mut n = kind.stats().name.to_string();
                if let Some(l) = legend {
                    n = format!("{} {}", l.name(), n);
                }
                if tune.is_some() {
                    n.push('+');
                }
                n
            }
        }
    }
}

/// A weapon in a mount, with its own reload clock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mount {
    pub kind: WeaponKind,
    pub cooldown: f32,
    pub legend: Option<LegendFx>,
    pub tune: Option<Tune>,
}

impl Mount {
    pub fn new(kind: WeaponKind) -> Mount {
        Mount { kind, cooldown: 0.0, legend: None, tune: None }
    }
    /// The weapon's numbers with its workshop tune and legendary effect.
    pub fn stats(&self) -> WeaponStats {
        let mut s = self.kind.stats();
        // Most mounts are stock: only read the table when something bends the numbers.
        if self.tune.is_some() || self.legend.is_some() {
            let t = crate::tweak::tweaks();
            let (tune, legend) = (&t.world.tune, &t.world.legend);
            match self.tune {
                Some(Tune::LongBarrel) => s.ttl *= tune.long_barrel_range,
                Some(Tune::Capacitor) => s.damage *= tune.capacitor_damage,
                Some(Tune::Coolant) => s.flux *= tune.coolant_flux,
                Some(Tune::Loader) => s.cooldown *= tune.loader_cooldown,
                Some(Tune::Gyro) => {
                    s.spread *= tune.gyro_spread;
                    s.damage *= tune.gyro_damage;
                }
                None => {}
            }
            match self.legend {
                Some(LegendFx::Overcharged) => {
                    s.damage *= legend.overcharged_damage;
                    s.flux *= legend.overcharged_flux;
                }
                Some(LegendFx::Rapid) => s.cooldown *= legend.rapid_cooldown,
                _ => {}
            }
        }
        s
    }
    pub fn loot(&self) -> Loot {
        Loot::Weapon { kind: self.kind, legend: self.legend, tune: self.tune }
    }
}

pub fn mounts(kinds: impl IntoIterator<Item = WeaponKind>) -> Vec<Mount> {
    kinds.into_iter().map(Mount::new).collect()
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
        self.shield_up && self.overload <= 0.0 && !self.venting && !self.broken(Subsystem::Shields)
    }
    pub fn broken(&self, s: Subsystem) -> bool {
        self.subsys[s as usize] <= 0.0
    }
    pub fn in_warp(&self) -> bool {
        matches!(self.warp, Some(Warp { stage: WarpStage::Warp { .. }, .. }))
    }
    pub fn is_derelict(&self) -> bool {
        matches!(self.brain, Brain::Derelict)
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
    pub stock: BTreeMap<Commodity, f32>,
}

// DECISION interaction-ranges [default]: You can dock within 420 m of a station and jump within 260 m of a gate (tweaks: world.dock_range, world.gate_range).
// DECISION warp-min [deliberate]: Warps must cover at least 2.5 km; shorter hops are flown (tweak: world.warp_min).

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

impl Asteroid {
    /// How it's turned at `time`: it tumbles slowly about its axis.
    pub fn rot(&self, time: f64) -> Quat {
        Quat::from_axis_angle(self.axis, time as f32 * self.spin + self.id as f32)
    }
}

/// Where rubble cluster `k` of field `fi` sits and how it's turned at `time`
/// (its rocks are `content::structures::debris_layout(k % 4)`). A field has
/// `world.rubble.per_field` clusters.
pub fn rubble(f: &AsteroidField, fi: usize, k: usize, time: f64) -> (Vec3, Quat) {
    let RubbleTweaks { flatten, spread, spin, yaw, .. } = crate::tweak::tweaks().world.rubble;
    let h = |axis: i64| crate::rng::hash01(0xdeb, fi as i64, k as i64, axis) * 2.0 - 1.0;
    let off = Vec3::new(h(0), h(1) * flatten, h(2));
    let pos = f.center + off.normalize_or_zero() * f.radius * spread * h(3).abs().sqrt();
    (pos, Quat::from_rotation_y(time as f32 * spin * h(4) + h(5) * yaw))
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
    /// 0..1; a wrecked facility produces nothing until repaired.
    pub health: f32,
    // DECISION facility-defence [inferred]: A facility can be fortified with up to three point-defence turrets.
    /// Point-defence turrets built (0..=3).
    pub defense: u8,
}

// ---- exploration ---------------------------------------------------------------

// DECISION site-kinds [deliberate]: Four kinds of site: pirate hideouts and battle wreckage are anomalies anyone can see; pirate bases and ancient ruins are signatures that must be scanned down. Bases have three deadspace pockets, ruins one.
//   why: an EVE-style exploration loop: see some content for free, earn the rest by scanning.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Assoc)]
#[func(pub fn name(self) -> &'static str)]
/// Anomalies show up on the overview; signatures must be scanned.
#[func(pub fn hidden(self) -> bool)]
/// Pockets behind acceleration gates (0 = it all happens in open space).
#[func(pub fn rooms(self) -> u8)]
pub enum SiteKind {
    /// A pirate hideout in plain sight (a combat anomaly).
    #[assoc(name = "Pirate Hideout", hidden = false, rooms = 0)]
    Hideout,
    /// A fortified pirate base behind acceleration gates (a signature).
    #[assoc(name = "Pirate Base", hidden = true, rooms = 3)]
    Base,
    /// Drifting ruins with relic and data caches (a signature).
    #[assoc(name = "Ancient Ruins", hidden = true, rooms = 1)]
    Ruins,
    /// The wreckage of a battle, ripe for salvage (an anomaly).
    #[assoc(name = "Battle Wreckage", hidden = false, rooms = 0)]
    Wrecks,
}

/// A place worth finding: an anomaly or a cosmic signature, and the
/// deadspace pockets behind its acceleration gates.
#[derive(Clone, Debug)]
pub struct Site {
    pub id: Id,
    pub system: SysId,
    pub kind: SiteKind,
    pub name: Rc<str>,
    /// Where it lies in normal space (the entrance gate, for gated sites).
    pub pos: Vec3,
    /// Whose it is: the pirates who hold it.
    pub faction: FactionId,
    pub level: u8,
    /// How faint its signal is (0 = an anomaly, visible to all).
    pub sig: f32,
    /// The player's scan progress, 0..1.
    pub scan: f32,
    /// Where its pockets start, far out in deadspace.
    pub pocket: Vec3,
    /// Pockets (or, for open sites, the one area) already populated.
    pub spawned: u8,
    /// Pockets cleared of guards.
    pub cleared: u8,
    pub expires: f64,
}

// DECISION deadspace-pockets [inferred]: A site's pockets lie far out in deadspace, 30 km apart (tweak: world.pocket_gap), each reached by an acceleration gate from the last.
//   why: pockets are separate arenas without needing separate systems.

impl Site {
    pub fn found(&self) -> bool {
        self.scan >= 1.0
    }
    pub fn room_centre(&self, k: u8) -> Vec3 {
        self.pocket + Vec3::Z * k as f32 * crate::tweak::tweaks().world.pocket_gap
    }
    /// The acceleration gate out of pocket `k` (the last one leads home).
    pub fn exit_gate(&self, k: u8) -> Vec3 {
        self.room_centre(k) + Vec3::new(0.0, 0.0, -crate::tweak::tweaks().world.exit_gate_dist)
    }
    /// Which pocket `p` is in, if any.
    pub fn room_at(&self, p: Vec3) -> Option<u8> {
        let room_radius = crate::tweak::tweaks().world.room_radius;
        (0..self.kind.rooms()).find(|&k| self.room_centre(k).distance(p) < room_radius)
    }
}

// DECISION cache-kinds [inferred]: Four kinds of container: relic caches (slow, yield exotics and legendaries), data cores (credits and circuits), pirate strongboxes, and derelict hulks to cut apart. Cracking wears down security, and if integrity hits zero the contents are lost.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CacheKind {
    /// Relic: ancient hardware; cracked slowly, yields exotics and legendaries.
    Relic,
    /// Data: encrypted cores; yields credits and circuits.
    Data,
    /// A pirate commander's strongbox.
    Strongbox,
    /// A hulk to cut apart for components.
    Hulk,
}

impl CacheKind {
    pub fn name(self) -> &'static str {
        match self {
            CacheKind::Relic => "Relic Cache",
            CacheKind::Data => "Data Core",
            CacheKind::Strongbox => "Strongbox",
            CacheKind::Hulk => "Derelict Hulk",
        }
    }
}

/// A container to crack open (hold [F] in range).
#[derive(Clone, Debug)]
pub struct Cache {
    pub id: Id,
    pub system: SysId,
    pub site: Option<Id>,
    pub kind: CacheKind,
    pub pos: Vec3,
    pub level: u8,
    /// 0..1 cracked.
    pub progress: f32,
    /// Security left; spikes wear it down and at 0 the contents are lost.
    pub integrity: f32,
}

/// Two fleets meeting in anger.
#[derive(Clone, Debug)]
pub struct Battle {
    pub id: Id,
    pub system: SysId,
    pub pos: Vec3,
    pub sides: [FactionId; 2],
    pub ends: f64,
    /// Ships lost per side.
    pub losses: [u32; 2],
    /// Enemy ships the player has destroyed, per side.
    pub player_kills: [u32; 2],
}

/// A companion who flies alongside you, with opinions about how you live.
#[derive(Clone, Debug)]
pub struct Wingman {
    pub name: Rc<str>,
    pub persona: Persona,
    pub design: DesignKey,
    /// The ship they fly, when they're out.
    pub ship: Option<Id>,
    /// -100..100: how they feel about you. At 100 their perk wakes.
    pub affinity: f32,
    /// Knocked out of the fight: back on duty after this time.
    pub down_until: f64,
    pub wage: i64,
}

// DECISION wingman-personas [deliberate]: Wingmen have one of three personas with opinions about how you play: the Mercenary likes bounties and pay, the Idealist likes standing by allies and hunting pirates, the Scavenger likes salvage and caches. At full affinity their perk wakes.
//   why: borrowed from Fallout 4's companions: they react to your choices, which makes play style matter.
/// What a wingman cares about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Persona {
    /// Likes bounties and pay; hates charity.
    Mercenary,
    /// Likes standing by allies and hunting pirates; hates bullying traders.
    Idealist,
    /// Likes salvage and cracked caches; hates waste.
    Scavenger,
}

impl Persona {
    pub fn name(self) -> &'static str {
        match self {
            Persona::Mercenary => "Mercenary",
            Persona::Idealist => "Idealist",
            Persona::Scavenger => "Scavenger",
        }
    }
    pub fn perk(self) -> &'static str {
        match self {
            Persona::Mercenary => "Bounty Hunter: +25% bounties",
            Persona::Idealist => "Shield Brother: +15% damage vs pirates",
            Persona::Scavenger => "Scrapper: +50% components",
        }
    }
}

// DECISION wingman-orders [inferred]: Wingmen take just two orders: form up (and fight back when you do) or engage your target.
/// Wingman orders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Orders {
    /// Stay in formation; fight back when the player does.
    FormUp,
    /// Engage the player's target.
    Engage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectileKind {
    Bolt,
    Missile,
    BoardingPod,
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
    pub kind: ProjectileKind,
    /// Guided munitions chase this ship.
    pub seek: Option<Id>,
    /// Legendary effect riding on the bolt.
    pub fx: Option<LegendFx>,
}

/// How deep an invading boarding party has fought into a ship.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Assoc)]
#[func(pub fn name(self) -> &'static str)]
#[func(pub fn next(self) -> Option<DeckZone>)]
pub enum DeckZone {
    #[assoc(name = "Airlock", next = DeckZone::Corridors)]
    Airlock,
    #[assoc(name = "Corridors", next = DeckZone::Engineering)]
    Corridors,
    #[assoc(name = "Engineering", next = DeckZone::Bridge)]
    Engineering,
    #[assoc(name = "Bridge")]
    Bridge,
}

/// An ongoing internal battle inside a boarded ship.
#[derive(Clone, Debug)]
pub struct Boarding {
    /// The ship that launched the invading droids.
    pub attacker: Id,
    pub attacker_faction: FactionId,
    /// Invading combat droids still fighting.
    pub bots: u16,
    /// Defending crew still standing (abstracted for NPCs, tied to crew + watch for the player).
    pub defenders: u16,
    /// Automated internal security turrets / bulkhead defences still online.
    pub turrets: u16,
    /// Current deck being contested.
    pub zone: DeckZone,
    /// Seconds until the next skirmish beat resolves.
    pub timer: f32,
    /// Skirmish beats elapsed in this zone (drives push-forward pacing).
    pub progress: u8,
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
    /// Components and stash items, scooped along with the cargo.
    pub scrap: Parts,
    pub items: Vec<Loot>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FxKind {
    Explosion,
    Spark,
    Flash,
    Smoke,
    /// An expanding ring of light: a blast's shock front.
    Shock,
    /// A burning fragment flung out of a blast, cooling as it flies.
    Ember,
    /// A tumbling piece of hull (one of the scrap models).
    Chunk(u8),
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
    /// Tumble, as a rotation vector per second (hull chunks).
    pub spin: Vec3,
}

/// A beam laser that fired in the last moment: drawn from its mount out
/// along the ship's frame, so it swings with the ship.
#[derive(Clone, Copy, Debug)]
pub struct Laser {
    pub system: SysId,
    pub owner: Id,
    pub mount: u8,
    /// Direction in the ship's own frame.
    pub dir: Vec3,
    pub len: f32,
    /// Whether it ends on something (a hot spot where it cuts).
    pub hit: bool,
    pub ttl: f32,
    pub color: Vec3,
}

/// A ship's burning hulk in the moment between its death and its blast.
#[derive(Clone, Copy, Debug)]
pub struct Husk {
    pub system: SysId,
    pub design: DesignKey,
    pub pos: Vec3,
    pub vel: Vec3,
    pub rot: Quat,
    /// World-space tumble, radians per second about each axis.
    pub spin: Vec3,
    pub age: f32,
    pub ttl: f32,
    pub radius: f32,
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

impl PlanetKind {
    pub fn name(self) -> &'static str {
        match self {
            PlanetKind::Terran => "terran",
            PlanetKind::Ocean => "ocean world",
            PlanetKind::Desert => "desert",
            PlanetKind::Ice => "ice world",
            PlanetKind::Lava => "lava world",
            PlanetKind::Gas => "gas giant",
            PlanetKind::Barren => "barren",
            PlanetKind::Toxic => "toxic",
            PlanetKind::IceGiant => "ice giant",
        }
    }

    /// A representative colour for maps.
    pub fn tint(self) -> Vec3 {
        match self {
            PlanetKind::Terran => Vec3::new(0.35, 0.6, 0.45),
            PlanetKind::Ocean => Vec3::new(0.25, 0.45, 0.85),
            PlanetKind::Desert => Vec3::new(0.85, 0.65, 0.4),
            PlanetKind::Ice => Vec3::new(0.8, 0.88, 0.95),
            PlanetKind::Lava => Vec3::new(0.9, 0.35, 0.15),
            PlanetKind::Gas => Vec3::new(0.85, 0.7, 0.5),
            PlanetKind::Barren => Vec3::new(0.6, 0.58, 0.55),
            PlanetKind::Toxic => Vec3::new(0.75, 0.75, 0.35),
            PlanetKind::IceGiant => Vec3::new(0.45, 0.7, 0.9),
        }
    }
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
    // DECISION planets-on-rails [deliberate]: Planets orbit slowly on fixed rails; their position is a pure function of time.
    //   why: the sky moves, at no simulation cost.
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

impl StarSystem {
    /// Where the system sits in the 3D galaxy map: its chart position on the
    /// galactic plane, lifted a little above or below it.
    pub fn map3(&self) -> Vec3 {
        let h = ((self.map.x * 12.9898 + self.map.y * 78.233).sin() * 43758.547).fract();
        Vec3::new(self.map.x - 50.0, h * crate::tweak::tweaks().world.map_lift, self.map.y - 30.0)
    }

    /// Radius that holds every orbit, gate and station.
    pub fn extent(&self) -> f32 {
        self.planets.iter().map(|p| p.orbit + p.radius).fold(self.star.radius + crate::tweak::tweaks().world.extent_margin, f32::max)
    }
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

    // DECISION nearest-den-raids [inferred]: The pirates who prey on a system are whichever faction owns the nearest den system on the map.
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

    // DECISION shortest-hop-routes [default]: Routes take the fewest jumps, ignoring danger, faction ownership and distance within systems.
    //   alt: let the player prefer safe routes.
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

// DECISION mission-kinds [inferred]: Three kinds of contract: deliver sealed cargo, procure goods yourself, or kill a marked ship.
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
    /// Salvaged components (weightless, kept in the workshop's lockers).
    pub scrap: Parts,
    /// Weapons waiting in storage.
    pub stash: Vec<Loot>,
    /// Targeting-computer action points (0..100).
    pub ap: f32,
    pub wingmen: Vec<Wingman>,
    pub orders: Orders,
    /// The cache being cracked.
    pub cracking: Option<Id>,
    pub ship: Id,
    pub credits: i64,
    pub crew: Vec<CrewMember>,
    pub missions: Vec<Mission>,
    pub rep: BTreeMap<FactionId, f32>,
    pub kills: u32,
    /// Offers already taken: (station, day, slot). Keeps boards honest.
    pub taken: BTreeSet<(Id, u32, u8)>,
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
    /// Does a wingman with this persona ride along, and love you?
    pub fn perk(&self, p: Persona) -> bool {
        self.wingmen.iter().any(|w| w.persona == p && w.affinity >= 100.0)
    }
    pub fn scrap_of(&self, s: Scrap) -> u32 {
        self.scrap.get(&s).copied().unwrap_or(0)
    }
}

// DECISION ui-in-world [deliberate]: UI state (mode, target, camera, log, toggles) is part of the `World` value too.
//   why: the whole frame is one value, so UI flows are tested the same way as gameplay.
// ---- view state (UI is part of the world, too) ------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Market,
    Shipyard,
    Outfit,
    Missions,
    Crew,
    Industry,
    Workshop,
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
    Site(Id),
    Cache(Id),
    /// A planet: system and index.
    Planet(SysId, u8),
    /// An asteroid field (index into `Galaxy::fields`).
    Field(u16),
}

/// Which map the 3D map screen shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapScope {
    System,
    Galaxy,
}

/// What's picked on the map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MapSel {
    Object(Target),
    Star(SysId),
    System(SysId),
}

/// What a radial menu is about.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Subject {
    /// Something in flight.
    Target(Target),
    /// Empty space, this way (world direction).
    Space(Vec3),
    /// Something on the map.
    Map(MapSel),
}

/// A radial (ring) context menu, opened by holding the left button on
/// something. `expanded` is the inner item whose outer ring is showing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Radial {
    pub at: Vec2,
    pub subject: Subject,
    /// Seconds since it opened (real time, for the unfolding).
    pub age: f32,
    pub expanded: Option<u8>,
}

/// Autopilot station-keeping on the target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Keep {
    /// Circle it at this range.
    Orbit(f32),
    /// Hold this range from it.
    Range(f32),
}

/// An orbit camera around `focus`: yaw and pitch in radians, distance in
/// the map's own units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapCam {
    pub yaw: f32,
    pub pitch: f32,
    pub dist: f32,
    pub focus: Vec3,
    /// Roll about the view axis (nonzero only while easing to or from the
    /// flight camera).
    pub roll: f32,
}

impl MapCam {
    pub fn lerp(self, to: MapCam, k: f32) -> MapCam {
        MapCam {
            yaw: self.yaw + (to.yaw - self.yaw) * k,
            pitch: self.pitch + (to.pitch - self.pitch) * k,
            dist: self.dist * (to.dist / self.dist).powf(k),
            focus: self.focus.lerp(to.focus, k),
            roll: self.roll + (to.roll - self.roll) * k,
        }
    }
    pub fn eye(&self) -> Vec3 {
        self.focus + Quat::from_rotation_y(self.yaw) * Quat::from_rotation_x(-self.pitch) * Vec3::Z * self.dist
    }
    pub fn rot(&self) -> Quat {
        Quat::from_rotation_y(self.yaw) * Quat::from_rotation_x(-self.pitch) * Quat::from_rotation_z(self.roll)
    }
    /// The map camera seeing exactly what the flight camera `c` sees,
    /// orbiting the point `dist` ahead of it (yaw kept within a half turn
    /// of `near_yaw`, so easing between them never spins the long way).
    pub fn seeing(c: &Camera, dist: f32, near_yaw: f32) -> MapCam {
        let wrap = |a: f32| (a + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
        let f = c.rot * Vec3::NEG_Z;
        let d = -f;
        let pitch = d.y.clamp(-1.0, 1.0).asin();
        let yaw = near_yaw + wrap(d.x.atan2(d.z) - near_yaw);
        let base = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(-pitch);
        let x = (base.inverse() * c.rot) * Vec3::X;
        MapCam { yaw, pitch, dist, focus: c.pos + f * dist, roll: x.y.atan2(x.x) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapView {
    pub scope: MapScope,
    /// The system the system map shows.
    pub sys: SysId,
    /// Where the camera is headed, and where it is (eased each frame).
    pub cam: MapCam,
    pub shown: MapCam,
    pub sel: Option<MapSel>,
    /// The camera stays centred on the selection as it moves.
    pub follow: bool,
    /// Just closed: the flight camera is blending in from this map view
    /// (where it was, and how far through the blend, 0 to 1).
    pub closing: Option<(MapCam, f32)>,
}

impl MapView {
    pub fn new(sys: SysId) -> MapView {
        let MapCamTweaks { yaw, pitch, dist } = crate::tweak::tweaks().world.map_cam;
        let cam = MapCam { yaw, pitch, dist, focus: Vec3::ZERO, roll: 0.0 };
        MapView { scope: MapScope::System, sys, cam, shown: cam, sel: None, follow: false, closing: None }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Camera {
    pub pos: Vec3,
    pub rot: Quat,
    /// Free-look offset (yaw, pitch) under direct control, from the mouse.
    pub orbit: Vec2,
    /// Command mode: the direction the camera looks along, in the ship's
    /// own frame (its up is the ship's up).
    pub look: Vec3,
    /// The camera's turn in the ship's own frame, eased toward where you're
    /// looking, so the ship's own turning carries it along with no lag.
    pub rel: Quat,
}

// DECISION ship-up-camera [deliberate]: Looking round in command mode, the camera is fixed to the ship: its look direction is kept in the ship's own frame and its up is the ship's, so it turns and rolls with the ship. Dragging sideways turns round the ship's up, dragging up and down tilts toward it.
//   why: the player asked for the ship's orientation to define up, then for the camera to stay put relative to the ship when rolling with Q/E (a world-fixed look with the ship's up swung about strangely as the ship rolled).
//   alt: a look fixed in world space with the ship's up (the previous scheme); world up, as in EVE.
/// A camera rotation looking along `look` with its up as near `up` as it
/// can be (falling back to `prev` when the two line up).
pub fn look_rot(look: Vec3, up: Vec3, prev: Quat) -> Quat {
    let f = look.normalize_or(Vec3::NEG_Z);
    let right = f.cross(up).try_normalize().unwrap_or_else(|| prev * Vec3::X);
    let right = (right - f * right.dot(f)).normalize_or(Vec3::X);
    let up = right.cross(f);
    Quat::from_mat3(&glam::Mat3::from_cols(right, up, -f)).normalize()
}

/// Turn a command-camera look direction by a mouse drag `d` (pixels): yaw
/// round `up`, pitch toward or away from it, never quite over the pole.
pub fn drag_look(look: Vec3, up: Vec3, prev: Quat, d: Vec2) -> Vec3 {
    let f = look.normalize_or(Vec3::NEG_Z);
    let k = crate::tweak::tweaks().world.look_drag;
    let yawed = Quat::from_axis_angle(up, -d.x * k) * f;
    let right = yawed.cross(up).try_normalize().unwrap_or_else(|| prev * Vec3::X);
    let pitched = Quat::from_axis_angle(right, -d.y * k) * yawed;
    if pitched.dot(up).abs() < 0.995 { pitched } else { yawed }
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
    pub notes: Vec<Note>,
    pub help: bool,
    pub mouse_steer: bool,
    /// Direct control just began: the ship is turning to where the camera
    /// looks, and the camera holds still until it gets there.
    pub catchup: bool,
    /// The speed the helm holds with the throttle keys up, as a share of
    /// top speed; `None` until it's next set (from the speed you have).
    pub set_speed: Option<f32>,
    pub zoom: f32,
    /// Model viewer: index into `content::gallery`.
    pub showroom: Option<usize>,
    /// Holding the scanner on.
    pub scanning: bool,
    /// The targeting computer (time slows while it's up).
    pub tacs: Option<Tacs>,
    /// The 3D system / galaxy map.
    pub map: MapView,
    /// Command mode: autopilot flies this way (world direction).
    pub heading: Option<Vec3>,
    /// Autopilot fights (or mines) the target instead of parking by it.
    pub engage: bool,
    /// Steps up or down from the screen-derived UI scale.
    pub ui_scale: i8,
    /// All stop: retros on until the ship is at rest (cleared by any helm input).
    pub halt: bool,
    /// Autopilot orbits or keeps range on the target instead of parking.
    pub keep: Option<Keep>,
    /// Autopilot docks on arriving at the target station.
    pub dock_on_arrival: bool,
    /// The open radial menu.
    pub radial: Option<Radial>,
    /// The overview's filter tab.
    pub overview: u8,
    /// The tweak panel, when open.
    pub tweaks: Option<crate::ui::tweaks::TweakPanel>,
}

/// TACS: Targeting Assist and Combat System. Queue shots at a target's
/// subsystems while time crawls, then let the computer fire them.
#[derive(Clone, Debug, PartialEq)]
pub struct Tacs {
    pub target: Id,
    pub queue: Vec<Subsystem>,
}

// DECISION tacs-cost [inferred]: TACS slows the sim to 6% speed, and each queued shot costs 25 of 100 action points, so a full bar buys four shots (tweaks: tacs.time_scale, tacs.cost).
//   why: VATS-like: a powerful burst you can't use constantly.

// ---- the world ---------------------------------------------------------------------

#[derive(Clone)]
pub struct World {
    pub time: f64,
    pub rng: Rng,
    pub next_id: Id,
    pub galaxy: Rc<Galaxy>,
    pub ships: BTreeMap<Id, Ship>,
    pub stations: BTreeMap<Id, Station>,
    pub gates: BTreeMap<Id, Gate>,
    pub asteroids: BTreeMap<Id, Asteroid>,
    pub creatures: BTreeMap<Id, Creature>,
    pub facilities: BTreeMap<Id, Facility>,
    pub projectiles: Vec<Projectile>,
    pub pods: BTreeMap<Id, Pod>,
    pub sites: BTreeMap<Id, Site>,
    pub caches: BTreeMap<Id, Cache>,
    pub battles: BTreeMap<Id, Battle>,
    /// Active internal boarding battles, keyed by the target ship's Id.
    pub boardings: BTreeMap<Id, Boarding>,
    pub fx: Vec<Fx>,
    pub husks: Vec<Husk>,
    pub lasers: Vec<Laser>,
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
    pub sites: f32,
    pub battle: f32,
    pub raid: f32,
}

// DECISION game-time [default]: The economy ticks every 3 s, and a game day is 5 real minutes (tweaks: world.econ_tick, world.day_length).
/// Length of a game day, seconds.
pub fn day_length() -> f64 {
    crate::tweak::tweaks().world.day_length as f64
}

impl World {
    /// Which generation of ship designs the bureaus are on.
    pub fn generation(&self) -> u32 {
        self.day() / crate::tweak::tweaks().design.generation_days
    }

    pub fn day(&self) -> u32 {
        (self.time / day_length()) as u32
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
    pub fn note(mut self, text: impl Into<Rc<str>>, color: Vec3) -> World {
        self.view.notes.push(Note { t: self.time, text: text.into(), color });
        // DECISION log-length [default]: The message log keeps the last 40 notes (tweak: world.log_length).
        let keep = crate::tweak::tweaks().world.log_length;
        while self.view.notes.len() > keep {
            self.view.notes.remove(0);
        }
        self
    }

    pub fn player_in_flight(&self) -> bool {
        matches!(self.view.mode, Mode::Flight | Mode::Map)
    }

    pub fn with_player(self, f: impl FnOnce(Player) -> Player) -> World {
        let player = f(self.player);
        World { player, ..self }
    }

    pub fn with_view(self, f: impl FnOnce(View) -> View) -> World {
        let view = f(self.view);
        World { view, ..self }
    }

    pub fn with_ship(self, id: Id, f: impl FnOnce(Ship) -> Ship) -> World {
        let ships = crate::fp::update(self.ships, &id, f);
        World { ships, ..self }
    }

    pub fn with_station(self, id: Id, f: impl FnOnce(Station) -> Station) -> World {
        let stations = crate::fp::update(self.stations, &id, f);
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
            Target::Site(id) => self.sites.get(&id).map(|s| self.site_waypoint(s)),
            Target::Cache(id) => self.caches.get(&id).map(|c| c.pos),
            Target::Planet(sys, i) => self.planet(sys, i).map(|p| p.pos(self.time)),
            Target::Field(f) => self.galaxy.fields.get(f as usize).map(|f| f.center),
        }
    }

    /// Where to fly for a site: the gate out of the pocket you're in, else
    /// the entrance.
    pub fn site_waypoint(&self, s: &Site) -> Vec3 {
        let room = self.player_ship().filter(|p| p.system == s.system).and_then(|p| s.room_at(p.body.pos));
        match room {
            Some(k) => s.exit_gate(k),
            None => s.pos,
        }
    }

    pub fn target_name(&self, t: Target) -> String {
        match t {
            Target::Ship(id) => self.ships.get(&id).map_or("?".into(), |s| format!("{}{} ({})", if s.legend.is_some() { "* " } else { "" }, s.name, s.spec().class)),
            Target::Station(id) => self.stations.get(&id).map_or("?".into(), |s| format!("{} {}", s.name, s.kind.name())),
            Target::Gate(id) => self.gates.get(&id).map_or("?".into(), |g| format!("Gate to {}", self.sys(g.to).name)),
            Target::Asteroid(id) => self.asteroids.get(&id).map_or("?".into(), |a| format!("Asteroid ({} {:.0})", a.ore.name(), a.amount)),
            Target::Creature(id) => self.creatures.get(&id).map_or("?".into(), |c| match c.kind {
                CreatureKind::LumenRay => "Lumen Ray".into(),
                CreatureKind::VoidEel => "Void Eel".into(),
            }),
            Target::Facility(id) => self.facilities.get(&id).map_or("?".into(), |f| format!("Your {}", f.kind.name())),
            Target::Pod(id) => self.pods.get(&id).map_or("?".into(), |p| if p.items.is_empty() { format!("Cargo pod ({})", cargo_total(&p.cargo)) } else { "Loot".into() }),
            Target::Site(id) => self.sites.get(&id).map_or("?".into(), |s| format!("{} (L{})", s.name, s.level)),
            Target::Cache(id) => self.caches.get(&id).map_or("?".into(), |c| c.kind.name().into()),
            Target::Planet(sys, i) => self.planet(sys, i).map_or("?".into(), |p| format!("{} ({})", p.name, p.kind.name())),
            Target::Field(f) => self.galaxy.fields.get(f as usize).map_or("?".into(), |fd| {
                let ores: Vec<&str> = fd.ores.iter().take(2).map(|(c, _)| c.name()).collect();
                format!("Asteroid field {} ({})", (b'A' + (self.sys(fd.system).fields.iter().position(|&x| x == f as usize).unwrap_or(0) as u8)) as char, ores.join(", "))
            }),
        }
    }

    /// Rough size of a target (its bulk, for keeping range off its surface).
    pub fn target_radius(&self, t: Target) -> f32 {
        let tw = crate::tweak::tweaks();
        match t {
            Target::Ship(id) => self.ships.get(&id).map_or(10.0, |s| s.stats().radius),
            Target::Station(_) => tw.world.station_radius,
            Target::Gate(_) => tw.world.gate_radius,
            Target::Asteroid(id) => self.asteroids.get(&id).map_or(20.0, |a| a.radius),
            Target::Planet(sys, i) => self.planet(sys, i).map_or(1_000.0, |p| p.radius),
            Target::Facility(_) => tw.world.facility_radius,
            Target::Field(f) => self.galaxy.fields.get(f as usize).map_or(800.0, |f| f.radius),
            _ => 10.0,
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
            Target::Site(id) => self.sites.get(&id).map(|s| s.system),
            Target::Cache(id) => self.caches.get(&id).map(|c| c.system),
            Target::Planet(sys, i) => self.planet(sys, i).map(|_| sys),
            Target::Field(f) => self.galaxy.fields.get(f as usize).map(|f| f.system),
        }
    }

    pub fn planet(&self, sys: SysId, i: u8) -> Option<&Planet> {
        self.galaxy.systems.get(sys.0 as usize)?.planets.get(i as usize)
    }

    /// The gate in `from` that leads to `to`.
    pub fn gate_between(&self, from: SysId, to: SysId) -> Option<&Gate> {
        self.gates.values().find(|g| g.system == from && g.to == to)
    }
}
