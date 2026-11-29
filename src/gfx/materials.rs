//! The material library — declarative definitions, one expression each.
//!
//! A material is `{ surface: pixel -> Texel, emissive strength, texel density }`.
//! Everything that can be seen in the game is drawn from this list.

use super::texel::*;
use crate::fp::lerp;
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
    // DECISION swappable-liveries [deliberate]: Liveries are baked as masks (shade, trim, bare metal), and the mesh shader mixes in each faction's own paint colours, so any faction can wear any livery.
    /// Paint-swappable livery pattern `k`: the hull colours come from the
    /// part (see `Part::paint`), so any faction can wear any pattern.
    Livery(u8),
    /// The same pattern's secondary scheme (finer panels, no motif).
    Trim(u8),
    /// Brushed steel: long fine streaks.
    Brushed,
    /// Heat-tinted titanium: straw, purple and blue temper bands.
    Titanium,
    /// Dark polished gunmetal panels.
    Gunmetal,
    /// Polished brass fittings.
    Brass,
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

/// Baked livery patterns (paint colours are applied per part, per faction).
pub const LIVERY_PATTERNS: u8 = 12;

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
            OreRock, IceRock, CrystalRock, Star, PlanetRock, PlanetGas, PlanetLava, Skin, Chitin, Membrane, Biolume, Brushed, Titanium, Gunmetal, Brass,
        ];
        v.extend((0..LIVERY_PATTERNS).flat_map(|k| [Livery(k), Trim(k)]));
        v
    }

    pub fn def(self) -> MaterialDef {
        use Mat::*;
        let d = |surface: Box<dyn Fn(Vec2) -> Texel>, emissive: f32, density: f32| MaterialDef { surface, emissive, density };
        match self {
            Plate => d(Box::new(|p| plating(p, hex(0xa3a8ae), 0.4, 0.6, 11)), 0.0, 6.0),
            DarkPlate => d(Box::new(|p| plating(p, hex(0x4a5056), 0.5, 0.6, 23)), 0.0, 6.0),
            Hull => d(Box::new(|p| hull_plate(p, hex(0x6c727a), 41)), 0.0, 4.0),
            LampCyan => d(Box::new(|p| lamp(p, hex(0x7fe8ff))), 2.5, 4.0),
            LampAmber => d(Box::new(|p| lamp(p, hex(0xffb060))), 2.5, 4.0),
            LampRed => d(Box::new(|p| lamp(p, hex(0xff4a3a))), 2.5, 4.0),
            LampWhite => d(Box::new(|p| lamp(p, hex(0xf2f4ff))), 2.5, 4.0),
            Livery(k) => {
                let l = livery(k);
                d(Box::new(move |p| livery_texel(p, &l)), 0.0, 4.0)
            }
            Trim(k) => {
                let l = livery(k).trim();
                d(Box::new(move |p| livery_texel(p, &l)), 0.0, 5.0)
            }
            Brushed => d(
                Box::new(|p| {
                    let streak = vnoise(Vec2::new(p.x * 0.08, p.y * 6.0), 4, 61) * 0.6 + vnoise(Vec2::new(p.x * 0.3, p.y * 16.0), 8, 62) * 0.4;
                    let grain = fbm(p, 4, 3, 63);
                    Texel::metal(hex(0xb8bcc2) * (0.92 + 0.10 * streak + 0.05 * grain), 0.32 + 0.10 * streak)
                        .with_height(0.46 + 0.08 * streak + 0.04 * grain)
                }),
                0.0,
                6.0,
            ),
            Titanium => d(
                Box::new(|p| {
                    // Cool satin titanium alloy with subtle temper variation and fine brushed grain.
                    let streak = vnoise(Vec2::new(p.x * 0.12, p.y * 5.0), 4, 64);
                    let temper = fbm(Vec2::new(p.x * 0.4, p.y * 0.8), 2, 3, 64);
                    let base = hex(0x7c8490).lerp(hex(0x9a9386), ramp(temper, 0.45, 0.75) * 0.35);
                    Texel::metal(base * (0.93 + 0.10 * streak), 0.30 + 0.08 * streak)
                        .with_height(0.46 + 0.08 * streak)
                }),
                0.0,
                5.0,
            ),
            Gunmetal => d(
                Box::new(|p| {
                    let grain = fbm(p, 5, 3, 66);
                    let streak = vnoise(Vec2::new(p.x * 0.14, p.y * 4.5), 4, 67);
                    Texel::metal(hex(0x3c4046) * (0.90 + 0.14 * grain), 0.22 + 0.10 * streak)
                        .with_height(0.46 + 0.08 * grain)
                }),
                0.0,
                6.0,
            ),
            Brass => d(
                Box::new(|p| {
                    let tarnish = fbm(p, 4, 3, 68);
                    let ring = (p.y.rem_euclid(8.0) - 4.0).abs() < 0.6;
                    Texel::metal(hex(0xd4a84a).lerp(hex(0x8a6a2a), ramp(tarnish, 0.5, 0.8)), 0.18 + 0.25 * tarnish).pick(Texel::metal(hex(0x6a5020), 0.4).with_ao(0.6), ring)
                }),
                0.0,
                6.0,
            ),
            Chrome => d(
                Box::new(|p| {
                    let streak = vnoise(Vec2::new(p.x * 0.2, p.y * 3.0), 4, 3);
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
                    // Deep reflective armoured canopy glass with crisp dark mullions and subtle interior sheen.
                    let frame = stripes(p.x, 16.0, 1.3) || stripes(p.y, 16.0, 1.3);
                    let sheen = fbm(p * 0.45, 2, 2, 78);
                    let tint = hex(0x091620).lerp(hex(0x204d66), sheen * 0.7);
                    Texel::new(tint, 0.06, 0.35)
                        .with_emit(0.14 + 0.16 * sheen)
                        .pick(Texel::metal(hex(0x22262c), 0.36).with_ao(0.7).with_height(0.9), frame)
                }),
                0.7,
                6.0,
            ),
            EngineHot => d(Box::new(|p| Texel::glow(hex(0xff7824).lerp(hex(0xffdf9e), fbm(p, 4, 2, 9)), 1.0)), 2.2, 4.0),
            EngineCold => d(Box::new(|p| Texel::glow(hex(0x28a8ff).lerp(hex(0xc8f4ff), fbm(p, 4, 2, 10)), 1.0)), 2.0, 4.0),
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
                    let rust = Texel::dielectric(hex(0x8a4a24).lerp(hex(0xb5652b), fbm(p, 8, 3, 3)), 0.92);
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
                    Texel::dielectric(hex(0xe6e2d8) * (1.0 - 0.25 * dirt), 0.6).pick(Texel::dielectric(hex(0x8d8a84), 0.9).with_ao(0.6), tile)
                }),
                0.0,
                5.0,
            ),
            GateCore => d(
                Box::new(|p| {
                    let swirl = fbm(p + Vec2::new(p.y * 0.5, 0.0), 4, 3, 17);
                    Texel::glow(hex(0x5a2ccf).lerp(hex(0x8ee3ff), swirl), 0.5 + 0.5 * swirl)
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
                    let frost = fbm(p, 4, 3, 23);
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
                    let lane = (c * 1.4).min(1.0);
                    Texel::glow(Vec3::splat(1.0 - 0.45 * lane), 1.0 - 0.35 * lane)
                }),
                9.0,
                0.25,
            ),
            PlanetRock => d(Box::new(|p| Texel::dielectric(Vec3::splat(0.85 + 0.15 * fbm(p, 4, 4, 26)), 0.85)), 0.0, 0.05),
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
                    let mottle = fbm(p, 4, 3, 30);
                    let spot = dot_grid(p, 8.0, 1.5) && hash_cell(p, 8.0, 8.0, 31) > 0.5;
                    Texel::dielectric(hex(0x3a2d5c).lerp(hex(0x5b4c8a), mottle), 0.55).pick(Texel::glow(hex(0x7ff7ff), 1.0), spot)
                }),
                2.0,
                3.0,
            ),
            Chitin => d(
                Box::new(|p| {
                    let pl = panels(p, 2, 4, 32);
                    let sheen = pl.local.y / pl.size.y;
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
            Biolume => d(Box::new(|p| Texel::glow(hex(0x8ffcff).lerp(hex(0xffffff), fbm(p, 4, 2, 34)), 1.0)), 4.0, 3.0),
        }
    }
}

fn hash_cell(p: Vec2, w: f32, h: f32, seed: u64) -> f32 {
    crate::rng::hash01(seed, (p.x / w).floor() as i64, (p.y / h).floor() as i64, 0)
}

/// Rolled aerospace alloy: subtle brushed grain and tonal mottle (panel lines
/// are laid out hull-wide in the mesh shader so components never clash).
fn plating(p: Vec2, base: Vec3, rough: f32, metal: f32, seed: u64) -> Texel {
    let grain = vnoise(Vec2::new(p.x * 0.14, p.y * 4.5), 4, seed + 2) * 0.6 + fbm(p, 5, 3, seed + 1) * 0.4;
    let streak = ramp(vnoise(Vec2::new(p.x * 1.6, p.y * 0.14), 8, seed + 7), 0.64, 0.95);
    let tone = 0.94 + 0.10 * grain - 0.08 * streak;
    Texel::new(base * tone, (rough + 0.10 * streak - 0.04 * grain).clamp(0.08, 0.92), metal)
        .with_height(0.46 + 0.08 * grain)
}

/// Structural hull alloy: satin-matte metallic grain with subtle directional
/// weathering, letting the hull-wide shader define the panel layout.
fn hull_plate(p: Vec2, base: Vec3, seed: u64) -> Texel {
    let grain = fbm(p, 4, 3, seed + 1);
    let brush = vnoise(Vec2::new(p.x * 0.12, p.y * 5.0), 4, seed + 3);
    let streak = ramp(vnoise(Vec2::new(p.x * 1.8, p.y * 0.16), 8, seed + 5), 0.62, 0.94);
    let tone = (0.92 + 0.12 * grain + 0.05 * brush) * (1.0 - 0.14 * streak);
    Texel::new(base * tone, (0.44 + 0.18 * streak - 0.06 * brush).clamp(0.12, 0.9), 0.48)
        .with_height(0.48 + 0.08 * grain + 0.04 * brush)
}

/// A light fitting: bright lens, faint bands.
fn lamp(p: Vec2, c: Vec3) -> Texel {
    Texel::glow(c * (0.85 + 0.15 * vnoise(p, 4, 3)), 1.0)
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

// DECISION no-painted-motifs [deliberate]: Liveries carry no painted motifs; bold markings go on whole parts via paint layers instead.
//   why: motifs tiled into a texture read as wallpaper.
/// A faction's paint job, generated from its seed within its temperament.
/// No painted motifs: tiled into the texture they read as wallpaper. Bold
/// markings belong on whole parts (see `Layer::paint`).
#[derive(Clone, Copy, Debug)]
pub struct Livery {
    pub base: Vec3,
    pub trim: Vec3,
    pub cols: u32,
    pub rows: u32,
    pub chip: f32,
    pub grime: f32,
    pub gloss: f32,
    pub seed: u64,
}

impl Livery {
    /// The secondary scheme: trim colour, finer panels.
    pub fn trim(self) -> Livery {
        Livery { base: self.trim, trim: self.base, cols: self.cols.max(2), rows: self.rows.min(2), seed: self.seed + 1, ..self }
    }
}

/// Livery `k`: a finish, not a colour scheme — the colours come from the
/// faction, the stripes and two-tones from paint layers on the parts. Paint
/// schemes are kept clean so a hull reads as one colour with a little trim.
pub fn livery(k: u8) -> Livery {
    let mut g = crate::rng::Gen::seeded(0x11_7e_ee + k as u64 * 7919);
    let l = Livery { base: Vec3::ONE, trim: Vec3::ONE, cols: 2, rows: 2, chip: 0.2, grime: 0.25, gloss: 0.4, seed: g.u64() };
    match k % 12 {
        // Showroom gloss: big seamless panels.
        1 | 7 => Livery { cols: 1, rows: g.int(1, 2) as u32, chip: 0.0, grime: 0.03, gloss: 0.15, ..l },
        // Battered plate.
        2 | 8 => Livery { cols: 3, rows: 2, chip: 0.45, grime: 0.45, gloss: 0.6, ..l },
        // Navy plate: crisp panels.
        3 | 9 => Livery { cols: g.int(2, 3) as u32, rows: 4, chip: 0.06, grime: 0.12, gloss: 0.35, ..l },
        // Smooth long panels.
        4 | 10 => Livery { cols: 1, rows: 3, chip: 0.04, grime: 0.06, gloss: 0.22, ..l },
        // Workhorse: scuffed and grimy.
        5 | 11 => Livery { cols: 2, rows: 2, chip: 0.3, grime: 0.35, gloss: 0.5, ..l },
        // Grown shell: seamless, glossy.
        6 => Livery { cols: 1, rows: 1, chip: 0.0, grime: 0.0, gloss: 0.12, ..l },
        _ => Livery { cols: 2, rows: 2, chip: 0.15, grime: 0.25, ..l },
    }
}

// DECISION painted-armour-not-plastic [deliberate]: Livery reads as painted metal armour: colour barely varies between panels, but the finish does (satin, matte, the odd bare-metal plate), edges wear back to metal, grime streaks run down the hull, and there are no rivets.
//   why: the sun breaks up across a hull without it looking like a toy; rivets at hull scale look toy-like.
/// Paint over plating, baked as *masks* so the colours can be swapped per
/// faction: albedo r = shade, g = trim mask, b = bare-metal mask; the mesh
/// shader mixes the part's two paint colours and gunmetal by them.
///
/// It reads as painted armour, not plastic. Albedo barely changes from
/// panel to panel; the finish does: satin plates next to matte ones, the odd
/// plate left as bright bare metal, so the sun breaks up across the hull.
/// Big panels split into smaller plates with hairline seams; edges wear back
/// to metal; grime streaks run down the hull; the odd panel carries a
/// stencilled marking or a vent. No rivets: at hull scale they are a toy's.
pub fn livery_texel(p: Vec2, l: &Livery) -> Texel {
    // Panels, borders and seams are laid out per face in the shader, fitted
    // to the hull (see gfx::facet); the tile only carries what has no
    // edges of its own: subtle tonal mottle, light lengthwise weathering, and edge wear.
    let mask = |shade: f32, trim: f32, bare: f32| Vec3::new(shade.clamp(0.0, 1.0), trim, bare);
    let grime = fbm(p, 3, 4, l.seed + 1);
    let streak = ramp(vnoise(Vec2::new(p.x * 2.0, p.y * 0.14), 8, l.seed + 21), 0.62, 0.96);
    let dirt = l.grime * (0.45 * ramp(grime, 0.45, 0.85) + 0.35 * streak);
    let mottle = fbm(p, 6, 3, l.seed + 5);
    let shade = (0.97 + 0.04 * mottle) * (1.0 - 0.18 * dirt);
    let sheen = lerp(0.26, 0.40, mottle) + 0.14 * dirt + (1.0 - l.gloss) * 0.10;
    let metal = lerp(0.22, 0.38, 1.0 - l.gloss) * (1.0 - 0.35 * dirt);
    let paint = Texel::new(mask(shade, 0.0, 0.0), sheen, metal).with_height(0.5 + 0.05 * mottle);

    let chipped = l.chip > 0.0 && fbm(p, 8, 3, l.seed + 3) > 1.0 - (0.04 + l.chip) * 0.22;
    let scratch = {
        let v = p.x * 0.8 + p.y * 0.25 + fbm(p, 4, 2, l.seed + 7) * 6.0;
        (v.rem_euclid(7.3) - 0.15).abs() < 0.05 && vnoise(p, 4, l.seed + 8) > 0.91 - l.chip * 0.14
    };
    let worn = Texel::metal(mask(0.96, 0.0, 1.0), 0.32).with_height(0.48);
    paint.pick(worn, chipped || scratch)
}

/// Regolith: layered noise, soft craters with raised rims, fine grit.
fn rock(p: Vec2, base: Vec3, seed: u64) -> Texel {
    let n = fbm(p, 4, 5, seed);
    let (crater, _) = worley(p, 3, seed + 1);
    let bowl = 1.0 - ramp(crater, 0.0, 0.42);
    let rim = ramp(crater, 0.38, 0.5) * (1.0 - ramp(crater, 0.5, 0.68));
    let grit = dither(p, seed + 2) * 0.08;
    // Faint pits: the rock meshes carry the real craters, and strong painted
    // ones tile into a regular pattern.
    let m = fbm(p, 9, 3, seed + 3);
    let shade = (0.6 + 0.5 * n + 0.18 * (m - 0.5) + 0.1 * rim - 0.14 * bowl + grit).max(0.2);
    Texel::dielectric(base * shade, 0.9 - 0.1 * rim)
        .with_height((0.5 + 0.35 * n + 0.2 * (m - 0.5) + 0.12 * rim - 0.18 * bowl).clamp(0.0, 1.0))
        .with_ao(1.0 - 0.15 * bowl)
}
