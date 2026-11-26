//! The material library — declarative definitions, one expression each.
//!
//! A material is `{ surface: pixel -> Texel, emissive strength, texel density }`.
//! Everything that can be seen in the game is drawn from this list.

use super::texel::*;
use glam::{Vec2, Vec3};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Mat {
    Plate,
    DarkPlate,
    /// Big-structure plating: dark gunmetal, panels of mixed sizes.
    Hull,
    /// Plain emissive colours for light strips and running lights.
    LampCyan,
    LampAmber,
    LampRed,
    LampWhite,
    /// Faction livery (index into `FACTION_PAINT`).
    Paint(u8),
    /// Secondary livery accent.
    Accent(u8),
    Chrome,
    GoldFoil,
    Copper,
    Glass,
    EngineHot,
    EngineCold,
    Windows,
    Carbon,
    Rust,
    Grille,
    Hazard,
    Solar,
    Ceramic,
    GateCore,
    Rock,
    OreRock,
    IceRock,
    CrystalRock,
    Star,
    PlanetRock,
    PlanetGas,
    PlanetLava,
    Skin,
    Chitin,
    Membrane,
    Biolume,
}

/// Livery colours by faction id (0 = independent / player).
pub const FACTION_PAINT: [(u32, u32); 5] = [
    (0xd8d2c4, 0x3a7bd5), // independent: bone white + blue
    (0x3f8f8a, 0xe2ded2), // Aurelian Combine: teal + ivory
    (0xc9862f, 0x3b3530), // Free Prospectors: safety orange + soot
    (0x2b3f73, 0xc9b25a), // Vesper Navy: navy + brass
    (0x9b1f24, 0x1b1718), // Red Drift: blood red + black
];

pub struct MaterialDef {
    pub surface: Box<dyn Fn(Vec2) -> Texel>,
    /// Emission multiplier (HDR) applied to `albedo * emit`.
    pub emissive: f32,
    /// Texels per world unit.
    pub density: f32,
}

impl Mat {
    pub fn all() -> Vec<Mat> {
        use Mat::*;
        let mut v = vec![
            Plate, DarkPlate, Hull, LampCyan, LampAmber, LampRed, LampWhite, Chrome, GoldFoil, Copper, Glass, EngineHot, EngineCold, Windows, Carbon, Rust, Grille, Hazard, Solar, Ceramic, GateCore, Rock,
            OreRock, IceRock, CrystalRock, Star, PlanetRock, PlanetGas, PlanetLava, Skin, Chitin, Membrane, Biolume,
        ];
        v.extend((0..FACTION_PAINT.len() as u8).flat_map(|f| [Paint(f), Accent(f)]));
        v
    }

    pub fn def(self) -> MaterialDef {
        use Mat::*;
        let d = |surface: Box<dyn Fn(Vec2) -> Texel>, emissive: f32, density: f32| MaterialDef { surface, emissive, density };
        match self {
            Plate => d(Box::new(|p| plating(p, hex(0xa3a8ae), 0.4, 0.6, 11)), 0.0, 6.0),
            DarkPlate => d(Box::new(|p| plating(p, hex(0x4a5056), 0.5, 0.6, 23)), 0.0, 6.0),
            Hull => d(Box::new(|p| hull_plate(p, hex(0x6c727a), 41)), 0.0, 4.0),
            LampCyan => d(Box::new(|p| lamp(p, hex(0x7fe8ff))), 5.0, 4.0),
            LampAmber => d(Box::new(|p| lamp(p, hex(0xffb060))), 5.0, 4.0),
            LampRed => d(Box::new(|p| lamp(p, hex(0xff4a3a))), 5.0, 4.0),
            LampWhite => d(Box::new(|p| lamp(p, hex(0xf2f4ff))), 5.0, 4.0),
            Paint(f) => {
                let l = livery(f);
                d(Box::new(move |p| livery_texel(p, &l)), 0.0, 7.0)
            }
            Accent(f) => {
                let l = livery(f).trim();
                d(Box::new(move |p| livery_texel(p, &l)), 0.0, 8.0)
            }
            Chrome => d(
                Box::new(|p| {
                    let streak = steps(vnoise(Vec2::new(p.x * 0.2, p.y * 3.0), 4, 3), 4.0);
                    Texel::metal(hex(0xd9dde2) * (0.9 + 0.1 * streak), 0.1 + 0.06 * streak)
                }),
                0.0,
                6.0,
            ),
            GoldFoil => d(
                Box::new(|p| {
                    let (cell, id) = worley(p, 6, 5);
                    let crinkle = steps(id, 5.0);
                    Texel::metal(hex(0xd8a637).lerp(hex(0xf4d27a), crinkle), 0.22 + 0.25 * crinkle).with_ao(0.75 + 0.25 * cell.min(1.0))
                }),
                0.0,
                5.0,
            ),
            Copper => d(
                Box::new(|p| {
                    let patina = fbm(p, 4, 3, 77);
                    Texel::metal(hex(0xb86a3c), 0.35).pick(Texel::dielectric(hex(0x4f9e86), 0.8), patina > 0.6)
                }),
                0.0,
                6.0,
            ),
            Glass => d(
                Box::new(|p| {
                    let frame = stripes(p.x, 16.0, 1.0) || stripes(p.y, 16.0, 1.0);
                    let glint = (p.x - p.y).rem_euclid(24.0) < 2.0;
                    Texel::dielectric(hex(0x0b1a2e), 0.04)
                        .pick(Texel::dielectric(hex(0x9fd8ff), 0.1).with_emit(0.25), glint)
                        .pick(Texel::metal(hex(0x30353b), 0.4), frame)
                }),
                0.6,
                6.0,
            ),
            EngineHot => d(Box::new(|p| Texel::glow(hex(0xffb35a).lerp(hex(0xfff2d0), fbm(p, 4, 2, 9)), 1.0)), 3.0, 4.0),
            EngineCold => d(Box::new(|p| Texel::glow(hex(0x5ad1ff).lerp(hex(0xe0fbff), fbm(p, 4, 2, 10)), 1.0)), 2.5, 4.0),
            Windows => d(
                Box::new(|p| {
                    let lit = hash_cell(p, 4.0, 2.0, 12) > 0.35;
                    let window = p.x.rem_euclid(4.0) >= 1.0 && p.y.rem_euclid(8.0) >= 5.0;
                    let warm = hash_cell(p, 4.0, 8.0, 13);
                    let light = hex(0xffd88a).lerp(hex(0xbfe6ff), steps(warm, 2.0));
                    plating(p, hex(0x5c6168), 0.55, 0.6, 14).pick(Texel::glow(light, 1.0).pick(Texel::dielectric(hex(0x101418), 0.1), !lit), window)
                }),
                1.4,
                5.0,
            ),
            Carbon => d(
                Box::new(|p| {
                    let weave = ((p.x as i32 / 2 + p.y as i32 / 2) % 2 == 0) ^ ((p.x as i32 + p.y as i32) % 4 < 2);
                    Texel::dielectric(if weave { hex(0x24272b) } else { hex(0x191b1e) }, 0.35)
                }),
                0.0,
                8.0,
            ),
            Rust => d(
                Box::new(|p| {
                    let r = fbm(p, 4, 4, 55);
                    let metal = Texel::metal(hex(0x6c6f73), 0.5);
                    let rust = Texel::dielectric(hex(0x8a4a24).lerp(hex(0xb5652b), steps(dither(p, 3), 3.0)), 0.92);
                    metal.pick(rust, r > 0.45)
                }),
                0.0,
                6.0,
            ),
            Grille => d(
                Box::new(|p| {
                    let slot = p.y.rem_euclid(4.0) < 2.0 && p.x.rem_euclid(16.0) > 1.0;
                    Texel::metal(hex(0x55595e), 0.5).pick(Texel::dielectric(hex(0x0a0a0a), 0.9).with_ao(0.3), slot)
                }),
                0.0,
                8.0,
            ),
            Hazard => d(
                Box::new(|p| {
                    let yellow = (p.x + p.y).rem_euclid(16.0) < 8.0;
                    let wear = dither(p, 8) > 0.9;
                    painted(p, if yellow { hex(0xf2c230) } else { hex(0x1c1c1c) }, 60).pick(Texel::metal(hex(0x888888), 0.4), wear)
                }),
                0.0,
                6.0,
            ),
            Solar => d(
                Box::new(|p| {
                    let gap = p.x.rem_euclid(8.0) < 1.0 || p.y.rem_euclid(8.0) < 1.0;
                    let cell = hash_cell(p, 8.0, 8.0, 15);
                    Texel::new(hex(0x1d3d8f).lerp(hex(0x2c5cc5), steps(cell, 3.0)), 0.15, 0.3).pick(Texel::metal(hex(0xc8ccd0), 0.3), gap)
                }),
                0.0,
                6.0,
            ),
            Ceramic => d(
                Box::new(|p| {
                    let tile = p.x.rem_euclid(8.0) < 1.0 || p.y.rem_euclid(8.0) < 1.0;
                    let dirt = fbm(p, 4, 3, 16);
                    Texel::dielectric(hex(0xe6e2d8) * (1.0 - 0.25 * steps(dirt, 3.0)), 0.6).pick(Texel::dielectric(hex(0x8d8a84), 0.9).with_ao(0.6), tile)
                }),
                0.0,
                5.0,
            ),
            GateCore => d(
                Box::new(|p| {
                    let swirl = fbm(p + Vec2::new(p.y * 0.5, 0.0), 4, 3, 17);
                    Texel::glow(hex(0x5a2ccf).lerp(hex(0x8ee3ff), steps(swirl, 4.0)), 0.5 + 0.5 * steps(swirl, 3.0))
                }),
                1.1,
                2.0,
            ),
            Rock => d(Box::new(|p| rock(p, hex(0x5e554d), 20)), 0.0, 2.0),
            OreRock => d(
                Box::new(|p| {
                    // Thin meandering veins where a noise field crosses its midline.
                    let vein = (fbm(p, 3, 4, 77) - 0.5).abs() < 0.03 && fbm(p, 2, 2, 78) > 0.42;
                    let ore = Texel::metal(hex(0xc7a46a).lerp(hex(0xe8c98a), dither(p, 79)), 0.3).with_height(0.3).with_emit(0.15);
                    rock(p, hex(0x4f4842), 21).pick(ore, vein)
                }),
                0.0,
                2.0,
            ),
            IceRock => d(
                Box::new(|p| {
                    let (crack, _) = worley(p, 4, 22);
                    let frost = steps(fbm(p, 4, 3, 23), 4.0);
                    Texel::dielectric(hex(0x8fb4c6).lerp(hex(0xc9dde6), frost), 0.2 + 0.45 * frost).with_height(0.4 + 0.4 * frost).pick(Texel::dielectric(hex(0x41708c), 0.25).with_height(0.1), crack > 0.9)
                }),
                0.0,
                2.0,
            ),
            CrystalRock => d(
                Box::new(|p| {
                    // Glassy seams of crystal threading through dark rock.
                    let (c, id) = worley(p, 5, 24);
                    let facet = steps(id, 4.0);
                    let seam = (fbm(p, 3, 3, 25) - 0.5).abs() < 0.05;
                    let crystal = Texel::new(hex(0x8a4ad8).lerp(hex(0xe070d0), facet), 0.08, 0.0).with_emit(0.3 + 0.5 * facet).with_height(0.8);
                    rock(p, hex(0x3e3844), 24).pick(crystal, seam || c < 0.12)
                }),
                1.2,
                2.0,
            ),
            Star => d(
                Box::new(|p| {
                    // Granulation: bright cells with darker lanes between.
                    let (c, _) = worley(p, 6, 25);
                    let lane = steps((c * 1.4).min(1.0), 4.0);
                    Texel::glow(Vec3::splat(1.0 - 0.45 * lane), 1.0 - 0.35 * lane)
                }),
                9.0,
                0.25,
            ),
            PlanetRock => d(Box::new(|p| Texel::dielectric(Vec3::splat(0.85 + 0.15 * steps(fbm(p, 4, 4, 26), 4.0)), 0.85)), 0.0, 0.05),
            PlanetGas => d(
                Box::new(|p| {
                    // Colour comes from the planet's field; this is only fine haze.
                    Texel::dielectric(Vec3::splat(0.92 + 0.08 * fbm(p, 4, 3, 27)), 0.75)
                }),
                0.0,
                0.04,
            ),
            PlanetLava => d(
                Box::new(|p| {
                    let (c, _) = worley(p, 5, 28);
                    Texel::dielectric(Vec3::splat(0.6), 0.9).pick(Texel::glow(hex(0xff6a1a), 1.0), c > 0.85)
                }),
                3.0,
                0.05,
            ),
            Skin => d(
                Box::new(|p| {
                    let mottle = steps(fbm(p, 4, 3, 30), 4.0);
                    let spot = dot_grid(p, 8.0, 1.5) && hash_cell(p, 8.0, 8.0, 31) > 0.5;
                    Texel::dielectric(hex(0x3a2d5c).lerp(hex(0x5b4c8a), mottle), 0.55).pick(Texel::glow(hex(0x7ff7ff), 1.0), spot)
                }),
                2.0,
                3.0,
            ),
            Chitin => d(
                Box::new(|p| {
                    let pl = panels(p, 2, 4, 32);
                    let sheen = steps(pl.local.y / pl.size.y, 3.0);
                    Texel::dielectric(hex(0x1b2a2a).lerp(hex(0x2e5a50), sheen), 0.2).pick(Texel::dielectric(hex(0x0b0f0f), 0.6), pl.edge < 1.0)
                }),
                0.0,
                3.0,
            ),
            Membrane => d(
                Box::new(|p| {
                    let vein = worley(p, 4, 33).0 > 0.8;
                    Texel::dielectric(hex(0x7d5fb2), 0.45).pick(Texel::glow(hex(0x9fe9ff), 0.6), vein)
                }),
                1.5,
                2.0,
            ),
            Biolume => d(Box::new(|p| Texel::glow(hex(0x8ffcff).lerp(hex(0xffffff), steps(fbm(p, 4, 2, 34), 3.0)), 1.0)), 4.0, 3.0),
        }
    }
}

fn hash_cell(p: Vec2, w: f32, h: f32, seed: u64) -> f32 {
    crate::rng::hash01(seed, (p.x / w).floor() as i64, (p.y / h).floor() as i64, 0)
}

/// Generic hull plating: large panels, thin seams, the odd greeble strip,
/// rivets at the corners and a little grime.
fn plating(p: Vec2, base: Vec3, rough: f32, metal: f32, seed: u64) -> Texel {
    let big = p.y < 16.0;
    let pl = if big { panels(p, 1, 1, seed) } else { panels(p, 2, 1, seed + 5) };
    let tone = 0.9 + 0.1 * steps(pl.id, 3.0);
    let grime = steps(fbm(p, 4, 3, seed + 1), 3.0);
    let seam = pl.edge < 1.0 || (p.y as i32 == 16);
    let corner = (pl.local.x - 2.5).abs() < 0.6 && (pl.local.y - 2.5).abs() < 0.6;
    let greeble = !big && (p.y - 22.0).abs() < 1.5 && (p.x as i32 % 6) < 3;
    Texel::new(base * tone * (1.0 - 0.12 * grime), rough + 0.15 * grime, metal)
        .pick(Texel::new(base * 0.72, rough + 0.1, metal).with_ao(0.85), greeble)
        .pick(Texel::new(base * 0.5, 0.75, metal * 0.6).with_ao(0.55), seam)
        .pick(Texel::metal(base * 1.2, 0.25), corner)
}

/// Hull plating for big structures: a grid of large panels, some split into
/// smaller ones, each a slightly different tone; recessed seams; the odd
/// hatch and a little streaky grime.
fn hull_plate(p: Vec2, base: Vec3, seed: u64) -> Texel {
    let big = panels(p, 2, 2, seed);
    let (split, big_id) = (big.id > 0.55, big.id);
    let pl = if split { panels(p, 4, 4, seed + 3) } else { big };
    let tone = 0.86 + 0.22 * steps(pl.id, 4.0);
    let streak = vnoise(Vec2::new(p.x * 2.0, p.y * 0.15), 8, seed + 5);
    let grime = ramp(fbm(p, 3, 3, seed + 1), 0.45, 0.8) * 0.5 + ramp(streak, 0.6, 0.9) * 0.3;
    let warm = steps(hash_cell(p, 16.0, 16.0, seed + 9), 3.0) * 0.04;
    let colour = base * tone * (1.0 - 0.25 * grime) + Vec3::new(warm, warm * 0.6, 0.0);
    let hatch = !split && (pl.local - pl.size * 0.5).abs().max_element() < 2.2 && big_id < 0.2;
    let bevel = ramp(pl.edge, 0.3, 1.4);
    Texel::new(colour, 0.5 + 0.25 * grime, 0.4)
        .with_height(0.55 + 0.35 * bevel)
        .with_ao(0.8 + 0.2 * bevel)
        .pick(Texel::new(colour * 0.7, 0.5, 0.7).with_height(0.4).with_ao(0.7), hatch)
        .pick(Texel::new(base * 0.35, 0.8, 0.5).with_ao(0.4).with_height(0.0), pl.edge < 0.4)
}

/// A light fitting: bright lens, faint bands.
fn lamp(p: Vec2, c: Vec3) -> Texel {
    Texel::glow(c * (0.85 + 0.15 * steps(vnoise(p, 4, 3), 3.0)), 1.0)
}

/// Painted metal with chipped edges revealing bare metal underneath.
fn painted(p: Vec2, paint: Vec3, seed: u64) -> Texel {
    let pl = panels(p, 2, 2, seed);
    let chip = fbm(p, 8, 2, seed + 3) > 0.68 && pl.edge < 4.0;
    let seam = pl.edge < 1.0;
    Texel::dielectric(paint * (0.92 + 0.08 * steps(pl.id, 2.0)), 0.38)
        .pick(Texel::metal(hex(0xa7abb0), 0.3), chip)
        .pick(Texel::dielectric(paint * 0.4, 0.8).with_ao(0.5), seam)
}

// ---- procedural liveries ------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub enum Motif {
    Plain,
    /// Diagonal stripes in the trim colour.
    Stripe { angle: f32, period: f32, width: f32 },
    /// Hazard chevrons.
    Chevron { period: f32 },
    /// Blotchy two-tone camouflage.
    Camo { scale: u32, threshold: f32 },
    /// Warped "tiger" slashes.
    Tiger { period: f32, warp: f32 },
}

/// A faction's paint job, generated from its seed within its temperament.
#[derive(Clone, Copy, Debug)]
pub struct Livery {
    pub base: Vec3,
    pub trim: Vec3,
    pub cols: u32,
    pub rows: u32,
    pub rivets: bool,
    pub chip: f32,
    pub grime: f32,
    pub gloss: f32,
    pub motif: Motif,
    pub seed: u64,
}

impl Livery {
    /// The secondary scheme: trim colour, finer panels, no motif.
    pub fn trim(self) -> Livery {
        Livery { base: self.trim, trim: self.base, cols: self.cols.max(2), rows: self.rows.min(2), motif: Motif::Plain, seed: self.seed + 1, ..self }
    }
}

pub fn livery(f: u8) -> Livery {
    let mut g = crate::rng::Gen::seeded(0x11_7e_ee + f as u64 * 7919);
    let (base, trim) = FACTION_PAINT[f as usize % FACTION_PAINT.len()];
    let (base, trim) = (hex(base), hex(trim));
    let l = Livery { base, trim, cols: 2, rows: 2, rivets: false, chip: 0.2, grime: 0.25, gloss: 0.4, motif: Motif::Plain, seed: g.u64() };
    let stripe = |g: &mut crate::rng::Gen| Motif::Stripe { angle: *g.pick(&[0.0, 0.785, -0.785, 1.5708]), period: *g.pick(&[16.0, 32.0]), width: g.range(2.0, 6.0) };
    match f {
        // Combine: glossy, seamless, sweeping bands.
        1 => Livery { cols: 1, rows: g.int(1, 2) as u32, chip: 0.0, grime: 0.05, gloss: 0.18, motif: stripe(&mut g), ..l },
        // Prospectors: battered, chevroned, filthy.
        2 => Livery { cols: g.int(2, 4) as u32, rows: g.int(2, 3) as u32, rivets: true, chip: 0.55, grime: 0.6, gloss: 0.6, motif: if g.chance(0.6) { Motif::Chevron { period: 16.0 } } else { Motif::Camo { scale: 3, threshold: 0.6 } }, ..l },
        // Navy: crisp riveted plates, pinstripes.
        3 => Livery { cols: g.int(2, 3) as u32, rows: 4, rivets: true, chip: 0.08, grime: 0.15, gloss: 0.3, motif: Motif::Stripe { angle: 0.0, period: 32.0, width: 1.5 }, ..l },
        // Drift: tiger slashes over scratched plate.
        4 => Livery { cols: g.int(1, 3) as u32, rows: g.int(1, 3) as u32, chip: 0.35, grime: 0.4, gloss: 0.35, motif: Motif::Tiger { period: g.range(9.0, 14.0), warp: g.range(3.0, 6.0) }, ..l },
        _ => Livery { cols: 2, rows: 2, rivets: g.chance(0.5), motif: stripe(&mut g), ..l },
    }
}

fn motif_mask(p: Vec2, m: Motif, seed: u64) -> f32 {
    match m {
        Motif::Plain => 0.0,
        Motif::Stripe { angle, period, width } => {
            let v = p.x * angle.cos() + p.y * angle.sin();
            ramp(width * 0.5 - (v.rem_euclid(period) - width * 0.5).abs(), -0.3, 0.3)
        }
        Motif::Chevron { period } => {
            let v = (p.x - 16.0).abs() + p.y;
            if v.rem_euclid(period) < period * 0.5 && p.y > 20.0 { 1.0 } else { 0.0 }
        }
        Motif::Camo { scale, threshold } => ramp(fbm(p, scale, 3, seed + 5), threshold - 0.02, threshold + 0.02),
        Motif::Tiger { period, warp } => {
            let v = p.y + (fbm(p, 2, 2, seed + 9) - 0.5) * warp * 4.0 + p.x * 0.3;
            let w = 1.0 + 2.5 * vnoise(p, 4, seed + 11);
            ramp(w - (v.rem_euclid(period) - period * 0.5).abs(), -0.3, 0.3)
        }
    }
}

/// Paint over plating. Reads as painted *metal*, not plastic: the paint is a
/// metallic-flake finish whose sheen varies plate to plate; some panels are
/// left as bare gunmetal; big panels split into smaller plates with hairline
/// seams; edges are worn back to bright metal; grime streaks run down the
/// hull; and the odd panel carries a stencilled marking or a vent. Every
/// effect writes all channels, so a scratch is brighter, shinier, more
/// metallic and lower all at once.
pub fn livery_texel(p: Vec2, l: &Livery) -> Texel {
    let pl = panels(p, l.cols, l.rows, l.seed);
    let sub = panels(p, l.cols * 2, l.rows * 2, l.seed + 13);
    let grime = fbm(p, 3, 4, l.seed + 1);
    let streak = ramp(vnoise(Vec2::new(p.x * 2.0, p.y * 0.12), 8, l.seed + 21), 0.55, 0.95);
    let dirt = l.grime * (0.6 * ramp(grime, 0.35, 0.8) + 0.5 * streak);

    // Colour: the motif over the base, desaturated a little, toned per plate.
    let raw = l.base.lerp(l.trim, motif_mask(p, l.motif, l.seed));
    let grey = Vec3::splat(raw.dot(Vec3::new(0.3, 0.55, 0.15)));
    let tone = 0.88 + 0.1 * pl.id + 0.08 * sub.id;
    let colour = raw.lerp(grey, 0.18) * tone * (1.0 - 0.4 * dirt);
    let bevel = ramp(pl.edge, 0.35, 1.6) * ramp(sub.edge, 0.15, 0.8);
    let sheen = 0.34 + 0.1 * sub.id + 0.25 * dirt + (1.0 - l.gloss) * 0.15;
    let paint = Texel::new(colour, sheen, 0.4).with_height(0.55 + 0.4 * bevel).with_ao(0.78 + 0.22 * bevel);

    // Unpainted panels: dark gunmetal plating.
    let bare_panel = pl.id < 0.12 + 0.25 * l.grime;
    let gunmetal = Texel::new(hex(0x4c5258) * tone * (1.0 - 0.3 * dirt), 0.45 + 0.2 * dirt, 0.75).with_height(0.5 + 0.4 * bevel).with_ao(0.75 + 0.25 * bevel);
    let surface = if bare_panel { gunmetal } else { paint };

    // Wear: chips along panel edges and long scratches.
    let chipped = l.chip > 0.0 && fbm(p, 8, 3, l.seed + 3) > 1.0 - (0.08 + l.chip) * 0.45 && pl.edge < 2.0 + 4.0 * l.chip;
    let scratch = {
        let v = p.x * 0.8 + p.y * 0.25 + fbm(p, 4, 2, l.seed + 7) * 6.0;
        (v.rem_euclid(7.3) - 0.15).abs() < 0.1 && vnoise(p, 4, l.seed + 8) > 0.72 - l.chip * 0.3
    };
    let worn = Texel::metal(hex(0x9da2a8), 0.28).with_height(0.45);

    // Rivet rows just inside the big seams.
    let along = if pl.local.x.min(pl.size.x - pl.local.x) < pl.local.y.min(pl.size.y - pl.local.y) { p.y } else { p.x };
    let rivet = (l.rivets || l.grime > 0.3) && (0.7..1.2).contains(&pl.edge) && along.rem_euclid(1.6) < 0.5;

    // A stencilled block or stripe in the corner of the odd panel.
    let marked = (0.45..0.53).contains(&pl.id) && !bare_panel;
    let mark_box = marked && pl.local.x > 1.2 && pl.local.x < 1.2 + pl.size.x * 0.4 && pl.local.y > 1.2 && pl.local.y < 2.6;
    let mark_ticks = mark_box && (pl.local.x * 1.5).rem_euclid(1.0) < 0.55;
    let mark_colour = if l.base.dot(Vec3::ONE) > 1.5 { hex(0x2a2d31) } else { hex(0xe8e4d8) };

    // A vent plate on a few sub-panels.
    let vent = sub.id > 0.94 && sub.edge > 0.8 && sub.local.y.rem_euclid(0.8) < 0.4;

    surface
        .pick(worn, chipped || scratch)
        .pick(Texel::new(mark_colour, 0.5, 0.2).with_height(0.56), mark_ticks)
        .pick(Texel::dielectric(hex(0x0c0d0f), 0.8).with_ao(0.35).with_height(0.2), vent)
        .pick(Texel::metal(colour * 0.5 + Vec3::splat(0.3), 0.3).with_height(0.95), rivet)
        .pick(Texel::new(colour * 0.45, 0.7, 0.4).with_ao(0.65).with_height(0.42), sub.edge < 0.18 && !bare_panel)
        .pick(Texel::dielectric(colour * 0.25, 0.85).with_ao(0.4).with_height(0.0), pl.edge < 0.35)
}

/// Regolith: layered noise, soft craters with raised rims, fine grit.
fn rock(p: Vec2, base: Vec3, seed: u64) -> Texel {
    let n = fbm(p, 4, 5, seed);
    let (crater, _) = worley(p, 3, seed + 1);
    let bowl = 1.0 - ramp(crater, 0.0, 0.42);
    let rim = ramp(crater, 0.38, 0.5) * (1.0 - ramp(crater, 0.5, 0.68));
    let grit = dither(p, seed + 2) * 0.08;
    let shade = (0.62 + 0.55 * n + 0.25 * rim - 0.35 * bowl + grit).max(0.2);
    Texel::dielectric(base * shade, 0.9 - 0.1 * rim)
        .with_height((0.5 + 0.35 * n + 0.3 * rim - 0.45 * bowl).clamp(0.0, 1.0))
        .with_ao(1.0 - 0.35 * bowl)
}
