//! Ship designs, generated like everything else.
//!
//! A design is named by a small key — `(faction, role, tier, seed)` — and is a
//! pure function of it. The faction's *design language* picks a hull **form**
//! and a handful of **motifs**; role and tier set the size and the baseline;
//! form and motifs then bend the numbers (an armoured hull is tough and slow,
//! a trussed one roomy and fragile, a winged one turns). The same motifs drive
//! the model in `content::hullgen`, so what a ship looks like is what it does.
//!
//! Fitting follows EVE: a hull has **powergrid** (MW), **CPU** (tf), internal
//! **volume** (m³) and high / mid / low **slots**. Weapons go in highs, utility
//! modules in mids and lows; each draws power and CPU and takes up volume,
//! and the volume comes out of the cargo hold. Repeated modules suffer
//! stacking penalties.

use super::data::{Stock, WeaponKind};
use super::faction::{Ethos, Faction, FactionId};
use crate::rng::{mix64, Gen};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

// DECISION roles-and-tiers [inferred]: Six hull roles (courier, fighter, gunship, hauler, miner, capital), each in three tiers (light, standard, heavy) with their own class names.
//   why: covers the jobs the game has (travel, fight, trade, mine) with a size ladder to climb.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Role {
    Courier,
    Fighter,
    Gunship,
    Hauler,
    Miner,
    Capital,
}

impl Role {
    pub const ALL: [Role; 6] = [Role::Courier, Role::Fighter, Role::Gunship, Role::Hauler, Role::Miner, Role::Capital];
    pub fn name(self) -> &'static str {
        match self {
            Role::Courier => "Courier",
            Role::Fighter => "Fighter",
            Role::Gunship => "Gunship",
            Role::Hauler => "Hauler",
            Role::Miner => "Miner",
            Role::Capital => "Capital",
        }
    }
    /// Hull class name by tier.
    pub fn class(self, tier: u8) -> &'static str {
        let t = tier.min(2) as usize;
        match self {
            Role::Courier => ["Shuttle", "Courier", "Runner"][t],
            Role::Fighter => ["Interceptor", "Fighter", "Strike Fighter"][t],
            Role::Gunship => ["Frigate", "Destroyer", "Cruiser"][t],
            Role::Hauler => ["Freighter", "Hauler", "Bulk Freighter"][t],
            Role::Miner => ["Mining Skiff", "Prospector", "Excavator"][t],
            Role::Capital => ["Corvette", "Battlecruiser", "Dreadnought"][t],
        }
    }
}

// DECISION form-and-motifs-describe [deliberate]: A design's form (one of eight) and its one to three motifs (of seventeen) are read off its genome, not chosen. They describe the shape on the spec sheet and bend its stats, so what a ship looks like is what it does.
//   why: no mismatch between looks and numbers, and stats stay as varied as shapes.
/// The overall shape of the main hull.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Form {
    /// Lofted sections along a keel: the classic.
    Spine,
    /// Two parallel hulls on a bridging wing.
    Twin,
    /// A core threaded through a ring.
    Ring,
    /// A flat arrowhead.
    Delta,
    /// Stacked boxes and slabs.
    Block,
    /// A thin keel carrying pods and modules.
    Spindle,
    /// A saucer.
    Disc,
    /// Bulbs strung together.
    Cluster,
}

impl Form {
    pub const ALL: [Form; 8] = [Form::Spine, Form::Twin, Form::Ring, Form::Delta, Form::Block, Form::Spindle, Form::Disc, Form::Cluster];
    pub fn name(self) -> &'static str {
        match self {
            Form::Spine => "keel",
            Form::Twin => "twin-hull",
            Form::Ring => "ring",
            Form::Delta => "delta",
            Form::Block => "block",
            Form::Spindle => "spindle",
            Form::Disc => "saucer",
            Form::Cluster => "cluster",
        }
    }
}

/// A visual habit with consequences.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Motif {
    Sleek,
    Armoured,
    Industrial,
    Spined,
    Winged,
    Podded,
    Ringed,
    Organic,
    Monolith,
    Chrome,
    Ceramic,
    Asymmetric,
    Stacked,
    Trussed,
    Bulbous,
    Hammerhead,
    Crystal,
}

impl Motif {
    pub const ALL: [Motif; 17] = [
        Motif::Sleek,
        Motif::Armoured,
        Motif::Industrial,
        Motif::Spined,
        Motif::Winged,
        Motif::Podded,
        Motif::Ringed,
        Motif::Organic,
        Motif::Monolith,
        Motif::Chrome,
        Motif::Ceramic,
        Motif::Asymmetric,
        Motif::Stacked,
        Motif::Trussed,
        Motif::Bulbous,
        Motif::Hammerhead,
        Motif::Crystal,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Motif::Sleek => "sleek",
            Motif::Armoured => "armoured",
            Motif::Industrial => "industrial",
            Motif::Spined => "spined",
            Motif::Winged => "winged",
            Motif::Podded => "podded",
            Motif::Ringed => "ringed",
            Motif::Organic => "organic",
            Motif::Monolith => "monolithic",
            Motif::Chrome => "chromed",
            Motif::Ceramic => "ceramic",
            Motif::Asymmetric => "asymmetric",
            Motif::Stacked => "stacked",
            Motif::Trussed => "trussed",
            Motif::Bulbous => "bulbous",
            Motif::Hammerhead => "hammerhead",
            Motif::Crystal => "crystalline",
        }
    }
    /// What it says on the spec sheet.
    pub fn phrase(self) -> &'static str {
        match self {
            Motif::Sleek => "fast and narrow",
            Motif::Armoured => "heavy plate",
            Motif::Industrial => "a working hold",
            Motif::Spined => "a mean gun deck",
            Motif::Winged => "agile wings",
            Motif::Podded => "pod engines",
            Motif::Ringed => "field rings",
            Motif::Organic => "self-cooling skin",
            Motif::Monolith => "dense systems",
            Motif::Chrome => "mirror shielding",
            Motif::Ceramic => "heat tiles",
            Motif::Asymmetric => "a cheap refit",
            Motif::Stacked => "stacked decks",
            Motif::Trussed => "an open frame",
            Motif::Bulbous => "deep tanks",
            Motif::Hammerhead => "an armoured prow",
            Motif::Crystal => "lattice reactors",
        }
    }
}

// ---- the genome ------------------------------------------------------------------

/// Shape genes, each in [0,1]. A faction carries one; each of its designs is
/// a small mutation of it, bent by the role. The model generator
/// (`content::hullgen`) sculpts a hull from these numbers alone — there are no
/// ship types in it — and the design's form and motifs are *read off* the
/// genome, so the spec sheet describes the shape rather than choosing it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Genome(pub [f32; GENES]);

pub const GENES: usize = 18;
/// Length over width of the core.
pub const ELONG: usize = 0;
/// Height over width.
pub const FLAT: usize = 1;
/// Width at the nose (0 = a needle point).
pub const NOSE: usize = 2;
/// Width at the tail.
pub const TAIL: usize = 3;
/// Where along the hull it is widest.
pub const BULGE: usize = 4;
/// Cross-section facet count (low = faceted, high = smooth).
pub const FACETS: usize = 5;
/// Cross-section squareness (low = diamond, mid = ellipse, high = box).
pub const SQUARE: usize = 6;
/// Attachment sites per body.
pub const BRANCH: usize = 7;
/// Levels of attachments on attachments.
pub const DEPTH: usize = 8;
/// Size of a child relative to its parent.
pub const DECAY: usize = 9;
/// How far children stand off on struts.
pub const SPREAD: usize = 10;
/// Children as pods along the body (low) or blades out of it (high).
pub const SPLAY: usize = 11;
/// Aft lean of attachments and sweep of blades.
pub const SWEEP: usize = 12;
/// Mirror symmetry (low) or radial symmetry (high).
pub const SYM: usize = 13;
/// Surface detail density.
pub const DETAIL: usize = 14;
/// Edge rounding.
pub const ROUND: usize = 15;
/// A field ring around the body.
pub const RING: usize = 16;
/// Licence to be lopsided.
pub const ASYM: usize = 17;

impl Genome {
    pub fn random(g: &mut Gen) -> Genome {
        Genome([0.0; GENES].map(|_| g.f32()))
    }
    pub fn get(&self, i: usize) -> f32 {
        self.0[i]
    }
    /// Pull genes toward `prior` values by `k` (a temperament's leanings).
    pub fn lean(self, prior: &[(usize, f32)], k: f32) -> Genome {
        let mut v = self.0;
        for &(i, p) in prior {
            v[i] += (p - v[i]) * k;
        }
        Genome(v)
    }
    pub fn mutate(self, g: &mut Gen, amount: f32) -> Genome {
        Genome(self.0.map(|x| (x + (g.f32() + g.f32() - 1.0) * amount).clamp(0.0, 1.0)))
    }
    fn nudge(mut self, i: usize, d: f32) -> Genome {
        self.0[i] = (self.0[i] + d).clamp(0.0, 1.0);
        self
    }
    // DECISION role-bends-genome [deliberate]: The role nudges a design's genome: fighters toward blades, haulers toward pods and boxes, capitals toward depth and detail, couriers toward long and plain. Higher tiers grow deeper.
    //   why: a faction's hauler and fighter still look related, but each reads as its job.
    /// The job bends the shape: haulers grow pods, fighters blades, capitals depth.
    pub fn for_role(self, role: Role, tier: u8) -> Genome {
        let g = match role {
            Role::Fighter => self.nudge(ELONG, -0.1).nudge(SPLAY, 0.3).nudge(BRANCH, 0.15).nudge(DEPTH, -0.2),
            Role::Courier => self.nudge(ELONG, 0.12).nudge(DETAIL, -0.1).nudge(DEPTH, -0.25),
            Role::Gunship => self.nudge(DEPTH, 0.05),
            Role::Hauler => self.nudge(ELONG, 0.15).nudge(BRANCH, 0.3).nudge(SPLAY, -0.4).nudge(DECAY, 0.15).nudge(SQUARE, 0.15),
            Role::Miner => self.nudge(SQUARE, 0.15).nudge(DETAIL, 0.15).nudge(BRANCH, 0.1),
            Role::Capital => self.nudge(DEPTH, 0.3).nudge(ELONG, 0.1).nudge(DETAIL, 0.2).nudge(BRANCH, 0.1),
        };
        g.nudge(DEPTH, 0.08 * tier as f32)
    }
    /// The hull form this genome reads as.
    pub fn form(&self) -> Form {
        let x = |i| self.get(i);
        if x(ELONG) < 0.15 {
            Form::Disc
        } else if x(RING) > 0.72 && x(SYM) > 0.6 {
            Form::Ring
        } else if x(SPREAD) > 0.6 && x(BRANCH) > 0.35 {
            Form::Spindle
        } else if x(BRANCH) > 0.6 && x(SPLAY) < 0.4 && x(DECAY) > 0.55 && x(SYM) < 0.6 {
            Form::Twin
        } else if x(BRANCH) > 0.55 && x(SPLAY) < 0.4 && x(ROUND) > 0.5 {
            Form::Cluster
        } else if x(FLAT) < 0.35 && x(NOSE) < 0.35 {
            Form::Delta
        } else if x(SQUARE) > 0.7 {
            Form::Block
        } else {
            Form::Spine
        }
    }
    /// The motifs this genome shows, strongest first (one to three).
    pub fn motifs(&self, metal: f32) -> Vec<Motif> {
        let x = |i| self.get(i);
        let blades = x(SPLAY) > 0.4 && x(BRANCH) > 0.2;
        let pods = x(SPLAY) <= 0.4 && x(BRANCH) > 0.2;
        let mut scored = [
            (Motif::Sleek, x(ELONG) * (1.0 - x(DETAIL)) * 1.3),
            (Motif::Armoured, x(SQUARE) * (1.0 - x(ROUND)) * x(FLAT) * 2.0),
            (Motif::Industrial, x(DETAIL) * x(SQUARE) * 1.4),
            (Motif::Spined, if blades { x(SWEEP) * (1.0 - x(FACETS)) * 1.6 } else { 0.0 }),
            (Motif::Winged, if blades { x(SPLAY) * 0.95 } else { 0.0 }),
            (Motif::Podded, if pods { (1.0 - x(SPLAY)) * 0.9 } else { 0.0 }),
            (Motif::Ringed, x(RING) * 1.2 - 0.3),
            (Motif::Organic, x(ROUND) * x(FACETS) * 1.4),
            (Motif::Monolith, x(SQUARE) * (1.0 - x(BRANCH)) * 1.4),
            (Motif::Chrome, metal * 1.2),
            (Motif::Ceramic, (1.0 - x(DETAIL)) * x(NOSE) * 0.8),
            (Motif::Asymmetric, x(ASYM) * 1.1 - 0.3),
            (Motif::Stacked, x(DEPTH) * x(FLAT) * 1.2),
            (Motif::Trussed, x(SPREAD) * 1.1 - 0.15),
            (Motif::Bulbous, x(ROUND) * x(DECAY) * 1.6),
            (Motif::Hammerhead, x(NOSE) * x(SQUARE) * 1.3),
            (Motif::Crystal, (1.0 - x(FACETS)) * (1.0 - x(ROUND)) * (1.0 - x(SQUARE)) * 2.2),
        ];
        scored.sort_by(|a, b| b.1.total_cmp(&a.1));
        // DECISION motif-threshold [default]: A design shows up to three motifs scoring above 0.55, and always at least one.
        let mut v: Vec<Motif> = scored.iter().take(3).filter(|m| m.1 > 0.55).map(|m| m.0).collect();
        if v.is_empty() {
            v.push(scored[0].0);
        }
        v.sort();
        v
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DesignKey {
    pub faction: FactionId,
    pub role: Role,
    /// 0 light, 1 standard, 2 heavy.
    pub tier: u8,
    pub seed: u32,
}

/// What a hull offers before anything is fitted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HullStats {
    /// Collision / gameplay radius, metres.
    pub radius: f32,
    /// Tonnes.
    pub mass: f32,
    /// Signature radius, metres.
    pub sig: f32,
    pub hull: f32,
    pub flux_cap: f32,
    pub flux_diss: f32,
    pub shield_eff: f32,
    pub speed: f32,
    pub accel: f32,
    pub turn: f32,
    /// Internal volume available for cargo and fittings, m³.
    pub hold: f32,
    pub high: u32,
    pub mid: u32,
    pub low: u32,
    /// Powergrid, MW.
    pub power: f32,
    /// CPU, teraflops.
    pub cpu: f32,
    pub crew: u32,
    pub mining: f32,
    pub price: i64,
    pub rep_req: f32,
}

#[derive(Clone, Debug)]
pub struct Design {
    pub key: DesignKey,
    /// The shape genes the model grows from.
    pub genome: Genome,
    /// Model name, e.g. "Heron Mk II".
    pub model: Rc<str>,
    /// Hull class, e.g. "Heavy Hauler".
    pub class: &'static str,
    pub form: Form,
    pub motifs: Vec<Motif>,
    pub hull: HullStats,
    pub blurb: Rc<str>,
}

thread_local! {
    static CACHE: RefCell<HashMap<DesignKey, Rc<Design>>> = RefCell::new(HashMap::new());
}

const WORDS: [&[&str]; 6] = [
    &["Wren", "Swift", "Finch", "Lark", "Tern", "Petrel", "Sparrow", "Courier", "Dart", "Skiff", "Errand", "Glint"],
    &["Kestrel", "Falcon", "Talon", "Dagger", "Stiletto", "Hornet", "Wasp", "Harrier", "Shrike", "Needle", "Vespid", "Kite"],
    &["Lancer", "Warden", "Halberd", "Bastion", "Mace", "Pike", "Glaive", "Sentinel", "Ravager", "Partisan", "Morningstar", "Bulwark"],
    &["Mule", "Atlas", "Ox", "Barge", "Tortoise", "Caravan", "Yak", "Porter", "Drover", "Bison", "Cistern", "Hauler"],
    &["Prospector", "Pick", "Burrow", "Mole", "Delver", "Auger", "Sapper", "Gravel", "Lode", "Quarry", "Tunneler", "Dredge"],
    &["Sovereign", "Leviathan", "Citadel", "Dominion", "Cathedral", "Throne", "Colossus", "Paragon", "Monarch", "Aegis", "Vigil", "Tyrant"],
];
const SYL_A: &[&str] = &["Ka", "Ve", "Or", "Tal", "Su", "Mir", "Dra", "El", "Ny", "Qua", "Is", "Ro", "Ath", "Bel", "Cy", "Zan", "Hel", "Ul", "Pra", "Ost", "Vex", "Tor", "Sar", "Ix"];
const SYL_B: &[&str] = &["ar", "on", "is", "ae", "or", "un", "ix", "an", "el", "ith", "os", "ur", "ane", "ex"];

// DECISION model-names [inferred]: Model names are a role-flavoured word (Kestrel, Mule, Leviathan) or a made-up two-syllable name, sometimes with a mark ("Mk III") or a number ("-47").
fn model_name(g: &mut Gen, role: Role) -> String {
    let word = if g.chance(0.55) {
        g.pick(WORDS[role as usize]).to_string()
    } else {
        format!("{}{}", g.pick(SYL_A), g.pick(SYL_B))
    };
    match g.int(0, 5) {
        0 => format!("{word} Mk {}", ["II", "III", "IV", "V"][g.int(0, 3) as usize]),
        1 => format!("{word}-{}", g.int(2, 9) * 10 + g.int(0, 9)),
        _ => word,
    }
}

// DECISION courier-turn [deliberate]: Couriers (the starter hull among them) turn at 1.2 rad/s at tier 0, 1.1 and 1.0 above, before form and motif adjustments.
//   why: the player found the starter ship turned too fast.
//   alt: 1.9 / 1.75 / 1.6, the old rates.
// DECISION role-baselines [default]: Every role and tier has a hand-set baseline (radius, hull, flux, speed, hold, slots, powergrid, CPU, crew, price and standing to buy) that the form and motifs then bend.
//   why: the tables are where balance lives; everything generated varies around them.
/// Baseline per role and tier.
fn baseline(role: Role, tier: u8) -> HullStats {
    let t = tier.min(2) as usize;
    #[rustfmt::skip]
    let (r, hull, flux, diss, se, speed, accel, turn, hold, slots, power, cpu, crew, mining, price, rep): ([f32; 3], [f32; 3], [f32; 3], [f32; 3], f32, [f32; 3], [f32; 3], [f32; 3], [f32; 3], [[u32; 3]; 3], [f32; 3], [f32; 3], [u32; 3], [f32; 3], [i64; 3], [f32; 3]) = match role {
        Role::Courier => ([5.0, 6.0, 7.5], [110.0, 150.0, 200.0], [180.0, 230.0, 300.0], [22.0, 28.0, 34.0], 0.9, [100.0, 95.0, 90.0], [75.0, 68.0, 60.0], [1.2, 1.1, 1.0], [24.0, 38.0, 60.0], [[1, 1, 1], [1, 2, 1], [2, 2, 2]], [40.0, 55.0, 75.0], [110.0, 140.0, 180.0], [1, 1, 2], [1.0, 1.0, 1.0], [9_000, 16_000, 26_000], [-100.0, -100.0, 0.0]),
        Role::Fighter => ([5.5, 6.5, 8.0], [130.0, 160.0, 220.0], [240.0, 280.0, 360.0], [34.0, 40.0, 48.0], 0.7, [160.0, 150.0, 138.0], [140.0, 130.0, 115.0], [2.7, 2.5, 2.2], [12.0, 16.0, 22.0], [[2, 1, 1], [2, 1, 2], [3, 2, 2]], [60.0, 75.0, 100.0], [130.0, 160.0, 200.0], [1, 1, 1], [0.5, 0.5, 0.5], [26_000, 36_000, 52_000], [0.0, 5.0, 10.0]),
        Role::Gunship => ([7.5, 10.0, 13.0], [220.0, 380.0, 560.0], [320.0, 520.0, 760.0], [36.0, 55.0, 75.0], 0.65, [122.0, 112.0, 102.0], [95.0, 85.0, 72.0], [2.0, 1.6, 1.25], [26.0, 40.0, 55.0], [[3, 2, 2], [4, 2, 3], [5, 3, 3]], [110.0, 160.0, 220.0], [200.0, 260.0, 330.0], [2, 3, 3], [0.5, 0.5, 0.6], [58_000, 95_000, 140_000], [10.0, 15.0, 20.0]),
        Role::Hauler => ([10.0, 14.0, 19.0], [320.0, 450.0, 650.0], [220.0, 270.0, 330.0], [24.0, 28.0, 32.0], 1.0, [75.0, 65.0, 56.0], [34.0, 28.0, 22.0], [0.85, 0.7, 0.55], [120.0, 200.0, 330.0], [[1, 1, 2], [1, 2, 3], [2, 2, 4]], [60.0, 80.0, 110.0], [140.0, 170.0, 210.0], [2, 2, 3], [0.6, 0.6, 0.6], [42_000, 80_000, 150_000], [0.0, 5.0, 15.0]),
        Role::Miner => ([8.0, 9.5, 12.0], [230.0, 280.0, 360.0], [200.0, 240.0, 300.0], [24.0, 28.0, 34.0], 0.9, [80.0, 76.0, 70.0], [44.0, 40.0, 34.0], [1.05, 0.95, 0.85], [80.0, 105.0, 150.0], [[1, 2, 1], [1, 2, 2], [2, 3, 2]], [70.0, 90.0, 120.0], [160.0, 200.0, 240.0], [2, 2, 3], [2.6, 3.0, 3.8], [38_000, 48_000, 72_000], [-100.0, 0.0, 5.0]),
        Role::Capital => ([18.0, 22.0, 27.0], [1100.0, 1400.0, 1900.0], [1300.0, 1600.0, 2100.0], [110.0, 140.0, 180.0], 0.5, [92.0, 88.0, 80.0], [50.0, 46.0, 40.0], [0.85, 0.75, 0.65], [150.0, 180.0, 230.0], [[5, 3, 3], [6, 3, 4], [7, 4, 5]], [420.0, 520.0, 680.0], [520.0, 620.0, 780.0], [4, 5, 6], [2.0, 2.0, 2.2], [320_000, 420_000, 580_000], [35.0, 45.0, 55.0]),
    };
    HullStats {
        radius: r[t],
        mass: 4.0 * r[t].powi(3),
        sig: r[t] * 3.0,
        hull: hull[t],
        flux_cap: flux[t],
        flux_diss: diss[t],
        shield_eff: se,
        speed: speed[t],
        accel: accel[t],
        turn: turn[t],
        hold: hold[t],
        high: slots[t][0],
        mid: slots[t][1],
        low: slots[t][2],
        power: power[t],
        cpu: cpu[t],
        crew: crew[t],
        mining: mining[t],
        price: price[t],
        rep_req: rep[t],
    }
}

/// Multipliers a form or motif applies to a hull.
#[derive(Clone, Copy)]
struct Mods {
    hull: f32,
    speed: f32,
    accel: f32,
    turn: f32,
    hold: f32,
    flux_cap: f32,
    flux_diss: f32,
    shield: f32,
    power: f32,
    cpu: f32,
    mass: f32,
    sig: f32,
    price: f32,
}

const ONE: Mods = Mods { hull: 1.0, speed: 1.0, accel: 1.0, turn: 1.0, hold: 1.0, flux_cap: 1.0, flux_diss: 1.0, shield: 1.0, power: 1.0, cpu: 1.0, mass: 1.0, sig: 1.0, price: 1.0 };

// DECISION shape-stat-mods [deliberate]: Forms and motifs multiply stats by a few percent each: armoured hulls are tough and slow, trussed ones roomy and fragile, winged ones turn, podded ones accelerate, ringed ones hold more flux, crystalline ones have more power.
//   why: shape choices have consequences, and stacking several small effects gives each design a personality.
fn form_mods(f: Form) -> Mods {
    match f {
        Form::Spine => ONE,
        Form::Twin => Mods { hold: 1.1, turn: 0.95, power: 1.05, ..ONE },
        Form::Ring => Mods { flux_cap: 1.1, turn: 0.94, cpu: 1.05, ..ONE },
        Form::Delta => Mods { speed: 1.05, turn: 1.06, hold: 0.88, sig: 0.9, ..ONE },
        Form::Block => Mods { hull: 1.1, hold: 1.12, speed: 0.95, mass: 1.15, ..ONE },
        Form::Spindle => Mods { speed: 1.08, hull: 0.92, mass: 0.85, sig: 0.85, ..ONE },
        Form::Disc => Mods { shield: 0.92, turn: 1.08, speed: 0.96, sig: 1.15, ..ONE },
        Form::Cluster => Mods { hull: 1.05, flux_diss: 1.08, accel: 0.95, ..ONE },
    }
}

fn motif_mods(m: Motif) -> Mods {
    match m {
        Motif::Sleek => Mods { speed: 1.1, accel: 1.08, hull: 0.9, hold: 0.9, sig: 0.9, price: 1.08, ..ONE },
        Motif::Armoured => Mods { hull: 1.3, speed: 0.92, accel: 0.9, mass: 1.25, price: 1.1, ..ONE },
        Motif::Industrial => Mods { hold: 1.25, hull: 1.05, speed: 0.95, price: 0.9, ..ONE },
        Motif::Spined => Mods { flux_diss: 1.05, sig: 1.1, price: 1.05, ..ONE },
        Motif::Winged => Mods { turn: 1.12, sig: 1.1, ..ONE },
        Motif::Podded => Mods { accel: 1.15, speed: 1.05, power: 0.95, ..ONE },
        Motif::Ringed => Mods { flux_cap: 1.15, power: 1.1, ..ONE },
        Motif::Organic => Mods { flux_diss: 1.15, hull: 0.95, ..ONE },
        Motif::Monolith => Mods { hull: 1.15, cpu: 1.1, turn: 0.9, mass: 1.2, ..ONE },
        Motif::Chrome => Mods { shield: 0.9, price: 1.15, ..ONE },
        Motif::Ceramic => Mods { flux_diss: 1.1, hull: 0.95, ..ONE },
        Motif::Asymmetric => Mods { turn: 1.05, price: 0.9, ..ONE },
        Motif::Stacked => Mods { hold: 1.15, speed: 0.94, mass: 1.1, ..ONE },
        Motif::Trussed => Mods { hold: 1.2, hull: 0.88, mass: 0.85, price: 0.88, ..ONE },
        Motif::Bulbous => Mods { flux_cap: 1.12, hold: 1.1, sig: 1.15, ..ONE },
        Motif::Hammerhead => Mods { hull: 1.1, turn: 0.94, ..ONE },
        Motif::Crystal => Mods { power: 1.15, cpu: 1.1, price: 1.2, ..ONE },
    }
}


impl Design {
    /// The design behind `key`. Pure; memoized per thread.
    pub fn of(key: DesignKey) -> Rc<Design> {
        if let Some(d) = CACHE.with(|c| c.borrow().get(&key).cloned()) {
            return d;
        }
        let d = Rc::new(Design::generate(key));
        CACHE.with(|c| c.borrow_mut().insert(key, d.clone()));
        d
    }

    fn generate(key: DesignKey) -> Design {
        let f = Faction::of(key.faction);
        let mut g = Gen::seeded(mix64(key.seed as u64 ^ (key.faction.0 as u64) << 32 ^ (key.role as u64) << 48 ^ (key.tier as u64) << 56));
        // The faction's genome, mutated a little, bent by the job.
        let genome = f.language.genome.mutate(&mut g, 0.09).for_role(key.role, key.tier);
        let form = genome.form();
        let motifs = genome.motifs(f.language.metal);

        let mut h = baseline(key.role, key.tier);
        let jit = |g: &mut Gen| g.range(0.93, 1.07);
        let mods = std::iter::once(form_mods(form)).chain(motifs.iter().map(|&m| motif_mods(m)));
        let mut price = 1.0;
        for m in mods {
            h.hull *= m.hull;
            h.speed *= m.speed;
            h.accel *= m.accel;
            h.turn *= m.turn;
            h.hold *= m.hold;
            h.flux_cap *= m.flux_cap;
            h.flux_diss *= m.flux_diss;
            h.shield_eff *= m.shield;
            h.power *= m.power;
            h.cpu *= m.cpu;
            h.mass *= m.mass;
            h.sig *= m.sig;
            price *= m.price;
        }
        // DECISION stat-jitter [default]: On top of shape, each design's main stats are jittered by up to 7%.
        h.hull *= jit(&mut g);
        h.speed *= jit(&mut g);
        h.accel *= jit(&mut g);
        h.turn *= jit(&mut g);
        h.hold = (h.hold * jit(&mut g)).round();
        h.flux_cap *= jit(&mut g);
        h.power = (h.power * jit(&mut g)).round();
        h.cpu = (h.cpu * jit(&mut g)).round();
        h.radius *= g.range(0.95, 1.06);
        // DECISION slot-bending [inferred]: Motifs can change the slot layout: spined warships may gain a high slot, industrial or stacked hulls a low, monolithic ones a mid, and a quarter of hulls trade a mid for a low or back.
        //   why: every hull has a lean, so fitting choices differ between designs of the same class.
        // Slot layout bends with the motifs.
        let warlike = matches!(key.role, Role::Fighter | Role::Gunship | Role::Capital);
        if motifs.contains(&Motif::Spined) && warlike && g.chance(0.6) {
            h.high += 1;
            h.power *= 1.08;
        }
        if motifs.iter().any(|m| matches!(m, Motif::Industrial | Motif::Stacked)) && g.chance(0.6) {
            h.low += 1;
        }
        if motifs.contains(&Motif::Monolith) && g.chance(0.6) {
            h.mid += 1;
        }
        if g.chance(0.25) {
            // Trade a mid for a low or the reverse: every hull has a lean.
            if h.mid > 1 && g.chance(0.5) {
                h.mid -= 1;
                h.low += 1;
            } else if h.low > 1 {
                h.low -= 1;
                h.mid += 1;
            }
        }
        // DECISION builder-pricing [inferred]: Mercantile factions charge 8% more for their ships, industrial ones 8% less and pirates 15% less.
        // Wealthy builders charge for it.
        let wealth = match f.ethos {
            Ethos::Mercantile => 1.08,
            Ethos::Pirate => 0.85,
            Ethos::Industrial => 0.92,
            _ => 1.0,
        };
        h.price = ((h.price as f32 * price * wealth * jit(&mut g)) / 100.0).round() as i64 * 100;
        h.mass = (h.mass * jit(&mut g)).round();
        h.sig = h.sig.round();

        let model = model_name(&mut g, key.role);
        let class = key.role.class(key.tier);
        let ms: Vec<&str> = motifs.iter().map(|m| m.phrase()).collect();
        let lead = motifs.first().map_or("plain", |m| m.name());
        let blurb = match ms.len() {
            0 => format!("A {lead} {} {}.", form.name(), class.to_lowercase()),
            1 => format!("A {lead} {} {} with {}.", form.name(), class.to_lowercase(), ms[0]),
            _ => format!("A {lead} {} {}: {} and {}.", form.name(), class.to_lowercase(), ms[1..].join(", "), ms[0]),
        };
        Design { key, genome, model: model.into(), class, form, motifs, hull: h, blurb: blurb.into() }
    }

    /// Stats with nothing fitted.
    pub fn hull_stats_unfitted(&self) -> ShipStats {
        fitted(&self.hull, &[], &[])
    }

    pub fn has(&self, m: Motif) -> bool {
        self.motifs.contains(&m)
    }

    /// Full name for lists: "Heron Mk II Courier".
    pub fn title(&self) -> String {
        format!("{} {}", self.model, self.class)
    }

    // DECISION stock-fits [inferred]: Every new hull comes with a stock fit chosen for its role, with the faction's favourite gun up front, trimmed until it fits the grid. Which gun fills each slot is set by tags on the weapons themselves (`data::Stock`): today railguns for militaries, autocannons for pirates and industrials, beam lasers for collectives, pulse lasers otherwise, with capitals carrying a railgun first, missiles second and a beam laser third.
    //   why: a bought ship flies straight out of the yard, and NPCs use the same fits.
    /// What it leaves the yard with: weapons in the highs, modules in the
    /// mids and lows, chosen for the role and trimmed to fit the grid.
    pub fn stock_fit(&self) -> (Vec<WeaponKind>, Vec<ModuleKind>) {
        use ModuleKind::*;
        let ethos = Faction::ethos_of(self.key.faction);
        // Each slot takes the first weapon in the table carrying its tag.
        let pick = |want: fn(&Stock, Ethos) -> bool| WeaponKind::stock(|t| want(t, ethos)).unwrap_or(WeaponKind::ALL[0]);
        let favourite = WeaponKind::stock(|t| matches!(t, Stock::FavouriteOf(es) if es.contains(&ethos)))
            .unwrap_or_else(|| pick(|t, _| *t == Stock::FavouriteOfOthers));
        let light = pick(|t, _| *t == Stock::Light);
        let brawler = pick(|t, _| *t == Stock::Brawler);
        let rack = pick(|t, _| *t == Stock::Rack);
        let breacher = pick(|t, _| *t == Stock::Breacher);
        let h = &self.hull;
        let guns: Vec<WeaponKind> = (0..h.high)
            .map(|i| match (self.key.role, i) {
                (Role::Gunship, 0) if self.key.tier == 0 => rack,
                (Role::Gunship, 2) if matches!(ethos, Ethos::Pirate | Ethos::Military) => breacher,
                (Role::Gunship | Role::Capital, 1) => rack,
                (Role::Capital, 0) => pick(|t, _| *t == Stock::CapitalLead),
                (Role::Capital, 2) => pick(|t, _| *t == Stock::CapitalThird),
                (Role::Capital, 3) => breacher,
                (Role::Fighter, 0) => favourite,
                (Role::Fighter, _) => brawler,
                (Role::Courier | Role::Hauler | Role::Miner, _) => light,
                (_, 0) => favourite,
                (_, i) if i % 2 == 0 => light,
                _ => brawler,
            })
            .collect();
        let mids: &[ModuleKind] = match self.key.role {
            Role::Miner => &[MiningLaser, ShieldBooster, FluxCapacitor],
            Role::Fighter if ethos == Ethos::Pirate => &[Afterburner, WarpDisruptor, StasisWebifier],
            Role::Fighter | Role::Courier => &[Afterburner, ShieldBooster],
            Role::Hauler => &[ShieldBooster, FluxCapacitor],
            _ => &[ShieldBooster, FluxCapacitor, Afterburner],
        };
        let lows: &[ModuleKind] = match self.key.role {
            Role::Hauler => &[CargoExpander, ArmorPlate, CargoExpander],
            Role::Miner => &[CargoExpander, HeatSink],
            Role::Fighter => &[Gyrostabilizer, Nanofiber],
            Role::Courier => &[Nanofiber, CargoExpander],
            _ => &[ArmorPlate, HeatSink, Gyrostabilizer, ArmorPlate],
        };
        let mut mods: Vec<ModuleKind> = mids.iter().cycle().take(h.mid as usize).chain(lows.iter().cycle().take(h.low as usize)).copied().collect();
        let mut guns = guns;
        // Trim until it fits: swap guns for their cheaper stand-ins (`trim_to`), then drop modules from the end, then guns.
        while !fit_check(h, &guns, &mods).ok() {
            if let Some((i, cheaper)) = guns.iter().enumerate().find_map(|(i, w)| w.stats().trim_to.map(|c| (i, c))) {
                guns[i] = cheaper;
            } else if !mods.is_empty() {
                mods.pop();
            } else if !guns.is_empty() {
                guns.pop();
            } else {
                break;
            }
        }
        (guns, mods)
    }
}

// ---- modules ------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
// DECISION eve-fitting [deliberate]: Fitting works as in EVE: hulls have powergrid, CPU, internal volume and high, mid and low slots. Weapons go in highs and utility modules in mids and lows; every fitting draws power and CPU, and its volume comes out of the cargo hold.
//   why: a well-understood fitting puzzle where trade-offs come from the hull.
pub enum Slot {
    High,
    Mid,
    Low,
}

// DECISION module-roster [inferred]: Twelve modules. Mids: shield booster, flux capacitor, afterburner, mining laser, survey scanner, relic analyzer. Lows: armour plate, heat sink, cargo expander, gyrostabilizer, nanofiber frame, power relay.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ModuleKind {
    ShieldBooster,
    FluxCapacitor,
    Afterburner,
    MiningLaser,
    ArmorPlate,
    HeatSink,
    CargoExpander,
    Gyrostabilizer,
    Nanofiber,
    PowerRelay,
    /// Resolves cosmic signatures faster.
    SurveyScanner,
    /// Cracks relic and data caches faster, and more safely.
    Analyzer,
    /// Targeted: halves the target's top speed.
    StasisWebifier,
    /// Targeted: the target can't warp or micro-jump.
    WarpDisruptor,
    /// One-off: blinks the ship 6 km ahead.
    MicroJumpDrive,
    /// Targeted: mends a friendly ship's hull.
    RemoteRepairer,
    /// One-off: patches a quarter of the hull at once.
    HullRepairer,
}

/// How a module is used from the hotbar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Activation {
    /// Always working; not on the hotbar.
    Passive,
    /// On or off; burns `flux` a second while on.
    Toggle { flux: f32 },
    /// On a target within `range`; burns `flux` a second while on.
    Targeted { range: f32, flux: f32 },
    /// Fires once, then cools down for `cooldown` seconds.
    Pulse { cooldown: f32, flux: f32 },
}

#[derive(Clone, Copy, Debug)]
pub struct ModuleStats {
    pub name: &'static str,
    pub blurb: &'static str,
    pub slot: Slot,
    pub power: f32,
    pub cpu: f32,
    /// m³ taken out of the hold.
    pub volume: f32,
    pub price: i64,
}

impl ModuleKind {
    pub const ALL: [ModuleKind; 17] = [
        ModuleKind::ShieldBooster,
        ModuleKind::FluxCapacitor,
        ModuleKind::Afterburner,
        ModuleKind::MiningLaser,
        ModuleKind::ArmorPlate,
        ModuleKind::HeatSink,
        ModuleKind::CargoExpander,
        ModuleKind::Gyrostabilizer,
        ModuleKind::Nanofiber,
        ModuleKind::PowerRelay,
        ModuleKind::SurveyScanner,
        ModuleKind::Analyzer,
        ModuleKind::StasisWebifier,
        ModuleKind::WarpDisruptor,
        ModuleKind::MicroJumpDrive,
        ModuleKind::RemoteRepairer,
        ModuleKind::HullRepairer,
    ];
    pub fn stats(self) -> ModuleStats {
        use Slot::*;
        #[rustfmt::skip]
        let s = |name, blurb, slot, power, cpu, volume, price| ModuleStats { name, blurb, slot, power, cpu, volume, price };
        #[rustfmt::skip]
        let st = match self {
            ModuleKind::ShieldBooster => s("Shield Booster", "-20% flux per point absorbed.", Mid, 15.0, 30.0, 1.5, 6_000),
            ModuleKind::FluxCapacitor => s("Flux Capacitor", "+25% flux capacity.", Mid, 5.0, 15.0, 2.0, 4_500),
            ModuleKind::Afterburner => s("Afterburner", "Toggle: 2.2x top speed; burns flux.", Mid, 20.0, 20.0, 2.5, 5_000),
            ModuleKind::MiningLaser => s("Mining Laser", "+60% mining yield.", Mid, 10.0, 25.0, 2.0, 7_000),
            ModuleKind::ArmorPlate => s("Armor Plate", "+25% hull; heavier.", Low, 2.0, 5.0, 4.0, 4_000),
            ModuleKind::HeatSink => s("Heat Sink", "+20% flux dissipation.", Low, 3.0, 10.0, 1.5, 5_500),
            ModuleKind::CargoExpander => s("Cargo Expander", "+30% hold; -8% hull.", Low, 0.0, 5.0, 0.0, 3_000),
            ModuleKind::Gyrostabilizer => s("Gyrostabilizer", "+10% weapon damage.", Low, 2.0, 15.0, 1.0, 6_500),
            ModuleKind::Nanofiber => s("Nanofiber Frame", "+12% turn, +8% thrust; -5% hull.", Low, 0.0, 10.0, 0.5, 4_000),
            ModuleKind::PowerRelay => s("Power Relay", "+12% powergrid.", Low, 0.0, 15.0, 1.0, 5_000),
            ModuleKind::SurveyScanner => s("Survey Scanner", "Resolves signatures 2x faster.", Mid, 6.0, 30.0, 1.0, 5_500),
            ModuleKind::Analyzer => s("Relic Analyzer", "Cracks caches 2x faster, safer.", Mid, 4.0, 30.0, 1.0, 6_000),
            ModuleKind::StasisWebifier => s("Stasis Webifier", "Targeted: halves target's speed. 2.5 km.", Mid, 8.0, 20.0, 1.0, 6_000),
            ModuleKind::WarpDisruptor => s("Warp Disruptor", "Targeted: no warp or jump. 4 km.", Mid, 6.0, 20.0, 1.0, 5_500),
            ModuleKind::MicroJumpDrive => s("Micro Jump Drive", "One-off: blink 6 km ahead. 45 s.", Mid, 18.0, 20.0, 3.0, 9_000),
            ModuleKind::RemoteRepairer => s("Remote Repairer", "Targeted: mends a friend's hull. 2 km.", Mid, 12.0, 25.0, 1.5, 7_500),
            ModuleKind::HullRepairer => s("Hull Repairer", "One-off: +25% hull. 30 s.", Low, 5.0, 15.0, 1.5, 6_500),
        };
        st
    }
    // DECISION module-activation [deliberate]: Modules are passive, toggled (afterburner), targeted (web, disruptor, remote repairer) or one-off with a cooldown (micro jump drive, hull repairer). Active ones sit on the numbered hotbar beside the gun group, missiles and the mining beam; toggles and targeted modules burn flux while on.
    //   why: the player asked for EVE-like modules used from a numbered hotbar: some toggles, some targeted, some one-off.
    pub fn activation(self) -> Activation {
        match self {
            ModuleKind::Afterburner => Activation::Toggle { flux: 5.0 },
            ModuleKind::StasisWebifier => Activation::Targeted { range: 2_500.0, flux: 3.0 },
            ModuleKind::WarpDisruptor => Activation::Targeted { range: 4_000.0, flux: 2.5 },
            ModuleKind::RemoteRepairer => Activation::Targeted { range: 2_000.0, flux: 5.0 },
            ModuleKind::MicroJumpDrive => Activation::Pulse { cooldown: 45.0, flux: 25.0 },
            ModuleKind::HullRepairer => Activation::Pulse { cooldown: 30.0, flux: 20.0 },
            _ => Activation::Passive,
        }
    }
    /// A short hotbar label.
    pub fn short(self) -> &'static str {
        match self {
            ModuleKind::Afterburner => "BURNER",
            ModuleKind::StasisWebifier => "WEB",
            ModuleKind::WarpDisruptor => "DISRUPT",
            ModuleKind::RemoteRepairer => "REMOTE REP",
            ModuleKind::MicroJumpDrive => "MICRO JUMP",
            ModuleKind::HullRepairer => "REPAIR",
            _ => "",
        }
    }
}


// DECISION stacking-penalties [deliberate]: Repeated copies of a module are worth 100%, 87%, 57%, 28%, then 10%, as in EVE.
//   why: stops a fit from stacking one module to absurd values.
/// EVE-style diminishing returns for the `n`-th copy of a module (0-based).
fn stacking(n: usize) -> f32 {
    [1.0, 0.87, 0.57, 0.28, 0.1].get(n).copied().unwrap_or(0.05)
}

/// Resource use of a fit against a hull.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FitReport {
    pub power: f32,
    pub cpu: f32,
    pub volume: f32,
    pub power_max: f32,
    pub cpu_max: f32,
    pub high: (u32, u32),
    pub mid: (u32, u32),
    pub low: (u32, u32),
}

impl FitReport {
    pub fn ok(&self) -> bool {
        self.power <= self.power_max + 1e-3 && self.cpu <= self.cpu_max + 1e-3 && self.high.0 <= self.high.1 && self.mid.0 <= self.mid.1 && self.low.0 <= self.low.1
    }
}

pub fn fit_check(h: &HullStats, guns: &[WeaponKind], mods: &[ModuleKind]) -> FitReport {
    let relays = mods.iter().filter(|&&m| m == ModuleKind::PowerRelay).count();
    let power_max = h.power * (0..relays).map(|i| 1.0 + 0.12 * stacking(i)).product::<f32>();
    let (mut power, mut cpu, mut volume) = guns.iter().map(|&k| k.stats().fit).fold((0.0, 0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1, a.2 + b.2));
    for m in mods {
        let s = m.stats();
        power += s.power;
        cpu += s.cpu;
        volume += s.volume;
    }
    let count = |slot: Slot| mods.iter().filter(|m| m.stats().slot == slot).count() as u32;
    FitReport { power, cpu, volume, power_max, cpu_max: h.cpu, high: (guns.len() as u32, h.high), mid: (count(Slot::Mid), h.mid), low: (count(Slot::Low), h.low) }
}

/// A fitted ship's working numbers. `Copy`, so hot loops can take it freely.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShipStats {
    pub hull: f32,
    pub flux_cap: f32,
    pub flux_diss: f32,
    pub shield_eff: f32,
    pub speed: f32,
    pub accel: f32,
    pub turn: f32,
    pub cargo: u32,
    /// High slots (weapon mounts).
    pub slots: u32,
    pub mids: u32,
    pub lows: u32,
    /// Damage multiplier (gunnery crew and gyrostabilizers raise it).
    pub gunnery: f32,
    pub mining: f32,
    pub price: i64,
    pub crew: u32,
    pub rep_req: f32,
    pub radius: f32,
    pub power: f32,
    pub cpu: f32,
    pub power_used: f32,
    pub cpu_used: f32,
    pub mass: f32,
    pub sig: f32,
    /// Probe strength for resolving signatures.
    pub scan: f32,
    /// Cache-cracking speed.
    pub hack: f32,
}

/// Apply a fit to a hull.
pub fn fitted(h: &HullStats, guns: &[WeaponKind], mods: &[ModuleKind]) -> ShipStats {
    let rep = fit_check(h, guns, mods);
    let mut s = ShipStats {
        hull: h.hull,
        flux_cap: h.flux_cap,
        flux_diss: h.flux_diss,
        shield_eff: h.shield_eff,
        speed: h.speed,
        accel: h.accel,
        turn: h.turn,
        cargo: 0,
        slots: h.high,
        mids: h.mid,
        lows: h.low,
        gunnery: 1.0,
        mining: h.mining,
        price: h.price,
        crew: h.crew,
        rep_req: h.rep_req,
        radius: h.radius,
        power: rep.power_max,
        cpu: rep.cpu_max,
        power_used: rep.power,
        cpu_used: rep.cpu,
        mass: h.mass,
        sig: h.sig,
        scan: 1.0,
        hack: 1.0,
    };
    let mut hold = h.hold;
    // Each kind applies once, at the summed strength of its copies.
    let mut counts: Vec<(ModuleKind, usize)> = vec![];
    for &m in mods {
        match counts.iter_mut().find(|c| c.0 == m) {
            Some(c) => c.1 += 1,
            None => counts.push((m, 1)),
        }
    }
    for (m, n) in counts {
        let k: f32 = (0..n).map(stacking).sum();
        match m {
            ModuleKind::ShieldBooster => s.shield_eff *= 1.0 - 0.2 * k,
            ModuleKind::FluxCapacitor => s.flux_cap *= 1.0 + 0.25 * k,
            ModuleKind::Afterburner => s.accel *= 1.0 + 0.1 * k,
            ModuleKind::MiningLaser => s.mining *= 1.0 + 0.6 * k,
            ModuleKind::ArmorPlate => {
                s.hull += h.hull * 0.25 * k;
                s.speed *= 1.0 - 0.04 * k;
                s.mass += h.mass * 0.08 * n as f32;
            }
            ModuleKind::HeatSink => s.flux_diss *= 1.0 + 0.2 * k,
            ModuleKind::CargoExpander => {
                hold += h.hold * 0.3 * k;
                s.hull *= 1.0 - 0.08 * k;
            }
            ModuleKind::Gyrostabilizer => s.gunnery *= 1.0 + 0.1 * k,
            ModuleKind::Nanofiber => {
                s.turn *= 1.0 + 0.12 * k;
                s.accel *= 1.0 + 0.08 * k;
                s.hull *= 1.0 - 0.05 * k;
            }
            ModuleKind::PowerRelay => {}
            ModuleKind::SurveyScanner => s.scan *= 1.0 + k,
            ModuleKind::Analyzer => s.hack *= 1.0 + k,
            ModuleKind::StasisWebifier | ModuleKind::WarpDisruptor | ModuleKind::MicroJumpDrive | ModuleKind::RemoteRepairer | ModuleKind::HullRepairer => {}
        }
    }
    s.cargo = (hold - rep.volume).max(0.0).round() as u32;
    s
}

// ---- catalogues ---------------------------------------------------------------------

/// Game days per design generation: every few days each faction's bureaus
/// release new hulls (older ones keep flying).
// DECISION design-generations [deliberate]: Each faction keeps a few design lines per role and tier, and every 4 game days one line is renewed with a new design. Older models keep flying.
//   why: the yards and the traffic change over time, so there are always new ships to see.
pub const GENERATION_DAYS: u32 = 4;

/// The designs a faction currently builds for a role and tier.
pub fn catalog(f: FactionId, role: Role, tier: u8, generation: u32, n: usize) -> Vec<DesignKey> {
    let n = n.max(1) as u32;
    (0..n)
        .map(|line| {
            // Each line is renewed every `n` generations, staggered so one
            // line changes per generation; older models keep flying.
            let version = (generation + line) / n;
            let seed = mix64(0xde51_9000 ^ (f.0 as u64) << 20 ^ (role as u64) << 12 ^ (tier as u64) << 8 ^ (line as u64) << 40 ^ (version as u64).wrapping_mul(0x9e37_79b9));
            DesignKey { faction: f, role, tier, seed: seed as u32 }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn designs_are_pure_and_varied() {
        let keys: Vec<DesignKey> = (0..300u32).map(|i| DesignKey { faction: FactionId((i % 40) as u16 + 1), role: Role::ALL[i as usize % 6], tier: (i % 3) as u8, seed: i * 7919 }).collect();
        let forms: std::collections::HashSet<Form> = keys.iter().map(|&k| Design::of(k).form).collect();
        assert!(forms.len() >= 7, "forms used: {forms:?}");
        let motifs: std::collections::HashSet<Motif> = keys.iter().flat_map(|&k| Design::of(k).motifs.clone()).collect();
        assert!(motifs.len() >= 15);
        let a = Design::generate(keys[5]);
        assert_eq!(a.model, Design::of(keys[5]).model);
    }

    #[test]
    fn stock_fits_always_fit() {
        for i in 0..400u32 {
            let k = DesignKey { faction: FactionId((i % 50) as u16), role: Role::ALL[i as usize % 6], tier: (i % 3) as u8, seed: i * 31 };
            let d = Design::of(k);
            let (g, m) = d.stock_fit();
            let r = fit_check(&d.hull, &g, &m);
            assert!(r.ok(), "{}: {r:?}", d.title());
            let s = fitted(&d.hull, &g, &m);
            assert!(s.cargo > 0 || d.key.role == Role::Fighter, "{} has no hold", d.title());
            assert!(s.hull > 0.0 && s.speed > 0.0 && s.turn > 0.0);
        }
    }

    #[test]
    fn stacking_penalties_diminish() {
        let d = Design::of(DesignKey { faction: FactionId(3), role: Role::Capital, tier: 1, seed: 9 });
        let one = fitted(&d.hull, &[], &[ModuleKind::HeatSink]).flux_diss;
        let two = fitted(&d.hull, &[], &[ModuleKind::HeatSink, ModuleKind::HeatSink]).flux_diss;
        assert!(two > one && two - one < one - d.hull.flux_diss);
    }
}
