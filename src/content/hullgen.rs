//! Single-manifold procedural spaceship hulls.
//!
//! Every hull is ONE watertight polygon mesh. It starts as a loft whose
//! cross-sections, planform and profile come from the genome, then a run of
//! generic sculpting operations (limbs, pods, terraces, sponsons, ridges,
//! prongs, noses, vents) reshapes it. No operation names a face: each one
//! queries the surface (which way faces point, where they sit) for a region
//! to grow from, and is repeated across the hull's symmetry. Thrusters are
//! separate lathed bells seated in recessed collars carved into aft-facing
//! faces, and hardpoint sockets for fittings are chosen the same way.

use super::shipgen::{palette, Palette};
use crate::fp::lerp;
use crate::gfx::materials::Mat::{self, *};
use crate::gfx::model::{glow, mesh_part, Glow, GlowKind::*, Mesh, Model, ShipHull, Socket, SocketKind, WindowStyle, WindowTint};
use crate::rng::{hash01, mix64, Gen};
use crate::sim::design::*;
use crate::sim::faction::{Ethos, Faction};
use glam::{vec3, Mat3, Vec3};
use std::collections::{HashMap, HashSet, VecDeque};
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

// ---- semantic face tags -------------------------------------------------------------

/// What architectural role a face plays. Sets its material, whether its
/// edges stay crisp under subdivision, and whether windows may go on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum FaceTag {
    /// Hull plating: carries plating, livery, and windows.
    Hull,
    /// Wings, fins and pylons: plated and liveried, never windowed.
    Wing,
    /// Cockpit or bridge glazing.
    Canopy,
    /// The coaming round a canopy, or a bridge's armoured frame.
    CanopyFrame,
    /// Recessed collars, intakes and vents.
    Recess,
    /// The floor of an engine collar, where a bell is seated.
    EngineSeat,
    /// The glowing throat inside a thruster bell.
    EngineCore,
    /// Accent edges: wingtips, crests, prong tips.
    Trim,
    /// Bare metal: bell shells, socket pads.
    Metal,
    /// Running-light strips.
    Lamp,
}

impl FaceTag {
    fn mat(self, pal: Palette, lamp: Mat) -> Mat {
        match self {
            FaceTag::Lamp => lamp,
            FaceTag::Hull | FaceTag::Wing => pal.hull,
            FaceTag::Canopy => Glass,
            FaceTag::CanopyFrame | FaceTag::Recess | FaceTag::EngineSeat => pal.second,
            FaceTag::EngineCore => pal.engine,
            FaceTag::Trim => pal.trim,
            FaceTag::Metal => pal.metal,
        }
    }

    fn sharp_boundary(self) -> bool {
        matches!(self, FaceTag::Canopy | FaceTag::CanopyFrame | FaceTag::Recess | FaceTag::EngineSeat | FaceTag::EngineCore | FaceTag::Metal | FaceTag::Lamp)
    }
}

// ---- symmetry -----------------------------------------------------------------------

/// The hull's symmetry: a mirror across X (bilateral), or `m`-fold rotation
/// about the long axis (radial).
#[derive(Clone, Copy, Debug)]
struct Sym {
    m: usize,
    mirror: bool,
}

impl Sym {
    /// The non-identity transforms.
    fn images(self) -> Vec<Mat3> {
        if self.mirror {
            vec![Mat3::from_diagonal(vec3(-1.0, 1.0, 1.0))]
        } else {
            (1..self.m).map(|k| Mat3::from_rotation_z(k as f32 * TAU / self.m as f32)).collect()
        }
    }

    /// On the symmetry axis (a face that is its own image).
    fn on_axis(self, p: Vec3, eps: f32) -> bool {
        if self.mirror { p.x.abs() < eps } else { p.truncate().length() < eps }
    }

    /// In the seed's own slice of the symmetry, so a region grown there never
    /// meets its images.
    fn same_side(self, seed: Vec3, p: Vec3, eps: f32) -> bool {
        if self.mirror {
            p.x * seed.x.signum() > eps
        } else {
            p.truncate().length() > eps && p.truncate().normalize_or_zero().dot(seed.truncate().normalize_or_zero()) > (PI / self.m as f32).cos() + 0.02
        }
    }

    /// The representative of `p`'s symmetry class: the starboard side, or
    /// the first sector round the axis.
    fn canon(self, p: Vec3) -> Vec3 {
        if self.mirror {
            vec3(p.x.abs(), p.y, p.z)
        } else {
            let sector = TAU / self.m as f32;
            let k = (p.y.atan2(p.x).rem_euclid(TAU) / sector).floor();
            Mat3::from_rotation_z(-k * sector) * p
        }
    }

    /// -1 on the mirrored side, else 1: flips sideways offsets so detail mirrors.
    fn handed(self, p: Vec3) -> f32 {
        if self.mirror && p.x < 0.0 { -1.0 } else { 1.0 }
    }

    /// Outward direction of a lateral feature growing from a face with
    /// normal `n` at `p`.
    fn outward(self, p: Vec3, n: Vec3) -> Vec3 {
        if self.mirror { vec3(p.x.signum(), 0.0, 0.0) } else { vec3(n.x, n.y, 0.0).normalize_or(p.truncate().extend(0.0).normalize_or(Vec3::X)) }
    }
}

// ---- the manifold editor ------------------------------------------------------------

#[derive(Clone, Debug)]
struct Face {
    verts: Vec<u32>,
    tag: FaceTag,
    /// Still part of the original loft (lateral features only root here).
    base: bool,
    /// Feature id, kept through subdivision (engine seats).
    group: u32,
}

/// A local frame for pushing a region out: `d` outward, `a` the chord
/// (sweep) axis, `up` the lift direction.
#[derive(Clone, Copy, Debug)]
struct Frame {
    d: Vec3,
    a: Vec3,
    up: Vec3,
}

impl Frame {
    fn map(self, t: Mat3) -> Frame {
        Frame { d: t * self.d, a: t * self.a, up: t * self.up }
    }
}

/// One step of a limb: how far out, how much it sweeps along the chord and
/// lifts, and how its chord and thickness scale.
#[derive(Clone, Copy, Debug)]
struct Seg {
    out: f32,
    sweep: f32,
    lift: f32,
    chord: f32,
    thick: f32,
}

#[derive(Clone, Debug, Default)]
struct Sculpt {
    verts: Vec<Vec3>,
    faces: Vec<Face>,
    groups: u32,
}

crate::tweaks! {
    /// Baked ambient occlusion: how dark hollows and recesses shade.
    pub struct AoTweaks {
        /// Occlusion per concave edge, per unit of bend (1 - cos of the dihedral).
        crease: f32 = 0.42,
        /// Gain on a vertex's mean crease occlusion.
        gain: f32 = 1.45,
        /// Darkest a vertex gets from creases alone (1 = unshaded).
        crease_floor: f32 = 0.42,
        /// Brightness of recesses and engine seats (1 = unshaded).
        recess: f32 = 0.68,
        /// Brightness of canopy frames (1 = unshaded).
        canopy_frame: f32 = 0.85,
        /// Darkest any vertex gets (1 = unshaded).
        floor: f32 = 0.35,
    }
}

impl Sculpt {
    fn push_vert(&mut self, p: Vec3) -> u32 {
        self.verts.push(p);
        self.verts.len() as u32 - 1
    }

    fn push_face(&mut self, verts: Vec<u32>, tag: FaceTag) -> usize {
        self.faces.push(Face { verts, tag, base: false, group: 0 });
        self.faces.len() - 1
    }

    fn face_center(&self, fi: usize) -> Vec3 {
        let vs = &self.faces[fi].verts;
        vs.iter().map(|&i| self.verts[i as usize]).sum::<Vec3>() / vs.len().max(1) as f32
    }

    fn face_cross(&self, fi: usize) -> Vec3 {
        let vs = &self.faces[fi].verts;
        let c = self.face_center(fi);
        (0..vs.len()).map(|k| (self.verts[vs[k] as usize] - c).cross(self.verts[vs[(k + 1) % vs.len()] as usize] - c)).sum::<Vec3>()
    }

    fn face_normal(&self, fi: usize) -> Vec3 {
        self.face_cross(fi).normalize_or_zero()
    }

    fn area(&self, fi: usize) -> f32 {
        self.face_cross(fi).length() * 0.5
    }

    fn face_span(&self, fi: usize) -> f32 {
        let c = self.face_center(fi);
        self.faces[fi].verts.iter().map(|&i| self.verts[i as usize].distance(c)).fold(0.0f32, f32::max)
    }

    /// Distance from the centre to the nearest edge.
    fn inradius(&self, fi: usize) -> f32 {
        let vs = &self.faces[fi].verts;
        let c = self.face_center(fi);
        (0..vs.len())
            .map(|k| {
                let (a, b) = (self.verts[vs[k] as usize], self.verts[vs[(k + 1) % vs.len()] as usize]);
                let e = (b - a).normalize_or_zero();
                let q = c - a;
                (q - e * q.dot(e)).length()
            })
            .fold(f32::MAX, f32::min)
    }

    /// Whether a face straddles the symmetry axis (is its own image).
    fn on_axis(&self, sym: Sym, f: usize) -> bool {
        sym.on_axis(self.face_center(f), self.face_span(f) * 0.02 + 1e-4) && sym.on_axis(self.face_normal(f), 0.02)
    }

    fn centroid(&self, region: &[usize]) -> Vec3 {
        region.iter().map(|&f| self.face_center(f)).sum::<Vec3>() / region.len().max(1) as f32
    }

    fn centers(&self) -> Vec<Vec3> {
        (0..self.faces.len()).map(|f| self.face_center(f)).collect()
    }

    /// Faces sharing an edge with each face.
    fn adjacency(&self) -> Vec<Vec<usize>> {
        let mut edges: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
        for (fi, f) in self.faces.iter().enumerate() {
            for k in 0..f.verts.len() {
                let (a, b) = (f.verts[k], f.verts[(k + 1) % f.verts.len()]);
                edges.entry((a.min(b), a.max(b))).or_default().push(fi);
            }
        }
        edges.values().filter(|fs| fs.len() == 2).fold(vec![vec![]; self.faces.len()], |mut adj, fs| {
            adj[fs[0]].push(fs[1]);
            adj[fs[1]].push(fs[0]);
            adj
        })
    }

    /// The face that `t` carries `fi` onto, found by its centre.
    fn twin(&self, centers: &[Vec3], fi: usize, t: Mat3) -> Option<usize> {
        let want = t * centers[fi];
        let (tag, base) = (self.faces[fi].tag, self.faces[fi].base);
        let tol = self.face_span(fi) * 0.08 + 1e-4;
        (0..self.faces.len())
            .filter(|&o| self.faces[o].tag == tag && self.faces[o].base == base)
            .map(|o| (o, centers[o].distance_squared(want)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .filter(|&(_, d)| d < tol * tol)
            .map(|(o, _)| o)
    }

    /// A region and its images under the symmetry, each disjoint from the
    /// others. A region that is its own image appears once.
    fn orbit(&self, region: &[usize], sym: Sym) -> Vec<(Mat3, Vec<usize>)> {
        let centers = self.centers();
        sym.images().into_iter().fold(vec![(Mat3::IDENTITY, region.to_vec())], |mut acc, t| {
            let img: Option<Vec<usize>> = region.iter().map(|&f| self.twin(&centers, f, t)).collect();
            acc.extend(img.filter(|img| img.iter().collect::<HashSet<_>>().len() == region.len() && img.iter().all(|f| acc.iter().all(|(_, r)| !r.contains(f)))).map(|img| (t, img)));
            acc
        })
    }

    /// A region together with all of its images, as one region.
    fn closure(&self, region: &[usize], sym: Sym) -> Vec<usize> {
        let centers = self.centers();
        let centers = &centers;
        let all: HashSet<usize> = region.iter().flat_map(|&f| std::iter::once(f).chain(sym.images().into_iter().filter_map(move |t| self.twin(&centers, f, t)))).collect();
        let mut v: Vec<usize> = all.into_iter().collect();
        v.sort_unstable();
        v
    }

    /// The best-scoring face (`None` scores are ineligible).
    fn best(&self, score: impl Fn(usize) -> Option<f32>) -> Option<usize> {
        (0..self.faces.len()).filter_map(|f| score(f).map(|s| (f, s))).max_by(|a, b| a.1.total_cmp(&b.1)).map(|(f, _)| f)
    }

    /// Up to `n` connected faces from `seed`, breadth first, through faces
    /// that pass `ok`.
    fn grow(&self, seed: usize, n: usize, ok: impl Fn(usize) -> bool) -> Vec<usize> {
        let adj = self.adjacency();
        let mut seen: HashSet<usize> = HashSet::from([seed]);
        let mut queue = VecDeque::from([seed]);
        let mut out = vec![];
        while let Some(f) = queue.pop_front().filter(|_| out.len() < n) {
            out.push(f);
            for &o in &adj[f] {
                if ok(o) && seen.insert(o) {
                    queue.push_back(o);
                }
            }
        }
        out
    }

    /// Extrude one face along `offset`, scaling it about its centre in its
    /// own tangent axes. The face becomes the cap; side quads are appended.
    /// `u` runs along the hull (or outward from the axis on end faces), so a
    /// face and its mirror or rotated image scale alike.
    fn extrude_face(&mut self, fi: usize, offset: Vec3, scale_u: f32, scale_v: f32, side_tag: FaceTag, cap_tag: FaceTag) -> usize {
        let old = self.faces[fi].verts.clone();
        let n = self.face_normal(fi);
        let c = self.face_center(fi);
        let e = if n.z.abs() < 0.9 { Vec3::Z } else { c.truncate().extend(0.0).normalize_or(Vec3::X) };
        let u = (e - n * e.dot(n)).normalize_or(n.any_orthonormal_vector());
        let v = n.cross(u).normalize_or_zero();
        let new_vs: Vec<u32> = old
            .iter()
            .map(|&vi| {
                let d = self.verts[vi as usize] - c;
                self.push_vert(c + offset + u * (d.dot(u) * scale_u) + v * (d.dot(v) * scale_v) + n * d.dot(n))
            })
            .collect();
        let k = old.len();
        for i in 0..k {
            let j = (i + 1) % k;
            self.push_face(vec![old[i], old[j], new_vs[j], new_vs[i]], side_tag);
        }
        self.faces[fi] = Face { verts: new_vs, tag: cap_tag, base: false, group: 0 };
        fi
    }

    /// Inset a face, moving it `depth` along its normal (negative recesses).
    fn inset_face(&mut self, fi: usize, scale_u: f32, scale_v: f32, depth: f32, ring_tag: FaceTag, center_tag: FaceTag) -> usize {
        let n = self.face_normal(fi);
        self.extrude_face(fi, n * depth, scale_u, scale_v, ring_tag, center_tag)
    }

    /// Extrude a connected region as one welded piece: its boundary edges
    /// become side quads and its faces move to `move_fn` of their vertices.
    fn extrude_region<F: Fn(Vec3) -> Vec3>(&mut self, region: &[usize], move_fn: F, side_tag: FaceTag, cap_tag: FaceTag) -> Vec<usize> {
        let dir_edges: HashSet<(u32, u32)> = region
            .iter()
            .flat_map(|&fi| {
                let vs = &self.faces[fi].verts;
                (0..vs.len()).map(move |i| (vs[i], vs[(i + 1) % vs.len()]))
            })
            .collect();
        let boundary: Vec<(u32, u32)> = dir_edges.iter().copied().filter(|&(a, b)| !dir_edges.contains(&(b, a))).collect();
        let mut remap: HashMap<u32, u32> = HashMap::new();
        for &fi in region {
            let vs = self.faces[fi].verts.clone();
            let mapped: Vec<u32> = vs.iter().map(|&vi| *remap.entry(vi).or_insert_with(|| self.push_vert(move_fn(self.verts[vi as usize])))).collect();
            self.faces[fi] = Face { verts: mapped, tag: cap_tag, base: false, group: 0 };
        }
        for (a, b) in boundary {
            if let (Some(&na), Some(&nb)) = (remap.get(&a), remap.get(&b)) {
                self.push_face(vec![a, b, nb, na], side_tag);
            }
        }
        region.to_vec()
    }

    /// Push a region out along a frame one segment at a time. Returns the
    /// final cap region.
    fn limb(&mut self, region: &[usize], fr: Frame, segs: &[Seg], side: FaceTag, cap: FaceTag) -> Vec<usize> {
        let a = (fr.a - fr.d * fr.a.dot(fr.d)).normalize_or_zero();
        let last = segs.len().saturating_sub(1);
        segs.iter().enumerate().fold(region.to_vec(), |reg, (i, &sg)| {
            let c = self.centroid(&reg);
            self.extrude_region(
                &reg,
                |p| {
                    let q = p - c;
                    let (qd, qa) = (q.dot(fr.d), q.dot(a));
                    let qt = q - fr.d * qd - a * qa;
                    c + fr.d * (qd + sg.out) + a * (qa * sg.chord + sg.sweep) + qt * sg.thick + fr.up * sg.lift
                },
                side,
                if i == last { cap } else { side },
            )
        })
    }

    /// Extrude a region out by `out` and reshape it into a box `2 half_a`
    /// long and `2 half_t` thick, shifted `shift` along the chord: a pod.
    fn bloat(&mut self, region: &[usize], fr: Frame, out: f32, half_a: f32, half_t: f32, shift: f32, tag: FaceTag) -> Vec<usize> {
        let c = self.centroid(region);
        let a = (fr.a - fr.d * fr.a.dot(fr.d)).normalize_or_zero();
        let t = fr.d.cross(a).normalize_or_zero();
        let vs: Vec<Vec3> = region.iter().flat_map(|&f| self.faces[f].verts.iter().map(|&v| self.verts[v as usize] - c)).collect();
        let amax = vs.iter().map(|q| q.dot(a).abs()).fold(1e-6f32, f32::max);
        let tmax = vs.iter().map(|q| q.dot(t).abs()).fold(1e-6f32, f32::max);
        self.extrude_region(
            region,
            |p| {
                let q = p - c;
                c + fr.d * (q.dot(fr.d) + out) + a * (q.dot(a) / amax * half_a + shift) + t * (q.dot(t) / tmax * half_t)
            },
            tag,
            tag,
        )
    }

    /// A recessed intake, vent or sensor bay, its floor `floor` the size of its mouth.
    fn carve_recess(&mut self, fi: usize, su: f32, sv: f32, depth: f32, floor: f32) {
        let c = self.inset_face(fi, su, sv, 0.0, FaceTag::Hull, FaceTag::Recess);
        self.inset_face(c, floor, floor, -depth, FaceTag::Recess, FaceTag::Recess);
    }

    /// One pass of creased Catmull-Clark subdivision: hull, wings and pods
    /// flow together while collars, canopies and pads keep crisp edges.
    fn subdivide_creased(&mut self) {
        let nv = self.verts.len();
        let face_pts: Vec<Vec3> = self.centers();
        let mut edge_faces: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
        for (fi, f) in self.faces.iter().enumerate() {
            for i in 0..f.verts.len() {
                let (a, b) = (f.verts[i], f.verts[(i + 1) % f.verts.len()]);
                edge_faces.entry((a.min(b), a.max(b))).or_default().push(fi);
            }
        }
        let is_crease = |fs: &[usize]| -> bool {
            fs.len() != 2 || self.faces[fs[0]].tag != self.faces[fs[1]].tag || self.faces[fs[0]].tag.sharp_boundary() || self.faces[fs[1]].tag.sharp_boundary()
        };
        let mut vert_faces: Vec<Vec<usize>> = vec![vec![]; nv];
        for (fi, f) in self.faces.iter().enumerate() {
            for &vi in &f.verts {
                vert_faces[vi as usize].push(fi);
            }
        }
        let mut vert_edges: Vec<Vec<(u32, bool)>> = vec![vec![]; nv];
        for (&(a, b), fs) in &edge_faces {
            let cr = is_crease(fs);
            vert_edges[a as usize].push((b, cr));
            vert_edges[b as usize].push((a, cr));
        }
        let mut new_verts: Vec<Vec3> = (0..nv)
            .map(|vi| {
                let p = self.verts[vi];
                let creases: Vec<u32> = vert_edges[vi].iter().filter(|&&(_, cr)| cr).map(|&(o, _)| o).collect();
                let n = vert_edges[vi].len() as f32;
                if creases.len() >= 3 || n < 3.0 {
                    p
                } else if creases.len() == 2 {
                    p * 0.75 + (self.verts[creases[0] as usize] + self.verts[creases[1] as usize]) * 0.125
                } else {
                    let f_avg = vert_faces[vi].iter().map(|&fi| face_pts[fi]).sum::<Vec3>() / vert_faces[vi].len().max(1) as f32;
                    let r_avg = vert_edges[vi].iter().map(|&(o, _)| (p + self.verts[o as usize]) * 0.5).sum::<Vec3>() / n;
                    (f_avg + r_avg * 2.0 + p * (n - 3.0)) / n
                }
            })
            .collect();
        let face_v_start = new_verts.len() as u32;
        new_verts.extend(face_pts.iter().copied());
        let mut edge_v: HashMap<(u32, u32), u32> = HashMap::new();
        for (&(a, b), fs) in &edge_faces {
            let (pa, pb) = (self.verts[a as usize], self.verts[b as usize]);
            new_verts.push(if is_crease(fs) { (pa + pb) * 0.5 } else { (pa + pb + face_pts[fs[0]] + face_pts[fs[1]]) * 0.25 });
            edge_v.insert((a, b), new_verts.len() as u32 - 1);
        }
        let edge_v = &edge_v;
        let new_faces: Vec<Face> = self
            .faces
            .iter()
            .enumerate()
            .flat_map(|(fi, f)| {
                let k = f.verts.len();
                (0..k).map(move |i| {
                    let (v, vn, vp) = (f.verts[i], f.verts[(i + 1) % k], f.verts[(i + k - 1) % k]);
                    let e_next = edge_v[&(v.min(vn), v.max(vn))];
                    let e_prev = edge_v[&(v.min(vp), v.max(vp))];
                    Face { verts: vec![v, e_next, face_v_start + fi as u32, e_prev], ..f.clone() }
                })
            })
            .collect();
        self.verts = new_verts;
        self.faces = new_faces;
    }

    /// Centre the mesh on its bounds and scale it to bounding radius `target_r`.
    fn normalize_to_radius(&mut self, target_r: f32) {
        let (lo, hi) = self.verts.iter().fold((Vec3::MAX, Vec3::MIN), |(a, b), &p| (a.min(p), b.max(p)));
        let mid = (lo + hi) * 0.5;
        let r = self.verts.iter().map(|p| (*p - mid).length()).fold(0.0f32, f32::max).max(1e-4);
        let k = target_r / r;
        for p in &mut self.verts {
            *p = (*p - mid) * k;
        }
    }

    /// Triangulate into a `Mesh` with crease-angle normals, concave-edge
    /// occlusion and per-triangle materials.
    fn finalize(&self, crease_deg: f32, pal: Palette, lamp: Mat, t: &AoTweaks) -> Mesh {
        let nf = self.faces.len();
        let nv = self.verts.len();
        let f_normals: Vec<Vec3> = (0..nf).map(|fi| self.face_normal(fi)).collect();
        let f_centers = self.centers();
        let cos_crease = crease_deg.to_radians().cos();
        let mut v_faces: Vec<Vec<usize>> = vec![vec![]; nv];
        let mut edge_faces: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
        for (fi, f) in self.faces.iter().enumerate() {
            for i in 0..f.verts.len() {
                let (a, b) = (f.verts[i], f.verts[(i + 1) % f.verts.len()]);
                v_faces[a as usize].push(fi);
                edge_faces.entry((a.min(b), a.max(b))).or_default().push(fi);
            }
        }
        // Concave dihedral occlusion per vertex.
        let (ao_sum, ao_n) = edge_faces.iter().filter(|(_, fs)| fs.len() == 2).fold((vec![0.0f32; nv], vec![0u32; nv]), |(mut s, mut n), (&(a, b), fs)| {
            let (n0, n1) = (f_normals[fs[0]], f_normals[fs[1]]);
            let concave = (f_centers[fs[1]] - f_centers[fs[0]]).normalize_or_zero().dot(n0) > 0.02;
            let occ = if concave { (1.0 - n0.dot(n1).clamp(-1.0, 1.0)) * t.crease } else { 0.0 };
            for v in [a, b] {
                s[v as usize] += occ;
                n[v as usize] += 1;
            }
            (s, n)
        });
        let vert_ao: Vec<f32> = (0..nv).map(|vi| (1.0 - ao_sum[vi] / ao_n[vi].max(1) as f32 * t.gain).max(t.crease_floor).min(1.0)).collect();
        let mut m = Mesh::default();
        for (fi, f) in self.faces.iter().enumerate().filter(|(fi, f)| f_normals[*fi].length_squared() >= 1e-6 && f.verts.len() >= 3) {
            let fn_dir = f_normals[fi];
            let base_idx = m.verts.len() as u32;
            let tag_ao = match f.tag {
                FaceTag::Recess | FaceTag::EngineSeat => t.recess,
                FaceTag::CanopyFrame => t.canopy_frame,
                _ => 1.0,
            };
            for &vi in &f.verts {
                let n_sum = v_faces[vi as usize]
                    .iter()
                    .filter(|&&o| (!f.tag.sharp_boundary() && !self.faces[o].tag.sharp_boundary() || self.faces[o].tag == f.tag) && f_normals[o].dot(fn_dir) >= cos_crease)
                    .map(|&o| f_normals[o])
                    .sum::<Vec3>();
                m.verts.push(self.verts[vi as usize]);
                m.normals.push(n_sum.normalize_or(fn_dir));
                m.ao.push((vert_ao[vi as usize] * tag_ao).max(t.floor).min(1.0));
            }
            for k in 1..f.verts.len() as u32 - 1 {
                m.tris.push([base_idx, base_idx + k, base_idx + k + 1]);
                m.tri_mat.push(f.tag.mat(pal, lamp));
                m.tri_win.push(f.tag == FaceTag::Hull);
            }
        }
        m
    }
}

// ---- design context -----------------------------------------------------------------

crate::tweaks! {
    /// Window style and tint, by gene (0..1) thresholds.
    pub struct WindowTweaks {
        /// Pirate and industrial hulls get portholes above this SQUARE gene, else slits.
        porthole_square: f32 = 0.58,
        /// Military hulls get panoramic windows above this ROUND gene, else slits.
        panoramic_round: f32 = 0.56,
        /// Mercantile and collective hulls get tall windows above this ROUND gene, else portholes.
        tall_round: f32 = 0.45,
        /// Military windows are cyan above this ROUND gene, else mixed.
        cyan_round: f32 = 0.52,
        /// Any hull is crewed (lit windows) above this DETAIL gene.
        crewed_detail: f32 = 0.45,
    }
}

struct HullCtx {
    /// The numbers the hull is built with (`tweaks.hullgen`).
    tweaks: Arc<crate::tweak::Tweaks>,
    gn: Genome,
    /// The faction's own genome: its design language, shared by its fleet.
    lang: Genome,
    /// Running-light material.
    lamp: Mat,
    ethos: Ethos,
    role: Role,
    tier: u8,
    /// Nominal length the hull is sculpted at (rescaled to fit at the end).
    scale: f32,
    crewed: bool,
    /// Weapon and utility sockets wanted (high and mid slots).
    high: u32,
    mid: u32,
}

impl HullCtx {
    fn x(&self, i: usize) -> f32 {
        self.gn.get(i)
    }

    fn small(&self) -> bool {
        matches!(self.role, Role::Fighter | Role::Courier)
    }

    fn big(&self) -> bool {
        matches!(self.role, Role::Capital | Role::Hauler | Role::Miner)
    }

    fn win_style(&self) -> WindowStyle {
        let t = &self.tweaks.hullgen.windows;
        match self.ethos {
            Ethos::Pirate | Ethos::Industrial => {
                if self.x(SQUARE) > t.porthole_square { WindowStyle::Porthole } else { WindowStyle::Slit }
            }
            Ethos::Military => {
                if self.x(ROUND) > t.panoramic_round { WindowStyle::Panoramic } else { WindowStyle::Slit }
            }
            Ethos::Mercantile | Ethos::Collective => {
                if self.x(ROUND) > t.tall_round { WindowStyle::Tall } else { WindowStyle::Porthole }
            }
        }
    }

    fn win_tint(&self) -> WindowTint {
        match self.ethos {
            Ethos::Collective => WindowTint::Cyan,
            Ethos::Military => {
                if self.x(ROUND) > self.tweaks.hullgen.windows.cyan_round { WindowTint::Cyan } else { WindowTint::Mixed }
            }
            Ethos::Pirate | Ethos::Industrial => WindowTint::Amber,
            Ethos::Mercantile => WindowTint::WarmWhite,
        }
    }
}

// ---- the base loft ------------------------------------------------------------------

crate::tweaks! {
    /// The loft's longitudinal profile: how its section swells from nose to tail, and the bumps on it.
    pub struct ProfileTweaks {
        /// Where the widest section sits at BULGE gene 0, as a fraction of the length from the nose.
        peak_fore: f32 = 0.3,
        /// Where the widest section sits at BULGE gene 1, as a fraction of the length from the nose.
        peak_aft: f32 = 0.7,
        /// Nose-tip width (fraction of the widest) at NOSE gene 1.
        nose_tip_sharp: f32 = 0.08,
        /// Nose-tip width (fraction of the widest) at NOSE gene 0.
        nose_tip_blunt: f32 = 0.34,
        /// Exponent of the swell from nose to peak at NOSE gene 0 (below 1 fills out early).
        nose_curve_blunt: f32 = 0.55,
        /// Exponent of the swell from nose to peak at NOSE gene 1.
        nose_curve_sharp: f32 = 1.45,
        /// Tail width (fraction of the widest) at TAIL gene 0.
        tail_narrow: f32 = 0.35,
        /// Tail width (fraction of the widest) at TAIL gene 1.
        tail_full: f32 = 0.95,
        /// Narrowest any section gets (fraction of the widest).
        min_width: f32 = 0.07,
        /// Most bumps on the half-width profile.
        width_bumps: i32 = 2,
        /// Largest half-width bump (fraction of the section).
        width_bump: f32 = 0.3,
        /// Most bumps on the top profile (mirror hulls).
        top_bumps: i32 = 2,
        /// Largest top bump (fraction of the section).
        top_bump: f32 = 0.4,
        /// Most bumps on the keel profile (mirror hulls).
        keel_bumps: i32 = 1,
        /// Largest keel bump (fraction of the section).
        keel_bump: f32 = 0.35,
        /// Bumps sit no nearer the nose than this (fraction of length).
        bump_from: f32 = 0.15,
        /// Bumps sit no nearer the tail than this (fraction of length from the nose).
        bump_to: f32 = 0.85,
        /// Narrowest bump (fraction of length).
        bump_width_min: f32 = 0.06,
        /// Widest bump (fraction of length).
        bump_width_max: f32 = 0.2,
    }
}

/// Smooth bumps on a longitudinal profile: `(centre, width, amplitude)`.
fn bumps(g: &mut Gen, max: i32, amp: f32, pt: &ProfileTweaks) -> Vec<(f32, f32, f32)> {
    (0..g.int(0, max)).map(|_| (g.range(pt.bump_from, pt.bump_to), g.range(pt.bump_width_min, pt.bump_width_max), g.range(-amp, amp))).collect()
}

fn bump_at(bs: &[(f32, f32, f32)], t: f32) -> f32 {
    1.0 + bs.iter().map(|&(c, w, a)| a * (-((t - c) / w).powi(2)).exp()).sum::<f32>()
}

/// Longitudinal envelope: how the section swells from nose to tail.
fn envelope(t: f32, nose: f32, bulge: f32, tail: f32, pt: &ProfileTweaks) -> f32 {
    let peak = lerp(pt.peak_fore, pt.peak_aft, bulge);
    let w = if t < peak {
        let u = (t / peak).clamp(0.0, 1.0);
        lerp(lerp(pt.nose_tip_sharp, pt.nose_tip_blunt, 1.0 - nose), 1.0, u.powf(lerp(pt.nose_curve_blunt, pt.nose_curve_sharp, nose)))
    } else {
        let u = ((t - peak) / (1.0 - peak)).clamp(0.0, 1.0);
        lerp(1.0, lerp(pt.tail_narrow, pt.tail_full, tail), u * u * (3.0 - 2.0 * u))
    };
    w.max(pt.min_width)
}

crate::tweaks! {
    /// The loft: the body's cross-sections and proportions.
    pub struct LoftTweaks {
        /// Radial hulls of up to this many folds may get dense sections.
        dense_max_fold: usize = 4,
        /// FACETS gene (0..1) above which those radial hulls get dense sections.
        dense_facets: f32 = 0.5,
        /// Section sides per fold for dense radial hulls.
        dense_sides: usize = 4,
        /// Section sides per fold for other radial hulls.
        sides: usize = 2,
        /// Fewest sections along the hull.
        stations: usize = 6,
        /// Extra sections at ELONG gene 1.
        stations_elong: f32 = 4.0,
        /// Extra sections at DETAIL gene 1.
        stations_detail: f32 = 2.0,
        /// Hauler girth (multiplies the half-width).
        girth_hauler: f32 = 1.35,
        /// Miner girth (multiplies the half-width).
        girth_miner: f32 = 1.25,
        /// Capital ship girth (multiplies the half-width).
        girth_capital: f32 = 1.12,
        /// Half-width at ELONG gene 1, fraction of length.
        half_width_slim: f32 = 0.08,
        /// Half-width at ELONG gene 0, fraction of length.
        half_width_stout: f32 = 0.2,
        /// Top half-height over half-width at FLAT gene 0 (mirror hulls).
        height_flat: f32 = 0.35,
        /// Top half-height over half-width at FLAT gene 1 (mirror hulls).
        height_tall: f32 = 1.05,
        /// Keel depth over top half-height at DEPTH gene 0 (mirror hulls).
        keel_shallow: f32 = 0.5,
        /// Keel depth over top half-height at DEPTH gene 1 (mirror hulls).
        keel_deep: f32 = 1.0,
        /// Section superellipse exponent at SQUARE gene 0 (2 = ellipse).
        round_exp: f32 = 1.7,
        /// Section superellipse exponent at SQUARE gene 1 (higher = boxier).
        square_exp: f32 = 5.5,
        /// Width of the section's top at SQUARE gene 0 (fraction of the middle).
        crown_narrow: f32 = 0.45,
        /// Width of the section's top at SQUARE gene 1.
        crown_full: f32 = 1.0,
        /// Width of the section's bottom at SQUARE gene 0 (fraction of the middle).
        keel_narrow: f32 = 0.4,
        /// Width of the section's bottom at SQUARE gene 1.
        keel_full: f32 = 1.0,
        /// Further narrowing of the bottom at DEPTH gene 0.
        keel_depth_narrow: f32 = 0.7,
        /// Further narrowing of the bottom at DEPTH gene 1.
        keel_depth_full: f32 = 1.0,
        /// Midships rise of the hull line at RING gene 0, fraction of length (negative sags).
        sheer_down: f32 = -0.05,
        /// Midships rise of the hull line at RING gene 1, fraction of length.
        sheer_up: f32 = 0.06,
        /// Smallest prow cap (fraction of the first section).
        prow_cap_min: f32 = 0.35,
        /// Largest prow cap (fraction of the first section).
        prow_cap_max: f32 = 0.6,
        /// Furthest the prow cap stands forward, fraction of length.
        prow_push: f32 = 0.03,
        /// Smallest stern cap (fraction of the last section).
        stern_cap_min: f32 = 0.45,
        /// Largest stern cap (fraction of the last section).
        stern_cap_max: f32 = 0.7,
        /// Furthest the stern cap stands in or out, fraction of length.
        stern_push: f32 = 0.01,
    }
}

/// Superellipse coordinate: `sign(c) |c|^(2/e)`.
fn sup(c: f32, e: f32) -> f32 {
    c.signum() * c.abs().powf(2.0 / e)
}

/// Loft the body from nose (-Z) to tail (+Z). Each end closes with a ring of
/// quads round a centre face, so prongs and engine clusters can root there.
fn base(c: &HullCtx, g: &mut Gen, sym: Sym) -> Sculpt {
    let l = c.scale;
    let (lt, pt) = (&c.tweaks.hullgen.loft, &c.tweaks.hullgen.profile);
    let k = if sym.mirror {
        [6usize, 8, 8, 10, 12, 12, 16][(c.x(FACETS) * 6.99) as usize]
    } else {
        sym.m * if sym.m <= lt.dense_max_fold && c.x(FACETS) > lt.dense_facets { lt.dense_sides } else { lt.sides }
    };
    let stations = lt.stations + (c.x(ELONG) * lt.stations_elong + c.x(DETAIL) * lt.stations_detail) as usize;
    let girth = match c.role {
        Role::Hauler => lt.girth_hauler,
        Role::Miner => lt.girth_miner,
        Role::Capital => lt.girth_capital,
        _ => 1.0,
    };
    let hw0 = l * lerp(lt.half_width_slim, lt.half_width_stout, 1.0 - c.x(ELONG)) * girth;
    let ht0 = if sym.mirror { hw0 * lerp(lt.height_flat, lt.height_tall, c.x(FLAT)) } else { hw0 };
    let hb0 = if sym.mirror { ht0 * lerp(lt.keel_shallow, lt.keel_deep, c.x(DEPTH)) } else { hw0 };
    // A superellipse is only four-fold symmetric; other radial hulls stay round.
    let e = if sym.mirror || sym.m % 4 == 0 { lerp(lt.round_exp, lt.square_exp, c.x(SQUARE)) } else { 2.0 };
    let crown = lerp(lt.crown_narrow, lt.crown_full, c.x(SQUARE));
    let keel = lerp(lt.keel_narrow, lt.keel_full, c.x(SQUARE)) * lerp(lt.keel_depth_narrow, lt.keel_depth_full, c.x(DEPTH));
    let sheer = if sym.mirror { l * lerp(lt.sheer_down, lt.sheer_up, c.x(RING)) } else { 0.0 };
    let (bw, bt, bb) = (bumps(g, pt.width_bumps, pt.width_bump, pt), bumps(g, pt.top_bumps, pt.top_bump, pt), bumps(g, pt.keel_bumps, pt.keel_bump, pt));
    let ring = |t: f32| -> Vec<Vec3> {
        let z = lerp(-0.5, 0.5, t) * l;
        let env = envelope(t, c.x(NOSE), c.x(BULGE), c.x(TAIL), pt);
        let hw = hw0 * env * bump_at(&bw, t);
        let (ht, hb) = if sym.mirror { (ht0 * env * bump_at(&bt, t), hb0 * env * bump_at(&bb, t)) } else { (hw, hw) };
        let yo = sheer * (t * PI).sin();
        (0..k)
            .map(|i| {
                let th = (i as f32 + 0.5) * TAU / k as f32;
                let (s, co) = th.sin_cos();
                let narrow = if !sym.mirror { 1.0 } else if co > 0.0 { lerp(1.0, crown, co) } else { lerp(1.0, keel, -co) };
                vec3(hw * sup(s, e) * narrow, yo + if co > 0.0 { ht } else { hb } * sup(co, e), z)
            })
            .collect()
    };
    let rings: Vec<Vec<Vec3>> = (0..stations).map(|i| ring(i as f32 / (stations - 1) as f32)).collect();
    let shrink = |r: &[Vec3], s: f32, dz: f32| -> Vec<Vec3> {
        let c0 = r.iter().sum::<Vec3>() / r.len() as f32;
        r.iter().map(|&p| c0 + (p - c0) * vec3(s, s, 1.0) + vec3(0.0, 0.0, dz)).collect()
    };
    let prow_in = shrink(&rings[0], g.range(lt.prow_cap_min, lt.prow_cap_max), -l * g.range(0.0, lt.prow_push));
    let stern_in = shrink(&rings[stations - 1], g.range(lt.stern_cap_min, lt.stern_cap_max), l * g.range(-lt.stern_push, lt.stern_push));
    let all: Vec<Vec<Vec3>> = std::iter::once(prow_in).chain(rings).chain(std::iter::once(stern_in)).collect();
    let mut s = Sculpt::default();
    let ids: Vec<Vec<u32>> = all.iter().map(|r| r.iter().map(|&p| s.push_vert(p)).collect()).collect();
    for r in 0..ids.len() - 1 {
        for i in 0..k {
            let j = (i + 1) % k;
            s.push_face(vec![ids[r][i], ids[r + 1][i], ids[r + 1][j], ids[r][j]], FaceTag::Hull);
        }
    }
    s.push_face(ids[0].clone(), FaceTag::Hull);
    s.push_face(ids[ids.len() - 1].iter().copied().rev().collect(), FaceTag::Hull);
    for f in &mut s.faces {
        f.base = true;
    }
    s
}

// ---- sculpting operations -----------------------------------------------------------

// DECISION hull-grammar [deliberate]: A hull is one manifold: a genome-driven loft reshaped by generic ops (wing, fin, pod, terrace, sponson, ridge, prong, nose, vents). Each op finds its own faces by querying the surface (facing, position, untouched loft) and repeats across the hull's mirror or radial symmetry; nothing names a face index.
//   why: the player disliked intersecting component parts, then found the six hand-built archetypes too simple and too hardcoded.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Op {
    /// A swept, tapering wing or arm out of the flank.
    Wing,
    /// A dorsal or ventral fin on the centreline.
    Fin,
    /// A pod (nacelle, pontoon) on a pylon.
    Pod,
    /// Stepped superstructure on the back.
    Terrace,
    /// A low bulge on the flank.
    Sponson,
    /// A raised spine along the centreline.
    Ridge,
    /// Forward prongs out of the nose ring.
    Prong,
    /// A spike or ram on the nose.
    Nose,
    /// A row of recessed vents.
    Vents,
}

/// Where along the hull an op goes, and how big it is relative to its
/// full size (1 for the hull's leading feature, smaller for accents).
#[derive(Clone, Copy, Debug)]
struct Place {
    zc: f32,
    size: f32,
}

crate::tweaks! {
    /// How much a faction's design language favours each op: weights on its genes (0..1) and role bonuses. The lead mass is the op scoring highest.
    pub struct AffinityTweaks {
        /// Wings: weight on the SPLAY gene.
        wing_splay: f32 = 1.0,
        /// Wings: bonus for fighters, couriers and gunships.
        wing_role: f32 = 0.25,
        /// Pods: weight on the BRANCH gene.
        pod_branch: f32 = 1.0,
        /// Pods: bonus for haulers and miners.
        pod_role: f32 = 0.2,
        /// Terraces: weight on the SQUARE gene.
        terrace_square: f32 = 0.5,
        /// Terraces: weight on the DEPTH gene.
        terrace_depth: f32 = 0.5,
        /// Terraces: bonus for capital ships and haulers.
        terrace_role: f32 = 0.25,
        /// Prongs: weight on the SPREAD gene.
        prong_spread: f32 = 0.9,
        /// Fins: weight on the DEPTH gene.
        fin_depth: f32 = 0.6,
        /// Fins: weight on the FLAT gene.
        fin_flat: f32 = 0.3,
        /// Sponsons: weight on the DECAY gene.
        sponson_decay: f32 = 0.6,
        /// Sponsons: base affinity.
        sponson_base: f32 = 0.1,
        /// Ridges: weight on the RING gene.
        ridge_ring: f32 = 0.6,
        /// Vents: weight on the DETAIL gene.
        vents_detail: f32 = 0.7,
        /// Nose spikes: weight on bluntness (1 - NOSE gene).
        nose_blunt: f32 = 0.5,
    }
}

impl Op {
    /// Big masses that can carry a hull's silhouette.
    const SECONDARY: [Op; 5] = [Op::Wing, Op::Pod, Op::Terrace, Op::Prong, Op::Fin];
    /// Small features that dress it.
    const ACCENT: [Op; 6] = [Op::Sponson, Op::Ridge, Op::Vents, Op::Nose, Op::Fin, Op::Wing];

    /// How much a faction's design language favours this op, read off the
    /// faction's own genome (so all its ships share a family look), bent a
    /// little by role. 0 = never.
    fn affinity(self, c: &HullCtx, sym: Sym) -> f32 {
        let x = |i| c.lang.get(i);
        let role = |roles: &[Role], k: f32| if roles.contains(&c.role) { k } else { 0.0 };
        let t = &c.tweaks.hullgen.affinity;
        match self {
            Op::Wing => x(SPLAY) * t.wing_splay + role(&[Role::Fighter, Role::Courier, Role::Gunship], t.wing_role),
            Op::Pod => x(BRANCH) * t.pod_branch + role(&[Role::Hauler, Role::Miner], t.pod_role),
            Op::Terrace if sym.mirror => x(SQUARE) * t.terrace_square + x(DEPTH) * t.terrace_depth + role(&[Role::Capital, Role::Hauler], t.terrace_role),
            Op::Prong => x(SPREAD) * t.prong_spread,
            Op::Fin if sym.mirror => x(DEPTH) * t.fin_depth + x(FLAT) * t.fin_flat,
            Op::Sponson => x(DECAY) * t.sponson_decay + t.sponson_base,
            Op::Ridge if sym.mirror => x(RING) * t.ridge_ring,
            Op::Vents => x(DETAIL) * t.vents_detail,
            Op::Nose => (1.0 - x(NOSE)) * t.nose_blunt,
            Op::Fin | Op::Terrace | Op::Ridge => 0.0,
        }
    }

    fn apply(self, s: &mut Sculpt, c: &HullCtx, g: &mut Gen, sym: Sym, p: Place) {
        match self {
            Op::Wing => wing(s, c, g, sym, p),
            Op::Fin => fin(s, c, g, sym, p),
            Op::Pod => pod(s, c, g, sym, p),
            Op::Terrace => terrace(s, c, g, sym, p),
            Op::Sponson => sponson(s, c, g, sym, p),
            Op::Ridge => ridge(s, c, g, sym, p),
            Op::Prong => prong(s, c, g, sym, p),
            Op::Nose => nose(s, c, g, sym, p),
            Op::Vents => vents(s, c, g, sym, p),
        }
    }
}

// DECISION hull-composition [deliberate]: A hull is composed, not scattered: the loft is the main mass; the op its faction favours most is the one leading secondary mass, full size, at a station along the hull set by the faction's sweep gene; a strong runner-up may add a smaller second mass ahead of it on bigger ships; then a few small accents fall on an even rhythm of stations clear of the lead.
//   why: the player found ships looked bad next to EVE's; scattered features read as noise, a clear main/secondary/accent hierarchy reads as designed, and drawing the choices from the faction genome keeps a faction's fleet a family.
crate::tweaks! {
    /// How a hull's features are composed: the lead mass, a second mass, and accents. Positions are fractions of hull length from the middle (negative is forward).
    pub struct CompositionTweaks {
        /// Lead mass position at the faction's SWEEP gene 0.
        anchor_fore: f32 = -0.08,
        /// Lead mass position at the faction's SWEEP gene 1.
        anchor_aft: f32 = 0.22,
        /// Random shift of the lead mass, either way.
        anchor_jitter: f32 = 0.03,
        /// Smallest lead mass (1 = full size).
        lead_min: f32 = 0.9,
        /// Largest lead mass (1 = full size).
        lead_max: f32 = 1.1,
        /// The runner-up op adds a second mass when its affinity is above this (tiered or big ships only).
        second_affinity: f32 = 0.55,
        /// Nearest the second mass sits ahead of the lead.
        second_ahead_min: f32 = 0.22,
        /// Furthest the second mass sits ahead of the lead.
        second_ahead_max: f32 = 0.32,
        /// Smallest second mass (1 = full size).
        second_min: f32 = 0.45,
        /// Largest second mass (1 = full size).
        second_max: f32 = 0.6,
        /// Accents on every hull.
        accents: usize = 1,
        /// Extra accents at the faction's DETAIL gene 1 (plus one per tier).
        accents_detail: f32 = 2.5,
        /// Number of accent stations along the hull.
        rhythm_stations: usize = 5,
        /// The foremost accent station.
        rhythm_start: f32 = -0.32,
        /// Spacing of accent stations.
        rhythm_step: f32 = 0.16,
        /// Accent stations keep at least this far from the lead mass.
        rhythm_clear: f32 = 0.1,
        /// Smallest accent (1 = full size).
        accent_min: f32 = 0.3,
        /// Largest accent (1 = full size).
        accent_max: f32 = 0.45,
    }
}

fn compose(c: &HullCtx, g: &mut Gen, sym: Sym) -> Vec<(Op, Place)> {
    let l = c.scale;
    let t = &c.tweaks.hullgen.composition;
    let mut ranked: Vec<(Op, f32)> = Op::SECONDARY.iter().map(|&op| (op, op.affinity(c, sym))).filter(|w| w.1 > 0.0).collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    let anchor = l * lerp(t.anchor_fore, t.anchor_aft, c.lang.get(SWEEP)) + l * g.range(-t.anchor_jitter, t.anchor_jitter);
    let lead = ranked.first().map(|&(op, _)| (op, Place { zc: anchor, size: g.range(t.lead_min, t.lead_max) }));
    let second = ranked
        .get(1)
        .filter(|w| w.1 > t.second_affinity && (c.tier > 0 || c.big()))
        .map(|&(op, _)| (op, Place { zc: anchor - l * g.range(t.second_ahead_min, t.second_ahead_max), size: g.range(t.second_min, t.second_max) }));
    let taken: Vec<Op> = lead.iter().chain(second.iter()).map(|&(op, _)| op).collect();
    let accents: Vec<(Op, f32)> = Op::ACCENT.iter().filter(|op| !taken.contains(op)).map(|&op| (op, op.affinity(c, sym))).filter(|w| w.1 > 0.0).collect();
    let n = t.accents + (c.lang.get(DETAIL) * t.accents_detail) as usize + c.tier as usize;
    // Accent stations: an even rhythm along the hull, clear of the lead mass.
    let rhythm: Vec<f32> = (0..t.rhythm_stations).map(|i| l * (t.rhythm_start + t.rhythm_step * i as f32)).filter(|z| (z - anchor).abs() > l * t.rhythm_clear).collect();
    let picks: Vec<(Op, Place)> = (0..n)
        .filter_map(|_| {
            let total: f32 = accents.iter().map(|w| w.1).sum();
            let mut x = g.f32() * total;
            // Tweaks can leave no stations clear of the lead: then no accent.
            let zc = rhythm.get(g.int(0, rhythm.len() as i32 - 1) as usize).copied();
            let size = g.range(t.accent_min, t.accent_max);
            accents
                .iter()
                .find(|w| {
                    x -= w.1;
                    x <= 0.0
                })
                .zip(zc)
                .map(|(&(op, _), zc)| (op, Place { zc, size }))
        })
        .collect();
    lead.into_iter().chain(second).chain(picks).collect()
}

/// A plain loft face that hasn't been built on.
fn fresh(s: &Sculpt, f: usize) -> bool {
    s.faces[f].base && s.faces[f].tag == FaceTag::Hull
}

crate::tweaks! {
    /// Where ops root: which faces count as flank or centreline, and how strongly the wanted station pulls.
    pub struct PlacementTweaks {
        /// Flank roots face at least this much outward (cosine).
        lateral_facing: f32 = 0.55,
        /// Flank roots face at most this much fore or aft (|normal z|).
        lateral_max_z: f32 = 0.6,
        /// How strongly a flank root keeps to its station (score per hull length of distance).
        lateral_pull: f32 = 2.5,
        /// Random preference among flank roots (score).
        lateral_jitter: f32 = 0.15,
        /// Faces join a flank root's strip when facing within this of the root (cosine).
        strip_facing: f32 = 0.8,
        /// A flank strip spreads at most this far along the hull, fraction of length.
        strip_reach: f32 = 0.3,
        /// Centreline roots face at least this much along the wanted direction (cosine).
        axial_facing: f32 = 0.6,
        /// How strongly a centreline root keeps to its station (score per hull length of distance).
        axial_pull: f32 = 3.0,
    }
}

/// The flank face nearest `zc` facing out sideways, with its outward direction.
fn lateral_seed(s: &Sculpt, sym: Sym, zc: f32, l: f32, jitter: u64, t: &PlacementTweaks) -> Option<(usize, Vec3)> {
    s.best(|f| {
        let (p, n) = (s.face_center(f), s.face_normal(f));
        let d = sym.outward(p, n);
        (fresh(s, f) && n.dot(d) > t.lateral_facing && n.z.abs() < t.lateral_max_z && !s.on_axis(sym, f) && (!sym.mirror || p.x > 0.0))
            .then(|| n.dot(d) - (p.z - zc).abs() / l * t.lateral_pull + hash01(jitter, f as i64, 0, 0) * t.lateral_jitter)
    })
    .map(|f| (f, sym.outward(s.face_center(f), s.face_normal(f))))
}

/// A strip of flank faces round `seed`, all on its side of the symmetry.
fn lateral_region(s: &Sculpt, sym: Sym, seed: usize, n: usize, l: f32, t: &PlacementTweaks) -> Vec<usize> {
    let (sp, sn) = (s.face_center(seed), s.face_normal(seed));
    s.grow(seed, n, |f| fresh(s, f) && s.face_normal(f).dot(sn) > t.strip_facing && sym.same_side(sp, s.face_center(f), l * 0.01) && (s.face_center(f).z - sp.z).abs() < l * t.strip_reach)
}

/// The centreline face nearest `zc` facing along `dir`.
fn axial_seed(s: &Sculpt, sym: Sym, dir: Vec3, zc: f32, l: f32, t: &PlacementTweaks) -> Option<usize> {
    s.best(|f| {
        let (p, n) = (s.face_center(f), s.face_normal(f));
        (fresh(s, f) && s.on_axis(sym, f) && n.dot(dir) > t.axial_facing).then(|| n.dot(dir) - (p.z - zc).abs() / l * t.axial_pull)
    })
}

crate::tweaks! {
    /// Shared by several ops.
    pub struct OpsTweaks {
        /// Features at least this size (1 = full) are big: broad roots, more segments, winglets, more tiers.
        big_size: f32 = 0.7,
        /// Smallest weight of one segment when a limb's length is split into segments (relative to share_max).
        share_min: f32 = 0.5,
        /// Largest weight of one segment.
        share_max: f32 = 1.0,
        /// A recess's floor, as a fraction of its mouth (intakes, vents, nose bays).
        recess_floor: f32 = 0.86,
    }
}

/// Split `total` into between `lo` and `hi` random shares.
fn shares(g: &mut Gen, lo: i32, hi: i32, total: f32, t: &OpsTweaks) -> Vec<f32> {
    let n = g.int(lo, hi);
    let w: Vec<f32> = (0..n).map(|_| g.range(t.share_min, t.share_max)).collect();
    let sum: f32 = w.iter().sum();
    w.iter().map(|x| x / sum * total).collect()
}

/// Big features grow from broad roots; accents from a single face.
fn root_faces(g: &mut Gen, p: Place, big: (i32, i32), t: &OpsTweaks) -> usize {
    if p.size > t.big_size { g.int(big.0, big.1) as usize } else { 1 }
}

crate::tweaks! {
    /// Wings and arms out of the flank. Lengths are fractions of hull length at full feature size.
    pub struct WingTweaks {
        /// Fewest root faces of a big wing.
        root_min: i32 = 2,
        /// Most root faces of a big wing.
        root_max: i32 = 3,
        /// Span at SPLAY gene 0.
        span_min: f32 = 0.15,
        /// Span at SPLAY gene 1.
        span_max: f32 = 0.38,
        /// Sweep back at SWEEP gene 0 (negative sweeps forward).
        sweep_min: f32 = -0.05,
        /// Sweep back at SWEEP gene 1.
        sweep_max: f32 = 0.3,
        /// Rise at RING gene 0 (negative droops; mirror hulls).
        lift_min: f32 = -0.08,
        /// Rise at RING gene 1.
        lift_max: f32 = 0.1,
        /// Most segments of a big wing (accent wings have one).
        segments: i32 = 3,
        /// Root segment chord taper, least (fraction kept).
        root_chord_min: f32 = 0.65,
        /// Root segment chord taper, most kept.
        root_chord_max: f32 = 0.9,
        /// Outer segment chord taper, least kept.
        outer_chord_min: f32 = 0.5,
        /// Outer segment chord taper, most kept.
        outer_chord_max: f32 = 0.8,
        /// Root segment thinning, least kept (the wing flattens from the hull's thickness).
        root_thick_min: f32 = 0.22,
        /// Root segment thinning, most kept.
        root_thick_max: f32 = 0.4,
        /// Outer segment thinning, least kept.
        outer_thick_min: f32 = 0.65,
        /// Outer segment thinning, most kept.
        outer_thick_max: f32 = 0.85,
        /// Chance of winglets on a big mirror wing, per unit of the faction's DEPTH gene.
        winglet_depth: f32 = 0.6,
        /// Chance a winglet points up rather than down.
        winglet_up: f32 = 0.7,
        /// Shortest winglet.
        winglet_min: f32 = 0.04,
        /// Tallest winglet.
        winglet_max: f32 = 0.09,
        /// Winglet sweep back, per unit of its height.
        winglet_sweep: f32 = 0.6,
        /// Winglet chord taper (fraction kept).
        winglet_chord: f32 = 0.6,
        /// Winglet thinning (fraction kept).
        winglet_thick: f32 = 0.8,
    }
}

fn wing(s: &mut Sculpt, c: &HullCtx, g: &mut Gen, sym: Sym, p: Place) {
    let l = c.scale;
    let (t, ops, pl) = (&c.tweaks.hullgen.wing, &c.tweaks.hullgen.ops, &c.tweaks.hullgen.placement);
    let jitter = g.u64();
    if let Some((seed, d)) = lateral_seed(s, sym, p.zc, l, jitter, pl) {
        let n = root_faces(g, p, (t.root_min, t.root_max), ops);
        let region = lateral_region(s, sym, seed, n, l, pl);
        let span = l * lerp(t.span_min, t.span_max, c.x(SPLAY)) * p.size;
        let sweep = l * lerp(t.sweep_min, t.sweep_max, c.x(SWEEP)) * p.size;
        let lift = if sym.mirror { l * lerp(t.lift_min, t.lift_max, c.x(RING)) * p.size } else { 0.0 };
        let segs: Vec<Seg> = shares(g, 1, if p.size > ops.big_size { t.segments } else { 1 }, 1.0, ops)
            .into_iter()
            .enumerate()
            .map(|(i, f)| Seg {
                out: span * f,
                sweep: sweep * f,
                lift: lift * f,
                chord: if i == 0 { g.range(t.root_chord_min, t.root_chord_max) } else { g.range(t.outer_chord_min, t.outer_chord_max) },
                thick: if i == 0 { g.range(t.root_thick_min, t.root_thick_max) } else { g.range(t.outer_thick_min, t.outer_thick_max) },
            })
            .collect();
        let winglet = sym.mirror && p.size > ops.big_size && g.chance(c.lang.get(DEPTH) * t.winglet_depth);
        let up = if g.chance(t.winglet_up) { Vec3::Y } else { Vec3::NEG_Y };
        let tip_h = l * g.range(t.winglet_min, t.winglet_max) * p.size;
        let fr = Frame { d, a: Vec3::Z, up: Vec3::Y };
        for (m, reg) in s.orbit(&region, sym) {
            let tip = s.limb(&reg, fr.map(m), &segs, FaceTag::Wing, if winglet { FaceTag::Wing } else { FaceTag::Trim });
            if winglet {
                s.limb(&tip, Frame { d: up, a: Vec3::Z, up: Vec3::ZERO }, &[Seg { out: tip_h, sweep: tip_h * t.winglet_sweep, lift: 0.0, chord: t.winglet_chord, thick: t.winglet_thick }], FaceTag::Wing, FaceTag::Trim);
            }
        }
    }
}

crate::tweaks! {
    /// Dorsal and ventral fins on the centreline. Lengths are fractions of hull length at full feature size.
    pub struct FinTweaks {
        /// Chance a fin is dorsal rather than ventral.
        dorsal: f32 = 0.7,
        /// Fewest root faces of a big fin.
        root_min: i32 = 2,
        /// Most root faces of a big fin.
        root_max: i32 = 3,
        /// Root faces must face at least this much along the fin (cosine).
        root_facing: f32 = 0.5,
        /// Height at DEPTH gene 0.
        height_min: f32 = 0.07,
        /// Height at DEPTH gene 1.
        height_max: f32 = 0.17,
        /// Sweep back at SWEEP gene 1 (none at 0).
        sweep: f32 = 0.2,
        /// Most segments.
        segments: i32 = 2,
        /// Chord taper per segment, least kept.
        chord_min: f32 = 0.5,
        /// Chord taper per segment, most kept.
        chord_max: f32 = 0.85,
        /// Root segment thinning, least kept.
        root_thick_min: f32 = 0.25,
        /// Root segment thinning, most kept.
        root_thick_max: f32 = 0.4,
        /// Outer segment thinning (fraction kept).
        outer_thick: f32 = 0.7,
    }
}

fn fin(s: &mut Sculpt, c: &HullCtx, g: &mut Gen, sym: Sym, p: Place) {
    let l = c.scale;
    let (t, ops) = (&c.tweaks.hullgen.fin, &c.tweaks.hullgen.ops);
    let dir = if g.chance(t.dorsal) { Vec3::Y } else { Vec3::NEG_Y };
    if let Some(seed) = axial_seed(s, sym, dir, p.zc, l, &c.tweaks.hullgen.placement) {
        let n = root_faces(g, p, (t.root_min, t.root_max), ops);
        let region = s.grow(seed, n, |f| fresh(s, f) && s.on_axis(sym, f) && s.face_normal(f).dot(dir) > t.root_facing);
        let h = l * lerp(t.height_min, t.height_max, c.x(DEPTH)) * p.size;
        let sweep = l * lerp(0.0, t.sweep, c.x(SWEEP)) * p.size;
        let segs: Vec<Seg> = shares(g, 1, t.segments, 1.0, ops)
            .into_iter()
            .enumerate()
            .map(|(i, f)| Seg { out: h * f, sweep: sweep * f, lift: 0.0, chord: g.range(t.chord_min, t.chord_max), thick: if i == 0 { g.range(t.root_thick_min, t.root_thick_max) } else { t.outer_thick } })
            .collect();
        s.limb(&region, Frame { d: dir, a: Vec3::Z, up: Vec3::ZERO }, &segs, FaceTag::Wing, FaceTag::Trim);
    }
}

crate::tweaks! {
    /// Pods (nacelles, pontoons) on pylons. Lengths are fractions of hull length at full feature size.
    pub struct PodTweaks {
        /// Pod radius at BULGE gene 0.
        radius_min: f32 = 0.04,
        /// Pod radius at BULGE gene 1.
        radius_max: f32 = 0.08,
        /// Pod length at ELONG gene 0.
        length_min: f32 = 0.3,
        /// Pod length at ELONG gene 1.
        length_max: f32 = 0.55,
        /// Shortest pylon.
        pylon_min: f32 = 0.03,
        /// Longest pylon.
        pylon_max: f32 = 0.12,
        /// Pylon chord taper (fraction kept).
        pylon_chord: f32 = 0.7,
        /// Pylon thinning (fraction kept).
        pylon_thick: f32 = 0.4,
        /// Furthest the pod slides aft along its pylon, fraction of hull length.
        shift: f32 = 0.1,
        /// Inner half of the pod: how far it swells out, per pod radius.
        body_out: f32 = 0.8,
        /// Outer half of the pod: how far it stands out, per pod radius.
        cap_out: f32 = 0.8,
        /// Outer half chord taper (fraction kept).
        cap_chord: f32 = 0.92,
        /// Outer half thinning (fraction kept).
        cap_thick: f32 = 0.75,
        /// Chance of an intake in the pod's front.
        intake: f32 = 0.6,
        /// Intake mouth, fraction of the pod's front.
        intake_mouth: f32 = 0.75,
        /// Intake depth, per pod radius.
        intake_depth: f32 = 0.4,
    }
}

fn pod(s: &mut Sculpt, c: &HullCtx, g: &mut Gen, sym: Sym, p: Place) {
    let l = c.scale;
    let t = &c.tweaks.hullgen.pod;
    let jitter = g.u64();
    if let Some((seed, d)) = lateral_seed(s, sym, p.zc, l, jitter, &c.tweaks.hullgen.placement) {
        let rp = l * lerp(t.radius_min, t.radius_max, c.x(BULGE)) * p.size;
        let lp = l * lerp(t.length_min, t.length_max, c.x(ELONG)) * p.size;
        let pylon = l * g.range(t.pylon_min, t.pylon_max) * p.size;
        let shift = l * g.range(0.0, t.shift);
        let intake = g.chance(t.intake);
        let fr = Frame { d, a: Vec3::Z, up: Vec3::Y };
        for (m, reg) in s.orbit(&[seed], sym) {
            let fr = fr.map(m);
            let r1 = s.limb(&reg, fr, &[Seg { out: pylon, sweep: 0.0, lift: 0.0, chord: t.pylon_chord, thick: t.pylon_thick }], FaceTag::Wing, FaceTag::Wing);
            let before = s.faces.len();
            let r2 = s.bloat(&r1, fr, rp * t.body_out, lp * 0.5, rp, shift, FaceTag::Hull);
            let fore = (before..s.faces.len()).find(|&f| s.face_normal(f).z < -0.8);
            s.limb(&r2, fr, &[Seg { out: rp * t.cap_out, sweep: 0.0, lift: 0.0, chord: t.cap_chord, thick: t.cap_thick }], FaceTag::Hull, FaceTag::Hull);
            if let Some(f) = fore.filter(|_| intake) {
                s.carve_recess(f, t.intake_mouth, t.intake_mouth, rp * t.intake_depth, c.tweaks.hullgen.ops.recess_floor);
            }
        }
    }
}

crate::tweaks! {
    /// Stepped superstructure on the back. Heights are fractions of hull length.
    pub struct TerraceTweaks {
        /// Fewest root faces of a big terrace.
        root_min: i32 = 4,
        /// Most root faces of a big terrace.
        root_max: i32 = 8,
        /// Root faces face at least this much up (normal y).
        root_facing: f32 = 0.45,
        /// Roots spread at most this far along the hull, fraction of length.
        reach: f32 = 0.3,
        /// Fewest tiers on a big terrace (accents have one).
        tiers_min: i32 = 2,
        /// Most tiers on a big terrace.
        tiers_max: i32 = 3,
        /// Lowest tier step.
        step_min: f32 = 0.02,
        /// Highest tier step.
        step_max: f32 = 0.045,
        /// Small terraces step as if at least this size (1 = full).
        step_size_floor: f32 = 0.5,
        /// Each tier's length, least kept.
        chord_min: f32 = 0.72,
        /// Each tier's length, most kept.
        chord_max: f32 = 0.9,
        /// Each tier's width, least kept.
        width_min: f32 = 0.72,
        /// Each tier's width, most kept.
        width_max: f32 = 0.9,
    }
}

fn terrace(s: &mut Sculpt, c: &HullCtx, g: &mut Gen, sym: Sym, p: Place) {
    let l = c.scale;
    let (t, ops) = (&c.tweaks.hullgen.terrace, &c.tweaks.hullgen.ops);
    if let Some(seed) = axial_seed(s, sym, Vec3::Y, p.zc, l, &c.tweaks.hullgen.placement) {
        let n = root_faces(g, p, (t.root_min, t.root_max), ops);
        let grown = s.grow(seed, n, |f| fresh(s, f) && s.face_normal(f).y > t.root_facing && (s.face_center(f).z - p.zc).abs() < l * t.reach);
        let region = s.closure(&grown, sym);
        let tiers = if p.size > ops.big_size { g.int(t.tiers_min, t.tiers_max) } else { 1 };
        let segs: Vec<Seg> = (0..tiers)
            .map(|_| Seg { out: l * g.range(t.step_min, t.step_max) * p.size.max(t.step_size_floor), sweep: 0.0, lift: 0.0, chord: g.range(t.chord_min, t.chord_max), thick: g.range(t.width_min, t.width_max) })
            .collect();
        s.limb(&region, Frame { d: Vec3::Y, a: Vec3::Z, up: Vec3::ZERO }, &segs, FaceTag::Hull, FaceTag::Hull);
    }
}

crate::tweaks! {
    /// Low bulges on the flank. Heights are fractions of hull length.
    pub struct SponsonTweaks {
        /// Fewest flank faces under a sponson.
        faces_min: i32 = 2,
        /// Most flank faces under a sponson.
        faces_max: i32 = 4,
        /// Fewest steps.
        steps_min: i32 = 1,
        /// Most steps.
        steps_max: i32 = 2,
        /// Lowest step.
        out_min: f32 = 0.015,
        /// Highest step.
        out_max: f32 = 0.04,
        /// Length kept per step, least.
        chord_min: f32 = 0.82,
        /// Length kept per step, most.
        chord_max: f32 = 0.95,
        /// Height kept per step, least.
        thick_min: f32 = 0.7,
        /// Height kept per step, most.
        thick_max: f32 = 0.9,
    }
}

fn sponson(s: &mut Sculpt, c: &HullCtx, g: &mut Gen, sym: Sym, p: Place) {
    let l = c.scale;
    let (t, pl) = (&c.tweaks.hullgen.sponson, &c.tweaks.hullgen.placement);
    let jitter = g.u64();
    if let Some((seed, d)) = lateral_seed(s, sym, p.zc, l, jitter, pl) {
        let region = lateral_region(s, sym, seed, g.int(t.faces_min, t.faces_max) as usize, l, pl);
        let segs: Vec<Seg> = (0..g.int(t.steps_min, t.steps_max))
            .map(|_| Seg { out: l * g.range(t.out_min, t.out_max), sweep: 0.0, lift: 0.0, chord: g.range(t.chord_min, t.chord_max), thick: g.range(t.thick_min, t.thick_max) })
            .collect();
        let fr = Frame { d, a: Vec3::Z, up: Vec3::ZERO };
        for (m, reg) in s.orbit(&region, sym) {
            s.limb(&reg, fr.map(m), &segs, FaceTag::Hull, FaceTag::Hull);
        }
    }
}

crate::tweaks! {
    /// A raised spine along the centreline. Heights are fractions of hull length.
    pub struct RidgeTweaks {
        /// Fewest faces along the ridge.
        faces_min: i32 = 3,
        /// Most faces along the ridge.
        faces_max: i32 = 6,
        /// Ridge faces face at least this much up (normal y).
        facing: f32 = 0.5,
        /// Lowest ridge.
        height_min: f32 = 0.012,
        /// Highest ridge.
        height_max: f32 = 0.03,
        /// Height scale at RING gene 0.
        ring_min: f32 = 0.7,
        /// Height scale at RING gene 1.
        ring_max: f32 = 1.3,
        /// Length kept on top.
        chord: f32 = 0.97,
        /// Width kept on top, least.
        thick_min: f32 = 0.3,
        /// Width kept on top, most.
        thick_max: f32 = 0.5,
    }
}

fn ridge(s: &mut Sculpt, c: &HullCtx, g: &mut Gen, sym: Sym, p: Place) {
    let l = c.scale;
    let t = &c.tweaks.hullgen.ridge;
    if let Some(seed) = axial_seed(s, sym, Vec3::Y, p.zc, l, &c.tweaks.hullgen.placement) {
        let region = s.grow(seed, g.int(t.faces_min, t.faces_max) as usize, |f| fresh(s, f) && s.on_axis(sym, f) && s.face_normal(f).y > t.facing);
        let seg = Seg { out: l * g.range(t.height_min, t.height_max) * lerp(t.ring_min, t.ring_max, c.x(RING)), sweep: 0.0, lift: 0.0, chord: t.chord, thick: g.range(t.thick_min, t.thick_max) };
        s.limb(&region, Frame { d: Vec3::Y, a: Vec3::Z, up: Vec3::ZERO }, &[seg], FaceTag::Hull, FaceTag::Trim);
    }
}

crate::tweaks! {
    /// Forward prongs out of the nose ring. Lengths are fractions of hull length at full feature size.
    pub struct ProngTweaks {
        /// Prong roots face at least this much forward (-normal z).
        facing: f32 = 0.6,
        /// Length at SPREAD gene 0.
        length_min: f32 = 0.1,
        /// Length at SPREAD gene 1.
        length_max: f32 = 0.25,
        /// Furthest the prongs toe in toward each other.
        toe: f32 = 0.04,
        /// Share of the length in the root segment.
        root_share: f32 = 0.6,
        /// Share of the length in the tip segment.
        tip_share: f32 = 0.4,
        /// Root segment chord taper (fraction kept).
        root_chord: f32 = 0.85,
        /// Root segment thinning (fraction kept).
        root_thick: f32 = 0.9,
        /// Tip segment chord taper (fraction kept).
        tip_chord: f32 = 0.55,
        /// Tip segment thinning (fraction kept).
        tip_thick: f32 = 0.6,
    }
}

fn prong(s: &mut Sculpt, c: &HullCtx, g: &mut Gen, sym: Sym, p: Place) {
    let l = c.scale;
    let t = &c.tweaks.hullgen.prong;
    let seed = s.best(|f| {
        let (q, n) = (s.face_center(f), s.face_normal(f));
        (fresh(s, f) && n.z < -t.facing && !s.on_axis(sym, f) && (!sym.mirror || q.x > 0.0)).then(|| -n.z + q.truncate().length() / l)
    });
    if let Some(seed) = seed {
        let q = s.face_center(seed);
        let a = if sym.mirror { vec3(q.x.signum(), 0.0, 0.0) } else { q.truncate().extend(0.0).normalize_or(Vec3::X) };
        let len = l * lerp(t.length_min, t.length_max, c.x(SPREAD)) * p.size;
        let toe = -l * g.range(0.0, t.toe);
        let segs = [
            Seg { out: len * t.root_share, sweep: toe * 0.5, lift: 0.0, chord: t.root_chord, thick: t.root_thick },
            Seg { out: len * t.tip_share, sweep: toe * 0.5, lift: 0.0, chord: t.tip_chord, thick: t.tip_thick },
        ];
        let fr = Frame { d: Vec3::NEG_Z, a, up: Vec3::ZERO };
        for (m, reg) in s.orbit(&[seed], sym) {
            s.limb(&reg, fr.map(m), &segs, FaceTag::Hull, FaceTag::Trim);
        }
    }
}

crate::tweaks! {
    /// A spike or ram on the nose, or a sensor bay in it. Lengths are fractions of hull length at full feature size.
    pub struct NoseTweaks {
        /// Chance of a recessed sensor bay instead of a spike.
        bay: f32 = 0.35,
        /// Bay mouth, fraction of the nose face.
        bay_mouth: f32 = 0.7,
        /// Bay depth, fraction of hull length.
        bay_depth: f32 = 0.03,
        /// Shortest spike.
        length_min: f32 = 0.05,
        /// Longest spike.
        length_max: f32 = 0.18,
        /// Spike length scale at NOSE gene 0.
        blunt_scale: f32 = 1.3,
        /// Spike length scale at NOSE gene 1.
        sharp_scale: f32 = 0.7,
        /// Most segments.
        segments: i32 = 2,
        /// Taper per segment, least kept.
        taper_min: f32 = 0.45,
        /// Taper per segment, most kept.
        taper_max: f32 = 0.85,
    }
}

fn nose(s: &mut Sculpt, c: &HullCtx, g: &mut Gen, sym: Sym, p: Place) {
    let l = c.scale;
    let t = &c.tweaks.hullgen.nose;
    if let Some(seed) = axial_seed(s, sym, Vec3::NEG_Z, -l * 0.6, l, &c.tweaks.hullgen.placement).filter(|&f| s.face_normal(f).z < -0.8) {
        if g.chance(t.bay) {
            s.carve_recess(seed, t.bay_mouth, t.bay_mouth, l * t.bay_depth, c.tweaks.hullgen.ops.recess_floor);
        } else {
            let len = l * g.range(t.length_min, t.length_max) * lerp(t.blunt_scale, t.sharp_scale, c.x(NOSE)) * p.size;
            // Radial hulls taper their nose evenly all round.
            let segs: Vec<Seg> = shares(g, 1, t.segments, len, &c.tweaks.hullgen.ops)
                .into_iter()
                .map(|out| {
                    let chord = g.range(t.taper_min, t.taper_max);
                    Seg { out, sweep: 0.0, lift: 0.0, chord, thick: if sym.mirror { g.range(t.taper_min, t.taper_max) } else { chord } }
                })
                .collect();
            s.limb(&[seed], Frame { d: Vec3::NEG_Z, a: Vec3::Y, up: Vec3::ZERO }, &segs, FaceTag::Hull, FaceTag::Trim);
        }
    }
}

crate::tweaks! {
    /// Rows of recessed vents on the flank.
    pub struct VentTweaks {
        /// Fewest vents in a row.
        count_min: i32 = 2,
        /// Most vents in a row.
        count_max: i32 = 5,
        /// Vent length, least (fraction of its face).
        length_min: f32 = 0.6,
        /// Vent length, most.
        length_max: f32 = 0.85,
        /// Vent height, least (fraction of its face).
        height_min: f32 = 0.35,
        /// Vent height, most.
        height_max: f32 = 0.7,
        /// Depth at DETAIL gene 0, fraction of hull length.
        depth_min: f32 = 0.006,
        /// Depth at DETAIL gene 1, fraction of hull length.
        depth_max: f32 = 0.02,
    }
}

fn vents(s: &mut Sculpt, c: &HullCtx, g: &mut Gen, sym: Sym, p: Place) {
    let l = c.scale;
    let (t, pl) = (&c.tweaks.hullgen.vents, &c.tweaks.hullgen.placement);
    let jitter = g.u64();
    if let Some((seed, _)) = lateral_seed(s, sym, p.zc, l, jitter, pl) {
        let region = lateral_region(s, sym, seed, g.int(t.count_min, t.count_max) as usize, l, pl);
        let (su, sv, depth) = (g.range(t.length_min, t.length_max), g.range(t.height_min, t.height_max), l * lerp(t.depth_min, t.depth_max, c.x(DETAIL)));
        for (_, reg) in s.orbit(&region, sym) {
            for f in reg {
                s.carve_recess(f, su, sv, depth, c.tweaks.hullgen.ops.recess_floor);
            }
        }
    }
}

// ---- cockpit / bridge ---------------------------------------------------------------

crate::tweaks! {
    /// Cockpit canopies (fighters, couriers) and the nose domes of radial hulls. Heights are per the seat face's size unless noted.
    pub struct CanopyTweaks {
        /// Cockpit seats face at least this much up (normal y; also bridges).
        seat_facing: f32 = 0.6,
        /// Cockpits and bridges sit within this of the middle, fraction of hull length either way.
        seat_reach: f32 = 0.42,
        /// Where the cockpit wants to sit, fraction of hull length ahead of the middle.
        seat_ahead: f32 = 0.2,
        /// Faces in the cockpit's strip.
        seat_faces: usize = 2,
        /// Strip faces face at least this much up (normal y; also bridges).
        strip_facing: f32 = 0.5,
        /// Coaming height at DETAIL gene 0.
        coaming_min: f32 = 0.18,
        /// Coaming height at DETAIL gene 1.
        coaming_max: f32 = 0.34,
        /// Lowest coaming, fraction of hull length.
        coaming_floor: f32 = 0.012,
        /// Coaming width (fraction of the seat).
        coaming_width: f32 = 0.82,
        /// Coaming length (fraction of the seat).
        coaming_length: f32 = 0.88,
        /// Glass height at FLAT gene 1.
        glass_min: f32 = 0.3,
        /// Glass height at FLAT gene 0.
        glass_max: f32 = 0.5,
        /// Lowest glass, fraction of hull length.
        glass_floor: f32 = 0.02,
        /// Glass top width (fraction of the coaming).
        glass_width: f32 = 0.58,
        /// Glass top reach forward (fraction of the coaming).
        glass_fore: f32 = 0.72,
        /// Glass top reach aft (fraction of the coaming).
        glass_aft: f32 = 0.86,
        /// Glass top slides aft by this, fraction of hull length.
        glass_slide: f32 = 0.01,
        /// The roof is glass too above this ROUND gene, else framed.
        glass_roof_round: f32 = 0.45,
        /// Radial nose dome: frame inset (fraction of the nose face).
        dome_frame: f32 = 0.7,
        /// Radial nose dome: glass inset (fraction of the frame).
        dome_glass: f32 = 0.6,
        /// Radial nose dome: height of frame and of glass, per the nose face's inradius.
        dome_rise: f32 = 0.25,
    }
}

crate::tweaks! {
    /// Stepped bridges on bigger ships. Heights are per the seat face's size unless noted.
    pub struct BridgeTweaks {
        /// Bridge seats prefer height: score per hull length of height.
        height_pull: f32 = 4.0,
        /// Where the bridge wants to sit, fraction of hull length aft of the middle.
        seat_aft: f32 = 0.15,
        /// Faces in the bridge's strip.
        seat_faces: usize = 1,
        /// Base deck height at DEPTH gene 0.
        deck_min: f32 = 0.28,
        /// Base deck height at DEPTH gene 1.
        deck_max: f32 = 0.52,
        /// Lowest base deck, fraction of hull length.
        deck_floor: f32 = 0.025,
        /// Base deck width (fraction of the seat).
        deck_width: f32 = 0.78,
        /// Base deck length (fraction of the seat).
        deck_length: f32 = 0.82,
        /// Upper tier width (fraction of the deck).
        tier_width: f32 = 0.74,
        /// Upper tier length (fraction of the deck).
        tier_length: f32 = 0.72,
        /// Upper tier height (per base deck height).
        tier_height: f32 = 0.55,
        /// Upper tier walls facing at least this much forward (-normal z) are visor glass.
        visor_facing: f32 = 0.5,
        /// Roof plate inset (fraction of the roof).
        crown: f32 = 0.55,
        /// Roof plate height (per base deck height).
        crown_height: f32 = 0.18,
    }
}

/// Sculpt a canopy (small ships) or stepped bridge (large ones) out of a
/// symmetric dorsal region.
fn sculpt_canopy(s: &mut Sculpt, region: &[usize], c: &HullCtx, h: f32) {
    let l = c.scale;
    let center = s.centroid(region);
    if c.small() {
        let t = &c.tweaks.hullgen.canopy;
        let coam_h = (h * lerp(t.coaming_min, t.coaming_max, c.x(DETAIL))).max(l * t.coaming_floor);
        let glass_h = (h * lerp(t.glass_min, t.glass_max, 1.0 - c.x(FLAT))).max(l * t.glass_floor);
        let coam = s.extrude_region(region, |p| center + (p - center) * vec3(t.coaming_width, 1.0, t.coaming_length) + vec3(0.0, coam_h, 0.0), FaceTag::CanopyFrame, FaceTag::CanopyFrame);
        let top = s.centroid(&coam);
        let roof = if c.x(ROUND) > t.glass_roof_round { FaceTag::Canopy } else { FaceTag::CanopyFrame };
        s.extrude_region(
            &coam,
            |p| {
                let d = p - top;
                top + vec3(d.x * t.glass_width, d.y + glass_h, d.z * if d.z < 0.0 { t.glass_fore } else { t.glass_aft } + l * t.glass_slide)
            },
            FaceTag::Canopy,
            roof,
        );
    } else {
        let t = &c.tweaks.hullgen.bridge;
        let base_h = (h * lerp(t.deck_min, t.deck_max, c.x(DEPTH))).max(l * t.deck_floor);
        let tier1 = s.extrude_region(region, |p| center + (p - center) * vec3(t.deck_width, 1.0, t.deck_length) + vec3(0.0, base_h, 0.0), FaceTag::Hull, FaceTag::Hull);
        let c1 = s.centroid(&tier1);
        let before = s.faces.len();
        let tier2 = s.extrude_region(&tier1, |p| c1 + (p - c1) * vec3(t.tier_width, 1.0, t.tier_length) + vec3(0.0, base_h * t.tier_height, 0.0), FaceTag::CanopyFrame, FaceTag::CanopyFrame);
        // The forward wall of the upper tier is the bridge's visor.
        let visor: Vec<usize> = (before..s.faces.len()).filter(|&f| s.face_normal(f).z < -t.visor_facing).collect();
        for f in visor {
            s.faces[f].tag = FaceTag::Canopy;
        }
        if let Some(&crown) = tier2.first() {
            s.inset_face(crown, t.crown, t.crown, base_h * t.crown_height, FaceTag::CanopyFrame, FaceTag::Metal);
        }
    }
}

fn canopy(s: &mut Sculpt, c: &HullCtx, sym: Sym) {
    let l = c.scale;
    let (t, bt) = (&c.tweaks.hullgen.canopy, &c.tweaks.hullgen.bridge);
    if sym.mirror {
        // Small ships look out from the front of the back; large ones build
        // their bridge on the highest deck.
        let seed = s.best(|f| {
            let (p, n) = (s.face_center(f), s.face_normal(f));
            (s.faces[f].tag == FaceTag::Hull && s.on_axis(sym, f) && n.y > t.seat_facing && p.z > -l * t.seat_reach && p.z < l * t.seat_reach)
                .then(|| if c.small() { -(p.z + l * t.seat_ahead).abs() } else { p.y / l * bt.height_pull - (p.z - l * bt.seat_aft).abs() / l })
        });
        if let Some(seed) = seed {
            let h = s.face_span(seed);
            let n = if c.small() { t.seat_faces } else { bt.seat_faces };
            let strip = s.grow(seed, n, |f| s.faces[f].tag == FaceTag::Hull && s.on_axis(sym, f) && s.face_normal(f).y > t.strip_facing);
            let region = s.closure(&strip, sym);
            sculpt_canopy(s, &region, c, h);
        }
    } else if let Some(f) = s.best(|f| (matches!(s.faces[f].tag, FaceTag::Hull | FaceTag::Trim) && s.on_axis(sym, f)).then(|| -s.face_normal(f).z)) {
        // Radial hulls look out through a dome on the nose.
        let h = s.inradius(f);
        let coam = s.inset_face(f, t.dome_frame, t.dome_frame, h * t.dome_rise, FaceTag::CanopyFrame, FaceTag::CanopyFrame);
        s.inset_face(coam, t.dome_glass, t.dome_glass, h * t.dome_rise, FaceTag::Canopy, FaceTag::Canopy);
    }
}

// ---- thrusters ----------------------------------------------------------------------

// DECISION seated-bells [deliberate]: Thrusters are separate lathed bells, each seated in a recessed collar (optionally on a cowl) carved into an aft-facing face of the hull, sized and shaped (round, squarish, slot) to fit it.
//   why: the player wanted thrusters as special parts that still join the hull cleanly.

crate::tweaks! {
    /// Engine collars carved into aft-facing faces.
    pub struct EngineTweaks {
        /// Engines prefer faces built out by ops over the plain loft by this factor (area score).
        built_preference: f32 = 1.5,
        /// Faces this small or smaller take no engine (inradius, fraction of hull length).
        min_face: f32 = 0.01,
        /// Engines go on faces facing at least this much aft (normal z), if there are any...
        aft_strict: f32 = 0.75,
        /// ...else on faces facing at least this much aft, if any, else on any aft-ish face.
        aft_loose: f32 = 0.4,
        /// Engines wanted on fighters and couriers.
        light: usize = 1,
        /// Engines wanted on gunships, haulers and miners.
        medium: usize = 2,
        /// Engines wanted on capital ships.
        heavy: usize = 3,
        /// Extra engines wanted at BRANCH gene 1.
        branch: f32 = 2.99,
        /// One more engine wanted per this many tiers.
        tiers_per_engine: usize = 2,
        /// Chance of a cowl round an engine group at ROUND gene 0...
        cowl: f32 = 0.65,
        /// ...less this much at ROUND gene 1.
        cowl_round: f32 = 0.3,
        /// Shortest cowl, fraction of hull length.
        cowl_min: f32 = 0.01,
        /// Longest cowl, fraction of hull length.
        cowl_max: f32 = 0.07,
        /// Cowl end size, least (fraction of its root).
        cowl_taper_min: f32 = 0.82,
        /// Cowl end size, most.
        cowl_taper_max: f32 = 0.97,
        /// Collar mouth, least (fraction of the face).
        collar_min: f32 = 0.78,
        /// Collar mouth, most.
        collar_max: f32 = 0.9,
        /// Collar lip height, fraction of hull length.
        collar_lip: f32 = 0.002,
        /// Collar depth, per the collar's inradius.
        collar_depth: f32 = 0.5,
        /// Seat at the collar's floor (fraction of the mouth).
        seat: f32 = 0.92,
    }
}

/// Carve engine collars into aft-facing faces: the biggest first, a whole
/// symmetry orbit at a time, until the hull has enough. Each collar's floor
/// is an `EngineSeat` group where a bell is seated later.
fn engines(s: &mut Sculpt, c: &HullCtx, g: &mut Gen, sym: Sym) {
    let l = c.scale;
    let t = &c.tweaks.hullgen.engines;
    let score = |s: &Sculpt, f: usize| s.area(f) * if s.faces[f].base { 1.0 } else { t.built_preference };
    let aft = |s: &Sculpt, f: usize, z: f32| matches!(s.faces[f].tag, FaceTag::Hull | FaceTag::Trim) && s.face_normal(f).z > z && s.inradius(f) > l * t.min_face;
    // Squarely aft-facing faces if there are any, else whatever faces most nearly aft.
    let mut cands: Vec<usize> = [t.aft_strict, t.aft_loose, 0.0].into_iter().map(|z| (0..s.faces.len()).filter(|&f| aft(s, f, z)).collect::<Vec<_>>()).find(|v| !v.is_empty()).unwrap_or_default();
    cands.sort_by(|&a, &b| score(s, b).total_cmp(&score(s, a)));
    let orbits: Vec<Vec<usize>> = cands.iter().fold(vec![], |mut acc: Vec<Vec<usize>>, &f| {
        if !acc.iter().any(|o| o.contains(&f)) {
            acc.push(s.orbit(&[f], sym).into_iter().flat_map(|(_, r)| r).collect());
        }
        acc
    });
    let want = match c.role {
        Role::Fighter | Role::Courier => t.light,
        Role::Gunship | Role::Hauler | Role::Miner => t.medium,
        Role::Capital => t.heavy,
    } + (c.x(BRANCH) * t.branch) as usize
        + c.tier as usize / t.tiers_per_engine.max(1);
    let chosen: Vec<Vec<usize>> = orbits
        .into_iter()
        .scan(0usize, |n, o| {
            (*n < want).then(|| {
                *n += o.len();
                o
            })
        })
        .collect();
    for orbit in chosen {
        let cowl = g.chance(t.cowl - c.x(ROUND) * t.cowl_round).then(|| (l * g.range(t.cowl_min, t.cowl_max), g.range(t.cowl_taper_min, t.cowl_taper_max)));
        let collar = g.range(t.collar_min, t.collar_max);
        for f in orbit {
            let n = s.face_normal(f);
            let f = cowl.map_or(f, |(len, k)| s.extrude_face(f, n * len, k, k, FaceTag::Hull, FaceTag::Hull));
            let f = s.inset_face(f, collar, collar, l * t.collar_lip, FaceTag::Recess, FaceTag::Recess);
            let depth = s.inradius(f) * t.collar_depth;
            let f = s.inset_face(f, t.seat, t.seat, -depth, FaceTag::Recess, FaceTag::EngineSeat);
            s.groups += 1;
            s.faces[f].group = s.groups;
        }
    }
}

crate::tweaks! {
    /// Thruster bells lathed onto the engine seats. Radii are fractions of the bell's mouth; heights of its length.
    pub struct ThrusterTweaks {
        /// Sides round a bell.
        sides: usize = 16,
        /// Bell superellipse exponent at SQUARE gene 0 (2 = round).
        round_exp: f32 = 2.0,
        /// Bell superellipse exponent at SQUARE gene 1 (higher = squarer).
        square_exp: f32 = 5.0,
        /// Bell length per mouth radius at ELONG gene 0.
        length_min: f32 = 0.7,
        /// Bell length per mouth radius at ELONG gene 1.
        length_max: f32 = 1.6,
        /// Mouth size, fraction of the seat.
        fit: f32 = 0.9,
        /// Throat radius, where the bell is buried in its seat.
        throat: f32 = 0.8,
        /// Height of the lower shell ring.
        lower_z: f32 = 0.35,
        /// Radius of the lower shell ring.
        lower: f32 = 0.86,
        /// Height of the upper shell ring.
        upper_z: f32 = 0.75,
        /// Radius of the upper shell ring.
        upper: f32 = 0.96,
        /// Inner radius of the lip (its thickness is 1 minus this).
        inner_lip: f32 = 0.86,
        /// Height of the middle inner ring.
        inner_mid_z: f32 = 0.6,
        /// Radius of the middle inner ring.
        inner_mid: f32 = 0.72,
        /// Height of the deepest inner ring (the glowing core's floor).
        inner_deep_z: f32 = 0.3,
        /// Radius of the deepest inner ring.
        inner_deep: f32 = 0.6,
        /// Exhaust glow position, fraction of the bell's length.
        glow_depth: f32 = 0.9,
        /// Exhaust glow size, per the bell's larger mouth radius.
        glow_size: f32 = 0.95,
    }
}

/// Lathe a thruster bell onto each engine seat, sized and shaped to fit it:
/// round, squarish or a wide slot, after the seat and the genome. Returns
/// the bells as one sculpt, and their exhaust glows.
fn bells(s: &Sculpt, c: &HullCtx, pal: Palette) -> (Sculpt, Vec<Glow>) {
    let t = &c.tweaks.hullgen.thrusters;
    let around = t.sides.max(3);
    let e = lerp(t.round_exp, t.square_exp, c.x(SQUARE));
    let flare = lerp(t.length_min, t.length_max, c.x(ELONG));
    let groups: HashMap<u32, Vec<usize>> = (0..s.faces.len()).filter(|&f| s.faces[f].group > 0).fold(HashMap::new(), |mut m, f| {
        m.entry(s.faces[f].group).or_default().push(f);
        m
    });
    let mut keys: Vec<u32> = groups.keys().copied().collect();
    keys.sort_unstable();
    keys.into_iter().fold((Sculpt::default(), vec![]), |(mut b, mut glows), k| {
        let faces = &groups[&k];
        let pts: Vec<Vec3> = faces.iter().flat_map(|&f| s.faces[f].verts.iter().map(|&v| s.verts[v as usize])).collect();
        let c0 = pts.iter().sum::<Vec3>() / pts.len() as f32;
        let n = faces.iter().map(|&f| s.face_cross(f)).sum::<Vec3>().normalize_or(Vec3::Z);
        let u = (Vec3::X - n * n.x).normalize_or(Vec3::Y.cross(n).normalize_or(Vec3::X));
        let v = n.cross(u);
        let ru = pts.iter().map(|p| (*p - c0).dot(u).abs()).fold(0.0f32, f32::max) * t.fit;
        let rv = pts.iter().map(|p| (*p - c0).dot(v).abs()).fold(0.0f32, f32::max) * t.fit;
        let len = ru.min(rv) * flare;
        // Outer shell from the buried throat to the lip, then back down inside.
        let profile = [(0.0, t.throat), (t.lower_z, t.lower), (t.upper_z, t.upper), (1.0, 1.0), (1.0, t.inner_lip), (t.inner_mid_z, t.inner_mid), (t.inner_deep_z, t.inner_deep)];
        let rings: Vec<Vec<u32>> = profile
            .iter()
            .map(|&(z, sc)| {
                (0..around)
                    .map(|i| {
                        let (si, co) = (i as f32 * TAU / around as f32).sin_cos();
                        b.push_vert(c0 + n * (z * len) + u * (ru * sc * sup(si, e)) + v * (rv * sc * sup(co, e)))
                    })
                    .collect()
            })
            .collect();
        for r in 0..rings.len() - 1 {
            let tag = match r {
                0..=2 => FaceTag::Metal,
                3 => FaceTag::Trim,
                _ => FaceTag::EngineCore,
            };
            for i in 0..around {
                let j = (i + 1) % around;
                b.push_face(vec![rings[r][i], rings[r + 1][i], rings[r + 1][j], rings[r][j]], tag);
            }
        }
        b.push_face(rings[0].clone(), FaceTag::Metal);
        b.push_face(rings[rings.len() - 1].iter().copied().rev().collect(), FaceTag::EngineCore);
        glows.push(glow(Engine, c0 + n * (len * t.glow_depth), pal.engine_color, ru.max(rv) * t.glow_size));
        (b, glows)
    })
}

// ---- surface detail -----------------------------------------------------------------

// DECISION hull-detail [deliberate]: After the form is settled the hull is dressed at smaller scales: running-light strips inset into the flanks, armour plates raised, panels recessed and seams cut in coherent patches (faces in one patch share a treatment), then greebles in recesses and on decks and antennae over the bridge. Every choice is hashed from the face's symmetric class, so detail mirrors like the form.
//   why: the player found ships plain next to EVE's, whose hulls carry layered plating and machinery at several scales.

/// A hash of a point's place on the hull, the same for it and all its
/// symmetric images, quantized to cells of size `cell`.
fn cell_hash(seed: u64, sym: Sym, p: Vec3, cell: f32) -> f32 {
    let q = (sym.canon(p) / cell).round();
    hash01(seed, q.x as i64, q.y as i64, q.z as i64)
}

crate::tweaks! {
    /// Running-light strips inset into the flanks. Sizes are fractions of the hull's radius.
    pub struct LampTweaks {
        /// Share of flank faces lit at the faction's DETAIL gene 0.
        share_min: f32 = 0.05,
        /// Share of flank faces lit at the faction's DETAIL gene 1.
        share_max: f32 = 0.22,
        /// Lit faces face at most this much up or down (|normal y|).
        max_y: f32 = 0.35,
        /// Lit faces face at most this much fore or aft (|normal z|).
        max_z: f32 = 0.5,
        /// Smallest lit face (inradius).
        min_face: f32 = 0.02,
        /// Size of the patches that are lit or not together.
        patch: f32 = 0.12,
        /// Strip length (fraction of its face).
        length: f32 = 0.8,
        /// Strip height (fraction of its face).
        height: f32 = 0.14,
        /// Strip recess depth.
        depth: f32 = 0.002,
    }
}

/// Inset thin light strips into flank faces, in a rhythm along the hull.
fn lamps(s: &mut Sculpt, c: &HullCtx, sym: Sym, seed: u64, r: f32) {
    let t = &c.tweaks.hullgen.lamps;
    let p = lerp(t.share_min, t.share_max, c.lang.get(DETAIL));
    let picks: Vec<usize> = (0..s.faces.len())
        .filter(|&f| {
            let (q, n) = (s.face_center(f), s.face_normal(f));
            s.faces[f].tag == FaceTag::Hull && n.y.abs() < t.max_y && n.z.abs() < t.max_z && s.inradius(f) > r * t.min_face && cell_hash(seed ^ 0x1a3b, sym, q, r * t.patch) < p
        })
        .collect();
    for f in picks {
        s.inset_face(f, t.length, t.height, -r * t.depth, FaceTag::Recess, FaceTag::Lamp);
    }
}

crate::tweaks! {
    /// Armour plates, sunk panels and seams, patch by patch. Sizes are fractions of the hull's radius; shares are of all plated faces.
    pub struct PlatingTweaks {
        /// Patch size at the faction's DETAIL gene 0.
        patch_coarse: f32 = 0.24,
        /// Patch size at the faction's DETAIL gene 1.
        patch_fine: f32 = 0.1,
        /// Smallest plated face (inradius).
        min_face: f32 = 0.012,
        /// Share raised as armour at the faction's SQUARE gene 0.
        raised_min: f32 = 0.15,
        /// Share raised as armour at the faction's SQUARE gene 1.
        raised_max: f32 = 0.35,
        /// Share sunk as panels at the faction's DECAY gene 0.
        sunk_min: f32 = 0.05,
        /// Share sunk as panels at the faction's DECAY gene 1.
        sunk_max: f32 = 0.2,
        /// Share cut with a seam.
        seamed: f32 = 0.35,
        /// Armour plate size (fraction of its face).
        plate: f32 = 0.9,
        /// Armour plate height.
        plate_height: f32 = 0.004,
        /// Sunk panel size (fraction of its face).
        panel: f32 = 0.86,
        /// Sunk panel depth.
        panel_depth: f32 = 0.005,
        /// Seam inset (fraction of its face; the seam is the rest).
        seam: f32 = 0.95,
    }
}

/// Raise armour plates, sink panels and cut seams, patch by patch.
fn plating(s: &mut Sculpt, c: &HullCtx, sym: Sym, seed: u64, r: f32) {
    let t = &c.tweaks.hullgen.plating;
    let cell = r * lerp(t.patch_coarse, t.patch_fine, c.lang.get(DETAIL));
    let raise = lerp(t.raised_min, t.raised_max, c.lang.get(SQUARE));
    let sink = raise + lerp(t.sunk_min, t.sunk_max, c.lang.get(DECAY));
    let seam = sink + t.seamed;
    let picks: Vec<(usize, f32)> = (0..s.faces.len())
        .filter(|&f| matches!(s.faces[f].tag, FaceTag::Hull | FaceTag::Wing) && s.inradius(f) > r * t.min_face)
        .map(|f| (f, cell_hash(seed ^ 0x9a7e, sym, s.face_center(f), cell)))
        .collect();
    for (f, h) in picks {
        let tag = s.faces[f].tag;
        if h < raise {
            s.inset_face(f, t.plate, t.plate, r * t.plate_height, FaceTag::Recess, tag);
        } else if h < sink {
            s.inset_face(f, t.panel, t.panel, -r * t.panel_depth, FaceTag::Recess, tag);
        } else if h < seam {
            s.inset_face(f, t.seam, t.seam, 0.0, FaceTag::Recess, tag);
        }
    }
}

impl Sculpt {
    /// A closed box standing on a face: base `2hu x 2hv` in the frame
    /// `(u, v)`, `h` tall along `n`, sunk a little into the surface.
    #[allow(clippy::too_many_arguments)]
    fn push_box(&mut self, at: Vec3, u: Vec3, v: Vec3, n: Vec3, hu: f32, hv: f32, h: f32, tag: FaceTag) {
        let corner = |a: f32, b: f32, z: f32| at + u * (a * hu) + v * (b * hv) + n * z;
        let ids: Vec<u32> = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .iter()
            .flat_map(|&(a, b)| [corner(a, b, -h * 0.2), corner(a, b, h)])
            .map(|p| self.push_vert(p))
            .collect();
        // ids: (b,t) pairs for corners 00, 10, 11, 01.
        let (b00, t00, b10, t10, b11, t11, b01, t01) = (ids[0], ids[1], ids[2], ids[3], ids[4], ids[5], ids[6], ids[7]);
        for vs in [[t00, t10, t11, t01], [b00, b01, b11, b10], [b10, b11, t11, t10], [b00, t00, t01, b01], [b01, t01, t11, b11], [b00, b10, t10, t00]] {
            self.push_face(vs.to_vec(), tag);
        }
    }
}

crate::tweaks! {
    /// Machinery: clusters of boxes on recess floors and on some decks. Sizes are fractions of the hull's radius unless noted.
    pub struct GreebleTweaks {
        /// Share of decks dressed at the faction's DETAIL gene 0.
        deck_share_min: f32 = 0.04,
        /// Share of decks dressed at the faction's DETAIL gene 1.
        deck_share_max: f32 = 0.16,
        /// Size of the deck patches dressed or not together.
        deck_patch: f32 = 0.1,
        /// Decks face at least this much up or down (|normal y|).
        deck_facing: f32 = 0.5,
        /// Smallest dressed deck face (inradius).
        deck_min: f32 = 0.015,
        /// Smallest dressed recess floor (inradius).
        floor_min: f32 = 0.012,
        /// Keep clear of sockets by this many socket sizes.
        socket_clearance: f32 = 1.8,
        /// Fewest boxes on a dressed face.
        boxes: i32 = 1,
        /// Up to this many more boxes on a dressed face.
        extra_boxes: f32 = 3.0,
        /// Chance a box is bare metal rather than recess-coloured.
        metal: f32 = 0.5,
        /// Smallest box footprint half-size, per the face's inradius.
        size_min: f32 = 0.08,
        /// Largest box footprint half-size, per the face's inradius.
        size_max: f32 = 0.28,
        /// Lowest box, per the face's inradius.
        height_min: f32 = 0.06,
        /// Tallest box, per the face's inradius.
        height_max: f32 = 0.4,
    }
}

crate::tweaks! {
    /// Antennae over the bridge (mirror hulls). Sizes are fractions of the hull's radius unless noted.
    pub struct AntennaTweaks {
        /// The bridge roof faces at least this much up (normal y).
        facing: f32 = 0.6,
        /// Chance of a single mast...
        one: f32 = 0.4,
        /// ...else chance (cumulative) of a pair; else three.
        two: f32 = 0.75,
        /// Pair spacing either side of the centre, per the roof's inradius.
        pair_offset: f32 = 0.5,
        /// Outer masts of three, either side of the centre, per the roof's inradius.
        trio_offset: f32 = 0.6,
        /// Shortest mast.
        height_min: f32 = 0.05,
        /// Tallest mast.
        height_max: f32 = 0.16,
        /// Mast half-thickness.
        width: f32 = 0.004,
        /// Mast half-thickness at most, per the roof's inradius.
        width_max: f32 = 0.1,
    }
}

/// Machinery: clusters of boxes on recess floors and on some decks, clear
/// of the sockets, and antennae over the bridge. Added to `out`.
fn greebles(out: &mut Sculpt, s: &Sculpt, c: &HullCtx, sym: Sym, seed: u64, r: f32, sockets: &[Socket]) {
    let t = &c.tweaks.hullgen.greebles;
    let p = lerp(t.deck_share_min, t.deck_share_max, c.lang.get(DETAIL));
    let clear = |q: Vec3| sockets.iter().all(|so| so.pos.distance(q) > so.size * t.socket_clearance);
    let hosts: Vec<usize> = (0..s.faces.len())
        .filter(|&f| {
            let (q, n) = (s.face_center(f), s.face_normal(f));
            let ir = s.inradius(f);
            let floor = s.faces[f].tag == FaceTag::Recess && ir > r * t.floor_min;
            let deck = s.faces[f].tag == FaceTag::Hull && n.y.abs() > t.deck_facing && ir > r * t.deck_min && cell_hash(seed ^ 0x6e3c, sym, q, r * t.deck_patch) < p;
            (floor || deck) && clear(q)
        })
        .collect();
    for f in hosts {
        let (q, n, ir) = (s.face_center(f), s.face_normal(f), s.inradius(f));
        let e = if n.z.abs() < 0.9 { Vec3::Z } else { q.truncate().extend(0.0).normalize_or(Vec3::X) };
        let u = (e - n * e.dot(n)).normalize_or(n.any_orthonormal_vector());
        let v = n.cross(u);
        let handed = sym.handed(q);
        let key = (sym.canon(q) / (r * 0.005)).round();
        let h = |i: i64| hash01(seed ^ 0x7f1d, key.x as i64 * 31 + i, key.y as i64, key.z as i64);
        for i in 0..t.boxes as i64 + (h(0) * t.extra_boxes) as i64 {
            let k = i * 8 + 1;
            let at = q + u * ((h(k) - 0.5) * ir) + v * ((h(k + 1) - 0.5) * ir * handed);
            let tag = if h(k + 5) < t.metal { FaceTag::Metal } else { FaceTag::Recess };
            out.push_box(at, u, v, n, ir * lerp(t.size_min, t.size_max, h(k + 2)), ir * lerp(t.size_min, t.size_max, h(k + 3)), ir * lerp(t.height_min, t.height_max, h(k + 4)), tag);
        }
    }
    // Antennae over the bridge: the highest canopy or crown face on the centreline.
    let t = &c.tweaks.hullgen.antennae;
    let top = sym.mirror.then(|| s.best(|f| (matches!(s.faces[f].tag, FaceTag::Metal | FaceTag::CanopyFrame) && s.on_axis(sym, f) && s.face_normal(f).y > t.facing).then(|| s.face_center(f).y))).flatten();
    if let Some(f) = top {
        let (q, ir) = (s.face_center(f), s.inradius(f));
        let n = hash01(seed, 5, 0, 0);
        let xs: Vec<f32> = if n < t.one {
            vec![0.0]
        } else if n < t.two {
            vec![-t.pair_offset, t.pair_offset]
        } else {
            vec![-t.trio_offset, 0.0, t.trio_offset]
        };
        for (i, x) in xs.into_iter().enumerate() {
            let h = r * lerp(t.height_min, t.height_max, hash01(seed, 6, (x.abs() * 10.0) as i64, i as i64 % 2));
            let w = (r * t.width).min(ir * t.width_max);
            out.push_box(q + Vec3::X * (x * ir), Vec3::Z, Vec3::NEG_X, Vec3::Y, w, w, h, FaceTag::Metal);
        }
    }
}

// ---- hardpoints ---------------------------------------------------------------------

// DECISION hull-sockets [deliberate]: Each hull carries one weapon socket per high slot and one utility socket per mid slot, on exposed faces, spread out and in symmetric pairs where they fit. The renderer stands each fitted weapon, and each mid module that works from the surface, on its socket; low-slot and internal modules show nothing.
//   why: EVE-like limited slots, with what's fitted visible on the hull.

crate::tweaks! {
    /// Hardpoint sockets for weapons (high slots) and utilities (mid slots). Sizes are fractions of the hull's radius unless noted.
    pub struct SocketTweaks {
        /// Weapon socket size, before crowding.
        weapon: f32 = 0.13,
        /// Utility socket size, before crowding.
        utility: f32 = 0.1,
        /// Sockets shrink by 1 + this per socket of their kind.
        crowding: f32 = 0.12,
        /// First pass: socket faces face at most this much fore or aft (|normal z|).
        strict_max_z: f32 = 0.75,
        /// Later passes: socket faces face at most this much fore or aft.
        loose_max_z: f32 = 0.95,
        /// First passes: smallest socket face (inradius, per socket size).
        strict_min_face: f32 = 0.5,
        /// Later passes: smallest socket face (inradius, per socket size).
        loose_min_face: f32 = 0.08,
        /// First pass spacing between sockets (per socket size).
        spread_strict: f32 = 2.6,
        /// Second and third pass spacing.
        spread_relaxed: f32 = 1.8,
        /// Fourth pass spacing.
        spread_loose: f32 = 1.0,
        /// Weapons prefer the bow: score per hull radius forward.
        weapon_fore: f32 = 0.35,
        /// Utilities prefer facing up or down: score weight on |normal y|.
        utility_facing: f32 = 0.8,
        /// Utilities prefer the stern: score per hull radius aft.
        utility_aft: f32 = 0.3,
        /// Bigger faces score better, up to this many socket sizes of inradius...
        roomy_cap: f32 = 1.2,
        /// ...with this weight.
        roomy: f32 = 0.3,
        /// A socket shrinks to fit at most this much of its face (inradius).
        fit: f32 = 0.85,
        /// A socket keeps at least this much of its size when shrinking to fit.
        min_size: f32 = 0.6,
        /// Faces this many socket sizes across (inradius) or more get a raised pad.
        pad_above: f32 = 1.25,
        /// Pad size, per socket size.
        pad: f32 = 1.15,
        /// Pad height, per socket size.
        pad_height: f32 = 0.15,
    }
}

/// Choose `n` sockets of `kind`: exposed faces, spread out, whole symmetry
/// orbits where they fit, each raised on a metal pad when the face is big
/// enough to take one.
fn place_sockets(s: &mut Sculpt, sym: Sym, kind: SocketKind, n: usize, r: f32, taken: &[Socket], t: &SocketTweaks) -> Vec<Socket> {
    let size = r * if kind == SocketKind::Weapon { t.weapon } else { t.utility } / (1.0 + t.crowding * n as f32);
    // Strict first; looser spacing and steeper or smaller faces until all fit.
    let pick = |s: &Sculpt, spread: f32, loose: bool| -> Vec<usize> {
        let score = |f: usize| -> Option<f32> {
            let (p, nn) = (s.face_center(f), s.face_normal(f));
            let tags = matches!(s.faces[f].tag, FaceTag::Hull | FaceTag::Wing) || loose && s.faces[f].tag == FaceTag::Trim;
            let ok = tags && nn.z.abs() < if loose { t.loose_max_z } else { t.strict_max_z } && s.inradius(f) > size * if loose { t.loose_min_face } else { t.strict_min_face };
            ok.then(|| match kind {
                SocketKind::Weapon => nn.y - p.z / r * t.weapon_fore + (s.inradius(f) / size).min(t.roomy_cap) * t.roomy,
                SocketKind::Utility => nn.y.abs() * t.utility_facing + p.z / r * t.utility_aft + (s.inradius(f) / size).min(t.roomy_cap) * t.roomy,
            })
        };
        let mut cands: Vec<(usize, f32)> = (0..s.faces.len()).filter_map(|f| score(f).map(|sc| (f, sc))).collect();
        cands.sort_by(|a, b| b.1.total_cmp(&a.1));
        let spacing = size * spread;
        let clear = |chosen: &[usize], f: usize| {
            let p = s.face_center(f);
            taken.iter().all(|t| t.pos.distance(p) > spacing) && chosen.iter().all(|&o| o != f && s.face_center(o).distance(p) > spacing)
        };
        // Whole orbits first, then single faces to make up the count.
        let paired = cands.iter().fold(vec![], |mut chosen: Vec<usize>, &(f, _)| {
            let orbit: Vec<usize> = s.orbit(&[f], sym).into_iter().flat_map(|(_, r)| r).collect();
            if chosen.len() + orbit.len() <= n && orbit.iter().all(|&o| clear(&chosen, o)) {
                chosen.extend(orbit);
            }
            chosen
        });
        cands.iter().fold(paired, |mut chosen, &(f, _)| {
            if chosen.len() < n && clear(&chosen, f) {
                chosen.push(f);
            }
            chosen
        })
    };
    let chosen = [(t.spread_strict, false), (t.spread_relaxed, false), (t.spread_relaxed, true), (t.spread_loose, true)]
        .into_iter()
        .map(|(spread, loose)| pick(s, spread, loose))
        .find(|c| c.len() >= n)
        .unwrap_or_else(|| pick(s, 0.0, true));
    chosen
        .into_iter()
        .map(|f| {
            let ir = s.inradius(f);
            let sz = size.min(ir * t.fit).max(size * t.min_size);
            let f = if ir > sz * t.pad_above {
                let k = sz * t.pad / ir;
                s.inset_face(f, k, k, sz * t.pad_height, FaceTag::Metal, FaceTag::Metal)
            } else {
                f
            };
            Socket { kind, pos: s.face_center(f), up: s.face_normal(f), fwd: Vec3::NEG_Z, size: sz }
        })
        .collect()
}

// ---- the design ---------------------------------------------------------------------

crate::tweaks! {
    /// Mirror or radial symmetry.
    pub struct SymmetryTweaks {
        /// Hulls are radial below this SYM gene (0..1), mirrored above.
        radial_below: f32 = 0.24,
        /// Fewest folds of a radial hull.
        folds: usize = 3,
        /// Extra folds at FACETS gene 1 (rounded down).
        folds_facets: f32 = 3.99,
    }
}

/// The genome's symmetry: radial for the lowest SYM, mirror otherwise.
fn symmetry(c: &HullCtx) -> Sym {
    let t = &c.tweaks.hullgen.symmetry;
    if c.x(SYM) < t.radial_below { Sym { m: t.folds.max(2) + (c.x(FACETS) * t.folds_facets) as usize, mirror: false } } else { Sym { m: 2, mirror: true } }
}

/// Loft, sculpt, add a canopy and carve the engines: the hull before smoothing.
fn sculpt(c: &HullCtx, g: &mut Gen, sym: Sym) -> Sculpt {
    let mut s = base(c, g, sym);
    for (op, place) in compose(c, g, sym) {
        op.apply(&mut s, c, g, sym, place);
    }
    canopy(&mut s, c, sym);
    engines(&mut s, c, g, sym);
    s
}

fn context(key: DesignKey) -> HullCtx {
    let d = Design::of(key);
    let f = Faction::of(key.faction);
    HullCtx {
        tweaks: crate::tweak::tweaks(),
        gn: d.genome,
        lang: f.language.genome,
        lamp: super::structures::lamp(key.faction),
        ethos: f.ethos,
        role: key.role,
        tier: key.tier,
        scale: 2.0 * d.hull.radius,
        crewed: matches!(key.role, Role::Capital | Role::Hauler | Role::Miner | Role::Gunship),
        high: d.hull.high,
        mid: d.hull.mid,
    }
}

fn seed_of(key: DesignKey) -> u64 {
    mix64(key.seed as u64 ^ 0x5419_9e11 ^ (key.faction.0 as u64) << 40)
}

/// A finished hull before it becomes a `Model`.
struct Built {
    hull: Sculpt,
    /// Bells, greebles and antennae: separate closed solids.
    kit: Sculpt,
    glows: Vec<Glow>,
    sockets: Vec<Socket>,
}

crate::tweaks! {
    /// Smoothing, fit and finish of the whole hull.
    pub struct FinishTweaks {
        /// Hulls are smoothed (one creased subdivision) above this ROUND gene (0..1).
        smooth_round: f32 = 0.58,
        /// Hull's bounding radius, per its gameplay radius.
        fit: f32 = 1.05,
        /// Hull normals stay smooth across edges up to this angle at ROUND gene 0, degrees.
        crease_min: f32 = 24.0,
        /// Hull normals stay smooth across edges up to this angle at ROUND gene 1, degrees.
        crease_max: f32 = 58.0,
        /// Bells, greebles and antennae: smooth-normal angle, degrees.
        kit_crease: f32 = 40.0,
        /// Factions whose metal language is above this get chrome on chrome-motif designs.
        chrome_metal: f32 = 0.35,
        /// Plating texture scale is this over the hull radius...
        uv_radius: f32 = 13.0,
        /// ...but at least this...
        uv_min: f32 = 0.55,
        /// ...and at most this.
        uv_max: f32 = 2.5,
    }
}

crate::tweaks! {
    /// Blinking running lights on the outermost points to port and starboard.
    pub struct NavLightTweaks {
        /// Light size on a hull of the reference radius.
        size: f32 = 0.26,
        /// Reference hull radius; lights grow with the square root of radius over this.
        radius: f32 = 9.0,
        /// Lights on small hulls are at least this much of the reference size, before the square root.
        min_scale: f32 = 0.8,
        /// Only when the outermost point is this far out, per hull radius.
        min_reach: f32 = 0.3,
    }
}

crate::tweaks! {
    /// Every number the hull generator is built with, by stage.
    pub struct Tweaks {
        symmetry: SymmetryTweaks,
        loft: LoftTweaks,
        profile: ProfileTweaks,
        composition: CompositionTweaks,
        affinity: AffinityTweaks,
        placement: PlacementTweaks,
        ops: OpsTweaks,
        wing: WingTweaks,
        fin: FinTweaks,
        pod: PodTweaks,
        terrace: TerraceTweaks,
        sponson: SponsonTweaks,
        ridge: RidgeTweaks,
        prong: ProngTweaks,
        nose: NoseTweaks,
        vents: VentTweaks,
        canopy: CanopyTweaks,
        bridge: BridgeTweaks,
        engines: EngineTweaks,
        thrusters: ThrusterTweaks,
        sockets: SocketTweaks,
        lamps: LampTweaks,
        plating: PlatingTweaks,
        greebles: GreebleTweaks,
        antennae: AntennaTweaks,
        finish: FinishTweaks,
        ao: AoTweaks,
        nav_lights: NavLightTweaks,
        windows: WindowTweaks,
    }
}

/// Sculpt, smooth, fit to size, dress and fit out the hull for `key`.
fn build(key: DesignKey, pal: Palette) -> Built {
    let d = Design::of(key);
    let seed = seed_of(key);
    let c = context(key);
    let t = &c.tweaks.hullgen;
    let sym = symmetry(&c);
    let mut g = Gen::seeded(seed);
    let mut s = sculpt(&c, &mut g, sym);
    if c.x(ROUND) > t.finish.smooth_round {
        s.subdivide_creased();
    }
    // Fit the gameplay radius, so what you see is what you hit.
    let r = d.hull.radius;
    s.normalize_to_radius(r * t.finish.fit);
    // Sockets claim clean faces first; the dressing goes round them.
    let weapons = place_sockets(&mut s, sym, SocketKind::Weapon, c.high as usize, r, &[], &t.sockets);
    let utility = place_sockets(&mut s, sym, SocketKind::Utility, c.mid as usize, r, &weapons, &t.sockets);
    let sockets: Vec<Socket> = weapons.into_iter().chain(utility).collect();
    lamps(&mut s, &c, sym, seed, r);
    plating(&mut s, &c, sym, seed, r);
    let (mut kit, engine_glows) = bells(&s, &c, pal);
    greebles(&mut kit, &s, &c, sym, seed, r, &sockets);
    // Running lights on the outermost points to port and starboard.
    let nl = &t.nav_lights;
    let (port, stbd) = s.verts.iter().fold((Vec3::ZERO, Vec3::ZERO), |(a, b), &p| (if p.x < a.x { p } else { a }, if p.x > b.x { p } else { b }));
    let nav_r = nl.size * (r / nl.radius).max(nl.min_scale).sqrt();
    let nav = [(port, -1.0, vec3(1.0, 0.2, 0.18)), (stbd, 1.0, vec3(0.2, 1.0, 0.4))]
        .into_iter()
        .filter(|&(p, side, _)| p.x * side > r * nl.min_reach)
        .map(|(p, side, col)| glow(Blink, p + vec3(side * nav_r * 0.5, 0.0, 0.0), col, nav_r));
    Built { hull: s, kit, glows: engine_glows.into_iter().chain(nav).collect(), sockets }
}

/// Build the model for `key`. Pure and deterministic.
pub fn design(key: DesignKey) -> Model {
    let d = Design::of(key);
    let f = Faction::of(key.faction);
    let c = context(key);
    let t = &c.tweaks.hullgen;
    let pal = palette(&f, d.has(Motif::Chrome) && f.language.metal > t.finish.chrome_metal);
    let b = build(key, pal);
    let r = d.hull.radius;
    let ship_hull = ShipHull { seed: seed_of(key), win_style: c.win_style(), win_tint: c.win_tint(), crewed: c.crewed || c.role == Role::Courier || c.x(DETAIL) > t.windows.crewed_detail };
    let m = Model::new()
        .with(mesh_part(b.hull.finalize(lerp(t.finish.crease_min, t.finish.crease_max, c.x(ROUND)), pal, c.lamp, &t.ao), pal.hull))
        .with(mesh_part(b.kit.finalize(t.finish.kit_crease, pal, c.lamp, &t.ao), pal.metal))
        .uv_scale((t.finish.uv_radius / r).max(t.finish.uv_min).min(t.finish.uv_max))
        .liveried(f.paint, f.trim)
        .holistic_ship(ship_hull)
        .sockets(b.sockets);
    b.glows.into_iter().fold(m, Model::glow)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::data::FactionId;

    fn verify_manifold(s: &Sculpt, label: &str) {
        let mut half_edges: HashMap<(u32, u32), usize> = HashMap::new();
        let mut vol6 = 0.0f64;
        for f in &s.faces {
            let k = f.verts.len();
            assert!(k >= 3, "{label}: degenerate face with {k} verts");
            let v0 = s.verts[f.verts[0] as usize].as_dvec3();
            for i in 0..k {
                let (a, b) = (f.verts[i], f.verts[(i + 1) % k]);
                assert_ne!(a, b, "{label}: zero-length edge");
                *half_edges.entry((a, b)).or_default() += 1;
            }
            for i in 1..k - 1 {
                vol6 += v0.dot(s.verts[f.verts[i] as usize].as_dvec3().cross(s.verts[f.verts[i + 1] as usize].as_dvec3()));
            }
        }
        for (&(a, b), &cnt) in &half_edges {
            assert_eq!(cnt, 1, "{label}: duplicate half-edge ({a}, {b})");
            assert_eq!(half_edges.get(&(b, a)).copied().unwrap_or(0), 1, "{label}: unmatched half-edge ({a}, {b})");
        }
        assert!(vol6 > 0.0, "{label}: non-positive signed volume {vol6}");
    }

    fn keys() -> impl Iterator<Item = DesignKey> {
        (0..240u32).map(|i| DesignKey { faction: FactionId((i * 13) as u16 % 997), role: Role::ALL[i as usize % 6], tier: (i / 6 % 3) as u8, seed: i.wrapping_mul(2654435761) })
    }

    #[test]
    fn hulls_and_kit_are_watertight_oriented_manifolds() {
        for key in keys() {
            let label = format!("{key:?}");
            let c = context(key);
            let mut s = sculpt(&c, &mut Gen::seeded(seed_of(key)), symmetry(&c));
            s.subdivide_creased();
            verify_manifold(&s, &format!("{label} subdivided"));
            let b = build(key, palette(&Faction::of(key.faction), false));
            verify_manifold(&b.hull, &format!("{label} hull"));
            verify_manifold(&b.kit, &format!("{label} kit"));
            assert!(b.glows.iter().any(|g| g.kind == Engine), "{label}: no engines");
        }
    }

    #[test]
    fn hulls_keep_their_symmetry() {
        for key in keys() {
            let c = context(key);
            let sym = symmetry(&c);
            let s = sculpt(&c, &mut Gen::seeded(seed_of(key)), sym);
            let centers = s.centers();
            let lost = (0..s.faces.len()).filter(|&f| sym.images().into_iter().any(|t| s.twin(&centers, f, t).is_none())).count();
            let bad: Vec<_> = (0..s.faces.len()).filter(|&f| sym.images().into_iter().any(|t| s.twin(&centers, f, t).is_none())).map(|f| (s.faces[f].tag, s.faces[f].base, centers[f], s.face_span(f))).collect();
            assert_eq!(lost, 0, "{key:?} ({sym:?}): {lost} of {} faces have no mirror image: {bad:?}", s.faces.len());
        }
    }

    #[test]
    fn every_slot_gets_a_socket_and_hulls_vary() {
        let shapes: HashSet<usize> = keys()
            .map(|key| {
                let d = Design::of(key);
                let m = design(key);
                let want = (d.hull.high + d.hull.mid) as usize;
                assert_eq!(m.sockets.len(), want, "{key:?}: {} sockets for {want} slots", m.sockets.len());
                assert!(m.glows.iter().any(|g| g.kind == Engine), "{key:?}: no engine glow");
                m.parts[0].mesh.as_ref().map_or(0, |mesh| mesh.tris.len())
            })
            .collect();
        assert!(shapes.len() > 120, "only {} distinct hull triangle counts in 240 designs", shapes.len());
    }
}
