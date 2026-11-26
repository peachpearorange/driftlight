//! The renderer: the one place that touches the GPU. It reads a `&World`
//! and a widget list and draws them; it never changes game state.
//!
//! Passes: (1) offscreen (optionally low-resolution for a pixel-art look) —
//! sky, PBR hull meshes, additive glows; (2) upscale to the window; (3) UI.

pub mod font;
pub mod icons;
pub mod shaders;

use crate::content::{self, ModelKey};
use crate::gfx::anim::skin;
use crate::gfx::atlas::{bake_atlas, MatInfo};
use crate::gfx::materials::Mat;
use crate::gfx::mesh::bake_mesh;
use crate::gfx::model::{Bone, Glow, GlowKind};
use crate::sim::world::*;
use crate::ui::camera::{camera, CamMats};
use crate::ui::widgets::{Rect, Screen, Widget, GLYPH_H, GLYPH_W};
use glam::{Mat4, Quat, Vec2, Vec3, Vec4};
use miniquad::*;
use std::collections::HashMap;

const MAX_BONES: usize = 16;

#[repr(C)]
struct MeshUniforms {
    view_proj: Mat4,
    bones: [Mat4; MAX_BONES],
    light_pos: [f32; 4],
    light_color: [f32; 4],
    sky_a: [f32; 4],
    sky_b: [f32; 4],
    sky_axis: [f32; 4],
    params: [f32; 4],
}

#[repr(C)]
struct SkyUniforms {
    inv_view_proj: Mat4,
    sky_a: [f32; 4],
    sky_b: [f32; 4],
    sky_axis: [f32; 4],
    sun_dir: [f32; 4],
    sun_color: [f32; 4],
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
}

struct Offscreen {
    pass: RenderPass,
    color: TextureId,
    depth: TextureId,
    size: (u32, u32),
}

struct Stream {
    vb: BufferId,
    ib: BufferId,
    cap: usize,
}

pub struct Renderer {
    ctx: Box<dyn RenderingBackend>,
    mesh: Pipeline,
    sky: Pipeline,
    glow: Pipeline,
    blit: Pipeline,
    ui: Pipeline,
    albedo: TextureId,
    surface: TextureId,
    font: TextureId,
    font_size: (f32, f32),
    icon_base: u32,
    info: HashMap<Mat, MatInfo>,
    atlas_px: (f32, f32),
    models: HashMap<ModelKey, Gpu>,
    quad: (BufferId, BufferId),
    glow_stream: Stream,
    ui_stream: Stream,
    target: Option<Offscreen>,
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
        let (fw, fh0, mut fpx) = font::atlas();
        let fh = fh0 + icons::rows() * icons::CELL;
        fpx.resize((fw * fh * 4) as usize, 0);
        icons::paint(&mut fpx, fw, fh0);
        let font = c.new_texture_from_rgba8(fw as u16, fh as u16, &fpx);
        c.texture_set_filter(font, FilterMode::Nearest, MipmapFilterMode::None);

        let mesh_shader = shader(
            c,
            shaders::MESH_VS,
            shaders::MESH_FS,
            &["albedo_tex", "surface_tex"],
            vec![
                UniformDesc::new("view_proj", UniformType::Mat4),
                UniformDesc::new("bones", UniformType::Mat4).array(MAX_BONES),
                UniformDesc::new("light_pos", UniformType::Float4),
                UniformDesc::new("light_color", UniformType::Float4),
                UniformDesc::new("sky_a", UniformType::Float4),
                UniformDesc::new("sky_b", UniformType::Float4),
                UniformDesc::new("sky_axis", UniformType::Float4),
                UniformDesc::new("params", UniformType::Float4),
            ],
        );
        let mesh = c.new_pipeline(
            &[BufferLayout::default()],
            &[
                VertexAttribute::new("in_pos", VertexFormat::Float3),
                VertexAttribute::new("in_normal", VertexFormat::Float3),
                VertexAttribute::new("in_uv", VertexFormat::Float2),
                VertexAttribute::new("in_tint", VertexFormat::Float4),
                VertexAttribute::new("in_misc", VertexFormat::Float4),
                VertexAttribute::new("in_frame", VertexFormat::Float4),
            ],
            mesh_shader,
            PipelineParams { depth_test: Comparison::LessOrEqual, depth_write: true, cull_face: CullFace::Back, ..Default::default() },
        );

        let sky_shader = shader(
            c,
            shaders::SKY_VS,
            shaders::SKY_FS,
            &[],
            vec![
                UniformDesc::new("inv_view_proj", UniformType::Mat4),
                UniformDesc::new("sky_a", UniformType::Float4),
                UniformDesc::new("sky_b", UniformType::Float4),
                UniformDesc::new("sky_axis", UniformType::Float4),
                UniformDesc::new("sun_dir", UniformType::Float4),
                UniformDesc::new("sun_color", UniformType::Float4),
            ],
        );
        let sky = c.new_pipeline(&[BufferLayout::default()], &[VertexAttribute::new("in_pos", VertexFormat::Float2)], sky_shader, PipelineParams::default());

        let additive = Some(BlendState::new(Equation::Add, BlendFactor::One, BlendFactor::One));
        let glow_shader = shader(c, shaders::GLOW_VS, shaders::GLOW_FS, &[], vec![UniformDesc::new("view_proj", UniformType::Mat4)]);
        let glow = c.new_pipeline(
            &[BufferLayout::default()],
            &[VertexAttribute::new("in_pos", VertexFormat::Float3), VertexAttribute::new("in_uv", VertexFormat::Float2), VertexAttribute::new("in_color", VertexFormat::Float4)],
            glow_shader,
            PipelineParams { depth_test: Comparison::LessOrEqual, depth_write: false, color_blend: additive, alpha_blend: Some(BlendState::new(Equation::Add, BlendFactor::Zero, BlendFactor::One)), ..Default::default() },
        );

        let blit_shader = shader(c, shaders::BLIT_VS, shaders::BLIT_FS, &["tex"], vec![]);
        let blit = c.new_pipeline(&[BufferLayout::default()], &[VertexAttribute::new("in_pos", VertexFormat::Float2)], blit_shader, PipelineParams::default());

        let ui_shader = shader(c, shaders::UI_VS, shaders::UI_FS, &["font"], vec![UniformDesc::new("screen", UniformType::Float4)]);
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

        let glow_stream = stream(c, std::mem::size_of::<GlowVertex>(), 4096);
        let ui_stream = stream(c, std::mem::size_of::<UiVertex>(), 8192);

        Renderer {
            ctx,
            mesh,
            sky,
            glow,
            blit,
            ui,
            albedo,
            surface,
            font,
            font_size: (fw as f32, fh as f32),
            icon_base: fh0,
            info: atlas.info,
            atlas_px: (atlas.width as f32, atlas.height as f32),
            models: HashMap::new(),
            quad: (quad_vb, quad_ib),
            glow_stream,
            ui_stream,
            target: None,
        }
    }

    fn model(&mut self, key: ModelKey, w: &World) -> &Gpu {
        if !self.models.contains_key(&key) {
            let m = content::build(key, &w.galaxy);
            let mesh = bake_mesh(&m, &self.info);
            let ctx = self.ctx.as_mut();
            let vb = ctx.new_buffer(BufferType::VertexBuffer, BufferUsage::Immutable, BufferSource::slice(&mesh.verts));
            let ib = ctx.new_buffer(BufferType::IndexBuffer, BufferUsage::Immutable, BufferSource::slice(&mesh.indices));
            self.models.insert(key, Gpu { vb, ib, n: mesh.indices.len() as i32, bones: m.bones, glows: m.glows });
        }
        &self.models[&key]
    }

    fn ensure_target(&mut self, w: u32, h: u32) {
        if self.target.as_ref().is_some_and(|t| t.size == (w, h)) {
            return;
        }
        let ctx = self.ctx.as_mut();
        if let Some(t) = self.target.take() {
            ctx.delete_render_pass(t.pass);
            ctx.delete_texture(t.color);
            ctx.delete_texture(t.depth);
        }
        let params = TextureParams { width: w, height: h, format: TextureFormat::RGBA8, min_filter: FilterMode::Nearest, mag_filter: FilterMode::Nearest, ..Default::default() };
        let color = ctx.new_render_texture(params);
        let depth = ctx.new_render_texture(TextureParams { format: TextureFormat::Depth32, ..params });
        let pass = ctx.new_render_pass(color, Some(depth));
        self.target = Some(Offscreen { pass, color, depth, size: (w, h) });
    }

    pub fn draw(&mut self, w: &World, widgets: &[Widget], sc: &Screen, mouse: Vec2) {
        let px = w.view.pixel.max(1) as f32;
        let (tw, th) = (((sc.w / px).ceil() as u32).max(1), ((sc.h / px).ceil() as u32).max(1));
        self.ensure_target(tw, th);
        let cam = camera(w, sc.w / sc.h);
        let sys = w.sys(w.here()).clone();
        let target = self.target.as_ref().unwrap();
        let (pass, color) = (target.pass, target.color);

        self.ctx.begin_pass(Some(pass), PassAction::clear_color(0.0, 0.0, 0.0, 1.0));
        self.draw_sky(&cam, &sys);
        let glows = self.draw_scene(w, &cam, &sys);
        self.draw_glows(&cam, glows);
        self.ctx.end_render_pass();

        self.ctx.begin_default_pass(PassAction::clear_color(0.0, 0.0, 0.0, 1.0));
        self.ctx.apply_pipeline(&self.blit);
        self.ctx.apply_bindings(&Bindings { vertex_buffers: vec![self.quad.0], index_buffer: self.quad.1, images: vec![color] });
        self.ctx.draw(0, 6, 1);
        self.draw_ui(widgets, sc, mouse);
        self.ctx.end_render_pass();
        self.ctx.commit_frame();
    }

    fn draw_sky(&mut self, cam: &CamMats, sys: &StarSystem) {
        let sun = (-cam.eye).normalize_or_zero();
        let u = SkyUniforms {
            inv_view_proj: cam.view_proj.inverse(),
            sky_a: v4(sys.sky.a, 1.0),
            sky_b: v4(sys.sky.b, 1.0),
            sky_axis: v4(sys.sky.axis, sys.sky.seed),
            sun_dir: v4(sun, 0.0),
            sun_color: v4(sys.star.color, 1.0),
        };
        self.ctx.apply_pipeline(&self.sky);
        self.ctx.apply_bindings(&Bindings { vertex_buffers: vec![self.quad.0], index_buffer: self.quad.1, images: vec![] });
        self.ctx.apply_uniforms(UniformsSource::table(&u));
        self.ctx.draw(0, 6, 1);
    }

    /// Draw every visible model; return the glow sprites they carry.
    fn draw_scene(&mut self, w: &World, cam: &CamMats, sys: &StarSystem) -> Vec<Sprite> {
        let items = scene(w, cam, sys);
        let mut sprites = effects(w, cam, sys.id);
        self.ctx.apply_pipeline(&self.mesh);
        let base = MeshUniforms {
            view_proj: cam.view_proj,
            bones: [Mat4::IDENTITY; MAX_BONES],
            light_pos: v4(-cam.eye, 1.0),
            light_color: v4(sys.star.color * 4.0, 1.0),
            sky_a: v4(sys.sky.a, 1.0),
            sky_b: v4(sys.sky.b, 1.0),
            sky_axis: v4(sys.sky.axis, 0.0),
            params: [self.atlas_px.0, self.atlas_px.1, 1.0, 2.0 * (crate::ui::camera::FOV_Y * 0.5).tan() / self.target.as_ref().map_or(720.0, |t| t.size.1 as f32)],
        };
        let (albedo, surface) = (self.albedo, self.surface);
        for it in items {
            let t = w.time as f32;
            let gpu = self.model(it.key, w);
            let pose = content::pose(it.key, gpu.bones.len(), t, it.phase);
            let skins = skin(&gpu.bones, &pose);
            let mut u = MeshUniforms { bones: [Mat4::IDENTITY; MAX_BONES], ..base };
            for (i, s) in skins.iter().take(MAX_BONES).enumerate() {
                u.bones[i] = it.xform * *s;
            }
            for g in &gpu.glows {
                let p = u.bones[(g.bone as usize).min(MAX_BONES - 1)].transform_point3(g.pos);
                let (size, alpha) = match g.kind {
                    GlowKind::Engine => (g.size * it.scale * (0.3 + it.throttle * 0.3).min(1.4), (0.25 + it.throttle * 0.5).min(1.2)),
                    GlowKind::Blink => (g.size * it.scale * 0.7, if (t * 1.3 + g.pos.x * 0.01 + it.phase).fract() < 0.18 { 1.2 } else { 0.0 }),
                    GlowKind::Steady => (g.size * it.scale * 0.5, 0.7),
                };
                if alpha > 0.0 {
                    sprites.push(Sprite::Point { pos: p, size, color: g.color * alpha });
                }
            }
            let (vb, ib, n) = (gpu.vb, gpu.ib, gpu.n);
            self.ctx.apply_bindings(&Bindings { vertex_buffers: vec![vb], index_buffer: ib, images: vec![albedo, surface] });
            self.ctx.apply_uniforms(UniformsSource::table(&u));
            self.ctx.draw(0, n, 1);
        }
        sprites
    }

    fn draw_glows(&mut self, cam: &CamMats, sprites: Vec<Sprite>) {
        let inv = cam.view.inverse();
        let right = inv.transform_vector3(Vec3::X);
        let up = inv.transform_vector3(Vec3::Y);
        let verts: Vec<GlowVertex> = sprites
            .iter()
            .flat_map(|s| match *s {
                Sprite::Point { pos, size, color } | Sprite::Bubble { pos, size, color } => {
                    let (r, u) = (right * size, up * size);
                    let c = [color.x, color.y, color.z, if matches!(s, Sprite::Bubble { .. }) { 2.0 } else { 1.0 }];
                    [(pos - r - u, [-1.0, -1.0]), (pos + r - u, [1.0, -1.0]), (pos + r + u, [1.0, 1.0]), (pos - r + u, [-1.0, 1.0])].map(|(p, uv)| GlowVertex { pos: p.to_array(), uv, color: c })
                }
                Sprite::Beam { a, b, width, color } => {
                    let dir = b - a;
                    let side = dir.cross((a + b) * 0.5).normalize_or_zero() * width;
                    let c = [color.x, color.y, color.z, 1.0];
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
        self.ctx.draw(0, (n * 6) as i32, 1);
    }

    fn draw_ui(&mut self, widgets: &[Widget], sc: &Screen, mouse: Vec2) {
        let mut q = UiQuads { verts: vec![], font: self.font_size, icon_base: self.icon_base, s: sc.s };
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
}

enum Sprite {
    Point { pos: Vec3, size: f32, color: Vec3 },
    /// A shield shell.
    Bubble { pos: Vec3, size: f32, color: Vec3 },
    Beam { a: Vec3, b: Vec3, width: f32, color: Vec3 },
}

fn visible(cam: &CamMats, p: Vec3, r: f32, max: f32) -> bool {
    let v = cam.view.transform_point3(p - cam.eye);
    v.z < r && v.length() - r < max
}

fn item(key: ModelKey, cam: &CamMats, pos: Vec3, rot: Quat, scale: f32) -> Item {
    Item { key, xform: Mat4::from_scale_rotation_translation(Vec3::splat(scale), rot, pos - cam.eye), scale, phase: 0.0, throttle: 0.0 }
}

/// What to draw this frame, as plain data.
fn scene(w: &World, cam: &CamMats, sys: &StarSystem) -> Vec<Item> {
    let here = sys.id;
    let t = w.time as f32;
    if let Some(i) = w.view.showroom {
        return showcase(w, cam, here, i).into_iter().collect();
    }
    let mut v = vec![item(ModelKey::Star(here.0), cam, Vec3::ZERO, Quat::from_rotation_y(t * 0.01), sys.star.radius)];
    v.extend(sys.planets.iter().enumerate().map(|(i, p)| item(ModelKey::Planet(here.0, i as u8), cam, p.pos(w.time), Quat::from_rotation_y(t * 0.004 + i as f32), p.radius)));
    v.extend(w.stations.values().filter(|s| s.system == here && visible(cam, s.pos, 200.0, 60_000.0)).map(|s| Item { phase: s.id as f32, ..item(ModelKey::Station(s.kind, s.faction.0), cam, s.pos, s.rot, 1.0) }));
    v.extend(w.gates.values().filter(|g| g.system == here && visible(cam, g.pos, 120.0, 60_000.0)).map(|g| item(ModelKey::Gate, cam, g.pos, g.rot, 1.0)));
    v.extend(w.facilities.values().filter(|f| f.system == here && visible(cam, f.pos, 40.0, 20_000.0)).map(|f| item(ModelKey::Facility(f.kind), cam, f.pos, Quat::from_rotation_y(t * 0.05 + f.id as f32), 1.0)));
    v.extend(
        w.asteroids
            .values()
            .filter(|a| a.system == here && visible(cam, a.pos, a.radius * 1.4, 14_000.0))
            .map(|a| item(ModelKey::Asteroid(a.variant, a.ore), cam, a.pos, Quat::from_axis_angle(a.axis, t * a.spin + a.id as f32), a.radius)),
    );
    v.extend(w.pods.values().filter(|p| p.system == here && visible(cam, p.pos, 5.0, 6_000.0)).map(|p| Item { phase: p.id as f32, ..item(ModelKey::Pod, cam, p.pos, Quat::from_rotation_z(t * 0.5 + p.id as f32) * Quat::from_rotation_x(t * 0.3), 1.0) }));
    v.extend(w.creatures.values().filter(|c| c.system == here && visible(cam, c.body.pos, 40.0, 12_000.0)).map(|c| Item { phase: c.phase, ..item(ModelKey::Creature(c.kind), cam, c.body.pos, c.body.rot, 1.0) }));
    v.extend(w.ships.values().filter(|s| s.system == here && visible(cam, s.body.pos, s.stats().radius * 2.0, 12_000.0)).map(|s| Item {
        throttle: s.throttle,
        phase: s.id as f32 * 0.37,
        ..item(ModelKey::Ship(s.class, s.faction.0, s.look()), cam, s.body.pos, s.body.rot, 1.0)
    }));
    v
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
    let rot = w.view.cam.rot * Quat::from_rotation_x(0.35) * Quat::from_rotation_y(t * 0.3);
    Some(Item { phase: t, throttle: 0.3, ..item(key, cam, pos, rot, scale) })
}

/// Bolts, beams, explosions and the star's corona.
fn effects(w: &World, cam: &CamMats, here: SysId) -> Vec<Sprite> {
    let rel = |p: Vec3| p - cam.eye;
    if w.view.showroom.is_some() {
        return vec![];
    }
    let sys = w.sys(here);
    let mut v = vec![
        Sprite::Point { pos: rel(Vec3::ZERO), size: sys.star.radius * 1.9, color: sys.star.color * 0.5 },
        Sprite::Point { pos: rel(Vec3::ZERO), size: sys.star.radius * 3.5, color: sys.star.color * 0.12 },
    ];
    v.extend(w.projectiles.iter().filter(|p| p.system == here).flat_map(|p| {
        let tail = p.pos - p.vel.normalize_or_zero() * 26.0;
        [Sprite::Beam { a: rel(p.pos), b: rel(tail), width: 1.8, color: p.color * 1.4 }, Sprite::Point { pos: rel(p.pos), size: 3.0, color: p.color }]
    }));
    v.extend(w.ships.values().filter(|s| s.system == here).filter_map(|s| {
        s.beam.map(|hit| {
            let muzzle = s.body.pos + s.body.forward() * s.stats().radius;
            Sprite::Beam { a: rel(muzzle), b: rel(hit), width: 1.6 + (w.time as f32 * 30.0).sin() * 0.4, color: Vec3::new(1.0, 0.7, 0.3) }
        })
    }));
    v.extend(w.ships.values().filter(|s| s.system == here && s.shielded()).map(|s| {
        let k = s.flux_frac();
        let color = Vec3::new(0.3, 0.75, 1.0).lerp(Vec3::new(0.85, 0.45, 1.0), k) * (0.55 + 0.6 * k);
        Sprite::Bubble { pos: rel(s.body.pos), size: crate::sim::combat::shield_radius(&s.stats()), color }
    }));
    v.extend(w.fx.iter().filter(|f| f.system == here).map(|f| {
        let k = f.age / f.ttl;
        let (size, color) = match f.kind {
            FxKind::Flash => (f.size * (0.6 + k), f.color * (1.0 - k) * 2.0),
            FxKind::Explosion => (f.size * (0.3 + k * 0.9), f.color * (1.0 - k).powi(2) * 1.6),
            FxKind::Spark => (f.size * (1.0 - k), f.color * (1.0 - k) * 1.5),
            FxKind::Smoke => (f.size * (0.5 + k), Vec3::splat(0.12) * (1.0 - k)),
        };
        Sprite::Point { pos: rel(f.pos), size, color }
    }));
    v
}

// ---- UI tessellation -------------------------------------------------------------

struct UiQuads {
    verts: Vec<UiVertex>,
    font: (f32, f32),
    icon_base: u32,
    s: f32,
}

impl UiQuads {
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

    fn icon(&mut self, at: Vec2, i: crate::ui::widgets::Icon, tint: Vec4, scale: f32) {
        let k = self.s * scale;
        let (x, y) = icons::cell(i, self.icon_base);
        let n = icons::SIZE as f32;
        let uv = [x as f32 / self.font.0, y as f32 / self.font.1, (x as f32 + n) / self.font.0, (y as f32 + n) / self.font.1];
        self.quad(Rect::new(at.x + k, at.y + k, n * k, n * k), uv, Vec4::new(0.0, 0.0, 0.0, 0.6 * tint.w));
        self.quad(Rect::new(at.x, at.y, n * k, n * k), uv, tint);
    }

    fn solid_uv(&self) -> [f32; 4] {
        let (cx, cy) = font::cell(font::SOLID);
        let u = (cx as f32 * font::CELL_W as f32 + 3.0) / self.font.0;
        let v = (cy as f32 * font::CELL_H as f32 + 4.0) / self.font.1;
        [u, v, u, v]
    }

    fn fill(&mut self, r: Rect, c: Vec4) {
        let uv = self.solid_uv();
        self.quad(r, uv, c);
    }

    fn frame(&mut self, r: Rect, c: Vec4) {
        let t = (self.s * 0.5).max(1.0);
        self.fill(Rect::new(r.x, r.y, r.w, t), c);
        self.fill(Rect::new(r.x, r.y + r.h - t, r.w, t), c);
        self.fill(Rect::new(r.x, r.y, t, r.h), c);
        self.fill(Rect::new(r.x + r.w - t, r.y, t, r.h), c);
    }

    fn text(&mut self, at: Vec2, t: &str, c: Vec4, c2: Vec4, scale: f32) {
        let k = self.s * scale;
        let (cw, ch) = (font::CELL_W as f32, font::CELL_H as f32);
        for pass in [true, false] {
            let shadow = Vec4::new(0.0, 0.0, 0.0, 0.7 * c.w);
            let (off, top, bottom) = if pass { (Vec2::splat(k), shadow, shadow) } else { (Vec2::ZERO, c, c2) };
            for (i, ch_) in t.chars().enumerate() {
                if ch_ == ' ' {
                    continue;
                }
                let (cx, cy) = font::cell(ch_);
                let uv = [cx as f32 * cw / self.font.0, cy as f32 * ch / self.font.1, (cx as f32 + 1.0) * cw / self.font.0, (cy as f32 + 1.0) * ch / self.font.1];
                self.quad2(Rect::new(at.x + off.x + i as f32 * GLYPH_W * k, at.y + off.y, cw * k, ch * k), uv, top, bottom);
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
            Widget::Text { at, text, c, c2, scale } => self.text(*at, &text.to_uppercase(), *c, *c2, *scale),
            Widget::Icon { at, icon, tint, scale } => self.icon(*at, *icon, *tint, *scale),
            Widget::Button { r, label, enabled, .. } => {
                let hot = *enabled && r.contains(mouse);
                let (bt, bb) = if hot { (Vec4::new(0.3, 0.62, 0.72, 0.92), Vec4::new(0.1, 0.3, 0.38, 0.92)) } else { (Vec4::new(0.1, 0.19, 0.25, 0.85), Vec4::new(0.03, 0.07, 0.1, 0.85)) };
                let uv = self.solid_uv();
                self.quad2(*r, uv, bt, bb);
                self.frame(*r, if *enabled { Vec4::new(0.35, 0.75, 0.9, 0.8) } else { Vec4::new(0.3, 0.3, 0.3, 0.6) });
                let ty = r.y + (r.h - GLYPH_H * self.s) * 0.5 + self.s * 0.5;
                let c = if *enabled { Vec4::new(0.9, 0.97, 1.0, 1.0) } else { Vec4::new(0.45, 0.48, 0.5, 1.0) };
                let (c, c2) = crate::ui::widgets::shade(c);
                self.text(Vec2::new(r.x + 3.0 * self.s, ty), &label.to_uppercase(), c, c2, 1.0);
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
