//! Stations, gates, player facilities, asteroids.

use crate::geom::noise::fbm3;
use crate::geom::Shape;
use crate::gfx::materials::Mat::{self, *};
use crate::gfx::model::{glow, mesh_part, part, GlowKind::*, Mesh, Model, Part};
use crate::rng::Gen;
use crate::sim::data::{Commodity, FacilityKind, FactionId, StationKind};
use crate::sim::world::CacheKind;
use glam::{vec3, Vec3};
use std::f32::consts::{FRAC_PI_2, TAU};

crate::tweaks! {
    pub struct Tweaks {}
}

// DECISION lamp-palette [default]: A faction's running-light colour is snapped to one of four lamp materials (white, amber, red, cyan) for station lights.
/// The lamp material closest to a faction's running-light colour.
pub fn lamp(f: FactionId) -> Mat {
    let c = f.get().lamp;
    let (mx, mn) = (c.max_element(), c.min_element());
    if mx - mn < 0.25 {
        LampWhite
    } else if c.x >= c.y && c.x >= c.z {
        if c.y > c.x * 0.55 { LampAmber } else { LampRed }
    } else if c.y > c.z * 1.2 && c.x > c.z {
        LampAmber
    } else {
        LampCyan
    }
}

pub fn station(kind: StationKind, f: FactionId) -> Model {
    super::stations::station(kind, f)
}

trait PipeModel: Sized {
    fn pipe(self, f: impl FnOnce(Self) -> Self) -> Self {
        f(self)
    }
}
impl PipeModel for Model {}

// DECISION fixed-props [inferred]: Gates, acceleration gates, caches, facilities and cargo pods are hand-built props, the same in every galaxy.
//   why: they're interface landmarks and should read the same everywhere.
pub fn gate() -> Model {
    Model::new()
        .bone(0, Vec3::ZERO)
        .with_all((0..12).map(|i| {
            let a0 = i as f32 / 12.0 * TAU;
            part(Shape::ring_segment(80.0, 100.0, 16.0, a0, a0 + TAU / 12.0 * 0.94), if i % 3 == 0 { Hazard } else { DarkPlate })
        }))
        .with_all((0..8).map(|i| {
            let a0 = i as f32 / 8.0 * TAU;
            part(Shape::ring_segment(62.0, 72.0, 6.0, a0, a0 + TAU / 8.0 * 0.7), Chrome).on(1)
        }))
        .with(part(Shape::cylinder(24, 60.0, 0.6), GateCore))
        .with_all((0..4).map(|i| {
            let a = i as f32 / 4.0 * TAU + 0.4;
            part(Shape::cuboid(12.0, 30.0, 22.0).rot_z(a).at(vec3(a.sin(), -a.cos(), 0.0) * -104.0), Plate)
        }))
        .pipe(|m| (0..4).fold(m, |m, i| {
            let a = i as f32 / 4.0 * TAU;
            m.glow(glow(Blink, vec3(a.cos(), a.sin(), 0.0) * 100.0, Vec3::new(0.7, 0.5, 1.0), 8.0))
        }))
}

/// An acceleration gate: a compact ring that flings ships into deadspace.
pub fn accel_gate() -> Model {
    let cyan = Vec3::new(0.4, 0.9, 1.0);
    Model::new()
        .bone(0, Vec3::ZERO)
        .with_all((0..10).map(|i| {
            let a0 = i as f32 / 10.0 * TAU;
            part(Shape::ring_segment(34.0, 44.0, 9.0, a0, a0 + TAU / 10.0 * 0.9), if i % 2 == 0 { Hazard } else { Gunmetal })
        }))
        .with_all((0..6).map(|i| {
            let a0 = i as f32 / 6.0 * TAU;
            part(Shape::ring_segment(27.0, 31.0, 4.0, a0, a0 + TAU / 6.0 * 0.6), Chrome).on(1)
        }))
        .with(part(Shape::cylinder(20, 26.0, 0.4), EngineCold))
        .with_all([-1.0, 1.0].map(|k| part(Shape::chamfered(8.0, 20.0, 14.0, 2.0).at_xyz(k * 50.0, 0.0, 0.0), DarkPlate)))
        .glow(glow(Steady, Vec3::ZERO, cyan, 30.0))
        .glow(glow(Blink, Vec3::new(50.0, 12.0, 0.0), cyan, 4.0))
        .glow(glow(Blink, Vec3::new(-50.0, 12.0, 0.0), cyan, 4.0))
}

/// Things to crack open: relic monoliths, data cores, strongboxes, hulks.
pub fn cache(kind: CacheKind) -> Model {
    match kind {
        CacheKind::Relic => Model::new()
            .with(part(Shape::gem(6, 6.0, 30.0, 0.5).rot_x(FRAC_PI_2), CrystalRock).sharp())
            .with_all([-1.0, 1.0].map(|k| part(Shape::cuboid(3.0, 22.0, 10.0).at_xyz(k * 8.0, -2.0, 0.0), Brass)))
            .with(part(Shape::cylinder(8, 10.0, 3.0).rot_x(FRAC_PI_2).at_xyz(0.0, -14.0, 0.0), Gunmetal))
            .glow(glow(Steady, Vec3::ZERO, Vec3::new(0.7, 0.5, 1.0), 12.0)),
        CacheKind::Data => Model::new()
            .with(part(Shape::chamfered(12.0, 12.0, 12.0, 2.0), DarkPlate).layer(crate::gfx::model::Layer::strip(LampCyan, Vec3::Y).facing(crate::gfx::model::Facing::Side).band(0.3, 0.7).pitch(1.2)))
            .with(part(Shape::cylinder(6, 0.5, 14.0).rot_x(FRAC_PI_2).at_xyz(0.0, 12.0, 0.0), Chrome))
            .glow(glow(Blink, Vec3::new(0.0, 19.0, 0.0), Vec3::new(0.4, 0.9, 1.0), 3.0)),
        CacheKind::Strongbox => Model::new()
            .with(part(Shape::chamfered(16.0, 10.0, 12.0, 2.0), Hazard))
            .with(part(Shape::cuboid(16.5, 2.0, 12.5).at_xyz(0.0, 2.0, 0.0), DarkPlate))
            .glow(glow(Blink, Vec3::new(0.0, 7.0, 0.0), Vec3::new(1.0, 0.8, 0.3), 2.5)),
        CacheKind::Hulk => {
            let mut g = Gen::seeded(77);
            Model::new()
                .with_all((0..7).map(|i| {
                    let s = vec3(g.range(8.0, 26.0), g.range(4.0, 12.0), g.range(10.0, 40.0));
                    part(Shape::cuboid(s.x, s.y, s.z).rot_y(g.range(-0.6, 0.6)).rot_z(g.range(-0.4, 0.4)).at(g.unit_vec3() * g.range(0.0, 14.0)), [Hull, Rust, DarkPlate][i % 3])
                }))
                .with(part(Shape::cylinder(10, 7.0, 20.0).rot_y(0.7).at_xyz(10.0, -4.0, 12.0), Rust))
        }
    }
}

pub fn facility(kind: FacilityKind) -> Model {
    let base = Model::new().with(part(Shape::cuboid(14.0, 6.0, 14.0), Plate)).with(part(Shape::cuboid(30.0, 0.6, 9.0).at_xyz(0.0, 4.0, 0.0), Solar));
    match kind {
        FacilityKind::MiningRig => base
            .with(part(Shape::cylinder(6, 1.2, 26.0).rot_x(FRAC_PI_2).at_xyz(0.0, -14.0, 0.0), Hazard))
            .with(part(Shape::cone(6, 3.0, 6.0).rot_x(-FRAC_PI_2).at_xyz(0.0, -29.0, 0.0), Chrome)),
        FacilityKind::IceHarvester => base.with_all([-8.0, 8.0].map(|x| part(Shape::sphere(24, 6.0).at_xyz(x, -6.0, 0.0), Chrome))),
        FacilityKind::Hydroponics => base.with(part(Shape::sphere(40, 10.0).scale(vec3(1.0, 0.6, 1.0)).at_xyz(0.0, -5.0, 0.0), Glass)),
        FacilityKind::Smelter => base.with(part(Shape::cuboid(10.0, 10.0, 10.0).at_xyz(0.0, -7.0, 0.0), Rust)).with(part(Shape::cuboid(4.0, 2.0, 10.5).at_xyz(0.0, -4.0, 0.0), EngineHot)),
        FacilityKind::FabLab => base.with(part(Shape::cuboid(12.0, 10.0, 12.0).at_xyz(0.0, -7.0, 0.0), Windows)),
    }
    .glow(glow(Blink, vec3(0.0, 8.0, 0.0), Vec3::new(0.4, 1.0, 0.6), 2.5))
}

// DECISION asteroid-shapes [deliberate]: Asteroids are real meshes, not hulls: a sphere subdivided to 5,120 triangles, pushed out into one to three fused lumps, with ridged noise for rubbly relief, 6 to 13 craters (bowls with raised rims) and fine grit, then stretched. Hollows bake darker occlusion. Rock, ore rock, ice or crystal by what they hold.
//   why: the player found the rocks ugly up close; convex hulls of noisy points had no craters or hollows, only big flat facets.
//   alt: noise-displaced convex hulls (the previous rocks).
/// Unit-radius asteroid.
/// An asteroid's shape, as a height over the unit sphere: a few lumps,
/// craters, ridges and flat cleavage faces on a stretched ball.
pub struct RockForm {
    seed: u64,
    lumps: Vec<(Vec3, f32)>,
    craters: Vec<(Vec3, f32, f32)>,
    stretch: Vec3,
    cuts: Vec<(Vec3, f32)>,
    /// The farthest point, so the model fits a unit sphere.
    reach: f32,
}

impl RockForm {
    fn new(variant: u8) -> RockForm {
        let mut g = Gen::seeded(variant as u64 * 7 + 1);
        let seed = variant as u64;
        // Extra lumps fused on, as bulges toward their directions.
        let lumps: Vec<(Vec3, f32)> = (0..(variant % 3) as usize).map(|_| (g.unit_vec3(), g.range(0.25, 0.45))).collect();
        let craters: Vec<(Vec3, f32, f32)> = (0..6 + (variant as usize * 5) % 8)
            .map(|_| {
                let a = g.range(0.12, 0.5);
                (g.unit_vec3(), a, a * g.range(0.18, 0.32))
            })
            .collect();
        let stretch = vec3(g.range(0.85, 1.25), g.range(0.6, 0.95), g.range(0.85, 1.25));
        // A few flat cleavage faces, so it reads as broken rock, not a lump.
        let cuts: Vec<(Vec3, f32)> = (0..3 + (variant as usize * 3) % 5).map(|_| (g.unit_vec3(), g.range(0.78, 0.97))).collect();
        let f = RockForm { seed, lumps, craters, stretch, cuts, reach: 1.0 };
        let reach = icosphere(4).0.iter().map(|&n| f.point(n).length()).fold(0.0f32, f32::max);
        RockForm { reach, ..f }
    }

    /// Height at a direction, and how hollow it is there.
    fn height(&self, n: Vec3) -> (f32, f32) {
        let seed = self.seed;
        let base = (fbm3(n * 1.3, 3, seed) - 0.5) * 0.45;
        let bulge: f32 = self.lumps.iter().map(|&(d, w)| w * n.dot(d).max(0.0).powi(4)).sum();
        let ridged = {
            let r = 1.0 - (fbm3(n * 3.2, 3, seed + 7) * 2.0 - 1.0).abs();
            r * r * 0.12
        };
        let grit = (fbm3(n * 11.0, 2, seed + 13) - 0.5) * 0.035;
        let mut crater = 0.0;
        let mut hollow = 0.0f32;
        for &(c, a, depth) in &self.craters {
            let t = n.dot(c).clamp(-1.0, 1.0).acos() / a;
            if t < 1.0 {
                crater += depth * (t * t - 1.0);
                hollow = hollow.max(1.0 - t * t);
            }
            let rim = 1.0 - ((t - 1.05) / 0.3).powi(2);
            if rim > 0.0 {
                crater += depth * 0.35 * rim;
            }
        }
        let h = 1.0 + base + bulge + ridged + grit + crater;
        // Cleaved: no further out along each cut's normal than its plane
        // (a soft minimum, so the edges are worn rather than knife-sharp).
        let h = self.cuts.iter().fold(h, |h, &(d, c)| {
            let k = n.dot(d);
            if k <= 0.05 {
                return h;
            }
            let lim = c / k + grit * 0.5;
            let s = 0.04;
            let t = ((lim - h) / s * 0.5 + 0.5).clamp(0.0, 1.0);
            lim + (h - lim) * t - s * t * (1.0 - t)
        });
        (h, hollow)
    }

    /// The surface point over unit direction `n` (before fitting the unit
    /// sphere).
    fn point(&self, n: Vec3) -> Vec3 {
        n * self.height(n).0 * self.stretch
    }

    /// How far the surface is from the centre along local direction `d`, in
    /// units of the rock's radius (at most 1).
    pub fn surface(&self, d: Vec3) -> f32 {
        // The stretch is linear, so the sphere direction under `d` is `d`
        // un-stretched.
        let n = (d / self.stretch).normalize_or(Vec3::Y);
        self.point(n).length() / self.reach
    }
}

/// The shape of asteroid `variant`, built once.
pub fn rock_form(variant: u8) -> &'static RockForm {
    use std::sync::OnceLock;
    static FORMS: [OnceLock<RockForm>; 16] = [const { OnceLock::new() }; 16];
    FORMS[variant as usize % 16].get_or_init(|| RockForm::new(variant % 16))
}

pub fn asteroid(variant: u8, ore: Commodity) -> Model {
    let mat = match ore {
        Commodity::Ice => IceRock,
        Commodity::Crystal => CrystalRock,
        _ if variant % 2 == 0 => OreRock,
        _ => Rock,
    };
    let form = rock_form(variant);
    let (verts, tris) = icosphere(4);
    let shaped: Vec<(Vec3, f32)> = verts.iter().map(|&n| (form.point(n), form.height(n).1)).collect();
    let pos: Vec<Vec3> = shaped.iter().map(|(p, _)| *p / form.reach).collect();
    // Smooth normals, area-weighted.
    let mut normals = vec![Vec3::ZERO; pos.len()];
    for t in &tris {
        let [a, b, c] = t.map(|i| pos[i as usize]);
        let n = (b - a).cross(c - a);
        for &i in t {
            normals[i as usize] += n;
        }
    }
    let normals: Vec<Vec3> = normals.into_iter().map(|n| n.normalize_or_zero()).collect();
    // Hollows: crater floors and anything sunk below its neighbours.
    let mean = pos.iter().map(|p| p.length()).sum::<f32>() / pos.len() as f32;
    let ao: Vec<f32> = shaped.iter().zip(&pos).map(|((_, hollow), p)| {
        let low = ((mean - p.length()) / 0.15).clamp(0.0, 1.0);
        (1.0 - 0.35 * hollow - 0.3 * low).clamp(0.35, 1.0)
    }).collect();
    let look = rock_look(mat, variant as f32 * 0.37 + 0.11, 1.0);
    let mesh = Mesh { verts: pos, normals, tris, ao, rock: Some(look), ..Default::default() };
    Model::new().with(mesh_part(mesh, mat))
}

/// How each rock material shades, as procedural rock.
fn rock_look(mat: Mat, seed: f32, noise: f32) -> crate::gfx::model::RockLook {
    use crate::gfx::model::RockLook;
    let hex = |c: u32| vec3(((c >> 16) & 255) as f32 / 255.0, ((c >> 8) & 255) as f32 / 255.0, (c & 255) as f32 / 255.0);
    match mat {
        OreRock => RockLook { base: hex(0x5a524b), vein: hex(0xd9b46e), veins: 0.75, metal: 0.9, emit: 0.1, rough: 0.82, seed, noise },
        IceRock => RockLook { base: hex(0xaecbdb), vein: hex(0x3f7393), veins: 0.6, metal: 0.0, emit: 0.0, rough: 0.32, seed, noise },
        CrystalRock => RockLook { base: hex(0x423b48), vein: hex(0xb46ae6), veins: 0.9, metal: 0.0, emit: 0.7, rough: 0.78, seed, noise },
        _ => RockLook { base: hex(0x645a51), vein: hex(0x463e37), veins: 0.35, metal: 0.0, emit: 0.0, rough: 0.88, seed, noise },
    }
}

/// A unit icosphere subdivided `level` times: (vertices, triangles).
fn icosphere(level: u32) -> (Vec<Vec3>, Vec<[u32; 3]>) {
    let t = (1.0 + 5f32.sqrt()) / 2.0;
    let mut v: Vec<Vec3> = [(-1.0, t, 0.0), (1.0, t, 0.0), (-1.0, -t, 0.0), (1.0, -t, 0.0), (0.0, -1.0, t), (0.0, 1.0, t), (0.0, -1.0, -t), (0.0, 1.0, -t), (t, 0.0, -1.0), (t, 0.0, 1.0), (-t, 0.0, -1.0), (-t, 0.0, 1.0)]
        .iter()
        .map(|&(x, y, z)| vec3(x, y, z).normalize())
        .collect();
    let mut f: Vec<[u32; 3]> = vec![
        [0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11], [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6], [7, 1, 8],
        [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9], [4, 9, 5], [2, 4, 11], [6, 2, 10], [8, 6, 7], [9, 8, 1],
    ];
    for _ in 0..level {
        let mut mid: std::collections::HashMap<(u32, u32), u32> = std::collections::HashMap::new();
        let mut split = |a: u32, b: u32, v: &mut Vec<Vec3>| *mid.entry((a.min(b), a.max(b))).or_insert_with(|| {
            v.push(((v[a as usize] + v[b as usize]) * 0.5).normalize());
            v.len() as u32 - 1
        });
        f = f.iter().flat_map(|&[a, b, c]| {
            let (ab, bc, ca) = (split(a, b, &mut v), split(b, c, &mut v), split(c, a, &mut v));
            [[a, ab, ca], [b, bc, ab], [c, ca, bc], [ab, bc, ca]]
        }).collect();
    }
    (v, f)
}

// DECISION debris-scenery [deliberate]: Asteroid fields are filled out with clusters of 44 small rocks baked into one model each; they're scenery only and can't be mined.
//   why: a dense field without a draw call per pebble.
/// A drifting cluster of small rocks and gravel, baked as one model so an
/// asteroid field can be dense without a draw call per pebble. Purely
/// scenery: the minable asteroids are separate.
/// One rock of a debris cluster: where it sits, its size and shape.
#[derive(Clone, Copy, Debug)]
pub struct Pebble {
    pub at: Vec3,
    pub r: f32,
    stretch: Vec3,
    turn: f32,
    big: bool,
    mat: Mat,
    seed: u64,
}

/// The rocks of debris cluster `variant` (in the cluster's own frame), laid
/// out once.
pub fn debris_layout(variant: u8) -> &'static [Pebble] {
    use std::sync::OnceLock;
    static LAYOUTS: [OnceLock<Vec<Pebble>>; 4] = [const { OnceLock::new() }; 4];
    LAYOUTS[variant as usize % 4].get_or_init(|| {
        let mut g = Gen::seeded((variant % 4) as u64 * 31 + 5);
        let seed = 1000 + (variant % 4) as u64 * 17;
        (0..44)
            .map(|i| {
                let big = g.chance(0.12);
                let r = g.range(0.8, 4.5) * if big { 2.2 } else { 1.0 };
                let at = g.unit_vec3() * g.range(10.0, 170.0) * vec3(1.0, 0.35, 1.0);
                let stretch = vec3(g.range(0.7, 1.3), g.range(0.5, 0.9), g.range(0.7, 1.3));
                let mat = *g.pick(&[Rock, Rock, Rock, OreRock, IceRock]);
                Pebble { at, r, stretch, turn: g.range(0.0, 6.0), big, mat, seed: seed + i as u64 }
            })
            .collect()
    })
}

impl Pebble {
    /// The radius of a ball that roughly fills it, for bumping into.
    pub fn solid(&self) -> f32 {
        self.r * (self.stretch.x + self.stretch.y + self.stretch.z) / 3.0 * 0.9
    }
}

pub fn debris(variant: u8) -> Model {
    let rocks: Vec<Part> = debris_layout(variant)
        .iter()
        .map(|p| {
            let (verts, tris) = icosphere(if p.big { 3 } else { 2 });
            let s = p.seed;
            let rot = glam::Quat::from_rotation_y(p.turn);
            let local: Vec<Vec3> = verts.iter().map(|&n| n * (1.0 + (fbm3(n * 2.0 * p.r.sqrt(), 3, s) - 0.5) * 0.8) * p.stretch).collect();
            let pos: Vec<Vec3> = local.iter().map(|&q| p.at + rot * (q * p.r)).collect();
            let mut normals = vec![Vec3::ZERO; pos.len()];
            for t in &tris {
                let [a, b, c] = t.map(|i| pos[i as usize]);
                let n = (b - a).cross(c - a);
                for &i in t {
                    normals[i as usize] += n;
                }
            }
            let normals: Vec<Vec3> = normals.into_iter().map(|n| n.normalize_or_zero()).collect();
            let ao = local.iter().map(|q| (0.55 + 0.45 * q.length()).clamp(0.4, 1.0)).collect();
            let look = rock_look(p.mat, (s % 97) as f32 * 0.37, 1.0 / p.r.max(0.5));
            mesh_part(Mesh { verts: pos, normals, tris, ao, rock: Some(look), ..Default::default() }, p.mat)
        })
        .collect();
    Model::new().with_all(rocks)
}

/// A torn-off piece of hull about a metre across: a jagged bit of plating,
/// sometimes with a length of frame still attached.
pub fn scrap(variant: u8) -> Model {
    let mut g = Gen::seeded(0x5c4a_9 + variant as u64 * 7);
    let flat = vec3(1.0, g.range(0.15, 0.35), g.range(0.6, 0.9));
    let plate = Shape::from_points((0..12).map(|_| g.unit_vec3() * flat * g.range(0.5, 1.0)));
    let mat = *g.pick(&[DarkPlate, Gunmetal, Plate, Carbon]);
    let mut m = Model::new().with(part(plate, mat));
    if variant % 2 == 0 {
        let strut = Shape::cuboid(0.12, 0.12, g.range(1.2, 1.8)).rot_y(g.range(-0.8, 0.8)).rot_x(g.range(-0.4, 0.4)).at_xyz(g.range(-0.3, 0.3), 0.1, 0.0);
        m = m.with(part(strut, Gunmetal));
    }
    m
}

/// A jettisoned cargo pod: hazard-striped canister with a beacon.
pub fn pod() -> Model {
    Model::new()
        .with(part(Shape::cylinder(8, 1.6, 4.0).rot_x(std::f32::consts::FRAC_PI_2), Hazard))
        .with(part(Shape::cylinder(8, 1.75, 0.6).rot_x(std::f32::consts::FRAC_PI_2).at_xyz(0.0, 1.6, 0.0), DarkPlate))
        .with(part(Shape::cylinder(8, 1.75, 0.6).rot_x(std::f32::consts::FRAC_PI_2).at_xyz(0.0, -1.6, 0.0), DarkPlate))
        .glow(glow(Blink, Vec3::new(0.0, 2.3, 0.0), Vec3::new(1.0, 0.8, 0.3), 1.6))
        .rounded(0.4)
}

/// A launchable droid breacher craft: armored hull, pointed hull-cutter nose,
/// stabilizer fins and thruster bell (oriented along -Z).
pub fn boarding_pod() -> Model {
    Model::new()
        .with(part(Shape::cylinder(8, 1.4, 4.6).rot_x(std::f32::consts::FRAC_PI_2), DarkPlate))
        .with(part(Shape::cone(8, 1.35, 2.2).rot_x(-std::f32::consts::FRAC_PI_2).at_xyz(0.0, 0.0, -3.3), Hazard))
        .with(part(Shape::cylinder(8, 1.0, 1.0).rot_x(std::f32::consts::FRAC_PI_2).at_xyz(0.0, 0.0, 2.5), Gunmetal))
        .with(part(Shape::cuboid(3.4, 0.22, 1.6).at_xyz(0.0, 0.0, 1.1), Gunmetal))
        .with(part(Shape::cuboid(0.22, 2.6, 1.6).at_xyz(0.0, 0.0, 1.1), Gunmetal))
        .glow(glow(Engine, Vec3::new(0.0, 0.0, 3.1), Vec3::new(0.45, 0.95, 0.65), 2.4))
        .rounded(0.25)
}
