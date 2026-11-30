//! The renderer: the one place that touches the GPU. It reads a `&World`
//! and a widget list and draws them; it never changes game state.
//!
//! Passes: (1) offscreen HDR — sky, PBR hull meshes, additive glows;
//! (2) bloom and grade to the window; (3) UI.

pub mod face;
pub mod font;
pub mod glyphs;
pub mod icons;
pub mod planet_glsl;
pub mod planets;
pub mod shaders;

use crate::content::fittings::{self, Fitting};
use crate::content::{self, ModelKey};
use crate::gfx::anim::skin;
use crate::gfx::atlas::{bake_atlas, MatInfo};
use crate::gfx::materials::Mat;
use crate::gfx::mesh::bake_mesh;
use crate::gfx::model::{Bone, Glow, GlowKind, Socket, SocketKind};
use crate::sim::data::WeaponKind;
use crate::sim::design::{Design, ModuleKind, Slot};
use crate::sim::world::*;
use crate::ui::camera::{camera, CamMats};
use crate::ui::widgets::{Rect, Screen, Widget};
use glyphs::{GlyphAtlas, Key};
use glam::{Mat4, Quat, Vec2, Vec3, Vec4};
use miniquad::*;
use crate::tweak::tweaks;
use std::collections::HashMap;

// DECISION render-passes [deliberate]: The scene renders in linear HDR into an offscreen target at the window's full resolution, then is bloomed and graded onto the window, with the UI drawn on top.
//   why: post-processing needs the HDR scene; full resolution keeps everything sharp.
const MAX_BONES: usize = 16;
const SHADOW_SIZE: u32 = 2048;
const BLOOM_LEVELS: usize = 6;

#[repr(C)]
struct MeshUniforms {
    view_proj: Mat4,
    bones: [Mat4; MAX_BONES],
    shadow_mat: Mat4,
    light_pos: [f32; 4],
    light_color: [f32; 4],
    params: [f32; 4],
    params2: [f32; 4],
    params3: [f32; 4],
}

#[repr(C)]
struct ShadowUniforms {
    view_proj: Mat4,
    bones: [Mat4; MAX_BONES],
}

#[repr(C)]
struct SkyBakeUniforms {
    sky_a: [f32; 4],
    sky_b: [f32; 4],
    sky_axis: [f32; 4],
    detail: [f32; 4],
}

#[repr(C)]
struct SkyUniforms {
    sky_basis: Mat4,
    sky_axis: [f32; 4],
    sun_dir: [f32; 4],
    sun_color: [f32; 4],
    sky_params: [f32; 4],
}

#[repr(C)]
struct CompositeUniforms {
    params: [f32; 4],
    grade: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct GlowVertex {
    pos: [f32; 3],
    uv: [f32; 2],
    color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct UiVertex {
    pos: [f32; 2],
    uv: [f32; 2],
    color: [f32; 4],
}

struct Gpu {
    vb: BufferId,
    ib: BufferId,
    n: i32,
    bones: Vec<Bone>,
    glows: Vec<Glow>,
    sockets: Vec<Socket>,
    radius: f32,
}

/// A colour render target, optionally with depth.
struct Target {
    pass: RenderPass,
    color: TextureId,
    depth: Option<TextureId>,
    size: (u32, u32),
}

impl Target {
    fn new(ctx: &mut dyn RenderingBackend, size: (u32, u32), format: TextureFormat, depth: bool) -> Target {
        Target::with_filter(ctx, size, format, depth, FilterMode::Linear)
    }

    fn with_filter(ctx: &mut dyn RenderingBackend, size: (u32, u32), format: TextureFormat, depth: bool, filter: FilterMode) -> Target {
        let params = TextureParams {
            width: size.0,
            height: size.1,
            format,
            min_filter: filter,
            mag_filter: filter,
            wrap: TextureWrap::Clamp,
            ..Default::default()
        };
        let color = ctx.new_render_texture(params);
        let depth = depth.then(|| ctx.new_render_texture(TextureParams { format: TextureFormat::Depth32, min_filter: FilterMode::Nearest, mag_filter: FilterMode::Nearest, ..params }));
        let pass = ctx.new_render_pass(color, depth);
        Target { pass, color, depth, size }
    }

    fn delete(self, ctx: &mut dyn RenderingBackend) {
        ctx.delete_render_pass(self.pass);
        ctx.delete_texture(self.color);
        if let Some(d) = self.depth {
            ctx.delete_texture(d);
        }
    }

    fn texel(&self) -> [f32; 2] {
        [1.0 / self.size.0 as f32, 1.0 / self.size.1 as f32]
    }
}

/// Everything sized to the screen: the HDR scene and its bloom chain.
struct Frame {
    scene: Target,
    bloom: Vec<Target>,
}

/// The current system's sky, baked once: sharp nebula plus two blurred
/// copies for environment lighting.
struct SkyMaps {
    key: u32,
    /// The bakes' (octaves, dust) it was made with: sharp, mid, low.
    detail: [[f32; 2]; 3],
    hi: Target,
    mid: Target,
    lo: Target,
}

struct Stream {
    vb: BufferId,
    ib: BufferId,
    cap: usize,
}

/// One model instance ready to draw: bone palette in camera-relative space.
struct Draw {
    key: ModelKey,
    bones: [Mat4; MAX_BONES],
    centre: Vec3,
    radius: f32,
    casts: bool,
}

pub struct Renderer {
    ctx: Box<dyn RenderingBackend>,
    mesh: Pipeline,
    shadow: Pipeline,
    sky: Pipeline,
    sky_bake: Pipeline,
    glow: Pipeline,
    plume: Pipeline,
    bloom_down: Pipeline,
    bloom_up: Pipeline,
    composite: Pipeline,
    ui: Pipeline,
    albedo: TextureId,
    surface: TextureId,
    font: TextureId,
    glyphs: GlyphAtlas,
    info: HashMap<Mat, MatInfo>,
    atlas_px: (f32, f32),
    models: HashMap<ModelKey, Gpu>,
    quad: (BufferId, BufferId),
    glow_stream: Stream,
    plume_stream: Stream,
    ui_stream: Stream,
    frame: Option<Frame>,
    sky_maps: Option<SkyMaps>,
    shadow_map: Target,
    worlds: planets::Worlds,
    /// Exhaust already thrown out of each engine, by ship and engine.
    trails: HashMap<(Id, usize), Trail>,
    /// The tweak epoch the cached models, planet maps and sky were built in.
    epoch: u32,
}

/// Mask GL depth writes without disabling `GL_DEPTH_TEST` (miniquad 0.4 disables
/// depth testing completely when `PipelineParams::depth_write` is false).
fn set_depth_mask(write: bool) {
    #[cfg(not(target_os = "macos"))]
    unsafe {
        miniquad::gl::glDepthMask(if write { miniquad::gl::GL_TRUE } else { miniquad::gl::GL_FALSE } as _);
    }
    #[cfg(target_os = "macos")]
    let _ = write;
}

fn v4(v: Vec3, w: f32) -> [f32; 4] {
    [v.x, v.y, v.z, w]
}

fn shader(ctx: &mut dyn RenderingBackend, vs: &str, fs: &str, images: &[&str], uniforms: Vec<UniformDesc>) -> ShaderId {
    ctx.new_shader(
        ShaderSource::Glsl { vertex: vs, fragment: fs },
        ShaderMeta { images: images.iter().map(|s| s.to_string()).collect(), uniforms: UniformBlockLayout { uniforms } },
    )
    .unwrap_or_else(|e| panic!("shader error: {e:?}"))
}

fn stream(ctx: &mut dyn RenderingBackend, vsize: usize, cap: usize) -> Stream {
    let vb = ctx.new_buffer(BufferType::VertexBuffer, BufferUsage::Stream, BufferSource::empty::<u8>(cap * 4 * vsize));
    let ib = ctx.new_buffer(BufferType::IndexBuffer, BufferUsage::Stream, BufferSource::empty::<u32>(cap * 6));
    Stream { vb, ib, cap }
}

fn quad_indices(n: usize) -> Vec<u32> {
    (0..n as u32).flat_map(|q| [0, 1, 2, 0, 2, 3].map(|i| q * 4 + i)).collect()
}

fn f4(name: &str) -> UniformDesc {
    UniformDesc::new(name, UniformType::Float4)
}

fn mesh_attributes() -> Vec<VertexAttribute> {
    ["in_pos", "in_normal", "in_uv", "in_tint", "in_tint2", "in_misc", "in_frame", "in_layer", "in_mask", "in_band", "in_edge", "in_cells", "in_tan"]
        .iter()
        .zip([VertexFormat::Float3, VertexFormat::Float3, VertexFormat::Float2, VertexFormat::Float4, VertexFormat::Float4, VertexFormat::Float4, VertexFormat::Float4, VertexFormat::Float4, VertexFormat::Float4, VertexFormat::Float4, VertexFormat::Float4, VertexFormat::Float4, VertexFormat::Float4])
        .map(|(n, f)| VertexAttribute::new(n, f))
        .collect()
}

crate::tweaks! {
    /// Engine glows and exhaust plumes.
    pub struct EngineTweaks {
        /// Glow disc radius at idle, in nozzle sizes.
        disc_idle: f32 = 0.28,
        /// Glow disc radius added at full throttle, in nozzle sizes.
        disc_throttle: f32 = 0.28,
        /// Largest glow disc radius, in nozzle sizes.
        disc_max: f32 = 0.62,
        /// Glow brightness at idle.
        glow_idle: f32 = 0.06,
        /// Glow brightness added per unit of throttle.
        glow_throttle: f32 = 0.65,
        /// Extra throttle the engines show per unit of warp charge.
        warp_flare: f32 = 2.5,
        /// Hot core sprite radius, as a share of the glow disc.
        nozzle_core_size: f32 = 0.32,
        /// Hot core sprite brightness.
        nozzle_core: f32 = 0.75,
        /// Warp spool-up halo growth per unit of charge, as a share of the glow disc.
        charge_halo: f32 = 2.2,
        /// Warp spool-up halo brightness.
        charge_glow: f32 = 0.75,
        /// Plumes smaller than this (nozzle size over distance, roughly radians) aren't built.
        plume_cull: f32 = 0.003,
        /// Plume length at idle, in nozzle sizes.
        plume_idle: f32 = 0.25,
        /// Plume length added at full throttle, in nozzle sizes.
        plume_full: f32 = 4.8,
        /// Plume length added per unit of throttle past full (afterburner, warp), in nozzle sizes.
        plume_boost: f32 = 2.4,
        /// Plume length flicker depth (share of the length).
        flicker: f32 = 0.06,
        /// Plume flicker speed, radians per second.
        flicker_rate: f32 = 31.0,
        /// Outer jet radius, in nozzle sizes.
        plume_radius: f32 = 0.34,
        /// Outer jet brightness.
        plume: f32 = 0.48,
        /// White-hot inner core length, as a share of the jet.
        plume_core_len: f32 = 0.42,
        /// White-hot inner core radius, in nozzle sizes.
        plume_core_radius: f32 = 0.16,
        /// White-hot inner core brightness.
        plume_core: f32 = 0.72,
    }
}

crate::tweaks! {
    /// Engine trails: puffs of exhaust thrown aft that coast and fade.
    pub struct TrailTweaks {
        /// How long a puff stays alight, seconds.
        span: f32 = 1.8,
        /// Speed a puff leaves the nozzle at, m/s.
        kick: f32 = 60.0,
        /// Time constant of a puff's slowing (space friction for light gas), seconds.
        tau: f32 = 0.5,
        /// Share of the ship's sideways velocity a puff keeps.
        drift: f32 = 0.25,
        /// Trail width, in nozzle sizes.
        width: f32 = 0.65,
        /// Width at the nozzle, as a share of the trail width.
        width_start: f32 = 0.55,
        /// Width gained by the time a puff dies, as a share of the trail width.
        spread: f32 = 1.65,
        /// Brightness at the nozzle.
        brightness: f32 = 0.38,
        /// How sharply brightness falls with age (power).
        fade_power: f32 = 1.5,
        /// How far the trail's colour is washed toward white (0 to 1).
        whiten: f32 = 0.35,
    }
}

crate::tweaks! {
    /// Running lights, glow sprites and legendary halos.
    pub struct LightTweaks {
        /// Blinking light radius, as a share of its model size.
        blink_size: f32 = 0.4,
        /// Blinks per second.
        blink_rate: f32 = 1.3,
        /// Share of each blink cycle the light is on.
        blink_on: f32 = 0.18,
        /// Blinking light brightness.
        blink: f32 = 2.5,
        /// Steady light radius, as a share of its model size.
        steady_size: f32 = 0.3,
        /// Steady light brightness.
        steady: f32 = 0.45,
        /// Glows start fading this many of their radii from the camera.
        near_fade_start: f32 = 2.0,
        /// Glows fade out over this many of their radii as the camera nears.
        near_fade_len: f32 = 10.0,
        /// Legendary halo pulse speed, radians per second.
        legend_pulse_rate: f32 = 3.0,
        /// Legendary halo radius, in ship radii.
        legend_size: f32 = 0.9,
        /// Legendary halo height above the ship, in ship radii.
        legend_height: f32 = 1.2,
    }
}

crate::tweaks! {
    /// Gun bolts and missiles.
    pub struct ShotTweaks {
        /// Bolt streak length, m.
        bolt_tail: f32 = 26.0,
        /// Bolt streak half-width, m.
        bolt_width: f32 = 1.8,
        /// Bolt streak brightness.
        bolt: f32 = 1.4,
        /// Bolt head glow radius, m.
        bolt_head: f32 = 3.0,
        /// Missile motor flare radius, m.
        missile_flare: f32 = 1.6,
        /// Missile exhaust ball radius, m.
        missile_exhaust: f32 = 5.0,
        /// Missile flame length, m.
        missile_flame: f32 = 14.0,
        /// Missile flame half-width, m.
        missile_flame_width: f32 = 1.6,
    }
}

crate::tweaks! {
    /// Beam lasers and mining beams.
    pub struct BeamTweaks {
        /// Distance between the pulses running down a beam, m.
        pulse_spacing: f32 = 9.0,
        /// Laser sheath radius, m.
        laser_radius: f32 = 1.3,
        /// Laser core radius, m.
        laser_core_radius: f32 = 0.3,
        /// Laser core brightness.
        laser_core: f32 = 2.2,
        /// Laser emitter flare radius, m.
        laser_emitter: f32 = 1.8,
        /// Laser burn glow radius where it hits, m.
        laser_burn: f32 = 9.0,
        /// Laser pulses per second.
        laser_pulse_rate: f32 = 4.0,
        /// A laser fades out over its last this many seconds.
        laser_fade: f32 = 0.06,
        /// Mining beam sheath radius, m.
        mining_radius: f32 = 0.9,
        /// Mining beam core radius, m.
        mining_core_radius: f32 = 0.22,
        /// Mining beam core brightness.
        mining_core: f32 = 1.8,
        /// Mining beam emitter glow radius, m.
        mining_emitter: f32 = 2.0,
        /// Mining beam hot spot radius, m.
        mining_burn: f32 = 7.0,
        /// Mining beam pulses per second.
        mining_pulse_rate: f32 = 2.6,
    }
}

crate::tweaks! {
    /// Flashes, explosions, sparks, smoke and debris.
    pub struct BlastTweaks {
        /// Flash size at birth, as a share of its full size.
        flash_start: f32 = 0.6,
        /// Flash brightness.
        flash: f32 = 2.0,
        /// Explosion size at birth, as a share of its full size.
        explosion_start: f32 = 0.3,
        /// Explosion growth over its life, as a share of its full size.
        explosion_grow: f32 = 0.9,
        /// Explosion brightness.
        explosion: f32 = 1.6,
        /// Spark brightness.
        spark: f32 = 1.5,
        /// Smoke size at birth, as a share of its full size.
        smoke_start: f32 = 0.5,
        /// Smoke brightness (grey).
        smoke: f32 = 0.12,
        /// Shock ring brightness.
        shock: f32 = 1.4,
        /// Ember brightness.
        ember: f32 = 2.4,
        /// Ember streak length, seconds of its motion.
        ember_streak: f32 = 0.08,
        /// Hot-edge glow round flying hull pieces, as a share of the piece's size.
        chunk_glow_size: f32 = 1.2,
        /// Hot-edge glow brightness.
        chunk_glow: f32 = 0.9,
        /// Hull pieces shrink away over this last share of their life.
        chunk_shrink: f32 = 0.15,
    }
}

crate::tweaks! {
    /// The star's corona, the sun in the sky, and the baked nebula.
    pub struct SkyTweaks {
        /// Corona radius, in star radii.
        corona_size: f32 = 1.9,
        /// Corona brightness.
        corona: f32 = 0.5,
        /// Outer halo radius, in star radii.
        halo_size: f32 = 3.5,
        /// Outer halo brightness.
        halo: f32 = 0.12,
        /// Map corona radius, in drawn star radii.
        map_corona_size: f32 = 1.6,
        /// Map corona brightness.
        map_corona: f32 = 0.3,
        /// Map halo radius, in drawn star radii.
        map_halo_size: f32 = 2.6,
        /// Map halo brightness.
        map_halo: f32 = 0.05,
        /// Background stars are one pixel across on a screen this many lines tall.
        star_lines: f32 = 900.0,
        /// Brightness of the sun's disc in the sky.
        sun_disc: f32 = 4.0,
        /// Brightness of the haze round the sun in the sky.
        sun_haze: f32 = 0.12,
        /// Nebula noise octaves in the sharp sky bake.
        hi_octaves: f32 = 7.0,
        /// Dust lane strength in the sharp sky bake.
        hi_dust: f32 = 1.0,
        /// Noise octaves in the blurred bake used for specular light.
        mid_octaves: f32 = 3.0,
        /// Dust lane strength in the blurred specular bake.
        mid_dust: f32 = 0.6,
        /// Noise octaves in the blurriest bake used for diffuse light.
        lo_octaves: f32 = 1.5,
        /// Dust lane strength in the blurriest diffuse bake.
        lo_dust: f32 = 0.3,
    }
}

crate::tweaks! {
    /// The sun's shadow map.
    pub struct ShadowTweaks {
        /// Half-size of the shadowed box round the player in flight, m.
        reach: f32 = 420.0,
        /// Where the box sits with no ship to centre on: this far ahead of the camera, m.
        ahead: f32 = 200.0,
        /// Showroom box half-size, in model radii.
        showroom_pad: f32 = 1.15,
        /// Box depth along the light, in half-sizes.
        depth: f32 = 6.0,
        /// Things cast shadows out to this many half-sizes from the box centre (plus their radius).
        casters: f32 = 1.8,
        /// Normal offset against shadow acne, in shadow texels.
        bias: f32 = 1.5,
        /// The map draws no shadows once zoomed out past this distance, m.
        map_cutoff: f32 = 3_000.0,
    }
}

crate::tweaks! {
    /// How far away things are still drawn in flight, m.
    pub struct RangeTweaks {
        station: f32 = 60_000.0,
        gate: f32 = 60_000.0,
        facility: f32 = 20_000.0,
        asteroid: f32 = 14_000.0,
        /// Scenery rubble in asteroid fields.
        rubble: f32 = 16_000.0,
        /// Acceleration gates of found sites.
        accel_gate: f32 = 30_000.0,
        cache: f32 = 10_000.0,
        pod: f32 = 6_000.0,
        boarding_pod: f32 = 10_000.0,
        creature: f32 = 12_000.0,
        ship: f32 = 12_000.0,
        /// Wrecks.
        husk: f32 = 12_000.0,
        /// Flying hull pieces.
        debris: f32 = 8_000.0,
    }
}

crate::tweaks! {
    /// How fast things turn on their own, radians per second.
    pub struct SpinTweaks {
        star: f32 = 0.01,
        facility: f32 = 0.05,
        cache: f32 = 0.1,
        /// Escape pods roll at this rate...
        pod_roll: f32 = 0.5,
        /// ...and tumble at this one.
        pod_tumble: f32 = 0.3,
        /// Models on the showroom turntable.
        showroom: f32 = 0.3,
        /// Planets in the showroom.
        showroom_planet: f32 = 0.05,
        /// Showroom tilt toward the camera, radians.
        showroom_tilt: f32 = 0.35,
    }
}

crate::tweaks! {
    /// Warp: the sheath round warping ships, shock flashes and the tunnel.
    pub struct WarpTweaks {
        /// Screen effect strength of the entry and exit flash.
        screen_flash: f32 = 0.6,
        /// The transit look builds over this first share of the warp.
        ramp_in: f32 = 0.14,
        /// ...and dies over this last share.
        ramp_out: f32 = 0.16,
        /// Entry and exit shock length, seconds.
        shock_time: f32 = 0.45,
        /// Slipstream sheath brightness.
        sheath: f32 = 0.34,
        /// Bow shock cone brightness.
        bow_cone: f32 = 0.28,
        /// Bow shock glow brightness.
        bow_glow: f32 = 0.65,
        /// Shock ring brightness.
        shock_ring: f32 = 1.8,
        /// Shock flash brightness.
        shock_glow: f32 = 1.5,
        /// Starlight streaks in the player's warp tunnel.
        streaks: u32 = 72,
        /// Streak brightness.
        streak: f32 = 0.55,
        /// Rings rushing past in the tunnel.
        rings: u32 = 4,
        /// Tunnel ring brightness.
        ring: f32 = 0.28,
        /// Colour split toward the screen edge in warp (share of the screen).
        split: f32 = 0.011,
    }
}

// DECISION grading [deliberate]: The look is graded by a handful of numbers kept together: sky light strength, sun strength 6, exposure 1.1, bloom threshold 1.6 and strength 0.28, saturation 1.08, vignette 0.55.
//   why: the player found the bloom too strong (it was threshold 1.1, strength 0.55).
crate::tweaks! {
    /// The look. Kept together so grading is one place.
    pub struct Tweaks {
        /// Diffuse strength of the baked-sky environment light.
        env_diffuse: f32 = 1.4,
        /// Specular strength of the baked-sky environment light.
        env_specular: f32 = 1.6,
        sun: f32 = 6.0,
        /// Brightness of lit hulls, stations and rocks.
        hull_light: f32 = 1.0,
        exposure: f32 = 1.1,
        bloom_threshold: f32 = 1.6,
        /// Softness of the bloom threshold, as a share of it.
        bloom_knee: f32 = 0.6,
        bloom: f32 = 0.28,
        /// Weight of each blurrier bloom level added back up the chain (wider glow above 1).
        bloom_spread: f32 = 1.0,
        saturation: f32 = 1.08,
        vignette: f32 = 0.55,
        engine: EngineTweaks,
        trail: TrailTweaks,
        lights: LightTweaks,
        shots: ShotTweaks,
        beam: BeamTweaks,
        blast: BlastTweaks,
        sky: SkyTweaks,
        shadow: ShadowTweaks,
        range: RangeTweaks,
        spin: SpinTweaks,
        warp: WarpTweaks,
    }
}

impl Renderer {
    pub fn new() -> Renderer {
        let mut ctx = window::new_rendering_backend();
        let c = ctx.as_mut();

        let atlas = bake_atlas(&Mat::all());
        let tex = |c: &mut dyn RenderingBackend, bytes: &[u8]| {
            let t = c.new_texture_from_rgba8(atlas.width as u16, atlas.height as u16, bytes);
            c.texture_set_filter(t, FilterMode::Linear, MipmapFilterMode::None);
            t
        };
        let albedo = tex(c, &atlas.albedo);
        let surface = tex(c, &atlas.surface);
        let glyphs = GlyphAtlas::build(Default::default());
        let font = c.new_texture_from_rgba8(glyphs.width as u16, glyphs.height as u16, &glyphs.rgba);
        c.texture_set_filter(font, FilterMode::Nearest, MipmapFilterMode::None);

        let mesh_fs = shaders::mesh_fs();
        let mesh_shader = shader(
            c,
            shaders::MESH_VS,
            &mesh_fs,
            &["albedo_tex", "surface_tex", "sky_tex", "env_mid", "env_lo", "shadow_tex"],
            vec![
                UniformDesc::new("view_proj", UniformType::Mat4),
                UniformDesc::new("bones", UniformType::Mat4).array(MAX_BONES),
                UniformDesc::new("shadow_mat", UniformType::Mat4),
                f4("light_pos"),
                f4("light_color"),
                f4("params"),
                f4("params2"),
                f4("params3"),
            ],
        );
        let mesh = c.new_pipeline(
            &[BufferLayout::default()],
            &mesh_attributes(),
            mesh_shader,
            PipelineParams { depth_test: Comparison::LessOrEqual, depth_write: true, cull_face: CullFace::Back, ..Default::default() },
        );

        let shadow_shader = shader(
            c,
            shaders::SHADOW_VS,
            shaders::SHADOW_FS,
            &[],
            vec![UniformDesc::new("view_proj", UniformType::Mat4), UniformDesc::new("bones", UniformType::Mat4).array(MAX_BONES)],
        );
        // DECISION shadow-map [deliberate]: One orthographic 2048 shadow map from the sun, centred on whatever the camera is looking at (420 m around the player in flight; tweak: look.shadow.reach), snapped to whole texels so shadows don't crawl, rendering back faces only, with 3x3 soft filtering.
        //   why: crisp shadows where you're looking, at a fixed cost.
        // Back faces only: closed convex hulls then never shadow their own lit side.
        let shadow = c.new_pipeline(
            &[BufferLayout::default()],
            &mesh_attributes(),
            shadow_shader,
            PipelineParams { depth_test: Comparison::LessOrEqual, depth_write: true, cull_face: CullFace::Front, ..Default::default() },
        );
        let shadow_map = Target::with_filter(c, (SHADOW_SIZE, SHADOW_SIZE), TextureFormat::RGBA8, true, FilterMode::Nearest);

        let quad_attr = [VertexAttribute::new("in_pos", VertexFormat::Float2)];
        let sky_fs = shaders::sky_fs();
        let sky_shader = shader(
            c,
            shaders::SKY_VS,
            &sky_fs,
            &["sky_tex"],
            vec![UniformDesc::new("sky_basis", UniformType::Mat4), f4("sky_axis"), f4("sun_dir"), f4("sun_color"), f4("sky_params")],
        );
        let sky = c.new_pipeline(&[BufferLayout::default()], &quad_attr, sky_shader, PipelineParams::default());
        let bake_fs = shaders::sky_bake_fs();
        let bake_shader = shader(c, shaders::QUAD_VS, &bake_fs, &[], vec![f4("sky_a"), f4("sky_b"), f4("sky_axis"), f4("detail")]);
        let sky_bake = c.new_pipeline(&[BufferLayout::default()], &quad_attr, bake_shader, PipelineParams::default());

        let additive = Some(BlendState::new(Equation::Add, BlendFactor::One, BlendFactor::One));
        let glow_shader = shader(c, shaders::GLOW_VS, shaders::GLOW_FS, &[], vec![UniformDesc::new("view_proj", UniformType::Mat4)]);
        // NOTE: miniquad 0.4's GL backend disables GL_DEPTH_TEST completely whenever
        // `depth_write` is false. Keep `depth_write: true` so hardware depth testing
        // occludes exhaust/trails behind solid hulls, and mask depth writes via
        // `set_depth_mask(false)` around the additive draw calls.
        let glow = c.new_pipeline(
            &[BufferLayout::default()],
            &[VertexAttribute::new("in_pos", VertexFormat::Float3), VertexAttribute::new("in_uv", VertexFormat::Float2), VertexAttribute::new("in_color", VertexFormat::Float4)],
            glow_shader,
            PipelineParams { depth_test: Comparison::LessOrEqual, depth_write: true, color_blend: additive, alpha_blend: Some(BlendState::new(Equation::Add, BlendFactor::Zero, BlendFactor::One)), ..Default::default() },
        );

        let plume_shader = shader(c, shaders::GLOW_VS, shaders::PLUME_FS, &[], vec![UniformDesc::new("view_proj", UniformType::Mat4)]);
        let plume = c.new_pipeline(
            &[BufferLayout::default()],
            &[VertexAttribute::new("in_pos", VertexFormat::Float3), VertexAttribute::new("in_uv", VertexFormat::Float2), VertexAttribute::new("in_color", VertexFormat::Float4)],
            plume_shader,
            PipelineParams { depth_test: Comparison::LessOrEqual, depth_write: true, color_blend: additive, alpha_blend: Some(BlendState::new(Equation::Add, BlendFactor::Zero, BlendFactor::One)), ..Default::default() },
        );
        let down_shader = shader(c, shaders::QUAD_VS, shaders::BLOOM_DOWN_FS, &["src"], vec![f4("params")]);
        let bloom_down = c.new_pipeline(&[BufferLayout::default()], &quad_attr, down_shader, PipelineParams::default());
        let up_shader = shader(c, shaders::QUAD_VS, shaders::BLOOM_UP_FS, &["src"], vec![f4("params")]);
        let bloom_up = c.new_pipeline(&[BufferLayout::default()], &quad_attr, up_shader, PipelineParams { color_blend: additive, ..Default::default() });
        let comp_shader = shader(c, shaders::QUAD_VS, shaders::COMPOSITE_FS, &["scene", "bloom"], vec![f4("params"), f4("grade")]);
        let composite = c.new_pipeline(&[BufferLayout::default()], &quad_attr, comp_shader, PipelineParams::default());

        let ui_shader = shader(c, shaders::UI_VS, shaders::UI_FS, &["font"], vec![f4("screen")]);
        let alpha = Some(BlendState::new(Equation::Add, BlendFactor::Value(BlendValue::SourceAlpha), BlendFactor::OneMinusValue(BlendValue::SourceAlpha)));
        let ui = c.new_pipeline(
            &[BufferLayout::default()],
            &[VertexAttribute::new("in_pos", VertexFormat::Float2), VertexAttribute::new("in_uv", VertexFormat::Float2), VertexAttribute::new("in_color", VertexFormat::Float4)],
            ui_shader,
            PipelineParams { color_blend: alpha, alpha_blend: Some(BlendState::new(Equation::Add, BlendFactor::Zero, BlendFactor::One)), ..Default::default() },
        );

        let quad_v: [f32; 8] = [-1.0, -1.0, 1.0, -1.0, 1.0, 1.0, -1.0, 1.0];
        let quad_vb = c.new_buffer(BufferType::VertexBuffer, BufferUsage::Immutable, BufferSource::slice(&quad_v));
        let quad_ib = c.new_buffer(BufferType::IndexBuffer, BufferUsage::Immutable, BufferSource::slice(&[0u32, 1, 2, 0, 2, 3]));

        let worlds = planets::Worlds::new(c);
        let glow_stream = stream(c, std::mem::size_of::<GlowVertex>(), 4096);
        let plume_stream = stream(c, std::mem::size_of::<GlowVertex>(), 32768);
        let ui_stream = stream(c, std::mem::size_of::<UiVertex>(), 32768);

        Renderer {
            ctx,
            mesh,
            shadow,
            sky,
            sky_bake,
            glow,
            plume,
            bloom_down,
            bloom_up,
            composite,
            ui,
            albedo,
            surface,
            font,
            glyphs,
            info: atlas.info,
            atlas_px: (atlas.width as f32, atlas.height as f32),
            models: HashMap::new(),
            quad: (quad_vb, quad_ib),
            glow_stream,
            plume_stream,
            ui_stream,
            frame: None,
            sky_maps: None,
            shadow_map,
            worlds,
            trails: HashMap::new(),
            epoch: crate::tweak::epoch(),
        }
    }

    /// Drop everything built from tweaks that have since changed.
    fn forget(&mut self) {
        self.epoch = crate::tweak::epoch();
        let ctx = self.ctx.as_mut();
        self.models.drain().for_each(|(_, g)| [g.vb, g.ib].into_iter().for_each(|b| ctx.delete_buffer(b)));
        self.worlds.ensure(ctx, self.quad, &[]);
        if let Some(m) = self.sky_maps.take() {
            [m.hi, m.mid, m.lo].into_iter().for_each(|t| t.delete(ctx));
        }
    }

    fn model(&mut self, key: ModelKey, w: &World) -> &Gpu {
        if !self.models.contains_key(&key) {
            let m = content::build(key, &w.galaxy);
            let mesh = bake_mesh(&m, &self.info);
            let ctx = self.ctx.as_mut();
            let vb = ctx.new_buffer(BufferType::VertexBuffer, BufferUsage::Immutable, BufferSource::slice(&mesh.verts));
            let ib = ctx.new_buffer(BufferType::IndexBuffer, BufferUsage::Immutable, BufferSource::slice(&mesh.indices));
            self.models.insert(key, Gpu { vb, ib, n: mesh.indices.len() as i32, bones: m.bones, glows: m.glows, sockets: m.sockets, radius: mesh.radius });
        }
        &self.models[&key]
    }

    fn ensure_frame(&mut self, w: u32, h: u32) {
        if self.frame.as_ref().is_some_and(|f| f.scene.size == (w, h)) {
            return;
        }
        let ctx = self.ctx.as_mut();
        if let Some(f) = self.frame.take() {
            f.scene.delete(ctx);
            f.bloom.into_iter().for_each(|t| t.delete(ctx));
        }
        let scene = Target::new(ctx, (w, h), TextureFormat::RGBA16F, true);
        let bloom = (1..=BLOOM_LEVELS).map(|i| Target::new(ctx, ((w >> i).max(1), (h >> i).max(1)), TextureFormat::RGBA16F, false)).collect();
        self.frame = Some(Frame { scene, bloom });
    }

    fn quad_draw(&mut self, images: Vec<TextureId>) {
        self.ctx.apply_bindings(&Bindings { vertex_buffers: vec![self.quad.0], index_buffer: self.quad.1, images });
    }

    /// Bake the system's nebula (once per system, and again when its detail
    /// tweaks change) into the sky maps.
    fn ensure_sky(&mut self, sys: &StarSystem) {
        let key = sys.id.0 as u32;
        let tw = tweaks();
        let sky = &tw.look.sky;
        let detail = [[sky.hi_octaves, sky.hi_dust], [sky.mid_octaves, sky.mid_dust], [sky.lo_octaves, sky.lo_dust]];
        if self.sky_maps.as_ref().is_some_and(|m| m.key == key && m.detail == detail) {
            return;
        }
        let ctx = self.ctx.as_mut();
        if let Some(m) = self.sky_maps.take() {
            [m.hi, m.mid, m.lo].into_iter().for_each(|t| t.delete(ctx));
        }
        let hi = Target::new(ctx, (2048, 1024), TextureFormat::RGBA16F, false);
        let mid = Target::new(ctx, (128, 64), TextureFormat::RGBA16F, false);
        let lo = Target::new(ctx, (32, 16), TextureFormat::RGBA16F, false);
        for (t, detail) in [&hi, &mid, &lo].into_iter().zip(detail) {
            let u = SkyBakeUniforms { sky_a: v4(sys.sky.a, 1.0), sky_b: v4(sys.sky.b, 1.0), sky_axis: v4(sys.sky.axis, sys.sky.seed), detail: [detail[0], detail[1], 0.0, 0.0] };
            self.ctx.begin_pass(Some(t.pass), PassAction::clear_color(0.0, 0.0, 0.0, 1.0));
            self.ctx.apply_pipeline(&self.sky_bake);
            self.ctx.apply_bindings(&Bindings { vertex_buffers: vec![self.quad.0], index_buffer: self.quad.1, images: vec![] });
            self.ctx.apply_uniforms(UniformsSource::table(&u));
            self.ctx.draw(0, 6, 1);
            self.ctx.end_render_pass();
        }
        self.sky_maps = Some(SkyMaps { key, detail, hi, mid, lo });
    }

    pub fn draw(&mut self, w: &World, widgets: &[Widget], sc: &Screen, mouse: Vec2) {
        if crate::tweak::epoch() != self.epoch {
            self.forget();
        }
        let (tw, th) = ((sc.w.ceil() as u32).max(1), (sc.h.ceil() as u32).max(1));
        self.ensure_frame(tw, th);
        // DECISION map-3d-render [deliberate]: The system map renders the real scene (the star, planets with their baked surfaces, atmospheres and rings, stations, gates and, in your own system, ships) through the map's orbit camera, under the holographic overlay. Far things are drawn no smaller than a few pixels (LOD by exaggeration), so a whole system stays legible and zooming in shows them at true size. The galaxy map stays a widget hologram.
        //   why: the player asked for ships, stations and actual planet textures on the map, with LOD as the camera nears things.
        // Risen into the galaxy, the system you came from stays drawn
        // under the galaxy's veil, through the same view.
        let map = w.view.mode == Mode::Map && w.view.showroom.is_none();
        let map_view = crate::ui::map::system_view(w);
        let (cam, sys) = if map {
            (crate::ui::camera::map_camera(&map_view, sc.w / sc.h), w.sys(w.view.map.sys).clone())
        } else {
            (camera(w, sc.w / sc.h), w.sys(w.here()).clone())
        };
        self.ensure_sky(&sys);

        let mut planets: Vec<((u8, u8), &Planet)> = sys.planets.iter().enumerate().map(|(i, p)| ((sys.id.0, i as u8), p)).collect();
        // The showroom may show a world from another system.
        if let Some((content::ModelKey::Planet(s, i), _)) = w.view.showroom.and_then(|k| content::gallery(&w.galaxy, w.here()).into_iter().nth(k)) {
            if s != sys.id.0 {
                planets.push(((s, i), &w.galaxy.systems[s as usize].planets[i as usize]));
            }
        }
        self.worlds.ensure(self.ctx.as_mut(), self.quad, &planets);
        // In your own system the map is the same scene from further out:
        // the near things (rocks, rubble, pods, shots) stay as in flight.
        let own = map && sys.id == w.here();
        let items = if map {
            let mut v = map_scene(w, &cam, &sys, sc);
            if own {
                v.extend(scene(w, &cam, &sys).into_iter().filter(|it| !matches!(it.key, ModelKey::Star(_) | ModelKey::Planet(..) | ModelKey::Station(..) | ModelKey::Gate | ModelKey::Ship(_))));
            }
            v
        } else {
            scene(w, &cam, &sys)
        };
        let (draws, mut sprites, worlds) = self.prepare(w, items, cam.eye);
        let focus = draws.first().map(|d| d.centre).or(worlds.first().map(|d| d.centre));
        let sun = sun_position(w, &cam, focus);
        let light = if map && map_view.dist > tweaks().look.shadow.map_cutoff { None } else { shadow_frame(w, &cam, &draws, sun) };
        if let Some(l) = &light {
            self.draw_shadows(&draws, l);
        }

        let scene = self.frame.as_ref().unwrap().scene.pass;
        self.ctx.begin_pass(Some(scene), PassAction::clear_color(0.0, 0.0, 0.0, 1.0));
        self.draw_sky(&cam, &sys);
        let fov = crate::ui::camera::fov_y();
        let pix = 2.0 * (fov * 0.5).tan() / th as f32;
        let sun_color = sys.star.color * tweaks().look.sun;
        let env_lo = self.sky_maps.as_ref().unwrap().lo.color;
        self.worlds.draw_bodies(self.ctx.as_mut(), cam.view_proj, &worlds, sun, sun_color, env_lo, (w.time % 100_000.0) as f32, pix);
        self.draw_meshes(w, &cam, &sys, &draws, light.as_ref(), sun, th as f32);
        self.worlds.draw_layers(self.ctx.as_mut(), cam.view_proj, &worlds, sun, sun_color);
        if map {
            sprites.extend(map_effects(&cam, &sys, &worlds));
            if own {
                // Shots, beams and the like (the first two are the star's
                // corona, which the map draws at its own size).
                sprites.extend(effects(w, &cam, sys.id).into_iter().skip(2));
            }
        } else {
            sprites.extend(effects(w, &cam, sys.id));
        }
        self.draw_glows(&cam, sprites);
        self.ctx.end_render_pass();

        let warp_fx = if map || w.view.showroom.is_some() {
            0.0
        } else {
            w.player_ship().map_or(0.0, |s| {
                let (transit, flash) = warp_intensity(s);
                (transit + flash * tweaks().look.warp.screen_flash).min(1.2)
            })
        };
        self.draw_bloom();
        self.ctx.begin_default_pass(PassAction::clear_color(0.0, 0.0, 0.0, 1.0));
        self.draw_composite(warp_fx);
        self.draw_ui(widgets, sc, mouse);
        self.ctx.end_render_pass();
        self.ctx.commit_frame();
    }

    /// Load models and pose every visible item; collect the glows they carry.
    fn prepare(&mut self, w: &World, items: Vec<Item>, eye: Vec3) -> (Vec<Draw>, Vec<Sprite>, Vec<planets::WorldDraw>) {
        let t = w.time as f32;
        let tw = tweaks();
        let (eng, trail, lights) = (&tw.look.engine, &tw.look.trail, &tw.look.lights);
        let sys = if w.view.mode == Mode::Map { w.view.map.sys } else { w.here() };
        // Forget the exhaust of ships long gone from view.
        self.trails.retain(|_, tr| tr.sys == sys && w.time - tr.seen < trail.span as f64 && w.time >= tr.seen);
        let mut sprites = vec![];
        let (bodies, items): (Vec<Item>, Vec<Item>) = items.into_iter().partition(|it| matches!(it.key, ModelKey::Star(_) | ModelKey::Planet(..)));
        let worlds = bodies
            .into_iter()
            .map(|it| {
                let (_, rot, centre) = it.xform.to_scale_rotation_translation();
                let (key, planet, star) = match it.key {
                    ModelKey::Planet(s, i) => ((s, i), Some(w.galaxy.systems[s as usize].planets[i as usize].clone()), None),
                    ModelKey::Star(s) => ((s, 255), None, Some(w.galaxy.systems[s as usize].star.color)),
                    _ => unreachable!(),
                };
                planets::WorldDraw { key, planet, centre, radius: it.scale, rot, ring_rot: it.aux_rot, star }
            })
            .collect();
        let draws = items
            .into_iter()
            .flat_map(|it| {
                let gpu = self.model(it.key, w);
                let pose = content::pose(it.key, gpu.bones.len(), t, it.phase);
                let skins = skin(&gpu.bones, &pose);
                let mut bones = [Mat4::IDENTITY; MAX_BONES];
                for (i, s) in skins.iter().take(MAX_BONES).enumerate() {
                    bones[i] = it.xform * *s;
                }
                let (glows, radius) = (gpu.glows.clone(), gpu.radius);
                for (gi, g) in glows.iter().enumerate() {
                    let bone = bones[(g.bone as usize).min(MAX_BONES - 1)];
                    let p = bone.transform_point3(g.pos);
                    // DECISION engine-discs [deliberate]: Engine glows are discs facing aft (round from behind, thin side-on, hidden behind the hull from in front), not camera-facing sprites, and they fade out as you come round in front of the engine (seen from ahead they used to peek round the hull); a small hot core stays a sprite but fades unless you can see into the nozzle.
                    //   why: the player could see thruster light through the ship; a flat billboard's halo lands on hull that's behind it in depth.
                    if g.kind == GlowKind::Engine {
                        let axis = bone.transform_vector3(Vec3::Z).normalize_or(Vec3::Z);
                        let nozzle = g.size * it.scale;
                        let th = (it.throttle + it.charge * eng.warp_flare).max(0.0);
                        let size = nozzle * (eng.disc_idle + th.min(1.0) * eng.disc_throttle).min(eng.disc_max);
                        let alpha = (eng.glow_idle + th * eng.glow_throttle).min(1.0);
                        let into = (-p).normalize_or_zero().dot(axis);
                        let core = ((into - 0.12) / 0.45).clamp(0.0, 1.0);
                        // The glow is the nozzle's mouth: lit from behind, dark from ahead.
                        let behind = ((into + 0.05) / 0.35).clamp(0.0, 1.0);
                        if behind > 0.0 {
                            sprites.push(Sprite::Disc { pos: p, axis, size, color: g.color * alpha * behind });
                        }
                        if core > 0.0 && th > 0.02 {
                            sprites.push(Sprite::Point { pos: p, size: size * eng.nozzle_core_size, color: g.color * alpha * core * eng.nozzle_core });
                        }
                        let warm = g.color.lerp(Vec3::new(0.6, 0.8, 1.4), it.charge);
                        // DECISION plume-cull [inferred]: Plumes under about two pixels across aren't built at all; a busy system has dozens of ships in view, and their cone meshes overflowed the buffer and crowded out beams.
                        if th > 0.02 && nozzle / p.length().max(1.0) > eng.plume_cull {
                            sprites.extend(plume(eng, p + axis * (nozzle * 0.1), axis, nozzle, th, t * eng.flicker_rate + g.pos.x + it.phase * 7.0, warm));
                        }
                        if it.charge > 0.0 && behind > 0.0 {
                            sprites.push(Sprite::Point { pos: p, size: size * (1.0 + eng.charge_halo * it.charge), color: Vec3::new(0.5, 0.7, 1.0) * it.charge * behind * eng.charge_glow });
                        }
                        if let Some((id, vel)) = it.trail {
                            let tr = self.trails.entry((id, gi)).or_insert_with(|| Trail { sys, seen: w.time, puffs: Default::default() });
                            tr.emit(trail, w.time, p + eye, vel, axis, it.throttle);
                            let ship_centre = it.xform.w_axis.truncate();
                            let ship_radius = radius * it.scale;
                            sprites.extend(tr.draw(trail, w.time, p, axis, eye, ship_centre, ship_radius, nozzle * trail.width, g.color.lerp(Vec3::ONE, trail.whiten)));
                        }
                        continue;
                    }
                    let (size, alpha) = match g.kind {
                        GlowKind::Blink => (g.size * it.scale * lights.blink_size, if (t * lights.blink_rate + g.pos.x * 0.01 + it.phase).fract() < lights.blink_on { lights.blink } else { 0.0 }),
                        GlowKind::Steady | GlowKind::Engine => (g.size * it.scale * lights.steady_size, lights.steady),
                    };
                    if alpha > 0.0 {
                        sprites.push(Sprite::Point { pos: p, size, color: g.color * alpha });
                    }
                }
                // Fittings stand on their sockets, riding the hull's root bone.
                let on = it.fit.on(&self.models[&it.key].sockets);
                let fitted: Vec<Draw> = on
                    .into_iter()
                    .map(|(so, key)| {
                        let at = bones[0] * so.xform();
                        let r = self.model(key, w).radius * so.size * it.scale;
                        Draw { key, bones: [at; MAX_BONES], centre: at.w_axis.truncate(), radius: r, casts: true }
                    })
                    .collect();
                std::iter::once(Draw { key: it.key, bones, centre: it.xform.w_axis.truncate(), radius: radius * it.scale, casts: true }).chain(fitted)
            })
            .collect();
        (draws, sprites, worlds)
    }

    fn draw_shadows(&mut self, draws: &[Draw], l: &LightFrame) {
        let reach = l.radius * tweaks().look.shadow.casters;
        self.ctx.begin_pass(Some(self.shadow_map.pass), PassAction::clear_color(1.0, 1.0, 1.0, 1.0));
        self.ctx.apply_pipeline(&self.shadow);
        for d in draws.iter().filter(|d| d.casts && (d.centre - l.focus).length() < reach + d.radius) {
            let gpu = &self.models[&d.key];
            let (vb, ib, n) = (gpu.vb, gpu.ib, gpu.n);
            self.ctx.apply_bindings(&Bindings { vertex_buffers: vec![vb], index_buffer: ib, images: vec![] });
            self.ctx.apply_uniforms(UniformsSource::table(&ShadowUniforms { view_proj: l.view_proj, bones: d.bones }));
            self.ctx.draw(0, n, 1);
        }
        self.ctx.end_render_pass();
    }

    fn draw_sky(&mut self, cam: &CamMats, sys: &StarSystem) {
        let tw = tweaks();
        let sky = &tw.look.sky;
        let sun = (-cam.eye).normalize_or_zero();
        // DECISION sky-dir-from-rotation [deliberate]: The sky's view direction per pixel comes from the camera rotation and lens scale, not from inverting the view-projection.
        //   why: with a 400 km far plane the inverse loses so much precision that the sky warped by up to ~17 px and wobbled as the camera turned.
        // Screen corner (x, y) -> world direction: rotation * (x * tan * aspect, y * tan, -1).
        let lens = Vec3::new(1.0 / cam.proj.x_axis.x, 1.0 / cam.proj.y_axis.y, 1.0);
        let u = SkyUniforms {
            sky_basis: cam.view.transpose() * Mat4::from_scale(lens),
            sky_axis: v4(sys.sky.axis, sys.sky.seed),
            sun_dir: v4(sun, 0.0),
            sun_color: v4(sys.star.color, 1.0),
            // DECISION point-stars [deliberate]: Background stars are drawn each frame as soft round points of a fixed angular size (one pixel on a 900-line screen; tweak: look.sky.star_lines), not baked into the sky texture.
            //   why: they stay sharp at any resolution, and keep the same apparent size on high-DPI screens instead of shrinking to specks.
            sky_params: [2.0 * (crate::ui::camera::fov_y() * 0.5).tan() / sky.star_lines, sky.sun_disc, sky.sun_haze, 0.0],
        };
        let hi = self.sky_maps.as_ref().unwrap().hi.color;
        self.ctx.apply_pipeline(&self.sky);
        self.quad_draw(vec![hi]);
        self.ctx.apply_uniforms(UniformsSource::table(&u));
        self.ctx.draw(0, 6, 1);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_meshes(&mut self, w: &World, cam: &CamMats, sys: &StarSystem, draws: &[Draw], light: Option<&LightFrame>, sun: Vec3, target_h: f32) {
        let maps = self.sky_maps.as_ref().unwrap();
        let images = vec![self.albedo, self.surface, maps.hi.color, maps.mid.color, maps.lo.color, self.shadow_map.color];
        let (shadow_mat, texel_world, on) = light.map_or((Mat4::IDENTITY, 0.0, 0.0), |l| (l.view_proj, l.radius * 2.0 / SHADOW_SIZE as f32, 1.0));
        let tw = tweaks();
        let look = &tw.look;
        let base = MeshUniforms {
            view_proj: cam.view_proj,
            bones: [Mat4::IDENTITY; MAX_BONES],
            shadow_mat,
            light_pos: v4(sun, 1.0),
            light_color: v4(sys.star.color * look.sun, 1.0),
            params: [self.atlas_px.0, self.atlas_px.1, look.hull_light, 2.0 * (crate::ui::camera::fov_y() * 0.5).tan() / target_h],
            params2: [(w.time % 100_000.0) as f32, on, 1.0 / SHADOW_SIZE as f32, texel_world * look.shadow.bias],
            params3: [look.env_diffuse, look.env_specular, 0.0, 0.0],
        };
        self.ctx.apply_pipeline(&self.mesh);
        for d in draws {
            let gpu = &self.models[&d.key];
            let (vb, ib, n) = (gpu.vb, gpu.ib, gpu.n);
            self.ctx.apply_bindings(&Bindings { vertex_buffers: vec![vb], index_buffer: ib, images: images.clone() });
            self.ctx.apply_uniforms(UniformsSource::table(&MeshUniforms { bones: d.bones, ..base }));
            self.ctx.draw(0, n, 1);
        }
    }

    fn draw_bloom(&mut self) {
        let tw = tweaks();
        let f = self.frame.as_ref().unwrap();
        let levels: Vec<(RenderPass, TextureId, [f32; 2])> = f.bloom.iter().map(|t| (t.pass, t.color, t.texel())).collect();
        let (scene, scene_texel) = (f.scene.color, f.scene.texel());
        // Down the chain, thresholding on the first step.
        for i in 0..levels.len() {
            let (src, texel, thr) = if i == 0 { (scene, scene_texel, tw.look.bloom_threshold) } else { (levels[i - 1].1, levels[i - 1].2, 0.0) };
            self.ctx.begin_pass(Some(levels[i].0), PassAction::Nothing);
            self.ctx.apply_pipeline(&self.bloom_down);
            self.quad_draw(vec![src]);
            self.ctx.apply_uniforms(UniformsSource::table(&[thr, tw.look.bloom_knee, texel[0], texel[1]]));
            self.ctx.draw(0, 6, 1);
            self.ctx.end_render_pass();
        }
        // Back up, each level accumulating the blurrier one below it.
        for i in (0..levels.len() - 1).rev() {
            let (_, src, texel) = levels[i + 1];
            self.ctx.begin_pass(Some(levels[i].0), PassAction::Nothing);
            self.ctx.apply_pipeline(&self.bloom_up);
            self.quad_draw(vec![src]);
            self.ctx.apply_uniforms(UniformsSource::table(&[tw.look.bloom_spread, 0.0, texel[0], texel[1]]));
            self.ctx.draw(0, 6, 1);
            self.ctx.end_render_pass();
        }
    }

    fn draw_composite(&mut self, warp: f32) {
        let f = self.frame.as_ref().unwrap();
        let (scene, bloom, size) = (f.scene.color, f.bloom[0].color, f.scene.size);
        let tw = tweaks();
        let look = &tw.look;
        let u = CompositeUniforms { params: [size.0 as f32, size.1 as f32, look.warp.split, look.exposure], grade: [look.bloom, look.saturation, look.vignette, warp] };
        self.ctx.apply_pipeline(&self.composite);
        self.quad_draw(vec![scene, bloom]);
        self.ctx.apply_uniforms(UniformsSource::table(&u));
        self.ctx.draw(0, 6, 1);
    }

    fn draw_glows(&mut self, cam: &CamMats, sprites: Vec<Sprite>) {
        let (cones, sprites): (Vec<Sprite>, Vec<Sprite>) = sprites.into_iter().partition(|s| matches!(s, Sprite::Cone { .. } | Sprite::Tube { .. }));
        self.draw_plumes(cam, &cones);
        let tw = tweaks();
        let lights = &tw.look.lights;
        let near = |pos: Vec3, size: f32| ((pos.length() - size * lights.near_fade_start) / (size * lights.near_fade_len)).clamp(0.0, 1.0);
        let inv = cam.view.inverse();
        let right = inv.transform_vector3(Vec3::X);
        let up = inv.transform_vector3(Vec3::Y);
        let verts: Vec<GlowVertex> = sprites
            .iter()
            .flat_map(|s| match *s {
                Sprite::Point { pos, size, color } | Sprite::Ring { pos, size, color } => {
                    let (r, u) = (right * size, up * size);
                    // DECISION near-glow-fade [inferred]: Glows fade out as the camera reaches them, so a light in front of the lens never floods the frame.
                    // A point light right in front of the lens would flood the
                    // frame; fade lights out as the camera reaches them.
                    let ring = matches!(s, Sprite::Ring { .. });
                    let color = color * if ring { 1.0 } else { near(pos, size) };
                    // Alpha 3 tells the shader to draw a ring.
                    let c = [color.x, color.y, color.z, if ring { 3.0 } else { 1.0 }];
                    [(pos - r - u, [-1.0, -1.0]), (pos + r - u, [1.0, -1.0]), (pos + r + u, [1.0, 1.0]), (pos - r + u, [-1.0, 1.0])].map(|(p, uv)| GlowVertex { pos: p.to_array(), uv, color: c })
                }
                Sprite::Disc { pos, axis, size, color } => {
                    let u = axis.any_orthonormal_vector() * size;
                    let v = axis.cross(u.normalize_or_zero()) * size;
                    let fade = near(pos, size);
                    let c = [color.x * fade, color.y * fade, color.z * fade, 1.0];
                    [(pos - u - v, [-1.0, -1.0]), (pos + u - v, [1.0, -1.0]), (pos + u + v, [1.0, 1.0]), (pos - u + v, [-1.0, 1.0])].map(|(p, uv)| GlowVertex { pos: p.to_array(), uv, color: c })
                }
                Sprite::Cone { .. } | Sprite::Tube { .. } => unreachable!("cones and tubes are drawn as plumes"),
                Sprite::Beam { a, b, width, color } | Sprite::Ribbon { a, b, width, color } => {
                    let dir = b - a;
                    let side = dir.cross((a + b) * 0.5).normalize_or_zero() * width;
                    let core = if matches!(s, Sprite::Ribbon { .. }) { 0.0 } else { 1.0 };
                    let c = [color.x, color.y, color.z, core];
                    [(a - side, [0.0, -1.0]), (b - side, [0.0, -1.0]), (b + side, [0.0, 1.0]), (a + side, [0.0, 1.0])].map(|(p, uv)| GlowVertex { pos: p.to_array(), uv, color: c })
                }
            })
            .take(self.glow_stream.cap * 4)
            .collect();
        if verts.is_empty() {
            return;
        }
        let n = verts.len() / 4;
        let idx = quad_indices(n);
        self.ctx.buffer_update(self.glow_stream.vb, BufferSource::slice(&verts));
        self.ctx.buffer_update(self.glow_stream.ib, BufferSource::slice(&idx));
        self.ctx.apply_pipeline(&self.glow);
        self.ctx.apply_bindings(&Bindings { vertex_buffers: vec![self.glow_stream.vb], index_buffer: self.glow_stream.ib, images: vec![] });
        self.ctx.apply_uniforms(UniformsSource::table(&cam.view_proj));
        set_depth_mask(false);
        self.ctx.draw(0, (n * 6) as i32, 1);
        set_depth_mask(true);
    }

    fn draw_plumes(&mut self, cam: &CamMats, cones: &[Sprite]) {
        // Beams first: if anything is cut for room, let it be exhaust.
        let spacing = tweaks().look.beam.pulse_spacing;
        let verts: Vec<GlowVertex> = cones
            .iter()
            .filter(|s| matches!(s, Sprite::Tube { .. }))
            .chain(cones.iter().filter(|s| matches!(s, Sprite::Cone { .. })))
            .flat_map(|s| match *s {
                Sprite::Cone { pos, axis, len, radius, color } => cone_quads(pos, axis, len, radius, color),
                Sprite::Tube { a, b, radius, color, phase } => tube_quads(a, b, radius, color, phase, spacing),
                _ => vec![],
            })
            .take(self.plume_stream.cap * 4)
            .collect();
        if verts.is_empty() {
            return;
        }
        let n = verts.len() / 4;
        self.ctx.buffer_update(self.plume_stream.vb, BufferSource::slice(&verts));
        self.ctx.buffer_update(self.plume_stream.ib, BufferSource::slice(&quad_indices(n)));
        self.ctx.apply_pipeline(&self.plume);
        self.ctx.apply_bindings(&Bindings { vertex_buffers: vec![self.plume_stream.vb], index_buffer: self.plume_stream.ib, images: vec![] });
        self.ctx.apply_uniforms(UniformsSource::table(&cam.view_proj));
        set_depth_mask(false);
        self.ctx.draw(0, (n * 6) as i32, 1);
        set_depth_mask(true);
    }

    /// Make sure every glyph size this frame's widgets use is in the atlas.
    fn ensure_glyphs(&mut self, widgets: &[Widget], sc: &Screen) {
        let need: std::collections::BTreeSet<u32> = widgets
            .iter()
            .filter_map(|w| match w {
                Widget::Text { scale, .. } | Widget::Icon { scale, .. } => Some(glyphs::quant(sc.s * scale)),
                Widget::Button { .. } => Some(glyphs::quant(sc.s)),
                _ => None,
            })
            .collect();
        if need.is_subset(&self.glyphs.scales) {
            return;
        }
        self.glyphs = GlyphAtlas::build(need);
        self.ctx.delete_texture(self.font);
        self.font = self.ctx.new_texture_from_rgba8(self.glyphs.width as u16, self.glyphs.height as u16, &self.glyphs.rgba);
        self.ctx.texture_set_filter(self.font, FilterMode::Nearest, MipmapFilterMode::None);
    }

    fn draw_ui(&mut self, widgets: &[Widget], sc: &Screen, mouse: Vec2) {
        self.ensure_glyphs(widgets, sc);
        let mut q = UiQuads { verts: vec![], atlas: &self.glyphs, s: sc.s };
        for wd in widgets {
            q.widget(wd, mouse);
        }
        let verts: Vec<UiVertex> = q.verts.into_iter().take(self.ui_stream.cap * 4).collect();
        if verts.is_empty() {
            return;
        }
        let n = verts.len() / 4;
        self.ctx.buffer_update(self.ui_stream.vb, BufferSource::slice(&verts));
        self.ctx.buffer_update(self.ui_stream.ib, BufferSource::slice(&quad_indices(n)));
        self.ctx.apply_pipeline(&self.ui);
        self.ctx.apply_bindings(&Bindings { vertex_buffers: vec![self.ui_stream.vb], index_buffer: self.ui_stream.ib, images: vec![self.font] });
        self.ctx.apply_uniforms(UniformsSource::table(&[sc.w, sc.h, 0.0, 0.0]));
        self.ctx.draw(0, (n * 6) as i32, 1);
    }
}

impl Default for Renderer {
    fn default() -> Self {
        Renderer::new()
    }
}

// ---- scene description (pure) ---------------------------------------------------

struct Item {
    key: ModelKey,
    /// Camera-relative model matrix.
    xform: Mat4,
    scale: f32,
    phase: f32,
    throttle: f32,
    /// Secondary orientation (a planet's ring plane).
    aux_rot: Quat,
    /// A moving ship's id and velocity, for engine trails.
    trail: Option<(Id, Vec3)>,
    /// Warp drive charge, 0 to 1 (engines flare as it spools up).
    charge: f32,
    /// What stands on the model's sockets.
    fit: Fit,
}

/// A ship's fittings in socket order: weapons on the weapon sockets, and
/// each mid-slot module on a utility socket (`None` for those that live
/// inside the hull, leaving the socket bare).
#[derive(Clone, Default)]
struct Fit {
    guns: Vec<ModelKey>,
    kit: Vec<Option<ModelKey>>,
}

impl Fit {
    fn of(guns: impl IntoIterator<Item = WeaponKind>, mods: impl IntoIterator<Item = ModuleKind>) -> Fit {
        Fit {
            guns: guns.into_iter().map(|k| ModelKey::Fitting(Fitting::Weapon(k))).collect(),
            kit: mods.into_iter().filter(|m| m.stats().slot == Slot::Mid).map(|m| fittings::on_surface(m).then_some(ModelKey::Fitting(Fitting::Module(m)))).collect(),
        }
    }

    fn ship(s: &Ship) -> Fit {
        Fit::of(s.mounts.iter().map(|m| m.kind), s.modules.iter().copied())
    }

    /// Which fitting stands on each socket, in socket order.
    fn on(&self, sockets: &[Socket]) -> Vec<(Socket, ModelKey)> {
        let (mut guns, mut kit) = (self.guns.iter(), self.kit.iter());
        sockets
            .iter()
            .filter_map(|&so| match so.kind {
                SocketKind::Weapon => guns.next().copied(),
                SocketKind::Utility => kit.next().copied().flatten(),
            }
            .map(|k| (so, k)))
            .collect()
    }
}

enum Sprite {
    Point { pos: Vec3, size: f32, color: Vec3 },
    /// A thin camera-facing ring of light (a blast's shock front).
    Ring { pos: Vec3, size: f32, color: Vec3 },
    Beam { a: Vec3, b: Vec3, width: f32, color: Vec3 },
    /// A glow lying in the plane across `axis` (an engine's exhaust disc).
    Disc { pos: Vec3, axis: Vec3, size: f32, color: Vec3 },
    /// A beam without the hot core line: soft all the way across.
    Ribbon { a: Vec3, b: Vec3, width: f32, color: Vec3 },
    /// A glowing cone of gas from `pos` along `axis` (an exhaust jet).
    Cone { pos: Vec3, axis: Vec3, len: f32, radius: f32, color: Vec3 },
    /// A glowing tube of light from `a` to `b` with pulses running along it
    /// (`phase` 0..1 moves them one spacing).
    Tube { a: Vec3, b: Vec3, radius: f32, color: Vec3, phase: f32 },
}

/// A beam's tube as quads, for the plume shader in its tube mode (colour
/// alpha 2 + phase): `uv.x` counts pulse spacings from `a`, `uv.y` how
/// squarely the surface faces the eye, pulses `spacing` apart. Each end
/// fades in over a couple of radii.
fn tube_quads(a: Vec3, b: Vec3, radius: f32, color: Vec3, phase: f32, spacing: f32) -> Vec<GlowVertex> {
    const AROUND: usize = 10;
    let axis = (b - a).normalize_or(Vec3::Z);
    let len = a.distance(b);
    let along = ((len / 8.0) as usize).clamp(3, 32);
    let u = axis.any_orthonormal_vector();
    let v = axis.cross(u);
    let vert = |j: usize, k: usize| {
        let t = j as f32 / along as f32;
        let d = len * t;
        let ends = ((d / (radius * 3.0)).min((len - d) / (radius * 1.5))).clamp(0.0, 1.0);
        let ang = k as f32 / AROUND as f32 * std::f32::consts::TAU;
        let radial = u * ang.cos() + v * ang.sin();
        let p = a + axis * d + radial * radius;
        let facing = radial.dot(-p.normalize_or_zero()).abs();
        let c = color * (0.35 + 0.65 * ends);
        GlowVertex { pos: p.to_array(), uv: [d / spacing, facing], color: [c.x, c.y, c.z, 2.0 + phase.fract()] }
    };
    let mut out = Vec::with_capacity(along * AROUND * 4);
    for j in 0..along {
        for k in 0..AROUND {
            let k1 = (k + 1) % AROUND;
            out.extend([vert(j, k), vert(j + 1, k), vert(j + 1, k1), vert(j, k1)]);
        }
    }
    out
}

/// A jet's surface as quads: each vertex knows how far along it is and how
/// squarely it faces the eye (the camera sits at the origin).
fn cone_quads(pos: Vec3, axis: Vec3, len: f32, radius: f32, color: Vec3) -> Vec<GlowVertex> {
    const AROUND: usize = 12;
    const ALONG: usize = 7;
    let u = axis.any_orthonormal_vector();
    let v = axis.cross(u);
    // Nozzle-wide at the start, a slight swell, then tapering to a point.
    let prof = |t: f32| radius * (1.0 + 0.3 * (t * 2.6).min(std::f32::consts::PI).sin()) * (1.0 - t).powf(0.7);
    let ring_t = |j: usize| (j as f32 / ALONG as f32).powf(1.4);
    let c = [color.x, color.y, color.z, 1.0];
    let vert = |j: usize, k: usize| {
        let t = ring_t(j);
        let a = k as f32 / AROUND as f32 * std::f32::consts::TAU;
        let radial = u * a.cos() + v * a.sin();
        let dt = 0.02;
        let slope = (prof((t + dt).min(1.0)) - prof(t)) / (dt * len);
        let p = pos + axis * (len * t) + radial * prof(t);
        let n = (radial - axis * slope).normalize_or_zero();
        let facing = n.dot(-p.normalize_or_zero()).abs();
        GlowVertex { pos: p.to_array(), uv: [t, facing], color: c }
    };
    let mut out = Vec::with_capacity(ALONG * AROUND * 4);
    for j in 0..ALONG {
        for k in 0..AROUND {
            let k1 = (k + 1) % AROUND;
            out.extend([vert(j, k), vert(j + 1, k), vert(j + 1, k1), vert(j, k1)]);
        }
    }
    out
}

// DECISION engine-trails [deliberate]: Moving ships leave glowing trails from each engine: soft ribbons about as wide as the nozzle, spreading to three times that and fading over 1.8 s (tweak: look.trail.span). Each point of a trail is a puff of exhaust, remembered from when it left the nozzle: it took the ship's velocity at that moment plus 60 m/s out of the back of the engine (tweak: look.trail.kick), and has coasted on that since, slowing in the same space friction as ships but much faster (light gas: time constant 0.5 s; tweak: look.trail.tau). So a turning ship leaves a curved wake that stays where it was laid, and the wake never catches up with the ship.
//   why: the player asked for trails thrown backwards with each point carrying its own starting velocity. Working the past out from the ship's present turn rate (the first version) made the whole wake swing the instant A or D was pressed, and without drag the exhaust kept the ship's speed and drifted ahead of it over the hull.
//   alt: trails fixed in space along the path the engine took (EVE-style).
/// How often an engine throws a puff, seconds of game time.
const TRAIL_EVERY: f64 = 1.0 / 30.0;

/// Exhaust thrown out of one engine: where each puff left the nozzle
/// (world space), its velocity then, and when.
struct Trail {
    sys: SysId,
    seen: f64,
    puffs: std::collections::VecDeque<Puff>,
}

#[derive(Clone, Copy)]
struct Puff {
    at: Vec3,
    vel: Vec3,
    t: f64,
    /// Brightness at birth: dim when the ship barely moves.
    heat: f32,
}

impl Puff {
    /// Where it has coasted to by `now`, slowing with time constant `tau`.
    fn pos(&self, now: f64, tau: f32) -> Vec3 {
        let age = (now - self.t).max(0.0) as f32;
        self.at + self.vel * (tau * (1.0 - (-age / tau).exp()))
    }
}

impl Trail {
    /// Throw a puff from the nozzle at `at` (world space) if one is due.
    fn emit(&mut self, k: &TrailTweaks, now: f64, at: Vec3, vel: Vec3, aft: Vec3, throttle: f32) {
        self.seen = now;
        let speed = vel.length();
        let last = self.puffs.front().copied();
        // Time ran backwards (a new game) or the engine jumped (warp,
        // a gate): the old wake no longer belongs to this engine.
        if last.is_some_and(|l| now < l.t || l.at.distance(at) > speed * (now - l.t) as f32 * 2.0 + 60.0) {
            self.puffs.clear();
        }
        while self.puffs.back().is_some_and(|p| now - p.t > k.span as f64) {
            self.puffs.pop_back();
        }
        if self.puffs.front().is_none_or(|l| now - l.t >= TRAIL_EVERY) {
            let heat = ((throttle - 0.02) / 0.98).clamp(0.0, 1.4);
            // Strip forward ship velocity so exhaust always jets aft in world
            // space and never overtakes or drifts forward through the hull.
            let fwd = -aft;
            let lateral = vel - fwd * vel.dot(fwd);
            self.puffs.push_front(Puff { at, vel: lateral * k.drift + aft * k.kick, t: now, heat });
        }
    }

    /// The wake as ribbons from just aft of the nozzle back through every
    /// puff still alight, skipping any segment that would cut through the hull.
    #[allow(clippy::too_many_arguments)]
    fn draw(&self, k: &TrailTweaks, now: f64, p: Vec3, axis: Vec3, eye: Vec3, ship_centre: Vec3, ship_radius: f32, width: f32, color: Vec3) -> Vec<Sprite> {
        let start = p + axis * (width * 0.55);
        let mut prev = start;
        let mut out = Vec::with_capacity(self.puffs.len());
        let hull_r2 = (ship_radius * 0.92).powi(2);
        for (i, puff) in self.puffs.iter().enumerate() {
            let at = puff.pos(now, k.tau) - eye;
            let f = 1.0 - ((now - puff.t) as f32 / k.span).clamp(0.0, 1.0);
            let clear = (at - start).dot(axis) > 0.0 && (at - ship_centre).length_squared() > hull_r2;
            // Bright and tight at the nozzle, spreading and dimming behind.
            if puff.heat > 0.0 && clear {
                let entry = if i == 0 { 0.65 } else { 1.0 };
                out.push(Sprite::Ribbon { a: prev, b: at, width: width * (k.width_start + k.spread * (1.0 - f)), color: color * (f.powf(k.fade_power) * k.brightness * puff.heat * entry) });
            }
            if clear {
                prev = at;
            }
        }
        out
    }
}

// DECISION exhaust-plumes [deliberate]: Every engine shows a flickering exhaust plume pointing aft, a soft jet, white-hot at the nozzle, that grows with the throttle (a stub at idle, about six nozzle widths at full burn, longer still with the afterburner or in warp), fading to the engine's colour at the tip (tweaks: look.engine.plume_*).
//   why: the player saw no exhaust from the thrusters.
/// An engine's jet: stacked beams along `axis` from the nozzle at `p`.
fn plume(k: &EngineTweaks, p: Vec3, axis: Vec3, size: f32, throttle: f32, phase: f32, color: Vec3) -> Vec<Sprite> {
    let th = throttle.clamp(0.0, 3.0);
    if th <= 0.02 {
        return vec![];
    }
    let flicker = 1.0 + k.flicker * (phase.sin() + 0.55 * (phase * 2.7).sin());
    let len = size * (k.plume_idle + k.plume_full * th.min(1.0) + k.plume_boost * (th - 1.0).max(0.0)) * flicker;
    let heat = (0.08 + 0.92 * th.min(1.0)) * (1.0 + 0.3 * (th - 1.0).max(0.0));
    // A sleek coloured outer jet round a crisp white-hot inner core.
    vec![
        Sprite::Cone { pos: p, axis, len, radius: size * k.plume_radius, color: color.lerp(Vec3::ONE, 0.16) * (k.plume * heat) },
        Sprite::Cone { pos: p, axis, len: len * k.plume_core_len, radius: size * k.plume_core_radius, color: Vec3::ONE * (k.plume_core * heat) },
    ]
}

/// The sun's view for the shadow map: an orthographic box around whatever
/// the camera is looking at, snapped to whole texels in world space so the
/// shadows don't crawl as the camera moves.
struct LightFrame {
    view_proj: Mat4,
    /// Box centre (camera-relative) and half-size.
    focus: Vec3,
    radius: f32,
}

/// Right-handed view matrix looking along `dir` from `eye`.
fn look_to(eye: Vec3, dir: Vec3, up: Vec3) -> Mat4 {
    let f = dir.normalize();
    let s = f.cross(up).normalize();
    let u = s.cross(f);
    Mat4::from_cols(
        Vec4::new(s.x, u.x, -f.x, 0.0),
        Vec4::new(s.y, u.y, -f.y, 0.0),
        Vec4::new(s.z, u.z, -f.z, 0.0),
        Vec4::new(-s.dot(eye), -u.dot(eye), f.dot(eye), 1.0),
    )
}

/// Orthographic projection with OpenGL's [-1, 1] clip depth.
fn ortho(l: f32, r: f32, b: f32, t: f32, n: f32, f: f32) -> Mat4 {
    Mat4::from_cols(
        Vec4::new(2.0 / (r - l), 0.0, 0.0, 0.0),
        Vec4::new(0.0, 2.0 / (t - b), 0.0, 0.0),
        Vec4::new(0.0, 0.0, -2.0 / (f - n), 0.0),
        Vec4::new(-(r + l) / (r - l), -(t + b) / (t - b), -(f + n) / (f - n), 1.0),
    )
}

// DECISION showroom-key-light [inferred]: In flight the only light is the system's star; the showroom uses a studio key light from high on the left.
/// Where the light comes from (camera-relative). In flight that's the star;
/// the showroom uses a studio key light from high on the left.
fn sun_position(w: &World, cam: &CamMats, focus: Option<Vec3>) -> Vec3 {
    match (w.view.showroom, focus) {
        (Some(_), Some(c)) => c + cam.view.inverse().transform_vector3(Vec3::new(-0.65, 0.6, 0.3).normalize()) * 1.0e7,
        _ => -cam.eye,
    }
}

fn shadow_frame(w: &World, cam: &CamMats, draws: &[Draw], sun: Vec3) -> Option<LightFrame> {
    let tw = tweaks();
    let k = &tw.look.shadow;
    let (focus, radius) = match w.view.showroom {
        Some(_) => draws.first().map(|d| (d.centre, d.radius * k.showroom_pad))?,
        None => (w.player_ship().map_or(cam.view.inverse().transform_vector3(Vec3::NEG_Z) * k.ahead, |s| s.body.pos - cam.eye), k.reach),
    };
    if radius <= 0.0 {
        return None;
    }
    let to_sun = (sun - focus).normalize_or_zero();
    if to_sun == Vec3::ZERO {
        return None;
    }
    let up = if to_sun.y.abs() > 0.9 { Vec3::X } else { Vec3::Y };
    let rot = look_to(Vec3::ZERO, -to_sun, up);
    // Snap the centre to the texel grid in world-anchored light space.
    let texel = radius * 2.0 / SHADOW_SIZE as f32;
    let world = rot.transform_point3(focus + cam.eye);
    let snapped = Vec3::new((world.x / texel).round() * texel, (world.y / texel).round() * texel, world.z);
    let centre = rot.inverse().transform_point3(snapped) - cam.eye;
    let depth = radius * k.depth;
    let view = look_to(centre + to_sun * depth * 0.5, -to_sun, up);
    let proj = ortho(-radius, radius, -radius, radius, 0.0, depth);
    Some(LightFrame { view_proj: proj * view, focus: centre, radius })
}

fn visible(cam: &CamMats, p: Vec3, r: f32, max: f32) -> bool {
    let v = cam.view.transform_point3(p - cam.eye);
    v.z < r && v.length() - r < max
}

fn item(key: ModelKey, cam: &CamMats, pos: Vec3, rot: Quat, scale: f32) -> Item {
    Item { key, xform: Mat4::from_scale_rotation_translation(Vec3::splat(scale), rot, pos - cam.eye), scale, phase: 0.0, throttle: 0.0, aux_rot: Quat::IDENTITY, trail: None, charge: 0.0, fit: Fit::default() }
}

/// What to draw this frame, as plain data.
fn scene(w: &World, cam: &CamMats, sys: &StarSystem) -> Vec<Item> {
    let here = sys.id;
    let t = w.time as f32;
    if let Some(i) = w.view.showroom {
        return showcase(w, cam, here, i).into_iter().collect();
    }
    let tw = tweaks();
    let (range, spin) = (&tw.look.range, &tw.look.spin);
    let mut v = vec![item(ModelKey::Star(here.0), cam, Vec3::ZERO, Quat::from_rotation_y(t * spin.star), sys.star.radius)];
    v.extend(sys.planets.iter().enumerate().map(|(i, p)| Item { aux_rot: planets::tilt(p), ..item(ModelKey::Planet(here.0, i as u8), cam, p.pos(w.time), planets::spin(p, t, i), p.radius) }));
    v.extend(w.stations.values().filter(|s| s.system == here && visible(cam, s.pos, 200.0, range.station)).map(|s| Item { phase: s.id as f32, ..item(ModelKey::Station(s.kind, s.faction), cam, s.pos, s.rot, 1.0) }));
    v.extend(w.gates.values().filter(|g| g.system == here && visible(cam, g.pos, 120.0, range.gate)).map(|g| item(ModelKey::Gate, cam, g.pos, g.rot, 1.0)));
    v.extend(w.facilities.values().filter(|f| f.system == here && visible(cam, f.pos, 40.0, range.facility)).map(|f| item(ModelKey::Facility(f.kind), cam, f.pos, Quat::from_rotation_y(t * spin.facility + f.id as f32), 1.0)));
    v.extend(
        w.asteroids
            .values()
            .filter(|a| a.system == here && visible(cam, a.pos, a.radius * 1.4, range.asteroid))
            .map(|a| item(ModelKey::Asteroid(a.variant, a.ore), cam, a.pos, a.rot(w.time), a.radius)),
    );
    // Scenery rubble filling each asteroid field.
    let rubble = range.rubble;
    v.extend(sys.fields.iter().flat_map(|&fi| {
        let f = &w.galaxy.fields[fi];
        (0..crate::tweak::tweaks().world.rubble.per_field).filter_map(move |k| {
            let (pos, spin) = crate::sim::world::rubble(f, fi, k, w.time);
            visible(cam, pos, 200.0, rubble).then(|| item(ModelKey::Debris((k % 4) as u8), cam, pos, spin, 1.0))
        })
    }));
    // Exploration: acceleration gates of found sites, and caches.
    v.extend(w.sites.values().filter(|s| s.system == here && s.found() && s.kind.rooms() > 0).flat_map(|s| std::iter::once(s.pos).chain((0..s.spawned).map(|k| s.exit_gate(k))).collect::<Vec<_>>()).filter(|&p| visible(cam, p, 60.0, range.accel_gate)).map(|p| item(ModelKey::AccelGate, cam, p, Quat::IDENTITY, 1.0)));
    v.extend(w.caches.values().filter(|c| c.system == here && visible(cam, c.pos, 40.0, range.cache)).map(|c| item(ModelKey::Cache(c.kind), cam, c.pos, Quat::from_rotation_y(t * spin.cache + c.id as f32), 1.0)));
    v.extend(w.pods.values().filter(|p| p.system == here && visible(cam, p.pos, 5.0, range.pod)).map(|p| Item { phase: p.id as f32, ..item(ModelKey::Pod, cam, p.pos, Quat::from_rotation_z(t * spin.pod_roll + p.id as f32) * Quat::from_rotation_x(t * spin.pod_tumble), 1.0) }));
    v.extend(w.projectiles.iter().filter(|p| p.system == here && p.kind == ProjectileKind::BoardingPod && visible(cam, p.pos, 8.0, range.boarding_pod)).map(|p| {
        let dir = p.vel.normalize_or(Vec3::NEG_Z);
        let rot = Quat::from_rotation_arc(Vec3::NEG_Z, dir);
        Item { throttle: 1.0, ..item(ModelKey::BoardingPod, cam, p.pos, rot, 1.0) }
    }));
    v.extend(w.creatures.values().filter(|c| c.system == here && visible(cam, c.body.pos, 40.0, range.creature)).map(|c| Item { phase: c.phase, ..item(ModelKey::Creature(c.kind), cam, c.body.pos, c.body.rot, 1.0) }));
    v.extend(w.ships.values().filter(|s| s.system == here && visible(cam, s.body.pos, s.stats().radius * 2.0, range.ship)).map(|s| Item {
        throttle: s.throttle,
        trail: (!in_warp(s)).then_some((s.id, s.body.vel)),
        charge: crate::sim::flight::warp_charge(s),
        phase: s.id as f32 * 0.37,
        fit: Fit::ship(s),
        ..item(ModelKey::Ship(s.design), cam, s.body.pos, s.body.rot, 1.0)
    }));
    v.extend(w.husks.iter().filter(|h| h.system == here && visible(cam, h.pos, h.radius * 2.0, range.husk)).map(|h| item(ModelKey::Ship(h.design), cam, h.pos, h.rot, 1.0)));
    v.extend(w.fx.iter().filter(|f| f.system == here && visible(cam, f.pos, f.size * 2.0, range.debris)).filter_map(|f| match f.kind {
        // Pieces shrink away over their last moments.
        FxKind::Chunk(k) => Some(item(ModelKey::Scrap(k), cam, f.pos, Quat::from_scaled_axis(f.spin * f.age), f.size * ((f.ttl - f.age) / (f.ttl * tw.look.blast.chunk_shrink)).min(1.0))),
        _ => None,
    }));
    v
}

fn in_warp(s: &Ship) -> bool {
    matches!(s.warp, Some(Warp { stage: WarpStage::Warp { .. }, .. }))
}

/// Warp visual intensity: (steady transit 0..1, entry/exit shock flash 0..1).
fn warp_intensity(s: &Ship) -> (f32, f32) {
    match s.warp {
        Some(Warp { stage: WarpStage::Warp { t, dur, .. }, .. }) => {
            let tw = tweaks();
            let k = &tw.look.warp;
            let u = (t / dur.max(0.01)).clamp(0.0, 1.0);
            let transit = (u / k.ramp_in).min((1.0 - u) / k.ramp_out).clamp(0.0, 1.0);
            let entry = (1.0 - t / k.shock_time).max(0.0).powi(2);
            let exit = (1.0 - (dur - t) / k.shock_time).max(0.0).powi(2);
            (transit * transit * (3.0 - 2.0 * transit), entry.max(exit))
        }
        _ => (0.0, 0.0),
    }
}

/// The system map's scene: everything at true size where the camera is
/// close, and no smaller than a few pixels where it isn't.
fn map_scene(w: &World, cam: &CamMats, sys: &StarSystem, sc: &Screen) -> Vec<Item> {
    use crate::ui::map::lod;
    let sid = sys.id;
    let t = w.time as f32;
    let tw = tweaks();
    let m = &tw.map;
    let k = |p: Vec3| crate::ui::map::px_per_unit(cam, sc.h, p);
    // A model of bulk `r` at `p`, scaled up to at least `min` UI units.
    let up = |p: Vec3, r: f32, min: f32| lod(r, min, sc.s, k(p)) / r;
    let mut v = vec![item(ModelKey::Star(sid.0), cam, Vec3::ZERO, Quat::from_rotation_y(t * tw.look.spin.star), lod(sys.star.radius, m.lod_star, sc.s, k(Vec3::ZERO)))];
    v.extend(sys.planets.iter().enumerate().map(|(i, p)| {
        let pos = p.pos(w.time);
        Item { aux_rot: planets::tilt(p), ..item(ModelKey::Planet(sid.0, i as u8), cam, pos, planets::spin(p, t, i), lod(p.radius, m.lod_planet, sc.s, k(pos))) }
    }));
    v.extend(w.stations.values().filter(|s| s.system == sid).map(|s| Item { phase: s.id as f32, ..item(ModelKey::Station(s.kind, s.faction), cam, s.pos, s.rot, up(s.pos, 150.0, m.lod_station)) }));
    v.extend(w.gates.values().filter(|g| g.system == sid).map(|g| item(ModelKey::Gate, cam, g.pos, g.rot, up(g.pos, 100.0, m.lod_gate))));
    if sid == w.here() {
        v.extend(w.ships.values().filter(|s| s.system == sid).map(|s| {
            let r = s.stats().radius * 1.6;
            Item {
                throttle: s.throttle,
                // A ship drawn larger than life on the map leaves no wake.
                trail: (!in_warp(s) && up(s.body.pos, r, m.lod_ship) <= 1.0).then_some((s.id, s.body.vel)),
                charge: crate::sim::flight::warp_charge(s),
                phase: s.id as f32 * 0.37,
                fit: Fit::ship(s),
                ..item(ModelKey::Ship(s.design), cam, s.body.pos, s.body.rot, up(s.body.pos, r, m.lod_ship))
            }
        }));
    }
    v
}

/// The star's corona on the map, sized like the star is drawn.
fn map_effects(cam: &CamMats, sys: &StarSystem, worlds: &[planets::WorldDraw]) -> Vec<Sprite> {
    let r = worlds.iter().find(|d| d.star.is_some()).map_or(sys.star.radius, |d| d.radius);
    let at = -cam.eye;
    let tw = tweaks();
    let k = &tw.look.sky;
    vec![Sprite::Point { pos: at, size: r * k.map_corona_size, color: sys.star.color * k.map_corona }, Sprite::Point { pos: at, size: r * k.map_halo_size, color: sys.star.color * k.map_halo }]
}

/// The showroom: one model, slowly turning, in front of the camera.
fn showcase(w: &World, cam: &CamMats, here: SysId, i: usize) -> Option<Item> {
    let (key, _) = content::gallery(&w.galaxy, here).into_iter().nth(i)?;
    let (scale, dist) = content::showroom_scale(key, &w.galaxy);
    let r = match key {
        ModelKey::Planet(..) => scale,
        _ => content::build(key, &w.galaxy).radius().max(1.0) * scale,
    };
    let fwd = w.view.cam.rot * Vec3::NEG_Z;
    let pos = cam.eye + fwd * r * dist * w.view.zoom;
    let t = w.time as f32;
    let tw = tweaks();
    let spin = &tw.look.spin;
    let base = w.view.cam.rot * Quat::from_rotation_x(spin.showroom_tilt);
    if let ModelKey::Planet(s, p) = key {
        let tilt = planets::tilt(&w.galaxy.systems[s as usize].planets[p as usize]);
        return Some(Item { aux_rot: base * tilt, ..item(key, cam, pos, base * tilt * Quat::from_rotation_y(t * spin.showroom_planet), scale) });
    }
    let rot = base * Quat::from_rotation_y(t * spin.showroom);
    // Ships leave the showroom with their stock fit on.
    let fit = match key {
        ModelKey::Ship(k) => {
            let (guns, mods) = Design::of(k).stock_fit();
            Fit::of(guns, mods)
        }
        _ => Fit::default(),
    };
    Some(Item { phase: t, throttle: 0.3, fit, ..item(key, cam, pos, rot, scale) })
}

/// Bolts, beams, explosions and the star's corona.
fn effects(w: &World, cam: &CamMats, here: SysId) -> Vec<Sprite> {
    let rel = |p: Vec3| p - cam.eye;
    if w.view.showroom.is_some() {
        return vec![];
    }
    let sys = w.sys(here);
    let tw = tweaks();
    let look = &tw.look;
    let (sky, shots, beam, lights, wk, blast) = (&look.sky, &look.shots, &look.beam, &look.lights, &look.warp, &look.blast);
    let mut v = vec![
        Sprite::Point { pos: rel(Vec3::ZERO), size: sys.star.radius * sky.corona_size, color: sys.star.color * sky.corona },
        Sprite::Point { pos: rel(Vec3::ZERO), size: sys.star.radius * sky.halo_size, color: sys.star.color * sky.halo },
    ];
    // DECISION missile-look [deliberate]: Missiles are drawn as a small white-hot motor flare in a ball of orange exhaust with a short fading flame behind, trailing smoke, not as a bolt's long streak.
    //   why: the player should be able to tell a missile from a gun bolt at a glance.
    v.extend(w.projectiles.iter().filter(|p| p.system == here).flat_map(|p| {
        let back = p.vel.normalize_or_zero();
        if p.seek.is_some() {
            let flick = 1.0 + 0.2 * (w.time as f32 * 41.0 + p.pos.x).sin();
            return vec![
                Sprite::Point { pos: rel(p.pos), size: shots.missile_flare, color: Vec3::new(1.0, 0.95, 0.85) * 2.5 },
                Sprite::Point { pos: rel(p.pos - back * 1.5), size: shots.missile_exhaust * flick, color: p.color * 1.2 },
                Sprite::Ribbon { a: rel(p.pos), b: rel(p.pos - back * shots.missile_flame), width: shots.missile_flame_width, color: p.color * 0.9 },
            ];
        }
        let tail = p.pos - back * shots.bolt_tail;
        vec![Sprite::Beam { a: rel(p.pos), b: rel(tail), width: shots.bolt_width, color: p.color * shots.bolt }, Sprite::Point { pos: rel(p.pos), size: shots.bolt_head, color: p.color }]
    }));
    // DECISION beam-laser-look [deliberate]: A beam laser is a tube of golden light from its mount to whatever it touches: a wide soft sheath round a thin white-hot core, both shimmering, with pulses racing down it, a flare at the emitter and a bright, flickering burn where it cuts. It swings with the ship between ticks.
    //   why: the player asked for lasers like EVE's Amarr beams.
    v.extend(w.lasers.iter().filter(|l| l.system == here).flat_map(|l| {
        let Some(s) = w.ships.get(&l.owner).filter(|s| s.system == here) else { return vec![] };
        let st = s.stats();
        let from = s.body.pos + s.body.rot * crate::sim::combat::muzzle(&st, l.mount as usize, s.mounts.len());
        let dir = s.body.rot * l.dir;
        let to = from + dir * l.len;
        let t = w.time as f32 + l.owner as f32 * 0.7 + l.mount as f32 * 1.3;
        let flick = 1.0 + 0.15 * (t * 53.0).sin() + 0.1 * (t * 31.0).sin();
        let fade = (l.ttl / beam.laser_fade).min(1.0);
        let c = l.color * fade;
        let mut v = vec![
            Sprite::Tube { a: rel(from), b: rel(to), radius: beam.laser_radius * flick, color: c * 1.0, phase: (t * beam.laser_pulse_rate).fract() },
            Sprite::Tube { a: rel(from), b: rel(to), radius: beam.laser_core_radius, color: Vec3::new(1.0, 0.95, 0.8) * beam.laser_core * fade, phase: (t * beam.laser_pulse_rate).fract() },
            Sprite::Point { pos: rel(from), size: beam.laser_emitter * flick, color: c * 1.4 },
        ];
        if l.hit {
            v.push(Sprite::Point { pos: rel(to - dir * 0.8), size: beam.laser_burn * flick, color: c * 1.8 });
            v.push(Sprite::Point { pos: rel(to - dir * 0.5), size: 3.0, color: Vec3::new(1.0, 0.95, 0.85) * 3.0 * flick * fade });
        }
        v
    }));
    // DECISION mining-beam-look [deliberate]: The mining beam is a tube of light in space, not a flat strip: a soft amber sheath round a thin white-hot core, both brightest down their middle as a lit gas would be, with bright pulses running down it from the ship to the rock, a glow where it leaves the emitter and a flickering hot spot where it cuts.
    //   why: the player saw the old beam was a flat billboard.
    v.extend(w.ships.values().filter(|s| s.system == here && s.beam.is_some()).flat_map(|s| {
        let hit = s.beam.unwrap_or_default();
        let t = w.time as f32 + s.id as f32 * 0.31;
        let muzzle = s.body.pos + s.body.forward() * s.stats().radius;
        let flick = 1.0 + 0.12 * (t * 37.0).sin() + 0.08 * (t * 23.0).sin();
        let amber = Vec3::new(1.0, 0.55, 0.18);
        let phase = (t * beam.mining_pulse_rate).fract();
        let back = (muzzle - hit).normalize_or_zero();
        vec![
            Sprite::Tube { a: rel(muzzle), b: rel(hit), radius: beam.mining_radius * flick, color: amber * 1.1, phase },
            Sprite::Tube { a: rel(muzzle), b: rel(hit), radius: beam.mining_core_radius, color: Vec3::new(1.0, 0.92, 0.75) * beam.mining_core, phase },
            Sprite::Point { pos: rel(muzzle), size: beam.mining_emitter * flick, color: amber * 1.0 },
            Sprite::Point { pos: rel(hit + back * 0.8), size: beam.mining_burn * flick, color: amber * 1.5 },
            Sprite::Point { pos: rel(hit + back * 0.5), size: 2.6, color: Vec3::new(1.0, 0.95, 0.8) * 2.5 * flick },
        ]
    }));
    // DECISION legendary-halo [inferred]: Legendary ships carry a pulsing gold halo above them.
    //   why: you can spot one across a fight.
    // Legendaries burn with a golden halo.
    v.extend(w.ships.values().filter(|s| s.system == here && s.legend.is_some()).map(|s| {
        let pulse = 0.7 + 0.3 * (w.time as f32 * lights.legend_pulse_rate + s.id as f32).sin();
        Sprite::Point { pos: rel(s.body.pos + s.body.up() * s.stats().radius * lights.legend_height), size: s.stats().radius * lights.legend_size, color: Vec3::new(1.0, 0.75, 0.25) * pulse }
    }));
    // Warp visuals: bow shock, luminous slipstream sheath, entry/exit shock rings,
    // and (for the player ship) a 3D hyperspace starlight tunnel rushing past.
    let wt = w.time as f32;
    for s in w.ships.values().filter(|s| s.system == here && in_warp(s)) {
        let (transit, flash) = warp_intensity(s);
        let r = s.stats().radius.max(4.0);
        let fwd = s.body.forward();
        let aft = -fwd;
        let p = rel(s.body.pos);
        let cyan = Vec3::new(0.32, 0.78, 1.35);
        let ice = Vec3::new(0.75, 0.92, 1.5);
        // Luminous slipstream sheath wrapping the ship from bow shock to aft wake.
        if transit > 0.01 {
            let bow = p + fwd * (r * 1.45);
            let tail = p + aft * (r * (5.5 + 3.5 * transit));
            v.push(Sprite::Tube { a: bow, b: tail, radius: r * 1.18, color: cyan * (wk.sheath * transit), phase: (wt * 6.5).fract() });
            v.push(Sprite::Cone { pos: bow, axis: aft, len: r * 3.2, radius: r * 1.35, color: ice * (wk.bow_cone * transit) });
            v.push(Sprite::Point { pos: bow, size: r * (0.95 + 0.3 * (wt * 29.0).sin()), color: ice * (wk.bow_glow * transit) });
        }
        // Entry / exit shock flash and expanding ring.
        if flash > 0.01 {
            v.push(Sprite::Ring { pos: p, size: r * (1.2 + (1.0 - flash) * 5.5), color: ice * (wk.shock_ring * flash) });
            v.push(Sprite::Point { pos: p, size: r * (2.6 * flash + 0.6), color: cyan * (wk.shock_glow * flash) });
        }
        // Player hyperspace starlight streak tunnel & rushing warp rings.
        if s.is_player() && transit > 0.02 {
            let right = fwd.any_orthonormal_vector();
            let up = fwd.cross(right);
            let span = r * 52.0;
            for i in 0..wk.streaks {
                let h1 = crate::rng::hash01(0x57a2_9111, i as i64, 1, 0);
                let h2 = crate::rng::hash01(0x57a2_9111, i as i64, 2, 0);
                let h3 = crate::rng::hash01(0x57a2_9111, i as i64, 3, 0);
                let ang = h1 * std::f32::consts::TAU;
                let rad = r * (2.2 + h2.powf(1.35) * 20.0);
                let speed = 1.6 + h3 * 1.8;
                let z0 = ((h3 + wt * speed).fract() - 0.15) * span;
                let len = r * (3.5 + 9.0 * h3) * transit;
                let radial = right * ang.cos() + up * ang.sin();
                let a = p + radial * rad + fwd * (span * 0.55 - z0);
                let b = a + aft * len;
                let tint = cyan.lerp(Vec3::new(0.85, 0.95, 1.4), h2).lerp(Vec3::new(0.55, 0.45, 1.35), (1.0 - h1) * 0.25);
                let edge = ((1.0 - (z0 / span - 0.4).abs() * 1.8).clamp(0.0, 1.0)) * transit;
                v.push(Sprite::Beam { a, b, width: r * (0.055 + 0.07 * h2), color: tint * (wk.streak * edge) });
            }
            for k in 0..wk.rings {
                let ph = (wt * 2.4 + k as f32 * 0.25).fract();
                let z = (0.45 - ph) * r * 28.0;
                let fade = (ph * (1.0 - ph) * 4.0).clamp(0.0, 1.0) * transit;
                v.push(Sprite::Ring { pos: p + fwd * z, size: r * (2.4 + ph * 2.8), color: cyan * (wk.ring * fade) });
            }
        }
    }
    // DECISION no-shield-bubble [deliberate]: Raised shields aren't drawn as a bubble round the ship; hits on them flash where they land (see `combat::projectiles`).
    //   why: the player asked for no shield visual round the ship, as in EVE.
    v.extend(w.fx.iter().filter(|f| f.system == here).flat_map(|f| {
        let k = f.age / f.ttl;
        let (size, color) = match f.kind {
            FxKind::Flash => (f.size * (blast.flash_start + k), f.color * (1.0 - k) * blast.flash),
            FxKind::Explosion => (f.size * (blast.explosion_start + k * blast.explosion_grow), f.color * (1.0 - k).powi(2) * blast.explosion),
            FxKind::Spark => (f.size * (1.0 - k), f.color * (1.0 - k) * blast.spark),
            FxKind::Smoke => (f.size * (blast.smoke_start + k), Vec3::splat(blast.smoke) * (1.0 - k)),
            // Fast out, then slowing, thinning as it goes.
            FxKind::Shock => return vec![Sprite::Ring { pos: rel(f.pos), size: f.size * k.sqrt().max(0.02), color: f.color * (1.0 - k).powf(1.5) * blast.shock }],
            // White-hot, cooling through orange to a dull red, with a streak.
            FxKind::Ember => {
                let hot = Vec3::new(1.0, 0.9, 0.65).lerp(Vec3::new(1.0, 0.3, 0.06), k.sqrt()) * (1.0 - k).powf(1.2) * blast.ember;
                return vec![
                    Sprite::Point { pos: rel(f.pos), size: f.size * (1.0 - 0.5 * k), color: hot },
                    Sprite::Beam { a: rel(f.pos), b: rel(f.pos - f.vel * blast.ember_streak), width: f.size * 0.35, color: hot * 0.6 },
                ];
            }
            // Hull pieces glow at their torn edges for a moment.
            FxKind::Chunk(_) => (f.size * blast.chunk_glow_size, Vec3::new(1.0, 0.45, 0.12) * (1.0 - k * 4.0).max(0.0) * blast.chunk_glow),
        };
        vec![Sprite::Point { pos: rel(f.pos), size, color }]
    }));
    v
}

// ---- UI tessellation -------------------------------------------------------------

struct UiQuads<'a> {
    verts: Vec<UiVertex>,
    atlas: &'a GlyphAtlas,
    s: f32,
}

impl UiQuads<'_> {
    fn quad(&mut self, r: Rect, uv: [f32; 4], c: Vec4) {
        self.quad2(r, uv, c, c);
    }

    /// A quad shaded from `top` to `bottom`.
    fn quad2(&mut self, r: Rect, uv: [f32; 4], top: Vec4, bottom: Vec4) {
        let (t, b) = (top.to_array(), bottom.to_array());
        let (x0, y0, x1, y1) = (r.x, r.y, r.x + r.w, r.y + r.h);
        self.verts.extend([
            UiVertex { pos: [x0, y0], uv: [uv[0], uv[1]], color: t },
            UiVertex { pos: [x1, y0], uv: [uv[2], uv[1]], color: t },
            UiVertex { pos: [x1, y1], uv: [uv[2], uv[3]], color: b },
            UiVertex { pos: [x0, y1], uv: [uv[0], uv[3]], color: b },
        ]);
    }

    /// Draw a rasterized glyph or symbol whose box starts at `at`, with
    /// `k` pixels per unit. The raster has a one-pixel margin and is drawn
    /// 1:1 on whole pixels so it stays sharp.
    fn sprite(&mut self, key: Key, at: Vec2, k: f32, top: Vec4, bottom: Vec4) {
        let Some(g) = self.atlas.get(k, key) else { return };
        let (aw, ah) = (self.atlas.width as f32, self.atlas.height as f32);
        let uv = [g.x as f32 / aw, g.y as f32 / ah, (g.x + g.w) as f32 / aw, (g.y + g.h) as f32 / ah];
        let o = at.round() - Vec2::ONE;
        self.quad2(Rect::new(o.x, o.y, g.w as f32, g.h as f32), uv, top, bottom);
    }

    /// The drop shadow offset for glyphs drawn at `k` pixels per unit.
    fn shadow_off(k: f32) -> Vec2 {
        Vec2::splat((k * 0.6).round().max(1.0))
    }

    fn icon(&mut self, at: Vec2, i: crate::ui::widgets::Icon, tint: Vec4, scale: f32) {
        let k = self.s * scale;
        let c = icons::colour(i) * tint;
        self.sprite(Key::Icon(i), at + Self::shadow_off(k), k, Vec4::new(0.0, 0.0, 0.0, 0.6 * c.w), Vec4::new(0.0, 0.0, 0.0, 0.6 * c.w));
        self.sprite(Key::Icon(i), at, k, c, c);
    }

    fn solid_uv(&self) -> [f32; 4] {
        let (u, v) = (glyphs::SOLID.0 / self.atlas.width as f32, glyphs::SOLID.1 / self.atlas.height as f32);
        [u, v, u, v]
    }

    fn fill(&mut self, r: Rect, c: Vec4) {
        let uv = self.solid_uv();
        self.quad(r, uv, c);
    }

    fn frame(&mut self, r: Rect, c: Vec4) {
        let t = (self.s * 0.4).round().max(1.0);
        self.fill(Rect::new(r.x, r.y, r.w, t), c);
        self.fill(Rect::new(r.x, r.y + r.h - t, r.w, t), c);
        self.fill(Rect::new(r.x, r.y, t, r.h), c);
        self.fill(Rect::new(r.x + r.w - t, r.y, t, r.h), c);
    }

    fn text(&mut self, at: Vec2, t: &str, c: Vec4, c2: Vec4, scale: f32) {
        let k = self.s * scale;
        let shadow = Vec4::new(0.0, 0.0, 0.0, 0.7 * c.w);
        for (off, top, bottom) in [(Self::shadow_off(k), shadow, shadow), (Vec2::ZERO, c, c2)] {
            let mut x = 0.0;
            for ch in t.chars() {
                if ch != ' ' {
                    self.sprite(Key::Char(font::glyph(ch)), at + off + Vec2::new(x, 0.0), k, top, bottom);
                }
                x += font::advance(ch) * k;
            }
        }
    }

    fn widget(&mut self, w: &Widget, mouse: Vec2) {
        match w {
            Widget::Fill { r, c } => self.fill(*r, *c),
            Widget::Grad { r, top, bottom } => {
                let uv = self.solid_uv();
                self.quad2(*r, uv, *top, *bottom)
            }
            Widget::Frame { r, c } => self.frame(*r, *c),
            Widget::Text { at, text, c, c2, scale } => self.text(*at, text, *c, *c2, *scale),
            Widget::Icon { at, icon, tint, scale } => self.icon(*at, *icon, *tint, *scale),
            Widget::Button { r, label, enabled, .. } => {
                let hot = *enabled && r.contains(mouse);
                let (bt, bb) = if hot { (Vec4::new(0.3, 0.62, 0.72, 0.92), Vec4::new(0.1, 0.3, 0.38, 0.92)) } else { (Vec4::new(0.1, 0.19, 0.25, 0.85), Vec4::new(0.03, 0.07, 0.1, 0.85)) };
                let uv = self.solid_uv();
                self.quad2(*r, uv, bt, bb);
                self.frame(*r, if *enabled { Vec4::new(0.35, 0.75, 0.9, 0.8) } else { Vec4::new(0.3, 0.3, 0.3, 0.6) });
                let ty = r.y + (r.h - crate::ui::widgets::GLYPH_H * self.s) * 0.5 + self.s * 0.5;
                let c = if *enabled { Vec4::new(0.9, 0.97, 1.0, 1.0) } else { Vec4::new(0.45, 0.48, 0.5, 1.0) };
                let (c, c2) = crate::ui::widgets::shade(c);
                self.text(Vec2::new(r.x + 3.0 * self.s, ty), label, c, c2, 1.0);
            }
            Widget::Hot { .. } | Widget::HotRound { .. } | Widget::Blocker { .. } | Widget::Knob { .. } => {}
            Widget::Arc { at, r0, r1, a0, a1, inner, outer } => {
                let n = (((a1 - a0).abs() * r1 / 5.0) as usize).clamp(2, 64);
                let uv = self.solid_uv();
                let (ci, co) = (inner.to_array(), outer.to_array());
                let v = |p: Vec2, c: [f32; 4]| UiVertex { pos: p.to_array(), uv: [uv[0], uv[1]], color: c };
                for i in 0..n {
                    let b0 = a0 + (a1 - a0) * i as f32 / n as f32;
                    let b1 = a0 + (a1 - a0) * (i + 1) as f32 / n as f32;
                    let (d0, d1) = (Vec2::new(b0.cos(), b0.sin()), Vec2::new(b1.cos(), b1.sin()));
                    self.verts.extend([v(*at + d0 * *r0, ci), v(*at + d0 * *r1, co), v(*at + d1 * *r1, co), v(*at + d1 * *r0, ci)]);
                }
            }
            Widget::Disc { at, r, inner, outer } => {
                let n = ((*r * 0.6) as usize).clamp(10, 48);
                let uv = self.solid_uv();
                let (ci, co) = (inner.to_array(), outer.to_array());
                for i in 0..n {
                    let a0 = i as f32 / n as f32 * std::f32::consts::TAU;
                    let a1 = (i + 1) as f32 / n as f32 * std::f32::consts::TAU;
                    let p0 = *at + Vec2::new(a0.cos(), a0.sin()) * *r;
                    let p1 = *at + Vec2::new(a1.cos(), a1.sin()) * *r;
                    let v = |p: Vec2, c: [f32; 4]| UiVertex { pos: p.to_array(), uv: [uv[0], uv[1]], color: c };
                    self.verts.extend([v(*at, ci), v(p0, co), v(p1, co), v(p1, co)]);
                }
            }
            Widget::Ball { at, r, c, light } => {
                let n = ((*r * 0.8) as usize).clamp(12, 40);
                let rings = [0.0f32, 0.4, 0.65, 0.82, 0.93, 1.0];
                let uv = self.solid_uv();
                let l = light.normalize_or_zero();
                let shade = |x: f32, y: f32| -> [f32; 4] {
                    let z = (1.0 - x * x - y * y).max(0.0).sqrt();
                    let nrm = glam::Vec3::new(x, y, z);
                    let lit = nrm.dot(l).max(0.0);
                    let rim = (1.0 - z).powi(3) * (nrm.dot(l) + 0.3).max(0.0);
                    let k = 0.07 + 0.93 * lit;
                    [c.x * k + rim * 0.35, c.y * k + rim * 0.45, c.z * k + rim * 0.6, c.w]
                };
                for ri in 0..rings.len() - 1 {
                    let (r0, r1) = (rings[ri], rings[ri + 1]);
                    for i in 0..n {
                        let a0 = i as f32 / n as f32 * std::f32::consts::TAU;
                        let a1 = (i + 1) as f32 / n as f32 * std::f32::consts::TAU;
                        let corner = |rr: f32, a: f32| {
                            let (x, y) = (a.cos() * rr, a.sin() * rr);
                            // Screen y runs down; the sphere's y runs up.
                            UiVertex { pos: (*at + Vec2::new(x, -y) * *r).to_array(), uv: [uv[0], uv[1]], color: shade(x, y) }
                        };
                        self.verts.extend([corner(r0, a0), corner(r1, a0), corner(r1, a1), corner(r0, a1)]);
                    }
                }
            }
            Widget::Line { a, b, c, width } => {
                let d = *b - *a;
                let n = d.perp().normalize_or_zero() * (*width * 0.5);
                let uv = self.solid_uv();
                let col = c.to_array();
                self.verts.extend([*a - n, *b - n, *b + n, *a + n].map(|p| UiVertex { pos: p.to_array(), uv: [uv[0], uv[1]], color: col }));
            }
        }
    }
}
