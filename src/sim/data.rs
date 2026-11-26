//! Static game data: commodities, factions, ship classes, station economies.
//! Plain tables; no behaviour beyond lookups.

use glam::Vec3;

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

// ---- factions ---------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FactionId(pub u8);

pub const INDEPENDENT: FactionId = FactionId(0);
pub const COMBINE: FactionId = FactionId(1);
pub const PROSPECTORS: FactionId = FactionId(2);
pub const NAVY: FactionId = FactionId(3);
pub const DRIFT: FactionId = FactionId(4);
pub const FACTIONS: [FactionId; 5] = [INDEPENDENT, COMBINE, PROSPECTORS, NAVY, DRIFT];

impl FactionId {
    pub fn name(self) -> &'static str {
        ["Independent", "Aurelian Combine", "Free Prospectors", "Vesper Navy", "Red Drift"][self.0 as usize]
    }
    pub fn short(self) -> &'static str {
        ["IND", "AUR", "FPG", "VSN", "RDR"][self.0 as usize]
    }
    pub fn color(self) -> Vec3 {
        [Vec3::new(0.8, 0.8, 0.8), Vec3::new(0.3, 0.85, 0.78), Vec3::new(1.0, 0.62, 0.2), Vec3::new(0.45, 0.6, 1.0), Vec3::new(1.0, 0.3, 0.3)][self.0 as usize]
    }
    /// Standing between NPC factions, in [-1, 1].
    pub fn relation(self, other: FactionId) -> f32 {
        if self == other {
            return 1.0;
        }
        let (a, b) = if self.0 < other.0 { (self, other) } else { (other, self) };
        match (a, b) {
            (_, DRIFT) => -1.0,
            (COMBINE, NAVY) => 0.6,
            (COMBINE, PROSPECTORS) => 0.1,
            (PROSPECTORS, NAVY) => -0.2,
            (INDEPENDENT, _) => 0.0,
            _ => 0.0,
        }
    }
}

// ---- ships ------------------------------------------------------------------

/// Procedural hull variants per (class, faction).
pub const HULL_VARIANTS: u8 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ShipClass {
    Wren,
    Kestrel,
    Lancer,
    Mule,
    Atlas,
    Prospector,
    Warden,
    Sovereign,
}

/// Hull performance. Shields follow Starsector: raising them turns incoming
/// damage into *flux* (`shield_eff` flux per point of damage); weapons add
/// flux too; the hull sheds `flux_diss` per second. Max out and you overload.
#[derive(Clone, Copy, Debug)]
pub struct ClassStats {
    pub name: &'static str,
    pub blurb: &'static str,
    pub hull: f32,
    pub flux_cap: f32,
    pub flux_diss: f32,
    pub shield_eff: f32,
    pub speed: f32,
    pub accel: f32,
    pub turn: f32,
    pub cargo: u32,
    /// Weapon mounts.
    pub slots: u32,
    /// Damage multiplier (gunnery crew raise it).
    pub gunnery: f32,
    pub mining: f32,
    pub price: i64,
    pub crew: u32,
    /// Standing with the shipyard's faction needed to buy.
    pub rep_req: f32,
    pub radius: f32,
}

impl ShipClass {
    pub const ALL: [ShipClass; 8] =
        [ShipClass::Wren, ShipClass::Kestrel, ShipClass::Lancer, ShipClass::Mule, ShipClass::Atlas, ShipClass::Prospector, ShipClass::Warden, ShipClass::Sovereign];

    pub fn stats(self) -> ClassStats {
        #[rustfmt::skip]
        let s = |name, blurb, hull, flux_cap, flux_diss, shield_eff, speed, accel, turn, cargo, slots, mining, price, crew, rep_req, radius| ClassStats {
            name, blurb, hull, flux_cap, flux_diss, shield_eff, speed, accel, turn, cargo, slots, gunnery: 1.0, mining, price, crew, rep_req, radius,
        };
        #[rustfmt::skip]
        let st = match self {
            ShipClass::Wren => s("Wren", "Nimble courier. Everyone starts somewhere.", 110.0, 180.0, 22.0, 0.9, 95.0, 70.0, 1.8, 20, 1, 1.0, 9_000, 1, -100.0, 5.0),
            ShipClass::Kestrel => s("Kestrel", "Interceptor. Two mounts, no patience.", 150.0, 260.0, 38.0, 0.7, 150.0, 130.0, 2.5, 8, 2, 0.5, 34_000, 1, 0.0, 6.0),
            ShipClass::Lancer => s("Lancer", "Missile frigate. Hits like a freight train, once.", 200.0, 300.0, 34.0, 0.8, 120.0, 95.0, 2.0, 12, 3, 0.4, 58_000, 2, 10.0, 7.5),
            ShipClass::Mule => s("Mule", "Slab-sided hauler with a cavernous hold.", 340.0, 240.0, 26.0, 1.0, 72.0, 32.0, 0.8, 120, 1, 0.6, 46_000, 2, 0.0, 11.0),
            ShipClass::Atlas => s("Atlas", "Bulk freighter. A warehouse with engines.", 620.0, 320.0, 30.0, 1.0, 58.0, 22.0, 0.55, 300, 2, 0.5, 145_000, 3, 15.0, 18.0),
            ShipClass::Prospector => s("Prospector", "Rock-cracker. Heavy beam, armoured nose.", 260.0, 220.0, 26.0, 0.9, 78.0, 42.0, 1.0, 80, 1, 3.0, 42_000, 2, 0.0, 9.0),
            ShipClass::Warden => s("Warden", "Gunship of the line. Four mounts.", 520.0, 700.0, 70.0, 0.6, 105.0, 75.0, 1.3, 30, 4, 0.6, 125_000, 3, 20.0, 12.0),
            ShipClass::Sovereign => s("Sovereign", "A corvette. A statement. A home.", 1400.0, 1600.0, 140.0, 0.5, 88.0, 46.0, 0.75, 160, 6, 2.0, 420_000, 5, 45.0, 22.0),
        };
        st
    }

    /// What this class carries out of the yard.
    pub fn loadout(self, f: FactionId) -> Vec<WeaponKind> {
        use WeaponKind::*;
        let favourite = match f {
            NAVY => Railgun,
            DRIFT | PROSPECTORS => Autocannon,
            _ => PulseLaser,
        };
        match self {
            ShipClass::Wren | ShipClass::Mule | ShipClass::Prospector => vec![PulseLaser],
            ShipClass::Kestrel => vec![favourite, Autocannon],
            ShipClass::Lancer => vec![Missiles, Missiles, PulseLaser],
            ShipClass::Atlas => vec![PulseLaser, PulseLaser],
            ShipClass::Warden => vec![favourite, Autocannon, PulseLaser, Missiles],
            ShipClass::Sovereign => vec![Railgun, favourite, PulseLaser, PulseLaser, Missiles, Missiles],
        }
    }
}

// ---- weapons -----------------------------------------------------------------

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
    pub const ALL: [WeaponKind; 4] = [WeaponKind::PulseLaser, WeaponKind::Autocannon, WeaponKind::Railgun, WeaponKind::Missiles];

    pub fn stats(self) -> WeaponStats {
        use DamageType::*;
        #[rustfmt::skip]
        let s = |name, blurb, dtype, damage, cooldown, speed, ttl, flux, spread, guided, price| WeaponStats { name, blurb, dtype, damage, cooldown, speed, ttl, flux, spread, guided, price };
        #[rustfmt::skip]
        let st = match self {
            WeaponKind::PulseLaser => s("Pulse Laser", "Reliable all-rounder.", Energy, 8.0, 0.2, 1400.0, 1.0, 7.0, 0.004, false, 4_000),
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

    pub fn sells_ships(self) -> &'static [ShipClass] {
        match self {
            StationKind::Shipyard => &ShipClass::ALL,
            StationKind::Hub => &[ShipClass::Wren, ShipClass::Mule],
            StationKind::Outpost => &[ShipClass::Wren, ShipClass::Prospector],
            StationKind::Den => &[ShipClass::Kestrel, ShipClass::Lancer],
            StationKind::Foundry => &[ShipClass::Lancer, ShipClass::Atlas],
            _ => &[],
        }
    }
}

// ---- crew & industry ---------------------------------------------------------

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
