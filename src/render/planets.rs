//! Worlds on the GPU: a dense UV sphere shared by every planet and star,
//! per-planet surface maps baked once on arrival in a system, an
//! atmosphere shell and ring annuli. See `planet_glsl` for the shaders.

use super::planet_glsl as glsl;
use crate::content::celestial;
use crate::gfx::texel::hex;
use crate::rng::Gen;
use crate::sim::world::{Planet, PlanetKind};
use glam::{Mat4, Quat, Vec3};
use miniquad::*;
use std::collections::HashMap;

crate::tweaks! {
    pub struct Tweaks {}
}

pub const MAP_W: u32 = 2048;
pub const MAP_H: u32 = 1024;
const RING_W: u32 = 1024;
const SEG_U: u32 = 160;
const SEG_V: u32 = 96;
const RING_SEGS: u32 = 256;
/// Atmosphere shell radius, in planet radii.
pub const AIR_TOP: f32 = 1.045;

#[repr(C)]
#[derive(Clone, Copy)]
struct SphereVertex {
    pos: [f32; 3],
    uv: [f32; 2],
}

#[repr(C)]
struct BakeUniforms {
    kind: [f32; 4],
    seed: [f32; 4],
    shape: [f32; 4],
    pal: [[f32; 4]; 6],
}

#[repr(C)]
pub struct BodyUniforms {
    pub view_proj: Mat4,
    pub model: Mat4,
    pub light_pos: [f32; 4],
    pub light_color: [f32; 4],
    pub params: [f32; 4],
    pub atmo: [f32; 4],
    pub glowc: [f32; 4],
    pub ring: [f32; 4],
    pub ring_n: [f32; 4],
    pub extra: [f32; 4],
}

#[repr(C)]
struct AtmoUniforms {
    view_proj: Mat4,
    model: Mat4,
    light_pos: [f32; 4],
    light_color: [f32; 4],
    atmo: [f32; 4],
    extra: [f32; 4],
}

#[repr(C)]
struct RingUniforms {
    view_proj: Mat4,
    model: Mat4,
    light_pos: [f32; 4],
    light_color: [f32; 4],
    ring: [f32; 4],
    extra: [f32; 4],
}

/// Baked maps for one planet.
struct Maps {
    surf: TextureId,
    aux: TextureId,
    ring: TextureId,
    passes: Vec<RenderPass>,
}

pub struct Worlds {
    bake: Pipeline,
    body: Pipeline,
    atmo: Pipeline,
    ring: Pipeline,
    sphere: (BufferId, BufferId, i32),
    annulus: (BufferId, BufferId, i32),
    maps: HashMap<(u8, u8), Maps>,
    blank: TextureId,
}

/// One world to draw this frame (camera-relative).
pub struct WorldDraw {
    pub key: (u8, u8),
    pub planet: Option<Planet>,
    pub centre: Vec3,
    pub radius: f32,
    pub rot: Quat,
    /// Orientation of the ring plane (the tilted equator).
    pub ring_rot: Quat,
    pub star: Option<Vec3>,
}

fn f4(name: &str) -> UniformDesc {
    UniformDesc::new(name, UniformType::Float4)
}

fn mat(name: &str) -> UniformDesc {
    UniformDesc::new(name, UniformType::Mat4)
}

fn shader(ctx: &mut dyn RenderingBackend, vs: &str, fs: &str, images: &[&str], uniforms: Vec<UniformDesc>) -> ShaderId {
    ctx.new_shader(
        ShaderSource::Glsl { vertex: vs, fragment: fs },
        ShaderMeta { images: images.iter().map(|s| s.to_string()).collect(), uniforms: UniformBlockLayout { uniforms } },
    )
    .unwrap_or_else(|e| panic!("planet shader error: {e:?}"))
}

/// Unit UV sphere whose seam column is duplicated, so texture coordinates
/// interpolate without a jump (and hardware mip selection stays sane).
fn uv_sphere() -> (Vec<SphereVertex>, Vec<u32>) {
    let mut v = vec![];
    for j in 0..=SEG_V {
        for i in 0..=SEG_U {
            let (u, t) = (i as f32 / SEG_U as f32, j as f32 / SEG_V as f32);
            let phi = (u - 0.5) * std::f32::consts::TAU;
            let th = t * std::f32::consts::PI;
            let p = Vec3::new(phi.cos() * th.sin(), th.cos(), phi.sin() * th.sin());
            v.push(SphereVertex { pos: p.to_array(), uv: [u, t] });
        }
    }
    let row = SEG_U + 1;
    let mut idx = vec![];
    for j in 0..SEG_V {
        for i in 0..SEG_U {
            let (a, b, c, d) = (j * row + i, j * row + i + 1, (j + 1) * row + i, (j + 1) * row + i + 1);
            // Counter-clockwise seen from outside.
            idx.extend([a, b, c, b, d, c]);
        }
    }
    (v, idx)
}

/// Flat annulus in the XZ plane, radii 0.4..1 (the shader reads radius from
/// position and discards outside the planet's ring span).
fn annulus() -> (Vec<SphereVertex>, Vec<u32>) {
    let mut v = vec![];
    for i in 0..=RING_SEGS {
        let a = i as f32 / RING_SEGS as f32 * std::f32::consts::TAU;
        let d = Vec3::new(a.cos(), 0.0, a.sin()) / (std::f32::consts::PI / RING_SEGS as f32).cos();
        v.push(SphereVertex { pos: (d * 0.4).to_array(), uv: [0.0, 0.0] });
        v.push(SphereVertex { pos: (d * 1.0).to_array(), uv: [1.0, 0.0] });
    }
    let idx = (0..RING_SEGS).flat_map(|i| {
        let (a, b, c, d) = (i * 2, i * 2 + 1, i * 2 + 2, i * 2 + 3);
        [a, b, c, b, d, c]
    });
    (v, idx.collect())
}

/// Everything the bake shader needs to paint one planet, from its seed.
fn recipe(p: &Planet) -> BakeUniforms {
    let mut g = Gen::seeded(p.seed ^ 0x9a1e7);
    let c = |x: u32| hex(x).extend(1.0).to_array();
    let jitter = |g: &mut Gen, x: u32, k: f32| {
        let v = hex(x) * Vec3::new(g.range(1.0 - k, 1.0 + k), g.range(1.0 - k, 1.0 + k), g.range(1.0 - k, 1.0 + k));
        v.clamp(Vec3::ZERO, Vec3::ONE).extend(1.0).to_array()
    };
    let (kind, shape, pal): (f32, [f32; 4], [[f32; 4]; 6]) = match p.kind {
        PlanetKind::Terran => (
            0.0,
            [g.range(-0.05, 0.08), g.range(0.78, 0.9), g.range(0.3, 0.45), g.range(0.6, 1.4)],
            [jitter(&mut g, 0x0e2f62, 0.2), jitter(&mut g, 0x1f6a9a, 0.15), jitter(&mut g, 0xc2a36a, 0.12), jitter(&mut g, 0x2f5a22, 0.2), jitter(&mut g, 0x4a7a3a, 0.2), jitter(&mut g, 0x7a6a5c, 0.15)],
        ),
        PlanetKind::Ocean => (
            1.0,
            [g.range(0.18, 0.3), g.range(0.8, 0.92), g.range(0.4, 0.55), g.range(0.8, 1.6)],
            [jitter(&mut g, 0x0a2350, 0.2), jitter(&mut g, 0x1a6aa0, 0.2), jitter(&mut g, 0xb8a070, 0.1), jitter(&mut g, 0x2a6a32, 0.2), jitter(&mut g, 0x3e7a3a, 0.2), jitter(&mut g, 0x6a645c, 0.1)],
        ),
        PlanetKind::Desert => {
            let pals = [[0xa8622e, 0xd8a060, 0xe8c890, 0x6a3418, 0xe0b070, 0xe8e0d0], [0x8a6a4a, 0xc0a080, 0xe0d0b0, 0x5a4030, 0xd8c098, 0xf0ece0], [0x9a4a3a, 0xc8785a, 0xe0a888, 0x5a2a22, 0xd89070, 0xe8d8d0]];
            let pl = pals[g.int(0, 2) as usize];
            (2.0, [0.0, g.range(0.85, 0.96), g.range(0.1, 0.3), g.range(0.6, 1.4)], pl.map(|x| jitter(&mut g, x, 0.08)))
        }
        PlanetKind::Ice => (
            3.0,
            [0.0, 0.0, g.range(0.0, 0.25), g.range(0.6, 1.4)],
            [jitter(&mut g, 0xdfe8ee, 0.05), jitter(&mut g, 0xf4f8fa, 0.03), jitter(&mut g, 0x9a6a50, 0.2), jitter(&mut g, 0x8ab0c8, 0.1), c(0xffffff), c(0xffffff)],
        ),
        PlanetKind::Lava => (
            4.0,
            [g.range(-0.34, -0.2), 0.0, g.range(0.2, 0.5), g.range(0.8, 1.6)],
            [jitter(&mut g, 0x1c1816, 0.1), jitter(&mut g, 0x3a302a, 0.1), jitter(&mut g, 0xff4a10, 0.1), jitter(&mut g, 0xffc040, 0.1), c(0), c(0)],
        ),
        PlanetKind::Barren => {
            let pals = [[0x6a6662, 0x9a948c, 0x3e3c3a], [0x7a6a58, 0xa8947a, 0x4a3e34], [0x5a5a60, 0x8a8a92, 0x2e2e34]];
            let pl = pals[g.int(0, 2) as usize].map(|x| jitter(&mut g, x, 0.06));
            (6.0, [0.0, 0.0, 0.0, 1.0], [pl[0], pl[1], pl[2], c(0), c(0), c(0)])
        }
        PlanetKind::Gas => {
            let pals = [
                [0xe8d2b0, 0xc79a6a, 0x8a5a3a, 0xf2e6d0, 0xf6eee0, 0xb04a2a],
                [0xb8d2ec, 0x6f95c4, 0x2f4f86, 0xe2eef8, 0xeaf2fa, 0x1a2a5a],
                [0xe6dca8, 0xb89a5a, 0x6e5a32, 0xf4eed2, 0xf8f2e0, 0x8a3a1a],
                [0xdcb8e6, 0x9a6ab8, 0x4e3478, 0xf0e2f4, 0xf6eef8, 0x3a1a5a],
                [0xd8c0a0, 0xa87850, 0x5a3820, 0xe8d8c0, 0xf0e4d0, 0x7a2a10],
            ];
            let pl = pals[g.int(0, pals.len() as i32 - 1) as usize].map(|x| jitter(&mut g, x, 0.06));
            (5.0, [0.0, 0.0, 0.0, g.range(0.8, 1.6)], pl)
        }
        PlanetKind::Toxic => (
            7.0,
            [0.0, 0.0, 0.0, g.range(1.5, 3.0)],
            [jitter(&mut g, 0xe8d090, 0.06), jitter(&mut g, 0xd0b060, 0.06), jitter(&mut g, 0xa88a40, 0.06), jitter(&mut g, 0xf4e8c0, 0.04), c(0xf0e0b0), c(0xc0a050)],
        ),
        PlanetKind::IceGiant => (
            8.0,
            [0.0, 0.0, 0.0, g.range(0.6, 1.2)],
            [jitter(&mut g, 0x8ad0e0, 0.08), jitter(&mut g, 0x5aa8d0, 0.08), jitter(&mut g, 0x3a78b0, 0.08), jitter(&mut g, 0xd8f4fa, 0.04), c(0xe8f8ff), c(0x1a3a6a)],
        ),
    };
    let s = Vec3::new(g.range(-40.0, 40.0), g.range(-40.0, 40.0), g.range(-40.0, 40.0));
    BakeUniforms { kind: [kind, 0.0, 0.0, 0.0], seed: [s.x, s.y, s.z, g.f32()], shape, pal }
}

// DECISION ring-profile [inferred]: Rings are a lit annulus with a baked radial profile of many ringlets of varying density and tint, with the odd clean gap. They scatter light forward when seen against the sun and take the planet's shadow.
/// Radial profile of the rings: many ringlets of varying density and tint,
/// with the odd clean gap.
fn ring_profile(p: &Planet) -> Vec<u8> {
    let mut g = Gen::seeded(p.seed ^ 0x7269_6e67);
    let tints = [Vec3::new(0.85, 0.78, 0.66), Vec3::new(0.72, 0.64, 0.52), Vec3::new(0.9, 0.88, 0.84), Vec3::new(0.62, 0.66, 0.72)];
    let tint = tints[g.int(0, 3) as usize];
    let gaps: Vec<(f32, f32)> = (0..g.int(1, 3)).map(|_| (g.range(0.2, 0.85), g.range(0.01, 0.04))).collect();
    let bands: Vec<(f32, f32, f32)> = (0..9).map(|_| (g.range(0.0, 1.0), g.range(0.04, 0.2), g.range(0.3, 1.0))).collect();
    let seed = g.u64();
    let mut px = vec![];
    for i in 0..RING_W {
        let u = (i as f32 + 0.5) / RING_W as f32;
        let fine = crate::geom::noise::fbm3(Vec3::new(u * 240.0, 0.5, 0.5), 5, seed);
        let lets = crate::geom::noise::fbm3(Vec3::new(u * 900.0, 3.5, 0.5), 3, seed + 1);
        let coarse: f32 = bands.iter().map(|&(c, w, k)| k * (-((u - c) / w).powi(2)).exp()).sum::<f32>().min(1.0);
        let edge = smoothstep(0.0, 0.04, u) * smoothstep(1.0, 0.92, u);
        let gap = gaps.iter().fold(1.0f32, |a, &(c, w)| a * smoothstep(w * 0.5, w, (u - c).abs()));
        let ringlets = smoothstep(0.25, 0.75, fine) * 0.7 + smoothstep(0.3, 0.7, lets) * 0.3;
        let a = (0.1 + 0.9 * coarse) * (0.15 + 0.95 * ringlets) * edge * gap;
        let shade = 0.7 + 0.45 * fine + 0.25 * lets;
        let c = (tint * shade).clamp(Vec3::ZERO, Vec3::ONE);
        let b = |x: f32| (x.clamp(0.0, 1.0) * 255.0) as u8;
        px.extend([b(c.x), b(c.y), b(c.z), b(a.min(0.95))]);
    }
    // Four identical rows (some drivers dislike one-texel-high mip chains).
    let row = px.clone();
    (0..3).for_each(|_| px.extend_from_slice(&row));
    px
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

// DECISION planet-tilt [inferred]: Each planet has a seeded axial tilt, and its rings lie in its tilted equator.
/// Spin axis and ring plane of a planet: a seeded tilt.
pub fn tilt(p: &Planet) -> Quat {
    let mut g = Gen::seeded(p.seed ^ 0x711);
    Quat::from_rotation_z(g.range(-0.45, 0.45)) * Quat::from_rotation_x(g.range(-0.3, 0.3))
}

/// Ring span in planet radii.
pub fn ring_span(p: &Planet) -> (f32, f32) {
    let mut g = Gen::seeded(p.seed ^ 0x5a5a);
    (g.range(1.3, 1.6), g.range(2.1, 2.6))
}

/// (emission colour, colour comes from the albedo?) for night lights.
fn glow_of(kind: PlanetKind) -> [f32; 4] {
    match kind {
        PlanetKind::Lava => [1.0, 0.5, 0.2, 1.0],
        PlanetKind::Toxic | PlanetKind::Gas | PlanetKind::IceGiant | PlanetKind::Barren => [0.0; 4],
        _ => [1.0, 0.72, 0.38, 0.0],
    }
}

/// Bump strength per kind (in units of planet radius per unit elevation).
fn relief(kind: PlanetKind) -> f32 {
    match kind {
        PlanetKind::Gas | PlanetKind::Toxic | PlanetKind::IceGiant => 0.0,
        PlanetKind::Barren => 0.02,
        PlanetKind::Ice => 0.012,
        _ => 0.016,
    }
}

fn is_giant(kind: PlanetKind) -> bool {
    matches!(kind, PlanetKind::Gas | PlanetKind::Toxic | PlanetKind::IceGiant)
}

impl Worlds {
    pub fn new(ctx: &mut dyn RenderingBackend) -> Worlds {
        let quad_attr = [VertexAttribute::new("in_pos", VertexFormat::Float2)];
        let bake_fs = format!("{}{}{}", glsl::BAKE_HEAD, glsl::NOISE, glsl::BAKE_BODY);
        let bake_shader = shader(ctx, super::shaders::QUAD_VS, &bake_fs, &[], vec![f4("kind"), f4("seed"), f4("shape"), f4("pal0"), f4("pal1"), f4("pal2"), f4("pal3"), f4("pal4"), f4("pal5")]);
        let bake = ctx.new_pipeline(&[BufferLayout::default()], &quad_attr, bake_shader, PipelineParams::default());

        let attrs = [VertexAttribute::new("in_pos", VertexFormat::Float3), VertexAttribute::new("in_uv", VertexFormat::Float2)];
        let body_fs = format!("{}{}{}", glsl::BODY_HEAD, glsl::NOISE, glsl::BODY_BODY);
        let body_shader = shader(
            ctx,
            glsl::BODY_VS,
            &body_fs,
            &["surf_tex", "aux_tex", "ring_tex", "env_lo"],
            vec![mat("view_proj"), mat("model"), f4("light_pos"), f4("light_color"), f4("params"), f4("atmo"), f4("glowc"), f4("ring"), f4("ring_n"), f4("extra")],
        );
        let body = ctx.new_pipeline(&[BufferLayout::default()], &attrs, body_shader, PipelineParams { depth_test: Comparison::LessOrEqual, depth_write: true, cull_face: CullFace::Back, ..Default::default() });

        let additive = Some(BlendState::new(Equation::Add, BlendFactor::One, BlendFactor::One));
        let keep_alpha = Some(BlendState::new(Equation::Add, BlendFactor::Zero, BlendFactor::One));
        // NB: miniquad only depth-tests pipelines that also write depth. The
        // shell (back faces only) and the thin ring can afford to write it.
        let atmo_fs = format!("{}{}", glsl::ATMO_HEAD, glsl::ATMO_BODY);
        let atmo_shader = shader(ctx, glsl::BODY_VS, &atmo_fs, &[], vec![mat("view_proj"), mat("model"), f4("light_pos"), f4("light_color"), f4("atmo"), f4("extra")]);
        let atmo = ctx.new_pipeline(
            &[BufferLayout::default()],
            &attrs,
            atmo_shader,
            PipelineParams { depth_test: Comparison::LessOrEqual, depth_write: true, cull_face: CullFace::Front, color_blend: additive, alpha_blend: keep_alpha, ..Default::default() },
        );

        let ring_fs = format!("{}{}", glsl::RING_HEAD, glsl::RING_BODY);
        let ring_shader = shader(ctx, glsl::BODY_VS, &ring_fs, &["ring_tex"], vec![mat("view_proj"), mat("model"), f4("light_pos"), f4("light_color"), f4("ring"), f4("extra")]);
        let over = Some(BlendState::new(Equation::Add, BlendFactor::One, BlendFactor::OneMinusValue(BlendValue::SourceAlpha)));
        let ring = ctx.new_pipeline(
            &[BufferLayout::default()],
            &attrs,
            ring_shader,
            PipelineParams { depth_test: Comparison::LessOrEqual, depth_write: true, cull_face: CullFace::Nothing, color_blend: over, alpha_blend: keep_alpha, ..Default::default() },
        );

        let upload = |ctx: &mut dyn RenderingBackend, (v, i): (Vec<SphereVertex>, Vec<u32>)| {
            let vb = ctx.new_buffer(BufferType::VertexBuffer, BufferUsage::Immutable, BufferSource::slice(&v));
            let ib = ctx.new_buffer(BufferType::IndexBuffer, BufferUsage::Immutable, BufferSource::slice(&i));
            (vb, ib, i.len() as i32)
        };
        let sphere = upload(ctx, uv_sphere());
        let annulus = upload(ctx, annulus());
        let blank = ctx.new_texture_from_rgba8(1, 1, &[0, 0, 0, 0]);
        Worlds { bake, body, atmo, ring, sphere, annulus, maps: HashMap::new(), blank }
    }

    /// Bake (once) the maps of every planet in `keep`; drop everything else.
    pub fn ensure(&mut self, ctx: &mut dyn RenderingBackend, quad: (BufferId, BufferId), planets: &[((u8, u8), &Planet)]) {
        let stale: Vec<(u8, u8)> = self.maps.keys().filter(|k| !planets.iter().any(|(p, _)| p == *k)).copied().collect();
        for k in stale {
            let m = self.maps.remove(&k).unwrap();
            m.passes.into_iter().for_each(|p| ctx.delete_render_pass(p));
            [m.surf, m.aux, m.ring].into_iter().for_each(|t| ctx.delete_texture(t));
        }
        for &(key, p) in planets {
            if self.maps.contains_key(&key) {
                continue;
            }
            let params = TextureParams {
                width: MAP_W,
                height: MAP_H,
                format: TextureFormat::RGBA8,
                min_filter: FilterMode::Linear,
                mag_filter: FilterMode::Linear,
                mipmap_filter: MipmapFilterMode::Linear,
                allocate_mipmaps: true,
                wrap: TextureWrap::Repeat,
                ..Default::default()
            };
            let r = recipe(p);
            let mut passes = vec![];
            let mut maps = [None, None];
            for (i, slot) in maps.iter_mut().enumerate() {
                let tex = ctx.new_render_texture(params);
                ctx.texture_set_wrap(tex, TextureWrap::Repeat, TextureWrap::Clamp);
                let pass = ctx.new_render_pass(tex, None);
                let u = BakeUniforms { kind: [r.kind[0], i as f32, 0.0, 0.0], ..r };
                ctx.begin_pass(Some(pass), PassAction::clear_color(0.0, 0.0, 0.0, 0.0));
                ctx.apply_pipeline(&self.bake);
                ctx.apply_bindings(&Bindings { vertex_buffers: vec![quad.0], index_buffer: quad.1, images: vec![] });
                ctx.apply_uniforms(UniformsSource::table(&u));
                ctx.draw(0, 6, 1);
                ctx.end_render_pass();
                ctx.texture_generate_mipmaps(tex);
                passes.push(pass);
                *slot = Some(tex);
            }
            let ring = if p.ring {
                let t = ctx.new_texture(
                    TextureAccess::Static,
                    TextureSource::Bytes(&ring_profile(p)),
                    TextureParams { width: RING_W, height: 4, format: TextureFormat::RGBA8, min_filter: FilterMode::Linear, mag_filter: FilterMode::Linear, mipmap_filter: MipmapFilterMode::Linear, allocate_mipmaps: true, ..Default::default() },
                );
                ctx.texture_generate_mipmaps(t);
                t
            } else {
                ctx.new_texture_from_rgba8(1, 1, &[0, 0, 0, 0])
            };
            self.maps.insert(key, Maps { surf: maps[0].unwrap(), aux: maps[1].unwrap(), ring, passes });
        }
    }

    fn light(sun: Vec3, sun_color: Vec3) -> ([f32; 4], [f32; 4]) {
        (sun.extend(1.0).to_array(), sun_color.extend(1.0).to_array())
    }

    /// Opaque bodies: planets and the star.
    pub fn draw_bodies(&self, ctx: &mut dyn RenderingBackend, view_proj: Mat4, draws: &[WorldDraw], sun: Vec3, sun_color: Vec3, env_lo: TextureId, time: f32, pix: f32) {
        let (light_pos, light_color) = Self::light(sun, sun_color);
        ctx.apply_pipeline(&self.body);
        for d in draws {
            let model = Mat4::from_scale_rotation_translation(Vec3::splat(d.radius), d.rot, d.centre);
            let (images, u) = match (&d.planet, d.star) {
                (_, Some(c)) => (
                    vec![self.blank, self.blank, self.blank, env_lo],
                    BodyUniforms {
                        view_proj,
                        model,
                        light_pos,
                        light_color: c.extend(1.0).to_array(),
                        params: [time, 0.0, pix, 0.0],
                        atmo: [0.0; 4],
                        glowc: [0.0; 4],
                        ring: [0.0; 4],
                        ring_n: [0.0; 4],
                        extra: [d.radius, 1.0, 9.0, 0.0],
                    },
                ),
                (Some(p), None) => {
                    let Some(m) = self.maps.get(&d.key) else { continue };
                    let (atmo_c, atmo_k) = celestial::atmosphere(p.kind).unwrap_or((Vec3::ZERO, 0.0));
                    let (r0, r1) = ring_span(p);
                    let rn = d.ring_rot * Vec3::Y;
                    let drift = if is_giant(p.kind) { 0.0006 } else { 0.0 };
                    (
                        vec![m.surf, m.aux, m.ring, env_lo],
                        BodyUniforms {
                            view_proj,
                            model,
                            light_pos,
                            light_color,
                            params: [time, 0.0, pix, relief(p.kind)],
                            atmo: atmo_c.extend(atmo_k).to_array(),
                            glowc: glow_of(p.kind),
                            ring: [r0, r1, if p.ring { 1.0 } else { 0.0 }, 0.00025],
                            ring_n: rn.extend(0.0).to_array(),
                            extra: [d.radius, 0.0, if p.kind == PlanetKind::Lava { 0.8 } else { 1.1 }, drift],
                        },
                    )
                }
                _ => continue,
            };
            ctx.apply_bindings(&Bindings { vertex_buffers: vec![self.sphere.0], index_buffer: self.sphere.1, images });
            ctx.apply_uniforms(UniformsSource::table(&u));
            ctx.draw(0, self.sphere.2, 1);
        }
    }

    /// Translucent layers: air shells, then rings.
    pub fn draw_layers(&self, ctx: &mut dyn RenderingBackend, view_proj: Mat4, draws: &[WorldDraw], sun: Vec3, sun_color: Vec3) {
        let (light_pos, light_color) = Self::light(sun, sun_color);
        ctx.apply_pipeline(&self.atmo);
        for d in draws {
            let Some(p) = &d.planet else { continue };
            let Some((c, k)) = celestial::atmosphere(p.kind) else { continue };
            let model = Mat4::from_scale_rotation_translation(Vec3::splat(d.radius * AIR_TOP), d.rot, d.centre);
            let u = AtmoUniforms { view_proj, model, light_pos, light_color, atmo: c.extend(k).to_array(), extra: [d.radius, AIR_TOP, 0.0, 0.0] };
            ctx.apply_bindings(&Bindings { vertex_buffers: vec![self.sphere.0], index_buffer: self.sphere.1, images: vec![] });
            ctx.apply_uniforms(UniformsSource::table(&u));
            ctx.draw(0, self.sphere.2, 1);
        }
        ctx.apply_pipeline(&self.ring);
        for d in draws {
            let Some(p) = d.planet.as_ref().filter(|p| p.ring) else { continue };
            let Some(m) = self.maps.get(&d.key) else { continue };
            let (r0, r1) = ring_span(p);
            let model = Mat4::from_scale_rotation_translation(Vec3::splat(d.radius * r1 * 1.01), d.ring_rot, d.centre);
            // The annulus spans 0.4..1 of its scale; express the ring span in that frame.
            let s = r1 * 1.01;
            let u = RingUniforms { view_proj, model, light_pos, light_color, ring: [r0 / s, r1 / s, 0.0, 0.0], extra: [d.radius, 0.0, 0.0, 0.0] };
            ctx.apply_bindings(&Bindings { vertex_buffers: vec![self.annulus.0], index_buffer: self.annulus.1, images: vec![m.ring] });
            ctx.apply_uniforms(UniformsSource::table(&u));
            ctx.draw(0, self.annulus.2, 1);
        }
    }
}

/// Model rotation of a planet at time `t`: tilted axis, slow spin.
pub fn spin(p: &Planet, t: f32, i: usize) -> Quat {
    tilt(p) * Quat::from_rotation_y(t * 0.004 + i as f32)
}

