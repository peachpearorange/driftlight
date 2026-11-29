//! Static game data: commodities, factions, ship classes, station economies.
//! Plain tables; no behaviour beyond lookups.


// DECISION nine-commodities [inferred]: The economy trades nine goods: raw ore, ice and crystal; refined alloy and fuel; food; and high-value electronics, munitions and biogel.
//   why: enough for a production chain with a few links, few enough to learn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Commodity {
    Ore,
    Ice,
    Crystal,
    Alloy,
    Fuel,
    Food,
    Electronics,
    Munitions,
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
    pub fn name(self) -> &'static str {
        match self {
            Commodity::Ore => "Ore",
            Commodity::Ice => "Ice",
            Commodity::Crystal => "Crystal",
            Commodity::Alloy => "Alloy",
            Commodity::Fuel => "Fuel",
            Commodity::Food => "Food",
            Commodity::Electronics => "Electronics",
            Commodity::Munitions => "Munitions",
            Commodity::Biogel => "Biogel",
        }
    }
    // DECISION base-prices [default]: Base prices run from 14 cr (ice) to 240 cr (biogel); refined goods are worth several times their inputs.
    pub fn base_price(self) -> f32 {
        match self {
            Commodity::Ore => 18.0,
            Commodity::Ice => 14.0,
            Commodity::Crystal => 70.0,
            Commodity::Alloy => 55.0,
            Commodity::Fuel => 32.0,
            Commodity::Food => 26.0,
            Commodity::Electronics => 120.0,
            Commodity::Munitions => 90.0,
            Commodity::Biogel => 240.0,
        }
    }
}

// ---- factions & ships (generated; see `faction` and `design`) ---------------

pub use super::design::{Design, DesignKey, ModuleKind, Role, ShipStats, Slot};
pub use super::faction::{Ethos, Faction, FactionId, INDEPENDENT};

// ---- weapons -----------------------------------------------------------------

// DECISION damage-types [deliberate]: Three damage types: kinetic does 1.6x to shields and 0.6x to hull, energy is even, explosive does 0.5x to shields and 1.7x to hull.
//   why: strip shields with slugs, then finish with warheads, so loadouts matter.
/// Damage types trade shield damage against hull damage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DamageType {
    /// Slugs: brutal on shields, glance off plating.
    Kinetic,
    /// Even-handed.
    Energy,
    /// Warheads: splash on shields, gut hulls.
    Explosive,
}

impl DamageType {
    pub fn vs_shield(self) -> f32 {
        match self {
            DamageType::Kinetic => 1.6,
            DamageType::Energy => 1.0,
            DamageType::Explosive => 0.5,
        }
    }
    pub fn vs_hull(self) -> f32 {
        match self {
            DamageType::Kinetic => 0.6,
            DamageType::Energy => 1.0,
            DamageType::Explosive => 1.7,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            DamageType::Kinetic => "KIN",
            DamageType::Energy => "EN",
            DamageType::Explosive => "HE",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WeaponKind {
    PulseLaser,
    BeamLaser,
    Autocannon,
    Railgun,
    Missiles,
}

#[derive(Clone, Copy, Debug)]
pub struct WeaponStats {
    pub name: &'static str,
    pub blurb: &'static str,
    pub dtype: DamageType,
    pub damage: f32,
    pub cooldown: f32,
    pub speed: f32,
    pub ttl: f32,
    /// Flux generated per shot.
    pub flux: f32,
    /// Random aim error in radians.
    pub spread: f32,
    /// Guided and fired with the secondary trigger; eats Munitions.
    pub guided: bool,
    pub price: i64,
}

impl WeaponKind {
    pub const ALL: [WeaponKind; 5] = [WeaponKind::PulseLaser, WeaponKind::BeamLaser, WeaponKind::Autocannon, WeaponKind::Railgun, WeaponKind::Missiles];

    /// Light-speed: the shot lands the moment it's fired, along a beam.
    pub fn hitscan(self) -> bool {
        self == WeaponKind::BeamLaser
    }

    // DECISION weapon-roster [inferred]: Five weapons: an accurate all-round pulse laser, a beam laser, a fast inaccurate autocannon, a slow long-range railgun with big flux cost, and a guided missile rack that costs no flux but eats Munitions.
    //   why: each fills a distinct role on the damage-type and range axes.
    // DECISION beam-laser [deliberate]: The beam laser is a steady golden beam that hits the instant it touches (no travel time, no spread, so no leading), out to 1.5 km. It works in ticks of a tenth of a second, 36 damage a second for 26 flux a second, a little less than the pulse laser's 40 for 35. Its "speed" is a million m/s so the shared range sum (speed x life) gives 1.5 km and leads come out as nothing.
    //   why: the player asked for laser guns like EVE's Amarr lasers: beams of light, not bolts.
    pub fn stats(self) -> WeaponStats {
        use DamageType::*;
        #[rustfmt::skip]
        let s = |name, blurb, dtype, damage, cooldown, speed, ttl, flux, spread, guided, price| WeaponStats { name, blurb, dtype, damage, cooldown, speed, ttl, flux, spread, guided, price };
        #[rustfmt::skip]
        let st = match self {
            WeaponKind::PulseLaser => s("Pulse Laser", "Reliable all-rounder.", Energy, 8.0, 0.2, 1400.0, 1.0, 7.0, 0.004, false, 4_000),
            WeaponKind::BeamLaser => s("Beam Laser", "Golden beam. Hits the instant it touches.", Energy, 3.6, 0.1, 1.0e6, 0.0015, 2.6, 0.0, false, 9_500),
            WeaponKind::Autocannon => s("Autocannon", "Hosepipe of slugs. Strips shields.", Kinetic, 4.0, 0.08, 1150.0, 1.0, 3.0, 0.02, false, 5_500),
            WeaponKind::Railgun => s("Railgun", "Slow, hard, far. Shield breaker.", Kinetic, 34.0, 1.0, 2600.0, 0.9, 26.0, 0.0, false, 14_000),
            WeaponKind::Missiles => s("Hornet Rack", "Guided warheads. One Munitions per 4.", Explosive, 48.0, 1.6, 420.0, 6.0, 0.0, 0.05, true, 9_000),
        };
        st
    }
}

// ---- stations & economy -----------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StationKind {
    Hub,
    Refinery,
    Shipyard,
    Farm,
    Foundry,
    Outpost,
    Den,
}

/// Per economy tick: consume `inputs`, produce `outputs` (all-or-nothing).
pub struct Recipe {
    pub inputs: &'static [(Commodity, f32)],
    pub outputs: &'static [(Commodity, f32)],
}

use Commodity::*;

impl StationKind {
    pub fn name(self) -> &'static str {
        match self {
            StationKind::Hub => "Trade Hub",
            StationKind::Refinery => "Refinery",
            StationKind::Shipyard => "Shipyard",
            StationKind::Farm => "Agri Ring",
            StationKind::Foundry => "Foundry",
            StationKind::Outpost => "Mining Outpost",
            StationKind::Den => "Pirate Den",
        }
    }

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
            StationKind::Den => &[WeaponKind::Autocannon, WeaponKind::Missiles],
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CrewRole {
    Pilot,
    Gunner,
    Engineer,
    Prospector,
}

impl CrewRole {
    pub const ALL: [CrewRole; 4] = [CrewRole::Pilot, CrewRole::Gunner, CrewRole::Engineer, CrewRole::Prospector];
    pub fn name(self) -> &'static str {
        match self {
            CrewRole::Pilot => "Pilot",
            CrewRole::Gunner => "Gunner",
            CrewRole::Engineer => "Engineer",
            CrewRole::Prospector => "Prospector",
        }
    }
    pub fn perk(self) -> &'static str {
        match self {
            CrewRole::Pilot => "+4% speed & turn / skill",
            CrewRole::Gunner => "+6% damage / skill",
            CrewRole::Engineer => "+10% shields, hull repair",
            CrewRole::Prospector => "+12% mining / skill",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FacilityKind {
    MiningRig,
    IceHarvester,
    Hydroponics,
    Smelter,
    FabLab,
}

impl FacilityKind {
    pub const ALL: [FacilityKind; 5] = [FacilityKind::MiningRig, FacilityKind::IceHarvester, FacilityKind::Hydroponics, FacilityKind::Smelter, FacilityKind::FabLab];
    pub fn name(self) -> &'static str {
        match self {
            FacilityKind::MiningRig => "Mining Rig",
            FacilityKind::IceHarvester => "Ice Harvester",
            FacilityKind::Hydroponics => "Hydroponics Bay",
            FacilityKind::Smelter => "Smelter",
            FacilityKind::FabLab => "Fab Lab",
        }
    }
    // DECISION facilities [inferred]: The player can build five kinds of facility, each producing one good from nothing: mining rigs and ice harvesters need no standing; hydroponics, smelters and fab labs cost more and need good standing with the system's owner.
    //   why: a late-game money sink and income that grows with reputation.
    /// (product, units per second, price, standing required)
    pub fn spec(self) -> (Commodity, f32, i64, f32) {
        match self {
            FacilityKind::MiningRig => (Ore, 0.6, 16_000, -100.0),
            FacilityKind::IceHarvester => (Ice, 0.7, 14_000, -100.0),
            FacilityKind::Hydroponics => (Food, 0.45, 24_000, 5.0),
            FacilityKind::Smelter => (Alloy, 0.25, 42_000, 10.0),
            FacilityKind::FabLab => (Electronics, 0.12, 70_000, 25.0),
        }
    }
}
