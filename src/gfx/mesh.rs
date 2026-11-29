//! Model → GPU-ready triangle soup. Every triangle owns its three vertices;
//! flat hulls shade as crisp planes, rounded hulls carry smooth bevel normals.

use super::atlas::MatInfo;
use super::facet::{facets, owner};
use super::materials::Mat;
use super::model::{Layer, LayerKind, Model, Wrap};
use super::texel::{RES, TILE};
use crate::geom::round::{faceted, rounded};
use crate::geom::convex_hull;
use glam::{Vec2, Vec3, Vec4};
use std::collections::HashMap;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    /// Texture coordinate in level-0 texels; the shader wraps it in the tile.
    pub uv: [f32; 2],
    /// rgb tint, a = wetness.
    pub tint: [f32; 4],
    /// Livery: rgb = secondary paint colour, a = 1 decodes the material's
    /// albedo as (shade, trim mask, bare mask) with `tint` as main paint.
    pub tint2: [f32; 4],
    /// xy = block origin (atlas px), z = emissive strength, w = bone index.
    pub misc: [f32; 4],
    /// x = projection axis (0,1,2), y = level-0 texels per model unit,
    /// z = atmosphere strength, w = atmosphere colour packed as 0xRRGGBB.
    pub frame: [f32; 4],
    /// Layer: xy = block origin, z = emission, w = kind (0 none, 1 overlay, 2 windows, 3 strip).
    pub layer: [f32; 4],
    /// Layer coordinates in model units: x = along the band, y = across it,
    /// z = seed; w = baked contact occlusion (1 open, lower in crevices).
    pub mask: [f32; 4],
    /// Layer band: (lo, hi) in model units along the axis, rows, pitch.
    pub band: [f32; 4],
    /// Distances to the four bounding edges of the face (see gfx::facet):
    /// +c, +a, -c, -a, in model units.
    pub edge: [f32; 4],
    /// Plates across and along the face, its seed, the part's bevel radius;
    /// x = 0 where the surface has no fitted frame.
    pub cells: [f32; 4],
    /// Texture tangent (+u) and the sign of the bitangent against N × T.
    pub tan: [f32; 4],
}

pub struct MeshData {
    pub verts: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub radius: f32,
}

/// Planar projection on the face's dominant axis keeps texels square and
/// continuous across coplanar triangles. Returns (axis, uv).
pub fn project(p: Vec3, n: Vec3) -> (u32, [f32; 2]) {
    let a = n.abs();
    if a.x >= a.y && a.x >= a.z {
        (0, [p.z, -p.y])
    } else if a.y >= a.z {
        (1, [p.x, p.z])
    } else {
        (2, [p.x, -p.y])
    }
}

/// Per-part constants a layer needs to place itself.
struct LayerFrame {
    layer: Layer,
    info: MatInfo,
    /// Band (lo, hi) in model units along the axis.
    band: Vec2,
    /// Point on the axis line (wrap origin or the part's centroid).
    origin: Vec3,
    /// Basis perpendicular to the axis, for measuring angles.
    e1: Vec3,
    e2: Vec3,
    /// Mean distance from the axis line (arc-length scale for `Wrap::Around`).
    radius: f32,
}

impl LayerFrame {
    fn new(layer: Layer, points: &[Vec3], centroid: Vec3, info: MatInfo) -> LayerFrame {
        let axis = layer.axis;
        let (lo, hi) = points.iter().map(|p| p.dot(axis)).fold((f32::MAX, f32::MIN), |(a, b), t| (a.min(t), b.max(t)));
        let band = Vec2::new(lo + (hi - lo) * layer.band.0, lo + (hi - lo) * layer.band.1);
        let origin = match layer.wrap {
            Wrap::Around(o) => o,
            Wrap::Planar => centroid,
        };
        let e1 = axis.any_orthonormal_vector();
        let e2 = axis.cross(e1);
        let radial = |p: Vec3| {
            let d = p - origin;
            d - axis * d.dot(axis)
        };
        let radius = points.iter().map(|&p| radial(p).length()).sum::<f32>() / points.len().max(1) as f32;
        LayerFrame { layer, info, band, origin, e1, e2, radius }
    }

    fn radial(&self, p: Vec3) -> Vec3 {
        let d = p - self.origin;
        d - self.layer.axis * d.dot(self.layer.axis)
    }

    fn accepts(&self, n: Vec3, centre: Vec3) -> bool {
        self.layer.facing.accepts(n, centre, self.layer.axis, self.origin)
    }

    /// Along-band coordinate for each corner of a face.
    fn along(&self, ps: &[Vec3; 3], n: Vec3) -> [f32; 3] {
        let axis = self.layer.axis;
        match self.layer.wrap {
            Wrap::Planar => {
                let t = axis.cross(n);
                let t = if t.length_squared() < 1e-6 { self.e1 } else { t.normalize() };
                ps.map(|p| p.dot(t))
            }
            Wrap::Around(_) => {
                let ang = |p: Vec3| {
                    let r = self.radial(p);
                    r.dot(self.e2).atan2(r.dot(self.e1))
                };
                // Unwrap across the ±π seam so a face never spans the circle.
                let a0 = ang(ps[0]);
                let unwrap = |a: f32| a0 + (a - a0 + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
                ps.map(|p| unwrap(ang(p)) * self.radius)
            }
        }
    }
}

fn layer_kind(k: LayerKind) -> f32 {
    match k {
        LayerKind::Overlay => 1.0,
        LayerKind::Windows => 2.0,
        LayerKind::Strip => 3.0,
        LayerKind::Paint => 4.0,
    }
}

// DECISION contact-shading [deliberate]: Vertices are darkened where a short probe off the surface lands inside another part, so joints, sockets and greeble feet shade as if they meet.
//   why: parts look attached instead of pasted on.
/// Every part as a convex solid, bucketed in a coarse grid, to bake contact
/// occlusion: a vertex goes dark where a short step off its surface lands
/// inside another part, so joints, sockets and the feet of greebles shade
/// as if they met, instead of looking pasted on.
struct Occluders {
    solids: Vec<(Vec3, Vec3, Vec<(Vec3, f32)>)>,
    grid: HashMap<glam::IVec3, Vec<u32>>,
    cell: f32,
}

impl Occluders {
    fn new(model: &Model) -> Occluders {
        let cell = (model.radius() / 6.0).max(0.05);
        let mut grid: HashMap<glam::IVec3, Vec<u32>> = HashMap::new();
        let mut solids = vec![];
        for p in &model.parts {
            let Some(h) = convex_hull(&p.shape.points) else { continue };
            let planes: Vec<(Vec3, f32)> = (0..h.tris.len()).map(|t| (h.normal(t), h.normal(t).dot(h.verts[h.tris[t][0] as usize]))).collect();
            let (lo, hi) = h.verts.iter().fold((Vec3::MAX, Vec3::MIN), |(a, b), &v| (a.min(v), b.max(v)));
            let i = solids.len() as u32;
            let (a, b) = ((lo / cell).floor().as_ivec3(), (hi / cell).floor().as_ivec3());
            if (b - a).max_element() < 12 {
                for x in a.x..=b.x {
                    for y in a.y..=b.y {
                        for z in a.z..=b.z {
                            grid.entry(glam::IVec3::new(x, y, z)).or_default().push(i);
                        }
                    }
                }
            }
            solids.push((lo, hi, planes));
        }
        Occluders { solids, grid, cell }
    }
    fn inside(&self, q: Vec3, skip: usize) -> bool {
        let Some(list) = self.grid.get(&(q / self.cell).floor().as_ivec3()) else { return false };
        list.iter().any(|&i| {
            let (lo, hi, planes) = &self.solids[i as usize];
            i as usize != skip && q.cmpge(*lo).all() && q.cmple(*hi).all() && planes.iter().all(|(n, d)| n.dot(q) <= *d)
        })
    }
    /// Openness at `p` with normal `n` on solid `skip`: two short probes.
    fn ao(&self, p: Vec3, n: Vec3, skip: usize, reach: f32) -> f32 {
        let near = self.inside(p + n * reach * 0.35, skip) as u8 as f32;
        let far = self.inside(p + n * reach, skip) as u8 as f32;
        1.0 - 0.38 * near - 0.24 * far
    }
}

/// A mesh part's vertices: shared between triangles that project their
/// texture along the same axis (so the texture never smears across a
/// projection seam), with the mesh's own normals and occlusion.
fn bake_indexed(part: &super::model::Part, m: &super::model::Mesh, mi: MatInfo, verts: &mut Vec<Vertex>, indices: &mut Vec<u32>) {
    let tpu = mi.density * part.uv_scale * (RES / TILE) as f32;
    let mut seen: HashMap<(u32, u32), u32> = HashMap::new();
    for t in &m.tris {
        let ps = t.map(|i| m.verts[i as usize]);
        // Project along the axis the triangle's *direction from the centre*
        // favours, not its own normal: on a bumpy rock the normal flips
        // axis from one triangle to the next and the texture tears.
        let centre = (ps[0] + ps[1] + ps[2]) / 3.0;
        let axis = project(centre, centre.normalize_or_zero()).0;
        for &i in t {
            let key = (i, axis);
            let idx = *seen.entry(key).or_insert_with(|| {
                let p = m.verts[i as usize];
                let sn = m.normals[i as usize];
                let (ta, ba) = match axis {
                    0 => (Vec3::Z, -Vec3::Y),
                    1 => (Vec3::X, Vec3::Z),
                    _ => (Vec3::X, -Vec3::Y),
                };
                let tan = ta.extend(if ta.cross(sn).dot(ba) < 0.0 { -1.0 } else { 1.0 });
                let uv = match axis {
                    0 => [p.z, -p.y],
                    1 => [p.x, p.z],
                    _ => [p.x, -p.y],
                };
                let tint = part.field.as_ref().map_or(Vec4::new(1.0, 1.0, 1.0, 0.0), |f| f(p));
                let ao = m.ao.get(i as usize).copied().unwrap_or(1.0);
                if let Some(r) = m.rock {
                    // Procedural rock: model position for the noise; the
                    // shader finds the model's axes itself (see MESH_VS).
                    verts.push(Vertex {
                        pos: p.to_array(),
                        normal: sn.to_array(),
                        uv: uv.map(|c| c * tpu),
                        tint: r.base.extend(0.0).to_array(),
                        tint2: r.vein.extend(0.0).to_array(),
                        misc: [mi.tile.0 as f32, mi.tile.1 as f32, 0.0, part.bone as f32],
                        frame: [axis as f32, tpu, 0.0, 0.0],
                        layer: [r.veins, r.metal, r.emit, 5.0],
                        mask: [p.x * r.noise, p.y * r.noise, p.z * r.noise, ao],
                        band: [r.seed, r.rough, r.noise, 0.0],
                        edge: [0.0; 4],
                        cells: [0.0; 4],
                        tan: [1.0, 0.0, 0.0, 1.0],
                    });
                    return verts.len() as u32 - 1;
                }
                verts.push(Vertex {
                    pos: p.to_array(),
                    normal: sn.to_array(),
                    uv: uv.map(|c| c * tpu),
                    tint: tint.to_array(),
                    tint2: [0.0; 4],
                    misc: [mi.tile.0 as f32, mi.tile.1 as f32, mi.emissive, part.bone as f32],
                    frame: [axis as f32, tpu, 0.0, 0.0],
                    layer: [0.0; 4],
                    mask: [0.0, 0.0, 0.0, ao],
                    band: [0.0; 4],
                    edge: [0.0; 4],
                    cells: [0.0; 4],
                    tan: tan.to_array(),
                });
                verts.len() as u32 - 1
            });
            indices.push(idx);
        }
    }
}

pub fn bake_mesh(model: &Model, info: &HashMap<Mat, MatInfo>) -> MeshData {
    let mut verts = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    // Only hulls built from many parts need contact shading.
    let occ = (model.parts.len() > 8).then(|| Occluders::new(model));
    let reach = model.radius() * 0.025;
    let mut solid = 0usize;
    for part in &model.parts {
        if let Some(m) = &part.mesh {
            bake_indexed(part, m, info[&part.mat], &mut verts, &mut indices);
            solid += 1;
            continue;
        }
        let first = verts.len() as u32;
        let surf = if part.round > 0.0 { rounded(&part.shape.points, part.round) } else { convex_hull(&part.shape.points).map(|h| faceted(&h)) };
        let skip = solid;
        if convex_hull(&part.shape.points).is_some() {
            solid += 1;
        }
        let Some(mut surf) = surf else { continue };
        let c = part.shape.centroid();
        if part.smooth {
            surf.normals = surf.tris.iter().map(|t| t.map(|p| (p - c).normalize_or_zero())).collect();
        } else if part.soft {
            let key = |p: Vec3| (p * 4096.0).round().as_ivec3();
            let mut acc: HashMap<glam::IVec3, Vec3> = HashMap::new();
            for t in &surf.tris {
                let n = (t[1] - t[0]).cross(t[2] - t[0]);
                t.iter().for_each(|&p| *acc.entry(key(p)).or_default() += n);
            }
            surf.normals = surf.tris.iter().map(|t| t.map(|p| acc[&key(p)].normalize_or_zero())).collect();
        }
        let mi = info[&part.mat];
        let tpu = mi.density * part.uv_scale * (RES / TILE) as f32;
        let atmo = part.atmosphere.map_or((0.0, 0.0), |(c, k)| {
            let b = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round();
            (b(c.x) * 65536.0 + b(c.y) * 256.0 + b(c.z), k)
        });
        let frame = part.layer.map(|l| LayerFrame::new(l, &part.shape.points, c, info[&l.mat]));
        // Flat faces with fitted frames; spheres keep the world projection.
        let faces = if part.smooth { vec![] } else { facets(&part.shape.points, Vec2::new(40.0, 64.0) / tpu) };
        let bevel = part.round.max(0.0);
        let plated = matches!(part.mat, Mat::Livery(_) | Mat::Trim(_) | Mat::Brushed | Mat::Titanium | Mat::Chrome);
        for ((ps, ns), &n) in surf.tris.iter().zip(&surf.normals).zip(&surf.face) {
            let centre = (ps[0] + ps[1] + ps[2]) / 3.0;
            // Smooth parts (planets) blend their colour field across faces.
            let tint_at = |q: Vec3| part.field.as_ref().map_or(Vec4::new(1.0, 1.0, 1.0, 0.0), |f| f(q));
            let tints = if part.smooth { ps.map(tint_at) } else { [tint_at(centre); 3] };
            let (tints, tint2) = match part.paint {
                Some((a, b)) => ([a.extend(0.0); 3], b.extend(1.0).to_array()),
                None => (tints, [0.0; 4]),
            };
            let axis = project(centre, n).0;
            let face = owner(&faces, n, centre, bevel * 1.6 + 1e-3);
            let tan = match face {
                Some(f) => f.c.extend(1.0),
                None => {
                    let (ta, ba) = match axis {
                        0 => (Vec3::Z, -Vec3::Y),
                        1 => (Vec3::X, Vec3::Z),
                        _ => (Vec3::X, -Vec3::Y),
                    };
                    ta.extend(if ta.cross(n).dot(ba) < 0.0 { -1.0 } else { 1.0 })
                }
            };
            let lay = frame.as_ref().filter(|f| f.accepts(n, centre));
            let along = lay.map_or([0.0; 3], |f| f.along(ps, n));
            verts.extend(ps.iter().zip(ns).zip(along).zip(tints).map(|(((&p, &sn), s), tint)| {
                let (layer, mask, band) = match lay {
                    Some(f) => {
                        let l = &f.layer;
                        let glow = if l.kind == LayerKind::Overlay { f.info.emissive.max(l.glow) } else { l.glow };
                        (
                            [f.info.tile.0 as f32, f.info.tile.1 as f32, glow, layer_kind(l.kind)],
                            [s, p.dot(l.axis), l.seed, 1.0],
                            [f.band.x, f.band.y, l.rows as f32, l.pitch],
                        )
                    }
                    None => ([0.0; 4], [0.0, 0.0, 0.0, 1.0], [0.0; 4]),
                };
                let mut mask = mask;
                if let Some(o) = &occ {
                    mask[3] = o.ao(p, sn.normalize_or_zero(), skip, reach);
                }
                let (uv, edge, cells) = match face {
                    Some(f) => {
                        // DECISION plates-on-hull-only [inferred]: Fitted plating only goes on hull and livery materials; machinery and other materials keep their own tile.
                        // Plates only on hull materials; machinery keeps its own tile.
                        let cells = if plated { [f.cells[0], f.cells[1], f.seed + (part.accent && f.n.y > 0.3) as u8 as f32, bevel] } else { [0.0; 4] };
                        ((f.local(p) - f.lo).to_array().map(|c| c * tpu), f.dist(p), cells)
                    }
                    None => (project(p, n).1.map(|c| c * tpu), [0.0; 4], [0.0; 4]),
                };
                Vertex {
                    pos: p.to_array(),
                    normal: sn.to_array(),
                    uv,
                    tint: tint.to_array(),
                    tint2,
                    misc: [mi.tile.0 as f32, mi.tile.1 as f32, mi.emissive, part.bone as f32],
                    frame: [axis as f32, tpu, atmo.1, atmo.0],
                    layer,
                    mask,
                    band,
                    edge,
                    cells,
                    tan: tan.to_array(),
                }
            }));
        }
        indices.extend(first..verts.len() as u32);
    }
    MeshData { verts, indices, radius: model.radius() }
}
