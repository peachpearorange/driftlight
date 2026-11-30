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
use std::rc::Rc;

crate::tweaks! {
    /// How the job bends a design's genome (gene shifts, each in 0..1 units).
    pub struct BendTweaks {
        /// Fighter: length.
        fighter_elong: f32 = -0.1,
        /// Fighter: blades rather than pods.
        fighter_splay: f32 = 0.3,
        /// Fighter: attachments.
        fighter_branch: f32 = 0.15,
        /// Fighter: attachment depth.
        fighter_depth: f32 = -0.2,
        /// Courier: length.
        courier_elong: f32 = 0.12,
        /// Courier: surface detail.
        courier_detail: f32 = -0.1,
        /// Courier: attachment depth.
        courier_depth: f32 = -0.25,
        /// Gunship: attachment depth.
        gunship_depth: f32 = 0.05,
        /// Hauler: length.
        hauler_elong: f32 = 0.15,
        /// Hauler: attachments.
        hauler_branch: f32 = 0.3,
        /// Hauler: blades rather than pods.
        hauler_splay: f32 = -0.4,
        /// Hauler: child size.
        hauler_decay: f32 = 0.15,
        /// Hauler: squareness.
        hauler_square: f32 = 0.15,
        /// Miner: squareness.
        miner_square: f32 = 0.15,
        /// Miner: surface detail.
        miner_detail: f32 = 0.15,
        /// Miner: attachments.
        miner_branch: f32 = 0.1,
        /// Capital: attachment depth.
        capital_depth: f32 = 0.3,
        /// Capital: length.
        capital_elong: f32 = 0.1,
        /// Capital: surface detail.
        capital_detail: f32 = 0.2,
        /// Capital: attachments.
        capital_branch: f32 = 0.1,
        /// Attachment depth added per tier.
        tier_depth: f32 = 0.08,
    }
}

crate::tweaks! {
    /// Gene thresholds that decide which form a genome reads as (checked in this order).
    pub struct FormRuleTweaks {
        /// Disc: length below this.
        disc_elong: f32 = 0.15,
        /// Ring: ring gene above this...
        ring_ring: f32 = 0.72,
        /// ...and symmetry above this.
        ring_sym: f32 = 0.6,
        /// Spindle: strut spread above this...
        spindle_spread: f32 = 0.6,
        /// ...and attachments above this.
        spindle_branch: f32 = 0.35,
        /// Twin: attachments above this...
        twin_branch: f32 = 0.6,
        /// ...splay below this...
        twin_splay: f32 = 0.4,
        /// ...child size above this...
        twin_decay: f32 = 0.55,
        /// ...and symmetry below this.
        twin_sym: f32 = 0.6,
        /// Cluster: attachments above this...
        cluster_branch: f32 = 0.55,
        /// ...splay below this...
        cluster_splay: f32 = 0.4,
        /// ...and rounding above this.
        cluster_round: f32 = 0.5,
        /// Delta: height below this...
        delta_flat: f32 = 0.35,
        /// ...and nose width below this.
        delta_nose: f32 = 0.35,
        /// Block: squareness above this.
        block_square: f32 = 0.7,
    }
}

crate::tweaks! {
    /// How strongly each motif scores from the genes it reads.
    pub struct MotifScoreTweaks {
        /// Attachments read as blades above this splay (else pods).
        blade_splay: f32 = 0.4,
        /// Attachments count only above this branch gene.
        min_branch: f32 = 0.2,
        /// Weight of the sleek (long, plain) score.
        sleek: f32 = 1.3,
        /// Weight of the armoured (square, sharp, tall) score.
        armoured: f32 = 2.0,
        /// Weight of the industrial (detailed, square) score.
        industrial: f32 = 1.4,
        /// Weight of the spined (swept blades, faceted) score.
        spined: f32 = 1.6,
        /// Weight of the winged (splayed blades) score.
        winged: f32 = 0.95,
        /// Weight of the podded (pods along the body) score.
        podded: f32 = 0.9,
        /// Weight of the ringed (the ring gene) score.
        ringed: f32 = 1.2,
        /// Subtracted from the ringed score.
        ringed_offset: f32 = 0.3,
        /// Weight of the organic (round, smooth) score.
        organic: f32 = 1.4,
        /// Weight of the monolithic (square, unbranched) score.
        monolith: f32 = 1.4,
        /// Weight of the chromed (the faction's metal) score.
        chrome: f32 = 1.2,
        /// Weight of the ceramic (plain, wide-nosed) score.
        ceramic: f32 = 0.8,
        /// Weight of the asymmetric (the asymmetry gene) score.
        asymmetric: f32 = 1.1,
        /// Subtracted from the asymmetric score.
        asymmetric_offset: f32 = 0.3,
        /// Weight of the stacked (deep, tall) score.
        stacked: f32 = 1.2,
        /// Weight of the trussed (strut spread) score.
        trussed: f32 = 1.1,
        /// Subtracted from the trussed score.
        trussed_offset: f32 = 0.15,
        /// Weight of the bulbous (round, big children) score.
        bulbous: f32 = 1.6,
        /// Weight of the hammerhead (wide square nose) score.
        hammerhead: f32 = 1.3,
        /// Weight of the crystalline (faceted, sharp, not square) score.
        crystal: f32 = 2.2,
        /// A motif shows when it scores above this.
        threshold: f32 = 0.55,
        /// Most motifs a design shows.
        max: usize = 3,
    }
}

crate::tweaks! {
    /// One tier of a role's baseline hull.
    pub struct HullTweaks {
        /// Collision and gameplay radius, metres.
        radius: f32,
        /// Hull points.
        hull: f32,
        /// Flux capacity.
        flux_cap: f32,
        /// Flux dissipation per second.
        flux_diss: f32,
        /// Top speed, m/s: the drive is sized to hold this against space
        /// friction (its thrust is the base mass times friction at this speed).
        speed: f32,
        /// Turn rate, rad/s.
        turn: f32,
        /// Internal volume, m³.
        hold: f32,
        /// High slots.
        high: u32,
        /// Mid slots.
        mid: u32,
        /// Low slots.
        low: u32,
        /// Powergrid, MW.
        power: f32,
        /// CPU, tf.
        cpu: f32,
        /// Crew.
        crew: u32,
        /// Mining strength.
        mining: f32,
        /// Price, credits.
        price: u32,
        /// Standing needed to buy.
        rep_req: f32,
    }
}

crate::tweaks! {
    /// A role's baseline hulls: light, standard and heavy.
    pub struct RoleTweaks {
        /// Shield efficiency (flux per point absorbed).
        shield_eff: f32,
        light: HullTweaks,
        standard: HullTweaks,
        heavy: HullTweaks,
    }
}

/// One role's row of the baseline table: each stat by tier, as the table
/// has always been written.
type RoleRow = ([f32; 3], [f32; 3], [f32; 3], [f32; 3], f32, [f32; 3], [f32; 3], [f32; 3], [[u32; 3]; 3], [f32; 3], [f32; 3], [u32; 3], [f32; 3], [u32; 3], [f32; 3]);

fn role_row((r, hull, flux, diss, shield_eff, speed, turn, hold, slots, power, cpu, crew, mining, price, rep): RoleRow) -> RoleTweaks {
    let tier = |t: usize| HullTweaks { radius: r[t], hull: hull[t], flux_cap: flux[t], flux_diss: diss[t], speed: speed[t], turn: turn[t], hold: hold[t], high: slots[t][0], mid: slots[t][1], low: slots[t][2], power: power[t], cpu: cpu[t], crew: crew[t], mining: mining[t], price: price[t], rep_req: rep[t] };
    RoleTweaks { shield_eff, light: tier(0), standard: tier(1), heavy: tier(2) }
}

crate::tweaks! {
    /// Baseline hulls per role and tier, before form and motifs bend them.
    pub struct HullTableTweaks {
        courier: RoleTweaks = role_row(([5.0, 6.0, 7.5], [110.0, 150.0, 200.0], [180.0, 230.0, 300.0], [22.0, 28.0, 34.0], 0.9, [100.0, 95.0, 90.0], [0.484, 0.444, 0.404], [24.0, 38.0, 60.0], [[1, 1, 1], [1, 2, 1], [2, 2, 2]], [40.0, 55.0, 75.0], [110.0, 140.0, 180.0], [1, 1, 2], [1.0, 1.0, 1.0], [9_000, 16_000, 26_000], [-100.0, -100.0, 0.0])),
        fighter: RoleTweaks = role_row(([5.5, 6.5, 8.0], [130.0, 160.0, 220.0], [240.0, 280.0, 360.0], [34.0, 40.0, 48.0], 0.7, [160.0, 150.0, 138.0], [1.09, 1.01, 0.892], [12.0, 16.0, 22.0], [[2, 1, 1], [2, 1, 2], [3, 2, 2]], [60.0, 75.0, 100.0], [130.0, 160.0, 200.0], [1, 1, 1], [0.5, 0.5, 0.5], [26_000, 36_000, 52_000], [0.0, 5.0, 10.0])),
        gunship: RoleTweaks = role_row(([7.5, 10.0, 13.0], [220.0, 380.0, 560.0], [320.0, 520.0, 760.0], [36.0, 55.0, 75.0], 0.65, [122.0, 112.0, 102.0], [0.808, 0.644, 0.504], [26.0, 40.0, 55.0], [[3, 2, 2], [4, 2, 3], [5, 3, 3]], [110.0, 160.0, 220.0], [200.0, 260.0, 330.0], [2, 3, 3], [0.5, 0.5, 0.6], [58_000, 95_000, 140_000], [10.0, 15.0, 20.0])),
        hauler: RoleTweaks = role_row(([10.0, 14.0, 19.0], [320.0, 450.0, 650.0], [220.0, 270.0, 330.0], [24.0, 28.0, 32.0], 1.0, [75.0, 65.0, 56.0], [0.344, 0.282, 0.222], [120.0, 200.0, 330.0], [[1, 1, 2], [1, 2, 3], [2, 2, 4]], [60.0, 80.0, 110.0], [140.0, 170.0, 210.0], [2, 2, 3], [0.6, 0.6, 0.6], [42_000, 80_000, 150_000], [0.0, 5.0, 15.0])),
        miner: RoleTweaks = role_row(([8.0, 9.5, 12.0], [230.0, 280.0, 360.0], [200.0, 240.0, 300.0], [24.0, 28.0, 34.0], 0.9, [80.0, 76.0, 70.0], [0.424, 0.384, 0.344], [80.0, 105.0, 150.0], [[1, 2, 1], [1, 2, 2], [2, 3, 2]], [70.0, 90.0, 120.0], [160.0, 200.0, 240.0], [2, 2, 3], [2.6, 3.0, 3.8], [38_000, 48_000, 72_000], [-100.0, 0.0, 5.0])),
        capital: RoleTweaks = role_row(([18.0, 22.0, 27.0], [1100.0, 1400.0, 1900.0], [1300.0, 1600.0, 2100.0], [110.0, 140.0, 180.0], 0.5, [92.0, 88.0, 80.0], [0.344, 0.302, 0.262], [150.0, 180.0, 230.0], [[5, 3, 3], [6, 3, 4], [7, 4, 5]], [420.0, 520.0, 680.0], [520.0, 620.0, 780.0], [4, 5, 6], [2.0, 2.0, 2.2], [320_000, 420_000, 580_000], [35.0, 45.0, 55.0])),
    }
}

crate::tweaks! {
    /// Multipliers a form or motif applies to a hull.
    pub struct ModTweaks {
        /// Hull points.
        hull: f32 = 1.0,
        /// Drive thrust.
        thrust: f32 = 1.0,
        /// Turn rate.
        turn: f32 = 1.0,
        /// Internal volume.
        hold: f32 = 1.0,
        /// Flux capacity.
        flux_cap: f32 = 1.0,
        /// Flux dissipation.
        flux_diss: f32 = 1.0,
        /// Shield efficiency (lower absorbs better).
        shield: f32 = 1.0,
        /// Powergrid.
        power: f32 = 1.0,
        /// CPU.
        cpu: f32 = 1.0,
        /// Mass.
        mass: f32 = 1.0,
        /// Signature radius.
        sig: f32 = 1.0,
        /// Price.
        price: f32 = 1.0,
    }
}

crate::tweaks! {
    /// What each hull form does to the stats.
    pub struct FormModTweaks {
        spine: ModTweaks,
        twin: ModTweaks = ModTweaks { hold: 1.1, turn: 0.95, power: 1.05, ..ModTweaks::default() },
        ring: ModTweaks = ModTweaks { flux_cap: 1.1, turn: 0.94, cpu: 1.05, ..ModTweaks::default() },
        delta: ModTweaks = ModTweaks { thrust: 1.1, turn: 1.06, hold: 0.88, sig: 0.9, ..ModTweaks::default() },
        block: ModTweaks = ModTweaks { hull: 1.1, hold: 1.12, mass: 1.15, ..ModTweaks::default() },
        spindle: ModTweaks = ModTweaks { hull: 0.92, mass: 0.85, sig: 0.85, ..ModTweaks::default() },
        disc: ModTweaks = ModTweaks { shield: 0.92, turn: 1.08, thrust: 0.92, sig: 1.15, ..ModTweaks::default() },
        cluster: ModTweaks = ModTweaks { hull: 1.05, flux_diss: 1.08, thrust: 0.95, ..ModTweaks::default() },
    }
}

crate::tweaks! {
    /// What each motif does to the stats.
    pub struct MotifModTweaks {
        sleek: ModTweaks = ModTweaks { thrust: 1.3, hull: 0.9, hold: 0.9, sig: 0.9, price: 1.08, ..ModTweaks::default() },
        armoured: ModTweaks = ModTweaks { hull: 1.3, mass: 1.25, price: 1.1, ..ModTweaks::default() },
        industrial: ModTweaks = ModTweaks { hold: 1.25, hull: 1.05, thrust: 0.9, price: 0.9, ..ModTweaks::default() },
        spined: ModTweaks = ModTweaks { flux_diss: 1.05, sig: 1.1, price: 1.05, ..ModTweaks::default() },
        winged: ModTweaks = ModTweaks { turn: 1.12, sig: 1.1, ..ModTweaks::default() },
        podded: ModTweaks = ModTweaks { thrust: 1.25, power: 0.95, ..ModTweaks::default() },
        ringed: ModTweaks = ModTweaks { flux_cap: 1.15, power: 1.1, ..ModTweaks::default() },
        organic: ModTweaks = ModTweaks { flux_diss: 1.15, hull: 0.95, ..ModTweaks::default() },
        monolith: ModTweaks = ModTweaks { hull: 1.15, cpu: 1.1, turn: 0.9, mass: 1.2, ..ModTweaks::default() },
        chrome: ModTweaks = ModTweaks { shield: 0.9, price: 1.15, ..ModTweaks::default() },
        ceramic: ModTweaks = ModTweaks { flux_diss: 1.1, hull: 0.95, ..ModTweaks::default() },
        asymmetric: ModTweaks = ModTweaks { turn: 1.05, price: 0.9, ..ModTweaks::default() },
        stacked: ModTweaks = ModTweaks { hold: 1.15, mass: 1.1, ..ModTweaks::default() },
        trussed: ModTweaks = ModTweaks { hold: 1.2, hull: 0.88, mass: 0.85, price: 0.88, ..ModTweaks::default() },
        bulbous: ModTweaks = ModTweaks { flux_cap: 1.12, hold: 1.1, sig: 1.15, ..ModTweaks::default() },
        hammerhead: ModTweaks = ModTweaks { hull: 1.1, turn: 0.94, ..ModTweaks::default() },
        crystal: ModTweaks = ModTweaks { power: 1.15, cpu: 1.1, price: 1.2, ..ModTweaks::default() },
    }
}

crate::tweaks! {
    /// Chances and bonuses that bend a design's slot layout.
    pub struct SlotTweaks {
        /// Chance a spined warship gains a high slot.
        spined_high: f32 = 0.6,
        /// Powergrid multiplier that comes with it.
        spined_power: f32 = 1.08,
        /// Chance an industrial or stacked hull gains a low slot.
        deck_low: f32 = 0.6,
        /// Chance a monolithic hull gains a mid slot.
        monolith_mid: f32 = 0.6,
        /// Chance a hull trades a mid for a low or back.
        lean: f32 = 0.25,
        /// Of those, the chance it trades a mid away.
        lean_to_low: f32 = 0.5,
    }
}

crate::tweaks! {
    /// Builders' price multipliers by temperament.
    pub struct WealthTweaks {
        /// Mercantile builders.
        mercantile: f32 = 1.08,
        /// Pirate builders.
        pirate: f32 = 0.85,
        /// Industrial builders.
        industrial: f32 = 0.92,
    }
}

crate::tweaks! {
    /// What a module costs to fit.
    pub struct FitTweaks {
        /// Powergrid, MW.
        power: f32,
        /// CPU, tf.
        cpu: f32,
        /// Volume taken from the hold, m³.
        volume: f32,
        /// Price, credits.
        price: u32,
    }
}

crate::tweaks! {
    /// Each module's fitting costs.
    pub struct FittingTweaks {
        shield_booster: FitTweaks = FitTweaks { power: 15.0, cpu: 30.0, volume: 1.5, price: 6_000 },
        flux_capacitor: FitTweaks = FitTweaks { power: 5.0, cpu: 15.0, volume: 2.0, price: 4_500 },
        afterburner: FitTweaks = FitTweaks { power: 20.0, cpu: 20.0, volume: 2.5, price: 5_000 },
        mining_laser: FitTweaks = FitTweaks { power: 10.0, cpu: 25.0, volume: 2.0, price: 7_000 },
        armor_plate: FitTweaks = FitTweaks { power: 2.0, cpu: 5.0, volume: 4.0, price: 4_000 },
        heat_sink: FitTweaks = FitTweaks { power: 3.0, cpu: 10.0, volume: 1.5, price: 5_500 },
        cargo_expander: FitTweaks = FitTweaks { power: 0.0, cpu: 5.0, volume: 0.0, price: 3_000 },
        gyrostabilizer: FitTweaks = FitTweaks { power: 2.0, cpu: 15.0, volume: 1.0, price: 6_500 },
        nanofiber: FitTweaks = FitTweaks { power: 0.0, cpu: 10.0, volume: 0.5, price: 4_000 },
        power_relay: FitTweaks = FitTweaks { power: 0.0, cpu: 15.0, volume: 1.0, price: 5_000 },
        survey_scanner: FitTweaks = FitTweaks { power: 6.0, cpu: 30.0, volume: 1.0, price: 5_500 },
        analyzer: FitTweaks = FitTweaks { power: 4.0, cpu: 30.0, volume: 1.0, price: 6_000 },
        stasis_webifier: FitTweaks = FitTweaks { power: 8.0, cpu: 20.0, volume: 1.0, price: 6_000 },
        warp_disruptor: FitTweaks = FitTweaks { power: 6.0, cpu: 20.0, volume: 1.0, price: 5_500 },
        micro_jump_drive: FitTweaks = FitTweaks { power: 18.0, cpu: 20.0, volume: 3.0, price: 9_000 },
        remote_repairer: FitTweaks = FitTweaks { power: 12.0, cpu: 25.0, volume: 1.5, price: 7_500 },
        hull_repairer: FitTweaks = FitTweaks { power: 5.0, cpu: 15.0, volume: 1.5, price: 6_500 },
    }
}

crate::tweaks! {
    /// Active modules' reach, upkeep and cooldowns.
    pub struct ActivationTweaks {
        /// Afterburner: flux per second while lit.
        afterburner_flux: f32 = 5.0,
        /// Stasis web: range, metres.
        web_range: f32 = 2_500.0,
        /// Stasis web: flux per second.
        web_flux: f32 = 3.0,
        /// Warp disruptor: range, metres.
        disruptor_range: f32 = 4_000.0,
        /// Warp disruptor: flux per second.
        disruptor_flux: f32 = 2.5,
        /// Remote repairer: range, metres.
        remote_repair_range: f32 = 2_000.0,
        /// Remote repairer: flux per second.
        remote_repair_flux: f32 = 5.0,
        /// Micro jump drive: cooldown, seconds.
        micro_jump_cooldown: f32 = 45.0,
        /// Micro jump drive: flux per jump.
        micro_jump_flux: f32 = 25.0,
        /// Hull repairer: cooldown, seconds.
        hull_repairer_cooldown: f32 = 30.0,
        /// Hull repairer: flux per use.
        hull_repairer_flux: f32 = 20.0,
    }
}

crate::tweaks! {
    /// What one full-strength copy of each passive module does (shares).
    pub struct EffectTweaks {
        /// Shield booster: flux per point absorbed taken off.
        shield_booster: f32 = 0.2,
        /// Flux capacitor: flux capacity added.
        flux_capacitor: f32 = 0.25,
        /// Afterburner: thrust added just by being fitted.
        afterburner_thrust: f32 = 0.1,
        /// Mining laser: mining yield added.
        mining_laser: f32 = 0.6,
        /// Armour plate: base hull added.
        armor_hull: f32 = 0.25,
        /// Armour plate: base mass added per plate (no stacking penalty).
        armor_mass: f32 = 0.08,
        /// Heat sink: flux dissipation added.
        heat_sink: f32 = 0.2,
        /// Cargo expander: base hold added.
        cargo_hold: f32 = 0.3,
        /// Cargo expander: hull taken off.
        cargo_hull: f32 = 0.08,
        /// Gyrostabilizer: weapon damage added.
        gyrostabilizer: f32 = 0.1,
        /// Gyrostabilizer: torque added.
        gyrostabilizer_torque: f32 = 0.2,
        /// Nanofiber frame: turn rate added.
        nanofiber_turn: f32 = 0.12,
        /// Nanofiber frame: thrust added.
        nanofiber_thrust: f32 = 0.08,
        /// Nanofiber frame: torque added.
        nanofiber_torque: f32 = 0.1,
        /// Nanofiber frame: hull taken off.
        nanofiber_hull: f32 = 0.05,
        /// Power relay: powergrid added.
        power_relay: f32 = 0.12,
        /// Survey scanner: probe strength added.
        survey_scanner: f32 = 1.0,
        /// Relic analyzer: cracking speed added.
        analyzer: f32 = 1.0,
    }
}

crate::tweaks! {
    /// What repeated copies of a module are worth (the first is worth 1).
    pub struct StackingTweaks {
        /// The second copy.
        second: f32 = 0.87,
        /// The third copy.
        third: f32 = 0.57,
        /// The fourth copy.
        fourth: f32 = 0.28,
        /// The fifth copy.
        fifth: f32 = 0.1,
        /// Every copy after the fifth.
        rest: f32 = 0.05,
    }
}

crate::tweaks! {
    /// How long each role's light hull takes to spin up from rest to its top
    /// turn rate, seconds; this sets its torque. Heavier variants (forms,
    /// armour) take longer, as their mass grows and the torque doesn't.
    pub struct SpinUpTweaks {
        courier: f32 = 0.5,
        fighter: f32 = 0.3,
        gunship: f32 = 0.8,
        hauler: f32 = 1.5,
        miner: f32 = 1.2,
        capital: f32 = 3.0,
        /// Each tier above light multiplies the spin-up time by this.
        per_tier: f32 = 1.25,
    }
}

crate::tweaks! {
    pub struct Tweaks {
        /// How far each design's genome strays from its faction's.
        mutation: f32 = 0.09,
        /// Lowest random multiplier on a design's main stats.
        jitter_min: f32 = 0.93,
        /// Highest random multiplier on a design's main stats.
        jitter_max: f32 = 1.07,
        /// Lowest random multiplier on a design's radius.
        radius_jitter_min: f32 = 0.95,
        /// Highest random multiplier on a design's radius.
        radius_jitter_max: f32 = 1.06,
        /// Mass per cubic metre of radius, tonnes.
        mass_per_r3: f32 = 4.0,
        /// Signature radius per metre of radius.
        sig_per_radius: f32 = 3.0,
        /// Chance a model name is a role word rather than made-up syllables.
        name_word: f32 = 0.55,
        /// Game days per design generation.
        generation_days: u32 = 4,
        bend: BendTweaks,
        forms: FormRuleTweaks,
        motif_score: MotifScoreTweaks,
        hulls: HullTableTweaks,
        spin_up: SpinUpTweaks,
        form_mods: FormModTweaks,
        motif_mods: MotifModTweaks,
        slots: SlotTweaks,
        wealth: WealthTweaks,
        fittings: FittingTweaks,
        activation: ActivationTweaks,
        effects: EffectTweaks,
        stacking: StackingTweaks,
    }
}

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
    // DECISION role-bends-genome [deliberate]: The role nudges a design's genome: fighters toward blades, haulers toward pods and boxes, capitals toward depth and detail, couriers toward long and plain. Higher tiers grow deeper (tweak: design.bend).
    //   why: a faction's hauler and fighter still look related, but each reads as its job.
    /// The job bends the shape: haulers grow pods, fighters blades, capitals depth.
    pub fn for_role(self, role: Role, tier: u8) -> Genome {
        let k = crate::tweak::tweaks().design.bend.clone();
        let g = match role {
            Role::Fighter => self.nudge(ELONG, k.fighter_elong).nudge(SPLAY, k.fighter_splay).nudge(BRANCH, k.fighter_branch).nudge(DEPTH, k.fighter_depth),
            Role::Courier => self.nudge(ELONG, k.courier_elong).nudge(DETAIL, k.courier_detail).nudge(DEPTH, k.courier_depth),
            Role::Gunship => self.nudge(DEPTH, k.gunship_depth),
            Role::Hauler => self.nudge(ELONG, k.hauler_elong).nudge(BRANCH, k.hauler_branch).nudge(SPLAY, k.hauler_splay).nudge(DECAY, k.hauler_decay).nudge(SQUARE, k.hauler_square),
            Role::Miner => self.nudge(SQUARE, k.miner_square).nudge(DETAIL, k.miner_detail).nudge(BRANCH, k.miner_branch),
            Role::Capital => self.nudge(DEPTH, k.capital_depth).nudge(ELONG, k.capital_elong).nudge(DETAIL, k.capital_detail).nudge(BRANCH, k.capital_branch),
        };
        g.nudge(DEPTH, k.tier_depth * tier as f32)
    }
    /// The hull form this genome reads as.
    pub fn form(&self) -> Form {
        let x = |i| self.get(i);
        let k = crate::tweak::tweaks().design.forms.clone();
        if x(ELONG) < k.disc_elong {
            Form::Disc
        } else if x(RING) > k.ring_ring && x(SYM) > k.ring_sym {
            Form::Ring
        } else if x(SPREAD) > k.spindle_spread && x(BRANCH) > k.spindle_branch {
            Form::Spindle
        } else if x(BRANCH) > k.twin_branch && x(SPLAY) < k.twin_splay && x(DECAY) > k.twin_decay && x(SYM) < k.twin_sym {
            Form::Twin
        } else if x(BRANCH) > k.cluster_branch && x(SPLAY) < k.cluster_splay && x(ROUND) > k.cluster_round {
            Form::Cluster
        } else if x(FLAT) < k.delta_flat && x(NOSE) < k.delta_nose {
            Form::Delta
        } else if x(SQUARE) > k.block_square {
            Form::Block
        } else {
            Form::Spine
        }
    }
    /// The motifs this genome shows, strongest first (one to three).
    pub fn motifs(&self, metal: f32) -> Vec<Motif> {
        let x = |i| self.get(i);
        let k = crate::tweak::tweaks().design.motif_score.clone();
        let blades = x(SPLAY) > k.blade_splay && x(BRANCH) > k.min_branch;
        let pods = x(SPLAY) <= k.blade_splay && x(BRANCH) > k.min_branch;
        let mut scored = [
            (Motif::Sleek, x(ELONG) * (1.0 - x(DETAIL)) * k.sleek),
            (Motif::Armoured, x(SQUARE) * (1.0 - x(ROUND)) * x(FLAT) * k.armoured),
            (Motif::Industrial, x(DETAIL) * x(SQUARE) * k.industrial),
            (Motif::Spined, if blades { x(SWEEP) * (1.0 - x(FACETS)) * k.spined } else { 0.0 }),
            (Motif::Winged, if blades { x(SPLAY) * k.winged } else { 0.0 }),
            (Motif::Podded, if pods { (1.0 - x(SPLAY)) * k.podded } else { 0.0 }),
            (Motif::Ringed, x(RING) * k.ringed - k.ringed_offset),
            (Motif::Organic, x(ROUND) * x(FACETS) * k.organic),
            (Motif::Monolith, x(SQUARE) * (1.0 - x(BRANCH)) * k.monolith),
            (Motif::Chrome, metal * k.chrome),
            (Motif::Ceramic, (1.0 - x(DETAIL)) * x(NOSE) * k.ceramic),
            (Motif::Asymmetric, x(ASYM) * k.asymmetric - k.asymmetric_offset),
            (Motif::Stacked, x(DEPTH) * x(FLAT) * k.stacked),
            (Motif::Trussed, x(SPREAD) * k.trussed - k.trussed_offset),
            (Motif::Bulbous, x(ROUND) * x(DECAY) * k.bulbous),
            (Motif::Hammerhead, x(NOSE) * x(SQUARE) * k.hammerhead),
            (Motif::Crystal, (1.0 - x(FACETS)) * (1.0 - x(ROUND)) * (1.0 - x(SQUARE)) * k.crystal),
        ];
        scored.sort_by(|a, b| b.1.total_cmp(&a.1));
        // DECISION motif-threshold [default]: A design shows up to three motifs scoring above 0.55, and always at least one (tweaks: design.motif_score.max, design.motif_score.threshold).
        let mut v: Vec<Motif> = scored.iter().take(k.max).filter(|m| m.1 > k.threshold).map(|m| m.0).collect();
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
    /// Drive thrust, kN (tonnes × m/s²): acceleration is this over mass,
    /// less space friction, so heavier ships are slower off the mark and
    /// top out lower.
    pub thrust: f32,
    pub turn: f32,
    /// How hard the ship can twist itself, t·m²/s² (angular acceleration is
    /// this over mass × radius²).
    pub torque: f32,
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
    static CACHE: RefCell<crate::tweak::Fresh<DesignKey, Rc<Design>>> = RefCell::new(crate::tweak::Fresh::new());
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
    let word = if g.chance(crate::tweak::tweaks().design.name_word) {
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

// DECISION hull-turn-rates [deliberate]: Every hull turns at about 40% of its old rate: 5.6 times what mouse steering used to give at the edge of the aim circle. Couriers (the starter hull among them) turn at 0.484 rad/s at tier 0 (about 28 degrees a second), fighters at 1.09, capitals at 0.344, before form and motif adjustments (tweak: design.hulls.*.turn).
//   why: the player found the starter ship turned too fast, and then wanted the turn they got with the mouse at the edge of the aim circle to be every ship's top turn rate, then for 40% more, then for twice that, twice over.
//   alt: couriers at 1.2 / 1.1 / 1.0 rad/s, and before that 1.9 / 1.75 / 1.6.
// DECISION role-baselines [default]: Every role and tier has a hand-set baseline (radius, hull, flux, speed, hold, slots, powergrid, CPU, crew, price and standing to buy) that the form and motifs then bend (tweak: design.hulls).
//   why: the tables are where balance lives; everything generated varies around them.
/// Baseline per role and tier.
fn baseline(k: &Tweaks, role: Role, tier: u8) -> HullStats {
    let r = match role {
        Role::Courier => &k.hulls.courier,
        Role::Fighter => &k.hulls.fighter,
        Role::Gunship => &k.hulls.gunship,
        Role::Hauler => &k.hulls.hauler,
        Role::Miner => &k.hulls.miner,
        Role::Capital => &k.hulls.capital,
    };
    let &HullTweaks { radius, hull, flux_cap, flux_diss, speed, turn, hold, high, mid, low, power, cpu, crew, mining, price, rep_req } = match tier.min(2) {
        0 => &r.light,
        1 => &r.standard,
        _ => &r.heavy,
    };
    let mass = k.mass_per_r3 * radius.powi(3);
    let s = &k.spin_up;
    let spin_up = match role {
        Role::Courier => s.courier,
        Role::Fighter => s.fighter,
        Role::Gunship => s.gunship,
        Role::Hauler => s.hauler,
        Role::Miner => s.miner,
        Role::Capital => s.capital,
    } * s.per_tier.powi(tier.min(2) as i32);
    let torque = mass * radius * radius * turn / spin_up.max(0.01);
    let thrust = mass * crate::sim::flight::drag(&crate::tweak::tweaks().flight.drag, speed);
    HullStats { radius, mass, sig: radius * k.sig_per_radius, hull, flux_cap, flux_diss, shield_eff: r.shield_eff, thrust, turn, torque, hold, high, mid, low, power, cpu, crew, mining, price: price as i64, rep_req }
}

// DECISION shape-stat-mods [deliberate]: Forms and motifs multiply stats by a few percent each: armoured hulls are tough and heavy, trussed ones roomy, light and fragile, winged ones turn, sleek and podded ones have more thrust, ringed ones hold more flux, crystalline ones have more power (tweaks: design.form_mods, design.motif_mods).
//   why: shape choices have consequences, and stacking several small effects gives each design a personality.
//   alt: speed and acceleration multipliers of their own; since ships got thrust and mass, the old speed penalties of heavy shapes (block, armoured, stacked) and bonus of the light spindle come from their mass instead.
fn form_mods(k: &FormModTweaks, f: Form) -> &ModTweaks {
    match f {
        Form::Spine => &k.spine,
        Form::Twin => &k.twin,
        Form::Ring => &k.ring,
        Form::Delta => &k.delta,
        Form::Block => &k.block,
        Form::Spindle => &k.spindle,
        Form::Disc => &k.disc,
        Form::Cluster => &k.cluster,
    }
}

fn motif_mods(k: &MotifModTweaks, m: Motif) -> &ModTweaks {
    match m {
        Motif::Sleek => &k.sleek,
        Motif::Armoured => &k.armoured,
        Motif::Industrial => &k.industrial,
        Motif::Spined => &k.spined,
        Motif::Winged => &k.winged,
        Motif::Podded => &k.podded,
        Motif::Ringed => &k.ringed,
        Motif::Organic => &k.organic,
        Motif::Monolith => &k.monolith,
        Motif::Chrome => &k.chrome,
        Motif::Ceramic => &k.ceramic,
        Motif::Asymmetric => &k.asymmetric,
        Motif::Stacked => &k.stacked,
        Motif::Trussed => &k.trussed,
        Motif::Bulbous => &k.bulbous,
        Motif::Hammerhead => &k.hammerhead,
        Motif::Crystal => &k.crystal,
    }
}

impl Design {
    /// The design behind `key`. Pure; memoized per thread.
    pub fn of(key: DesignKey) -> Rc<Design> {
        CACHE.with(|c| c.borrow_mut().get(&key)).unwrap_or_else(|| {
            let d = Rc::new(Design::generate(key));
            CACHE.with(|c| c.borrow_mut().put(key, d))
        })
    }

    fn generate(key: DesignKey) -> Design {
        let f = Faction::of(key.faction);
        let tw = crate::tweak::tweaks();
        let k = &tw.design;
        let mut g = Gen::seeded(mix64(key.seed as u64 ^ (key.faction.0 as u64) << 32 ^ (key.role as u64) << 48 ^ (key.tier as u64) << 56));
        // The faction's genome, mutated a little, bent by the job.
        let genome = f.language.genome.mutate(&mut g, k.mutation).for_role(key.role, key.tier);
        let form = genome.form();
        let motifs = genome.motifs(f.language.metal);

        let mut h = baseline(k, key.role, key.tier);
        let jit = |g: &mut Gen| g.range(k.jitter_min, k.jitter_max);
        let mods = std::iter::once(form_mods(&k.form_mods, form)).chain(motifs.iter().map(|&m| motif_mods(&k.motif_mods, m)));
        let mut price = 1.0;
        for m in mods {
            h.hull *= m.hull;
            h.thrust *= m.thrust;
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
        // DECISION stat-jitter [default]: On top of shape, each design's main stats are jittered by up to 7% (tweaks: design.jitter_min, design.jitter_max).
        h.hull *= jit(&mut g);
        h.thrust *= jit(&mut g);
        h.turn *= jit(&mut g);
        h.hold = (h.hold * jit(&mut g)).round();
        h.flux_cap *= jit(&mut g);
        h.power = (h.power * jit(&mut g)).round();
        h.cpu = (h.cpu * jit(&mut g)).round();
        h.radius *= g.range(k.radius_jitter_min, k.radius_jitter_max);
        // DECISION slot-bending [inferred]: Motifs can change the slot layout: spined warships may gain a high slot, industrial or stacked hulls a low, monolithic ones a mid, and a quarter of hulls trade a mid for a low or back (tweak: design.slots).
        //   why: every hull has a lean, so fitting choices differ between designs of the same class.
        // Slot layout bends with the motifs.
        let sl = &k.slots;
        let warlike = matches!(key.role, Role::Fighter | Role::Gunship | Role::Capital);
        if motifs.contains(&Motif::Spined) && warlike && g.chance(sl.spined_high) {
            h.high += 1;
            h.power *= sl.spined_power;
        }
        if motifs.iter().any(|m| matches!(m, Motif::Industrial | Motif::Stacked)) && g.chance(sl.deck_low) {
            h.low += 1;
        }
        if motifs.contains(&Motif::Monolith) && g.chance(sl.monolith_mid) {
            h.mid += 1;
        }
        if g.chance(sl.lean) {
            // Trade a mid for a low or the reverse: every hull has a lean.
            if h.mid > 1 && g.chance(sl.lean_to_low) {
                h.mid -= 1;
                h.low += 1;
            } else if h.low > 1 {
                h.low -= 1;
                h.mid += 1;
            }
        }
        // DECISION builder-pricing [inferred]: Mercantile factions charge 8% more for their ships, industrial ones 8% less and pirates 15% less (tweak: design.wealth).
        // Wealthy builders charge for it.
        let wealth = match f.ethos {
            Ethos::Mercantile => k.wealth.mercantile,
            Ethos::Pirate => k.wealth.pirate,
            Ethos::Industrial => k.wealth.industrial,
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
        let tw = crate::tweak::tweaks();
        let f = &tw.design.fittings;
        #[rustfmt::skip]
        let (name, blurb, slot, fit) = match self {
            ModuleKind::ShieldBooster => ("Shield Booster", "-20% flux per point absorbed.", Mid, &f.shield_booster),
            ModuleKind::FluxCapacitor => ("Flux Capacitor", "+25% flux capacity.", Mid, &f.flux_capacitor),
            ModuleKind::Afterburner => ("Afterburner", "Toggle: 2.5x thrust (about 1.6x top speed); burns flux.", Mid, &f.afterburner),
            ModuleKind::MiningLaser => ("Mining Laser", "+60% mining yield.", Mid, &f.mining_laser),
            ModuleKind::ArmorPlate => ("Armor Plate", "+25% hull; heavier.", Low, &f.armor_plate),
            ModuleKind::HeatSink => ("Heat Sink", "+20% flux dissipation.", Low, &f.heat_sink),
            ModuleKind::CargoExpander => ("Cargo Expander", "+30% hold; -8% hull.", Low, &f.cargo_expander),
            ModuleKind::Gyrostabilizer => ("Gyrostabilizer", "+10% weapon damage, +20% torque.", Low, &f.gyrostabilizer),
            ModuleKind::Nanofiber => ("Nanofiber Frame", "+12% turn, +10% torque, +8% thrust; -5% hull.", Low, &f.nanofiber),
            ModuleKind::PowerRelay => ("Power Relay", "+12% powergrid.", Low, &f.power_relay),
            ModuleKind::SurveyScanner => ("Survey Scanner", "Resolves signatures 2x faster.", Mid, &f.survey_scanner),
            ModuleKind::Analyzer => ("Relic Analyzer", "Cracks caches 2x faster, safer.", Mid, &f.analyzer),
            ModuleKind::StasisWebifier => ("Stasis Webifier", "Targeted: halves target's speed. 2.5 km.", Mid, &f.stasis_webifier),
            ModuleKind::WarpDisruptor => ("Warp Disruptor", "Targeted: no warp or jump. 4 km.", Mid, &f.warp_disruptor),
            ModuleKind::MicroJumpDrive => ("Micro Jump Drive", "One-off: blink 6 km ahead. 45 s.", Mid, &f.micro_jump_drive),
            ModuleKind::RemoteRepairer => ("Remote Repairer", "Targeted: mends a friend's hull. 2 km.", Mid, &f.remote_repairer),
            ModuleKind::HullRepairer => ("Hull Repairer", "One-off: +25% hull. 30 s.", Low, &f.hull_repairer),
        };
        let &FitTweaks { power, cpu, volume, price } = fit;
        ModuleStats { name, blurb, slot, power, cpu, volume, price: price as i64 }
    }
    // DECISION module-activation [deliberate]: Modules are passive, toggled (afterburner), targeted (web, disruptor, remote repairer) or one-off with a cooldown (micro jump drive, hull repairer). Active ones sit on the numbered hotbar beside the gun group, missiles and the mining beam; toggles and targeted modules burn flux while on.
    //   why: the player asked for EVE-like modules used from a numbered hotbar: some toggles, some targeted, some one-off.
    pub fn activation(self) -> Activation {
        let k = crate::tweak::tweaks().design.activation.clone();
        match self {
            ModuleKind::Afterburner => Activation::Toggle { flux: k.afterburner_flux },
            ModuleKind::StasisWebifier => Activation::Targeted { range: k.web_range, flux: k.web_flux },
            ModuleKind::WarpDisruptor => Activation::Targeted { range: k.disruptor_range, flux: k.disruptor_flux },
            ModuleKind::RemoteRepairer => Activation::Targeted { range: k.remote_repair_range, flux: k.remote_repair_flux },
            ModuleKind::MicroJumpDrive => Activation::Pulse { cooldown: k.micro_jump_cooldown, flux: k.micro_jump_flux },
            ModuleKind::HullRepairer => Activation::Pulse { cooldown: k.hull_repairer_cooldown, flux: k.hull_repairer_flux },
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

// DECISION stacking-penalties [deliberate]: Repeated copies of a module are worth 100%, 87%, 57%, 28%, then 10%, as in EVE (tweak: design.stacking).
//   why: stops a fit from stacking one module to absurd values.
/// EVE-style diminishing returns for the `n`-th copy of a module (0-based).
fn stacking(k: &StackingTweaks, n: usize) -> f32 {
    [1.0, k.second, k.third, k.fourth, k.fifth].get(n).copied().unwrap_or(k.rest)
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
    let tw = crate::tweak::tweaks();
    let power_max = h.power * (0..relays).map(|i| 1.0 + tw.design.effects.power_relay * stacking(&tw.design.stacking, i)).product::<f32>();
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
    /// Drive thrust (see `HullStats::thrust`).
    pub thrust: f32,
    pub turn: f32,
    /// How hard the ship can twist itself (see `HullStats::torque`).
    pub torque: f32,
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

impl ShipStats {
    /// How fast the helm can change the spin, rad/s²: torque over the
    /// moment of inertia (mass × radius²).
    pub fn spin_accel(&self) -> f32 {
        self.torque / (self.mass * self.radius * self.radius).max(1e-3)
    }

    /// The drive's push on this mass, m/s²: the acceleration from rest.
    pub fn accel(&self) -> f32 {
        self.thrust / self.mass.max(1e-3)
    }

    /// Top speed, m/s: where space friction matches the drive's push.
    pub fn speed(&self) -> f32 {
        crate::sim::flight::terminal(&crate::tweak::tweaks().flight.drag, self.accel())
    }
}

/// Apply a fit to a hull.
pub fn fitted(h: &HullStats, guns: &[WeaponKind], mods: &[ModuleKind]) -> ShipStats {
    let rep = fit_check(h, guns, mods);
    let mut s = ShipStats {
        hull: h.hull,
        flux_cap: h.flux_cap,
        flux_diss: h.flux_diss,
        shield_eff: h.shield_eff,
        thrust: h.thrust,
        turn: h.turn,
        torque: h.torque,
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
    let tw = crate::tweak::tweaks();
    let e = &tw.design.effects;
    for (m, n) in counts {
        let k: f32 = (0..n).map(|i| stacking(&tw.design.stacking, i)).sum();
        match m {
            ModuleKind::ShieldBooster => s.shield_eff *= 1.0 - e.shield_booster * k,
            ModuleKind::FluxCapacitor => s.flux_cap *= 1.0 + e.flux_capacitor * k,
            ModuleKind::Afterburner => s.thrust *= 1.0 + e.afterburner_thrust * k,
            ModuleKind::MiningLaser => s.mining *= 1.0 + e.mining_laser * k,
            ModuleKind::ArmorPlate => {
                s.hull += h.hull * e.armor_hull * k;
                s.mass += h.mass * e.armor_mass * n as f32;
            }
            ModuleKind::HeatSink => s.flux_diss *= 1.0 + e.heat_sink * k,
            ModuleKind::CargoExpander => {
                hold += h.hold * e.cargo_hold * k;
                s.hull *= 1.0 - e.cargo_hull * k;
            }
            ModuleKind::Gyrostabilizer => {
                s.gunnery *= 1.0 + e.gyrostabilizer * k;
                s.torque *= 1.0 + e.gyrostabilizer_torque * k;
            }
            ModuleKind::Nanofiber => {
                s.turn *= 1.0 + e.nanofiber_turn * k;
                s.torque *= 1.0 + e.nanofiber_torque * k;
                s.thrust *= 1.0 + e.nanofiber_thrust * k;
                s.hull *= 1.0 - e.nanofiber_hull * k;
            }
            ModuleKind::PowerRelay => {}
            ModuleKind::SurveyScanner => s.scan *= 1.0 + e.survey_scanner * k,
            ModuleKind::Analyzer => s.hack *= 1.0 + e.analyzer * k,
            ModuleKind::StasisWebifier | ModuleKind::WarpDisruptor | ModuleKind::MicroJumpDrive | ModuleKind::RemoteRepairer | ModuleKind::HullRepairer => {}
        }
    }
    s.cargo = (hold - rep.volume).max(0.0).round() as u32;
    s
}

// ---- catalogues ---------------------------------------------------------------------

// DECISION design-generations [deliberate]: Each faction keeps a few design lines per role and tier, and every 4 game days one line is renewed with a new design (tweak: design.generation_days). Older models keep flying.
//   why: the yards and the traffic change over time, so there are always new ships to see.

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
            assert!(s.hull > 0.0 && s.speed() > 0.0 && s.turn > 0.0);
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
