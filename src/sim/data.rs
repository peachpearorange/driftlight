//! Static game data: commodities, factions, ship classes, station economies.
//! Plain tables; no behaviour beyond lookups.

use enum_assoc::Assoc;
use glam::Vec3;


// DECISION nine-commodities [inferred]: The economy trades nine goods: raw ore, ice and crystal; refined alloy and fuel; food; and high-value electronics, munitions and biogel.
//   why: enough for a production chain with a few links, few enough to learn.
// DECISION base-prices [default]: Base prices run from 14 cr (ice) to 240 cr (biogel); refined goods are worth several times their inputs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Assoc)]
#[func(pub fn name(self) -> &'static str)]
#[func(pub fn base_price(self) -> f32)]
pub enum Commodity {
    #[assoc(name = "Ore", base_price = 18.0)]
    Ore,
    #[assoc(name = "Ice", base_price = 14.0)]
    Ice,
    #[assoc(name = "Crystal", base_price = 70.0)]
    Crystal,
    #[assoc(name = "Alloy", base_price = 55.0)]
    Alloy,
    #[assoc(name = "Fuel", base_price = 32.0)]
    Fuel,
    #[assoc(name = "Food", base_price = 26.0)]
    Food,
    #[assoc(name = "Electronics", base_price = 120.0)]
    Electronics,
    #[assoc(name = "Munitions", base_price = 90.0)]
    Munitions,
    #[assoc(name = "Biogel", base_price = 240.0)]
    Biogel,
}

impl Commodity {
    pub const ALL: [Commodity; 9] = [
        Commodity::Ore,
        Commodity::Ice,
        Commodity::Crystal,
        Commodity::Alloy,
        Commodity::Fuel,
        Commodity::Food,
        Commodity::Electronics,
        Commodity::Munitions,
        Commodity::Biogel,
    ];
}

// ---- factions & ships (generated; see `faction` and `design`) ---------------

pub use super::design::{Design, DesignKey, ModuleKind, Role, ShipStats, Slot};
pub use super::faction::{Ethos, Faction, FactionId, INDEPENDENT};

// ---- weapons -----------------------------------------------------------------

// DECISION damage-types [deliberate]: Three damage types: kinetic does 1.6x to shields and 0.6x to hull, energy is even, explosive does 0.5x to shields and 1.7x to hull.
//   why: strip shields with slugs, then finish with warheads, so loadouts matter.
/// Damage types trade shield damage against hull damage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Assoc)]
#[func(pub fn vs_shield(self) -> f32)]
#[func(pub fn vs_hull(self) -> f32)]
#[func(pub fn name(self) -> &'static str)]
pub enum DamageType {
    /// Slugs: brutal on shields, glance off plating.
    #[assoc(vs_shield = 1.6, vs_hull = 0.6, name = "KIN")]
    Kinetic,
    /// Even-handed.
    #[assoc(vs_shield = 1.0, vs_hull = 1.0, name = "EN")]
    Energy,
    /// Warheads: splash on shields, gut hulls.
    #[assoc(vs_shield = 0.5, vs_hull = 1.7, name = "HE")]
    Explosive,
}

// Everything about a weapon lives in its one record below: numbers, colour,
// icon family, fitting cost, which stock fits carry it and whether it can turn
// up as a legendary. The machinery (combat, drawing, the HUD) asks about these
// properties and never about a weapon by name, so adding a weapon is one new
// record and removing one is deleting it.

// DECISION weapons-in-one-place [deliberate]: Each weapon is one record holding everything about it; no code outside the weapon table matches on a weapon's name (a test enforces this). Code asks about properties instead: how it delivers its damage, its colour, its icon family, its stock-fit tags.
//   why: the player found a weapon's properties scattered over five files and eleven places, and wanted each weapon readable, changeable and removable in one spot.
//   alt: per-module `match` on the weapon in combat, fitting, loot and the HUD.

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WeaponKind {
    PulseLaser,
    BeamLaser,
    Autocannon,
    Railgun,
    Missiles,
    BoardingPod,
}

/// How a weapon's damage reaches its target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    /// A projectile flying at `speed` for `ttl` seconds.
    Bolt,
    /// Light-speed: lands the moment it's fired, along a beam out to `speed * ttl`.
    Beam,
    /// A self-steering missile on the secondary trigger that eats Munitions.
    Guided,
    /// A self-steering breacher craft carrying combat droids to invade a ship.
    Boarding,
}

/// What colour its shots burn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ShotColor {
    /// The firing faction's lamp colour; always cyan for the player.
    Lamp,
    Fixed(Vec3),
}

/// Which icon the HUD shows for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Laser,
    Cannon,
    Missile,
    Boarding,
}

/// The stock fits that carry a weapon (see `Design::stock_fit`). Each tag is
/// a gun slot the yards fill with the first weapon that carries the tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stock {
    /// The favourite front gun of factions with these ethoses.
    FavouriteOf(&'static [Ethos]),
    /// The favourite front gun of every faction not named elsewhere.
    FavouriteOfOthers,
    /// Couriers', haulers' and miners' gun, and the even back slots of warships.
    Light,
    /// Fighters' back guns, and the odd back slots of warships.
    Brawler,
    /// Gunships' and capitals' missile slot.
    Rack,
    /// Assault gunships' and capitals' boarding pod bay.
    Breacher,
    /// A capital's first gun.
    CapitalLead,
    /// A capital's third gun.
    CapitalThird,
}

#[derive(Clone, Copy, Debug)]
pub struct WeaponStats {
    pub name: &'static str,
    pub blurb: &'static str,
    pub dtype: DamageType,
    pub delivery: Delivery,
    /// Damage per shot (per tick, for a beam).
    pub damage: f32,
    /// Seconds between shots (between ticks, for a beam).
    pub cooldown: f32,
    pub speed: f32,
    pub ttl: f32,
    /// Flux generated per shot.
    pub flux: f32,
    /// Random aim error in radians.
    pub spread: f32,
    pub price: i64,
    pub color: ShotColor,
    pub family: Family,
    /// Fitting cost: powergrid, CPU, internal volume.
    pub fit: (f32, f32, f32),
    pub stock: &'static [Stock],
    /// Can turn up as a legendary in caches and wrecks.
    pub legend: bool,
    /// What a yard swaps it for when a stock fit is over the hull's grid.
    pub trim_to: Option<WeaponKind>,
    /// What stands on the hull socket it's fitted to.
    pub turret: Turret,
}

/// The look of a weapon's mount on the hull.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turret {
    /// Compact turret with twin short emitter barrels.
    TwinEmitter,
    /// Squat housing behind one big focusing lens.
    Lens,
    /// Boxy turret with a rotary barrel cluster.
    Rotary,
    /// Low wedge with two long parallel rails.
    Rails,
    /// Tilted box of launch tubes.
    Launcher,
    /// Cradle holding a small craft.
    Cradle,
}

impl WeaponStats {
    pub fn guided(&self) -> bool {
        matches!(self.delivery, Delivery::Guided | Delivery::Boarding)
    }
    pub fn beam(&self) -> bool {
        self.delivery == Delivery::Beam
    }
    pub fn boarding(&self) -> bool {
        self.delivery == Delivery::Boarding
    }
}

impl WeaponKind {
    pub const ALL: [WeaponKind; 6] = [
        WeaponKind::PulseLaser,
        WeaponKind::BeamLaser,
        WeaponKind::Autocannon,
        WeaponKind::Railgun,
        WeaponKind::Missiles,
        WeaponKind::BoardingPod,
    ];

    /// The first weapon in the table carrying a stock tag.
    pub fn stock(want: impl Fn(&Stock) -> bool) -> Option<WeaponKind> {
        Self::ALL.into_iter().find(|k| k.stats().stock.iter().any(&want))
    }

    /// Every weapon that can turn up as a legendary.
    pub fn legendaries() -> Vec<WeaponKind> {
        Self::ALL.into_iter().filter(|k| k.stats().legend).collect()
    }

    // DECISION weapon-roster [inferred]: Five weapons: an accurate all-round pulse laser, a beam laser, a fast inaccurate autocannon, a slow long-range railgun with big flux cost, and a guided missile rack that costs no flux but eats Munitions.
    //   why: each fills a distinct role on the damage-type and range axes.
    // DECISION beam-laser [deliberate]: The beam laser is a steady golden beam that hits the instant it touches (no travel time, no spread, so no leading), out to 1.5 km. It works in ticks of a tenth of a second, 36 damage a second for 26 flux a second, a little less than the pulse laser's 40 for 35. Its "speed" is a million m/s so the shared range sum (speed x life) gives 1.5 km and leads come out as nothing.
    //   why: the player asked for laser guns like EVE's Amarr lasers: beams of light, not bolts.
    // DECISION bolt-colours [inferred]: Each weapon has a fixed shot colour, except pulse lasers, which burn in the firing faction's lamp colour (the player's always cyan). Legendary shots are tinted gold.
    //   why: tells you at a glance what is shooting, and which shots are yours.
    pub fn stats(self) -> WeaponStats {
        use DamageType::*;
        match self {
            WeaponKind::PulseLaser => WeaponStats {
                name: "Pulse Laser", blurb: "Reliable all-rounder.",
                dtype: Energy, delivery: Delivery::Bolt,
                damage: 8.0, cooldown: 0.2, speed: 1400.0, ttl: 1.0, flux: 7.0, spread: 0.004,
                price: 4_000, color: ShotColor::Lamp, family: Family::Laser, fit: (12.0, 20.0, 1.0),
                stock: &[Stock::FavouriteOfOthers, Stock::Light], legend: true, trim_to: None, turret: Turret::TwinEmitter,
            },
            WeaponKind::BeamLaser => WeaponStats {
                name: "Beam Laser", blurb: "Golden beam. Hits the instant it touches.",
                dtype: Energy, delivery: Delivery::Beam,
                damage: 3.6, cooldown: 0.1, speed: 1.0e6, ttl: 0.0015, flux: 2.6, spread: 0.0,
                price: 9_500, color: ShotColor::Fixed(Vec3::new(1.0, 0.76, 0.32)), family: Family::Laser, fit: (16.0, 24.0, 1.5),
                stock: &[Stock::FavouriteOf(&[Ethos::Collective]), Stock::CapitalThird], legend: true, trim_to: None, turret: Turret::Lens,
            },
            WeaponKind::Autocannon => WeaponStats {
                name: "Autocannon", blurb: "Hosepipe of slugs. Strips shields.",
                dtype: Kinetic, delivery: Delivery::Bolt,
                damage: 4.0, cooldown: 0.08, speed: 1150.0, ttl: 1.0, flux: 3.0, spread: 0.02,
                price: 5_500, color: ShotColor::Fixed(Vec3::new(1.0, 0.8, 0.45)), family: Family::Cannon, fit: (8.0, 15.0, 1.5),
                stock: &[Stock::FavouriteOf(&[Ethos::Pirate, Ethos::Industrial]), Stock::Brawler], legend: true, trim_to: None, turret: Turret::Rotary,
            },
            WeaponKind::Railgun => WeaponStats {
                name: "Railgun", blurb: "Slow, hard, far. Shield breaker.",
                dtype: Kinetic, delivery: Delivery::Bolt,
                damage: 34.0, cooldown: 1.0, speed: 2600.0, ttl: 0.9, flux: 26.0, spread: 0.0,
                price: 14_000, color: ShotColor::Fixed(Vec3::new(0.75, 0.85, 1.0)), family: Family::Cannon, fit: (30.0, 35.0, 2.5),
                stock: &[Stock::FavouriteOf(&[Ethos::Military]), Stock::CapitalLead], legend: true, trim_to: Some(WeaponKind::Autocannon), turret: Turret::Rails,
            },
            WeaponKind::Missiles => WeaponStats {
                name: "Hornet Rack", blurb: "Guided warheads. One Munitions per 4.",
                dtype: Explosive, delivery: Delivery::Guided,
                damage: 48.0, cooldown: 1.6, speed: 420.0, ttl: 6.0, flux: 0.0, spread: 0.05,
                price: 9_000, color: ShotColor::Fixed(Vec3::new(1.0, 0.5, 0.25)), family: Family::Missile, fit: (6.0, 30.0, 2.0),
                stock: &[Stock::Rack], legend: false, trim_to: None, turret: Turret::Launcher,
            },
            // DECISION boarding-pod [deliberate]: A guided breacher craft carrying combat droids. Punches through deflector shields (taking light shield-burn losses if shields are up) and starts an internal deck-by-deck fight against crew and security turrets.
            WeaponKind::BoardingPod => WeaponStats {
                name: "Breacher Pod", blurb: "Launches droid boarding craft to invade ships.",
                dtype: Kinetic, delivery: Delivery::Boarding,
                damage: 6.0, cooldown: 5.5, speed: 300.0, ttl: 9.0, flux: 12.0, spread: 0.04,
                price: 12_500, color: ShotColor::Fixed(Vec3::new(0.45, 0.95, 0.65)), family: Family::Boarding, fit: (10.0, 28.0, 3.0),
                stock: &[Stock::Breacher], legend: false, trim_to: None, turret: Turret::Cradle,
            },
        }
    }
}

// ---- stations & economy -----------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Assoc)]
#[func(pub fn name(self) -> &'static str)]
pub enum StationKind {
    #[assoc(name = "Trade Hub")]
    Hub,
    #[assoc(name = "Refinery")]
    Refinery,
    #[assoc(name = "Shipyard")]
    Shipyard,
    #[assoc(name = "Agri Ring")]
    Farm,
    #[assoc(name = "Foundry")]
    Foundry,
    #[assoc(name = "Mining Outpost")]
    Outpost,
    #[assoc(name = "Pirate Den")]
    Den,
}

/// Per economy tick: consume `inputs`, produce `outputs` (all-or-nothing).
pub struct Recipe {
    pub inputs: &'static [(Commodity, f32)],
    pub outputs: &'static [(Commodity, f32)],
}

use Commodity::*;

impl StationKind {

    // DECISION production-chain [inferred]: Outposts pull ore and ice from nothing; refineries make alloy (from ore) and fuel (from ice); farms grow food from ice or biogel; foundries make electronics and munitions from alloy. Hubs, shipyards and dens only consume. Every station eats food.
    //   why: a chain long enough that goods have to move between stations, which is what traders and the player do.
    //   note: crystal has no producer; it only comes from asteroids.
    pub fn recipes(self) -> &'static [Recipe] {
        match self {
            StationKind::Hub => &[
                Recipe { inputs: &[(Food, 2.0)], outputs: &[] },
                Recipe { inputs: &[(Electronics, 0.4)], outputs: &[] },
                Recipe { inputs: &[(Fuel, 1.0)], outputs: &[] },
            ],
            StationKind::Refinery => &[
                Recipe { inputs: &[(Ore, 3.0)], outputs: &[(Alloy, 1.0)] },
                Recipe { inputs: &[(Ice, 2.0)], outputs: &[(Fuel, 1.0)] },
                Recipe { inputs: &[(Food, 0.5)], outputs: &[] },
            ],
            StationKind::Shipyard => &[
                Recipe { inputs: &[(Alloy, 2.0), (Electronics, 0.5)], outputs: &[] },
                Recipe { inputs: &[(Munitions, 0.5)], outputs: &[] },
                Recipe { inputs: &[(Food, 0.8)], outputs: &[] },
            ],
            StationKind::Farm => &[
                Recipe { inputs: &[(Ice, 1.5)], outputs: &[(Food, 2.5)] },
                Recipe { inputs: &[(Biogel, 0.1)], outputs: &[(Food, 1.0)] },
            ],
            StationKind::Foundry => &[
                Recipe { inputs: &[(Alloy, 1.0), (Crystal, 0.5)], outputs: &[(Electronics, 0.6)] },
                Recipe { inputs: &[(Alloy, 1.0), (Fuel, 0.5)], outputs: &[(Munitions, 0.8)] },
                Recipe { inputs: &[(Food, 0.6)], outputs: &[] },
            ],
            StationKind::Outpost => &[
                Recipe { inputs: &[], outputs: &[(Ore, 1.5), (Ice, 0.8)] },
                Recipe { inputs: &[(Food, 0.6)], outputs: &[] },
            ],
            StationKind::Den => &[
                Recipe { inputs: &[(Munitions, 0.4)], outputs: &[] },
                Recipe { inputs: &[(Food, 0.6)], outputs: &[] },
                Recipe { inputs: &[(Fuel, 0.5)], outputs: &[] },
            ],
        }
    }

    // DECISION station-markets [inferred]: What a station sells depends on its kind: shipyards and foundries sell every weapon and module, hubs sell trader gear, dens sell raider gear, outposts and refineries sell mining gear. Shipyards build every hull role; other stations build the roles that fit them.
    //   why: where you are shapes what you can buy, so travel matters.
    /// Weapons on the outfitting rack.
    pub fn sells_weapons(self) -> &'static [WeaponKind] {
        match self {
            StationKind::Shipyard | StationKind::Foundry => &WeaponKind::ALL,
            StationKind::Hub => &[WeaponKind::PulseLaser, WeaponKind::Autocannon],
            StationKind::Den => &[WeaponKind::Autocannon, WeaponKind::Missiles, WeaponKind::BoardingPod],
            StationKind::Outpost => &[WeaponKind::PulseLaser],
            _ => &[],
        }
    }

    /// Which hull roles the yard here builds.
    pub fn sells_roles(self) -> &'static [Role] {
        match self {
            StationKind::Shipyard => &Role::ALL,
            StationKind::Hub => &[Role::Courier, Role::Hauler],
            StationKind::Outpost => &[Role::Courier, Role::Miner],
            StationKind::Den => &[Role::Fighter, Role::Gunship],
            StationKind::Foundry => &[Role::Gunship, Role::Hauler, Role::Miner],
            _ => &[],
        }
    }

    /// Utility modules on the outfitting rack.
    pub fn sells_modules(self) -> &'static [ModuleKind] {
        use ModuleKind::*;
        match self {
            StationKind::Shipyard | StationKind::Foundry => &ModuleKind::ALL,
            StationKind::Hub => &[ShieldBooster, FluxCapacitor, CargoExpander, Afterburner, SurveyScanner, Analyzer, MicroJumpDrive, HullRepairer, RemoteRepairer],
            StationKind::Den => &[Afterburner, Gyrostabilizer, Nanofiber, HeatSink, SurveyScanner, StasisWebifier, WarpDisruptor],
            StationKind::Outpost | StationKind::Refinery => &[MiningLaser, CargoExpander, ArmorPlate],
            _ => &[],
        }
    }
}

// ---- crew & industry ---------------------------------------------------------

// DECISION crew-roles [inferred]: Four crew roles: pilot, gunner, engineer and prospector (see `flight::effective_stats`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Assoc)]
#[func(pub fn name(self) -> &'static str)]
#[func(pub fn perk(self) -> &'static str)]
pub enum CrewRole {
    #[assoc(name = "Pilot", perk = "+4% speed & turn / skill")]
    Pilot,
    #[assoc(name = "Gunner", perk = "+6% damage / skill")]
    Gunner,
    #[assoc(name = "Engineer", perk = "+10% shields, hull repair")]
    Engineer,
    #[assoc(name = "Prospector", perk = "+12% mining / skill")]
    Prospector,
}

impl CrewRole {
    pub const ALL: [CrewRole; 4] = [CrewRole::Pilot, CrewRole::Gunner, CrewRole::Engineer, CrewRole::Prospector];
}

// DECISION facilities [inferred]: The player can build five kinds of facility, each producing one good from nothing: mining rigs and ice harvesters need no standing; hydroponics, smelters and fab labs cost more and need good standing with the system's owner.
//   why: a late-game money sink and income that grows with reputation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Assoc)]
#[func(pub fn name(self) -> &'static str)]
/// (product, units per second, price, standing required)
#[func(pub fn spec(self) -> (Commodity, f32, i64, f32))]
pub enum FacilityKind {
    #[assoc(name = "Mining Rig", spec = (Ore, 0.6, 16_000, -100.0))]
    MiningRig,
    #[assoc(name = "Ice Harvester", spec = (Ice, 0.7, 14_000, -100.0))]
    IceHarvester,
    #[assoc(name = "Hydroponics Bay", spec = (Food, 0.45, 24_000, 5.0))]
    Hydroponics,
    #[assoc(name = "Smelter", spec = (Alloy, 0.25, 42_000, 10.0))]
    Smelter,
    #[assoc(name = "Fab Lab", spec = (Electronics, 0.12, 70_000, 25.0))]
    FabLab,
}

impl FacilityKind {
    pub const ALL: [FacilityKind; 5] = [FacilityKind::MiningRig, FacilityKind::IceHarvester, FacilityKind::Hydroponics, FacilityKind::Smelter, FacilityKind::FabLab];
}
