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

crate::tweaks! {
    pub struct Tweaks {}
}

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

    /// A recessed intake, vent or sensor bay.
    fn carve_recess(&mut self, fi: usize, su: f32, sv: f32, depth: f32) {
        let c = self.inset_face(fi, su, sv, 0.0, FaceTag::Hull, FaceTag::Recess);
        self.inset_face(c, 0.86, 0.86, -depth, FaceTag::Recess, FaceTag::Recess);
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
    fn finalize(&self, crease_deg: f32, pal: Palette, lamp: Mat) -> Mesh {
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
            let occ = if concave { (1.0 - n0.dot(n1).clamp(-1.0, 1.0)) * 0.42 } else { 0.0 };
            for v in [a, b] {
                s[v as usize] += occ;
                n[v as usize] += 1;
            }
            (s, n)
        });
        let vert_ao: Vec<f32> = (0..nv).map(|vi| (1.0 - ao_sum[vi] / ao_n[vi].max(1) as f32 * 1.45).clamp(0.42, 1.0)).collect();
        let mut m = Mesh::default();
        for (fi, f) in self.faces.iter().enumerate().filter(|(fi, f)| f_normals[*fi].length_squared() >= 1e-6 && f.verts.len() >= 3) {
            let fn_dir = f_normals[fi];
            let base_idx = m.verts.len() as u32;
            let tag_ao = match f.tag {
                FaceTag::Recess | FaceTag::EngineSeat => 0.68,
                FaceTag::CanopyFrame => 0.85,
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
                m.ao.push((vert_ao[vi as usize] * tag_ao).clamp(0.35, 1.0));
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

struct HullCtx {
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
        match self.ethos {
            Ethos::Pirate | Ethos::Industrial => {
                if self.x(SQUARE) > 0.58 { WindowStyle::Porthole } else { WindowStyle::Slit }
            }
            Ethos::Military => {
                if self.x(ROUND) > 0.56 { WindowStyle::Panoramic } else { WindowStyle::Slit }
            }
            Ethos::Mercantile | Ethos::Collective => {
                if self.x(ROUND) > 0.45 { WindowStyle::Tall } else { WindowStyle::Porthole }
            }
        }
    }

    fn win_tint(&self) -> WindowTint {
        match self.ethos {
            Ethos::Collective => WindowTint::Cyan,
            Ethos::Military => {
                if self.x(ROUND) > 0.52 { WindowTint::Cyan } else { WindowTint::Mixed }
            }
            Ethos::Pirate | Ethos::Industrial => WindowTint::Amber,
            Ethos::Mercantile => WindowTint::WarmWhite,
        }
    }
}

// ---- the base loft ------------------------------------------------------------------

/// Smooth bumps on a longitudinal profile: `(centre, width, amplitude)`.
fn bumps(g: &mut Gen, max: i32, amp: f32) -> Vec<(f32, f32, f32)> {
    (0..g.int(0, max)).map(|_| (g.range(0.15, 0.85), g.range(0.06, 0.2), g.range(-amp, amp))).collect()
}

fn bump_at(bs: &[(f32, f32, f32)], t: f32) -> f32 {
    1.0 + bs.iter().map(|&(c, w, a)| a * (-((t - c) / w).powi(2)).exp()).sum::<f32>()
}

/// Longitudinal envelope: how the section swells from nose to tail.
fn envelope(t: f32, nose: f32, bulge: f32, tail: f32) -> f32 {
    let peak = lerp(0.3, 0.7, bulge);
    let w = if t < peak {
        let u = (t / peak).clamp(0.0, 1.0);
        lerp(lerp(0.08, 0.34, 1.0 - nose), 1.0, u.powf(lerp(0.55, 1.45, nose)))
    } else {
        let u = ((t - peak) / (1.0 - peak)).clamp(0.0, 1.0);
        lerp(1.0, lerp(0.35, 0.95, tail), u * u * (3.0 - 2.0 * u))
    };
    w.max(0.07)
}

/// Superellipse coordinate: `sign(c) |c|^(2/e)`.
fn sup(c: f32, e: f32) -> f32 {
    c.signum() * c.abs().powf(2.0 / e)
}

/// Loft the body from nose (-Z) to tail (+Z). Each end closes with a ring of
/// quads round a centre face, so prongs and engine clusters can root there.
fn base(c: &HullCtx, g: &mut Gen, sym: Sym) -> Sculpt {
    let l = c.scale;
    let k = if sym.mirror {
        [6usize, 8, 8, 10, 12, 12, 16][(c.x(FACETS) * 6.99) as usize]
    } else {
        sym.m * if sym.m <= 4 && c.x(FACETS) > 0.5 { 4 } else { 2 }
    };
    let stations = 6 + (c.x(ELONG) * 4.0 + c.x(DETAIL) * 2.0) as usize;
    let girth = match c.role {
        Role::Hauler => 1.35,
        Role::Miner => 1.25,
        Role::Capital => 1.12,
        _ => 1.0,
    };
    let hw0 = l * lerp(0.08, 0.2, 1.0 - c.x(ELONG)) * girth;
    let ht0 = if sym.mirror { hw0 * lerp(0.35, 1.05, c.x(FLAT)) } else { hw0 };
    let hb0 = if sym.mirror { ht0 * lerp(0.5, 1.0, c.x(DEPTH)) } else { hw0 };
    // A superellipse is only four-fold symmetric; other radial hulls stay round.
    let e = if sym.mirror || sym.m % 4 == 0 { lerp(1.7, 5.5, c.x(SQUARE)) } else { 2.0 };
    let crown = lerp(0.45, 1.0, c.x(SQUARE));
    let keel = lerp(0.4, 1.0, c.x(SQUARE)) * lerp(0.7, 1.0, c.x(DEPTH));
    let sheer = if sym.mirror { l * lerp(-0.05, 0.06, c.x(RING)) } else { 0.0 };
    let (bw, bt, bb) = (bumps(g, 2, 0.3), bumps(g, 2, 0.4), bumps(g, 1, 0.35));
    let ring = |t: f32| -> Vec<Vec3> {
        let z = lerp(-0.5, 0.5, t) * l;
        let env = envelope(t, c.x(NOSE), c.x(BULGE), c.x(TAIL));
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
    let prow_in = shrink(&rings[0], g.range(0.35, 0.6), -l * g.range(0.0, 0.03));
    let stern_in = shrink(&rings[stations - 1], g.range(0.45, 0.7), l * g.range(-0.01, 0.01));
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
        match self {
            Op::Wing => x(SPLAY) + role(&[Role::Fighter, Role::Courier, Role::Gunship], 0.25),
            Op::Pod => x(BRANCH) + role(&[Role::Hauler, Role::Miner], 0.2),
            Op::Terrace if sym.mirror => x(SQUARE) * 0.5 + x(DEPTH) * 0.5 + role(&[Role::Capital, Role::Hauler], 0.25),
            Op::Prong => x(SPREAD) * 0.9,
            Op::Fin if sym.mirror => x(DEPTH) * 0.6 + x(FLAT) * 0.3,
            Op::Sponson => x(DECAY) * 0.6 + 0.1,
            Op::Ridge if sym.mirror => x(RING) * 0.6,
            Op::Vents => x(DETAIL) * 0.7,
            Op::Nose => (1.0 - x(NOSE)) * 0.5,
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
fn compose(c: &HullCtx, g: &mut Gen, sym: Sym) -> Vec<(Op, Place)> {
    let l = c.scale;
    let mut ranked: Vec<(Op, f32)> = Op::SECONDARY.iter().map(|&op| (op, op.affinity(c, sym))).filter(|w| w.1 > 0.0).collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    let anchor = l * lerp(-0.08, 0.22, c.lang.get(SWEEP)) + l * g.range(-0.03, 0.03);
    let lead = ranked.first().map(|&(op, _)| (op, Place { zc: anchor, size: g.range(0.9, 1.1) }));
    let second = ranked
        .get(1)
        .filter(|w| w.1 > 0.55 && (c.tier > 0 || c.big()))
        .map(|&(op, _)| (op, Place { zc: anchor - l * g.range(0.22, 0.32), size: g.range(0.45, 0.6) }));
    let taken: Vec<Op> = lead.iter().chain(second.iter()).map(|&(op, _)| op).collect();
    let accents: Vec<(Op, f32)> = Op::ACCENT.iter().filter(|op| !taken.contains(op)).map(|&op| (op, op.affinity(c, sym))).filter(|w| w.1 > 0.0).collect();
    let n = 1 + (c.lang.get(DETAIL) * 2.5) as usize + c.tier as usize;
    // Accent stations: an even rhythm along the hull, clear of the lead mass.
    let rhythm: Vec<f32> = (0..5).map(|i| l * (-0.32 + 0.16 * i as f32)).filter(|z| (z - anchor).abs() > l * 0.1).collect();
    let picks: Vec<(Op, Place)> = (0..n)
        .filter_map(|_| {
            let total: f32 = accents.iter().map(|w| w.1).sum();
            let mut x = g.f32() * total;
            let zc = rhythm[g.int(0, rhythm.len() as i32 - 1) as usize];
            let size = g.range(0.3, 0.45);
            accents
                .iter()
                .find(|w| {
                    x -= w.1;
                    x <= 0.0
                })
                .map(|&(op, _)| (op, Place { zc, size }))
        })
        .collect();
    lead.into_iter().chain(second).chain(picks).collect()
}

/// A plain loft face that hasn't been built on.
fn fresh(s: &Sculpt, f: usize) -> bool {
    s.faces[f].base && s.faces[f].tag == FaceTag::Hull
}

/// The flank face nearest `zc` facing out sideways, with its outward direction.
fn lateral_seed(s: &Sculpt, sym: Sym, zc: f32, l: f32, jitter: u64) -> Option<(usize, Vec3)> {
    s.best(|f| {
        let (p, n) = (s.face_center(f), s.face_normal(f));
        let d = sym.outward(p, n);
        (fresh(s, f) && n.dot(d) > 0.55 && n.z.abs() < 0.6 && !s.on_axis(sym, f) && (!sym.mirror || p.x > 0.0))
            .then(|| n.dot(d) - (p.z - zc).abs() / l * 2.5 + hash01(jitter, f as i64, 0, 0) * 0.15)
    })
    .map(|f| (f, sym.outward(s.face_center(f), s.face_normal(f))))
}

/// A strip of flank faces round `seed`, all on its side of the symmetry.
fn lateral_region(s: &Sculpt, sym: Sym, seed: usize, n: usize, l: f32) -> Vec<usize> {
    let (sp, sn) = (s.face_center(seed), s.face_normal(seed));
    s.grow(seed, n, |f| fresh(s, f) && s.face_normal(f).dot(sn) > 0.8 && sym.same_side(sp, s.face_center(f), l * 0.01) && (s.face_center(f).z - sp.z).abs() < l * 0.3)
}

/// The centreline face nearest `zc` facing along `dir`.
fn axial_seed(s: &Sculpt, sym: Sym, dir: Vec3, zc: f32, l: f32) -> Option<usize> {
    s.best(|f| {
        let (p, n) = (s.face_center(f), s.face_normal(f));
        (fresh(s, f) && s.on_axis(sym, f) && n.dot(dir) > 0.6).then(|| n.dot(dir) - (p.z - zc).abs() / l * 3.0)
    })
}

/// Split `total` into between `lo` and `hi` random shares.
fn shares(g: &mut Gen, lo: i32, hi: i32, total: f32) -> Vec<f32> {
    let n = g.int(lo, hi);
    let w: Vec<f32> = (0..n).map(|_| g.range(0.5, 1.0)).collect();
    let sum: f32 = w.iter().sum();
    w.iter().map(|x| x / sum * total).collect()
}

/// Big features grow from broad roots; accents from a single face.
fn root_faces(g: &mut Gen, p: Place, big: (i32, i32)) -> usize {
    if p.size > 0.7 { g.int(big.0, big.1) as usize } else { 1 }
}

fn wing(s: &mut Sculpt, c: &HullCtx, g: &mut Gen, sym: Sym, p: Place) {
    let l = c.scale;
    let jitter = g.u64();
    if let Some((seed, d)) = lateral_seed(s, sym, p.zc, l, jitter) {
        let n = root_faces(g, p, (2, 3));
        let region = lateral_region(s, sym, seed, n, l);
        let span = l * lerp(0.15, 0.38, c.x(SPLAY)) * p.size;
        let sweep = l * lerp(-0.05, 0.3, c.x(SWEEP)) * p.size;
        let lift = if sym.mirror { l * lerp(-0.08, 0.1, c.x(RING)) * p.size } else { 0.0 };
        let segs: Vec<Seg> = shares(g, 1, if p.size > 0.7 { 3 } else { 1 }, 1.0)
            .into_iter()
            .enumerate()
            .map(|(i, f)| Seg {
                out: span * f,
                sweep: sweep * f,
                lift: lift * f,
                chord: if i == 0 { g.range(0.65, 0.9) } else { g.range(0.5, 0.8) },
                thick: if i == 0 { g.range(0.22, 0.4) } else { g.range(0.65, 0.85) },
            })
            .collect();
        let winglet = sym.mirror && p.size > 0.7 && g.chance(c.lang.get(DEPTH) * 0.6);
        let up = if g.chance(0.7) { Vec3::Y } else { Vec3::NEG_Y };
        let tip_h = l * g.range(0.04, 0.09) * p.size;
        let fr = Frame { d, a: Vec3::Z, up: Vec3::Y };
        for (t, reg) in s.orbit(&region, sym) {
            let tip = s.limb(&reg, fr.map(t), &segs, FaceTag::Wing, if winglet { FaceTag::Wing } else { FaceTag::Trim });
            if winglet {
                s.limb(&tip, Frame { d: up, a: Vec3::Z, up: Vec3::ZERO }, &[Seg { out: tip_h, sweep: tip_h * 0.6, lift: 0.0, chord: 0.6, thick: 0.8 }], FaceTag::Wing, FaceTag::Trim);
            }
        }
    }
}

fn fin(s: &mut Sculpt, c: &HullCtx, g: &mut Gen, sym: Sym, p: Place) {
    let l = c.scale;
    let dir = if g.chance(0.7) { Vec3::Y } else { Vec3::NEG_Y };
    if let Some(seed) = axial_seed(s, sym, dir, p.zc, l) {
        let n = root_faces(g, p, (2, 3));
        let region = s.grow(seed, n, |f| fresh(s, f) && s.on_axis(sym, f) && s.face_normal(f).dot(dir) > 0.5);
        let h = l * lerp(0.07, 0.17, c.x(DEPTH)) * p.size;
        let sweep = l * lerp(0.0, 0.2, c.x(SWEEP)) * p.size;
        let segs: Vec<Seg> = shares(g, 1, 2, 1.0)
            .into_iter()
            .enumerate()
            .map(|(i, f)| Seg { out: h * f, sweep: sweep * f, lift: 0.0, chord: g.range(0.5, 0.85), thick: if i == 0 { g.range(0.25, 0.4) } else { 0.7 } })
            .collect();
        s.limb(&region, Frame { d: dir, a: Vec3::Z, up: Vec3::ZERO }, &segs, FaceTag::Wing, FaceTag::Trim);
    }
}

fn pod(s: &mut Sculpt, c: &HullCtx, g: &mut Gen, sym: Sym, p: Place) {
    let l = c.scale;
    let jitter = g.u64();
    if let Some((seed, d)) = lateral_seed(s, sym, p.zc, l, jitter) {
        let rp = l * lerp(0.04, 0.08, c.x(BULGE)) * p.size;
        let lp = l * lerp(0.3, 0.55, c.x(ELONG)) * p.size;
        let pylon = l * g.range(0.03, 0.12) * p.size;
        let shift = l * g.range(0.0, 0.1);
        let intake = g.chance(0.6);
        let fr = Frame { d, a: Vec3::Z, up: Vec3::Y };
        for (t, reg) in s.orbit(&[seed], sym) {
            let fr = fr.map(t);
            let r1 = s.limb(&reg, fr, &[Seg { out: pylon, sweep: 0.0, lift: 0.0, chord: 0.7, thick: 0.4 }], FaceTag::Wing, FaceTag::Wing);
            let before = s.faces.len();
            let r2 = s.bloat(&r1, fr, rp * 0.8, lp * 0.5, rp, shift, FaceTag::Hull);
            let fore = (before..s.faces.len()).find(|&f| s.face_normal(f).z < -0.8);
            s.limb(&r2, fr, &[Seg { out: rp * 0.8, sweep: 0.0, lift: 0.0, chord: 0.92, thick: 0.75 }], FaceTag::Hull, FaceTag::Hull);
            if let Some(f) = fore.filter(|_| intake) {
                s.carve_recess(f, 0.75, 0.75, rp * 0.4);
            }
        }
    }
}

fn terrace(s: &mut Sculpt, c: &HullCtx, g: &mut Gen, sym: Sym, p: Place) {
    let l = c.scale;
    if let Some(seed) = axial_seed(s, sym, Vec3::Y, p.zc, l) {
        let n = root_faces(g, p, (4, 8));
        let grown = s.grow(seed, n, |f| fresh(s, f) && s.face_normal(f).y > 0.45 && (s.face_center(f).z - p.zc).abs() < l * 0.3);
        let region = s.closure(&grown, sym);
        let tiers = if p.size > 0.7 { g.int(2, 3) } else { 1 };
        let segs: Vec<Seg> = (0..tiers).map(|_| Seg { out: l * g.range(0.02, 0.045) * p.size.max(0.5), sweep: 0.0, lift: 0.0, chord: g.range(0.72, 0.9), thick: g.range(0.72, 0.9) }).collect();
        s.limb(&region, Frame { d: Vec3::Y, a: Vec3::Z, up: Vec3::ZERO }, &segs, FaceTag::Hull, FaceTag::Hull);
    }
}

fn sponson(s: &mut Sculpt, c: &HullCtx, g: &mut Gen, sym: Sym, p: Place) {
    let l = c.scale;
    let jitter = g.u64();
    if let Some((seed, d)) = lateral_seed(s, sym, p.zc, l, jitter) {
        let region = lateral_region(s, sym, seed, g.int(2, 4) as usize, l);
        let segs: Vec<Seg> = (0..g.int(1, 2)).map(|_| Seg { out: l * g.range(0.015, 0.04), sweep: 0.0, lift: 0.0, chord: g.range(0.82, 0.95), thick: g.range(0.7, 0.9) }).collect();
        let fr = Frame { d, a: Vec3::Z, up: Vec3::ZERO };
        for (t, reg) in s.orbit(&region, sym) {
            s.limb(&reg, fr.map(t), &segs, FaceTag::Hull, FaceTag::Hull);
        }
    }
}

fn ridge(s: &mut Sculpt, c: &HullCtx, g: &mut Gen, sym: Sym, p: Place) {
    let l = c.scale;
    if let Some(seed) = axial_seed(s, sym, Vec3::Y, p.zc, l) {
        let region = s.grow(seed, g.int(3, 6) as usize, |f| fresh(s, f) && s.on_axis(sym, f) && s.face_normal(f).y > 0.5);
        let seg = Seg { out: l * g.range(0.012, 0.03) * lerp(0.7, 1.3, c.x(RING)), sweep: 0.0, lift: 0.0, chord: 0.97, thick: g.range(0.3, 0.5) };
        s.limb(&region, Frame { d: Vec3::Y, a: Vec3::Z, up: Vec3::ZERO }, &[seg], FaceTag::Hull, FaceTag::Trim);
    }
}

fn prong(s: &mut Sculpt, c: &HullCtx, g: &mut Gen, sym: Sym, p: Place) {
    let l = c.scale;
    let seed = s.best(|f| {
        let (q, n) = (s.face_center(f), s.face_normal(f));
        (fresh(s, f) && n.z < -0.6 && !s.on_axis(sym, f) && (!sym.mirror || q.x > 0.0)).then(|| -n.z + q.truncate().length() / l)
    });
    if let Some(seed) = seed {
        let q = s.face_center(seed);
        let a = if sym.mirror { vec3(q.x.signum(), 0.0, 0.0) } else { q.truncate().extend(0.0).normalize_or(Vec3::X) };
        let len = l * lerp(0.1, 0.25, c.x(SPREAD)) * p.size;
        let toe = -l * g.range(0.0, 0.04);
        let segs = [Seg { out: len * 0.6, sweep: toe * 0.5, lift: 0.0, chord: 0.85, thick: 0.9 }, Seg { out: len * 0.4, sweep: toe * 0.5, lift: 0.0, chord: 0.55, thick: 0.6 }];
        let fr = Frame { d: Vec3::NEG_Z, a, up: Vec3::ZERO };
        for (t, reg) in s.orbit(&[seed], sym) {
            s.limb(&reg, fr.map(t), &segs, FaceTag::Hull, FaceTag::Trim);
        }
    }
}

fn nose(s: &mut Sculpt, c: &HullCtx, g: &mut Gen, sym: Sym, p: Place) {
    let l = c.scale;
    if let Some(seed) = axial_seed(s, sym, Vec3::NEG_Z, -l * 0.6, l).filter(|&f| s.face_normal(f).z < -0.8) {
        if g.chance(0.35) {
            s.carve_recess(seed, 0.7, 0.7, l * 0.03);
        } else {
            let len = l * g.range(0.05, 0.18) * lerp(1.3, 0.7, c.x(NOSE)) * p.size;
            // Radial hulls taper their nose evenly all round.
            let segs: Vec<Seg> = shares(g, 1, 2, len)
                .into_iter()
                .map(|out| {
                    let chord = g.range(0.45, 0.85);
                    Seg { out, sweep: 0.0, lift: 0.0, chord, thick: if sym.mirror { g.range(0.45, 0.85) } else { chord } }
                })
                .collect();
            s.limb(&[seed], Frame { d: Vec3::NEG_Z, a: Vec3::Y, up: Vec3::ZERO }, &segs, FaceTag::Hull, FaceTag::Trim);
        }
    }
}

fn vents(s: &mut Sculpt, c: &HullCtx, g: &mut Gen, sym: Sym, p: Place) {
    let l = c.scale;
    let jitter = g.u64();
    if let Some((seed, _)) = lateral_seed(s, sym, p.zc, l, jitter) {
        let region = lateral_region(s, sym, seed, g.int(2, 5) as usize, l);
        let (su, sv, depth) = (g.range(0.6, 0.85), g.range(0.35, 0.7), l * lerp(0.006, 0.02, c.x(DETAIL)));
        for (_, reg) in s.orbit(&region, sym) {
            for f in reg {
                s.carve_recess(f, su, sv, depth);
            }
        }
    }
}

// ---- cockpit / bridge ---------------------------------------------------------------

/// Sculpt a canopy (small ships) or stepped bridge (large ones) out of a
/// symmetric dorsal region.
fn sculpt_canopy(s: &mut Sculpt, region: &[usize], c: &HullCtx, h: f32) {
    let l = c.scale;
    let center = s.centroid(region);
    if c.small() {
        let coam_h = (h * lerp(0.18, 0.34, c.x(DETAIL))).max(l * 0.012);
        let glass_h = (h * lerp(0.3, 0.5, 1.0 - c.x(FLAT))).max(l * 0.02);
        let coam = s.extrude_region(region, |p| center + (p - center) * vec3(0.82, 1.0, 0.88) + vec3(0.0, coam_h, 0.0), FaceTag::CanopyFrame, FaceTag::CanopyFrame);
        let top = s.centroid(&coam);
        let roof = if c.x(ROUND) > 0.45 { FaceTag::Canopy } else { FaceTag::CanopyFrame };
        s.extrude_region(
            &coam,
            |p| {
                let d = p - top;
                top + vec3(d.x * 0.58, d.y + glass_h, d.z * if d.z < 0.0 { 0.72 } else { 0.86 } + l * 0.01)
            },
            FaceTag::Canopy,
            roof,
        );
    } else {
        let base_h = (h * lerp(0.28, 0.52, c.x(DEPTH))).max(l * 0.025);
        let tier1 = s.extrude_region(region, |p| center + (p - center) * vec3(0.78, 1.0, 0.82) + vec3(0.0, base_h, 0.0), FaceTag::Hull, FaceTag::Hull);
        let c1 = s.centroid(&tier1);
        let before = s.faces.len();
        let tier2 = s.extrude_region(&tier1, |p| c1 + (p - c1) * vec3(0.74, 1.0, 0.72) + vec3(0.0, base_h * 0.55, 0.0), FaceTag::CanopyFrame, FaceTag::CanopyFrame);
        // The forward wall of the upper tier is the bridge's visor.
        let visor: Vec<usize> = (before..s.faces.len()).filter(|&f| s.face_normal(f).z < -0.5).collect();
        for f in visor {
            s.faces[f].tag = FaceTag::Canopy;
        }
        if let Some(&crown) = tier2.first() {
            s.inset_face(crown, 0.55, 0.55, base_h * 0.18, FaceTag::CanopyFrame, FaceTag::Metal);
        }
    }
}

fn canopy(s: &mut Sculpt, c: &HullCtx, sym: Sym) {
    let l = c.scale;
    if sym.mirror {
        // Small ships look out from the front of the back; large ones build
        // their bridge on the highest deck.
        let seed = s.best(|f| {
            let (p, n) = (s.face_center(f), s.face_normal(f));
            (s.faces[f].tag == FaceTag::Hull && s.on_axis(sym, f) && n.y > 0.6 && p.z > -l * 0.42 && p.z < l * 0.42)
                .then(|| if c.small() { -(p.z + l * 0.2).abs() } else { p.y / l * 4.0 - (p.z - l * 0.15).abs() / l })
        });
        if let Some(seed) = seed {
            let h = s.face_span(seed);
            let n = if c.small() { 2 } else { 1 };
            let strip = s.grow(seed, n, |f| s.faces[f].tag == FaceTag::Hull && s.on_axis(sym, f) && s.face_normal(f).y > 0.5);
            let region = s.closure(&strip, sym);
            sculpt_canopy(s, &region, c, h);
        }
    } else if let Some(f) = s.best(|f| (matches!(s.faces[f].tag, FaceTag::Hull | FaceTag::Trim) && s.on_axis(sym, f)).then(|| -s.face_normal(f).z)) {
        // Radial hulls look out through a dome on the nose.
        let h = s.inradius(f);
        let coam = s.inset_face(f, 0.7, 0.7, h * 0.25, FaceTag::CanopyFrame, FaceTag::CanopyFrame);
        s.inset_face(coam, 0.6, 0.6, h * 0.25, FaceTag::Canopy, FaceTag::Canopy);
    }
}

// ---- thrusters ----------------------------------------------------------------------

// DECISION seated-bells [deliberate]: Thrusters are separate lathed bells, each seated in a recessed collar (optionally on a cowl) carved into an aft-facing face of the hull, sized and shaped (round, squarish, slot) to fit it.
//   why: the player wanted thrusters as special parts that still join the hull cleanly.

/// Carve engine collars into aft-facing faces: the biggest first, a whole
/// symmetry orbit at a time, until the hull has enough. Each collar's floor
/// is an `EngineSeat` group where a bell is seated later.
fn engines(s: &mut Sculpt, c: &HullCtx, g: &mut Gen, sym: Sym) {
    let l = c.scale;
    let score = |s: &Sculpt, f: usize| s.area(f) * if s.faces[f].base { 1.0 } else { 1.5 };
    let aft = |s: &Sculpt, f: usize, z: f32| matches!(s.faces[f].tag, FaceTag::Hull | FaceTag::Trim) && s.face_normal(f).z > z && s.inradius(f) > l * 0.01;
    // Squarely aft-facing faces if there are any, else whatever faces most nearly aft.
    let mut cands: Vec<usize> = [0.75, 0.4, 0.0].into_iter().map(|z| (0..s.faces.len()).filter(|&f| aft(s, f, z)).collect::<Vec<_>>()).find(|v| !v.is_empty()).unwrap_or_default();
    cands.sort_by(|&a, &b| score(s, b).total_cmp(&score(s, a)));
    let orbits: Vec<Vec<usize>> = cands.iter().fold(vec![], |mut acc: Vec<Vec<usize>>, &f| {
        if !acc.iter().any(|o| o.contains(&f)) {
            acc.push(s.orbit(&[f], sym).into_iter().flat_map(|(_, r)| r).collect());
        }
        acc
    });
    let want = match c.role {
        Role::Fighter | Role::Courier => 1,
        Role::Gunship | Role::Hauler | Role::Miner => 2,
        Role::Capital => 3,
    } + (c.x(BRANCH) * 2.99) as usize
        + c.tier as usize / 2;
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
        let cowl = g.chance(0.65 - c.x(ROUND) * 0.3).then(|| (l * g.range(0.01, 0.07), g.range(0.82, 0.97)));
        let collar = g.range(0.78, 0.9);
        for f in orbit {
            let n = s.face_normal(f);
            let f = cowl.map_or(f, |(len, k)| s.extrude_face(f, n * len, k, k, FaceTag::Hull, FaceTag::Hull));
            let f = s.inset_face(f, collar, collar, l * 0.002, FaceTag::Recess, FaceTag::Recess);
            let depth = s.inradius(f) * 0.5;
            let f = s.inset_face(f, 0.92, 0.92, -depth, FaceTag::Recess, FaceTag::EngineSeat);
            s.groups += 1;
            s.faces[f].group = s.groups;
        }
    }
}

/// Lathe a thruster bell onto each engine seat, sized and shaped to fit it:
/// round, squarish or a wide slot, after the seat and the genome. Returns
/// the bells as one sculpt, and their exhaust glows.
fn bells(s: &Sculpt, c: &HullCtx, pal: Palette) -> (Sculpt, Vec<Glow>) {
    const AROUND: usize = 16;
    let e = lerp(2.0, 5.0, c.x(SQUARE));
    let flare = lerp(0.7, 1.6, c.x(ELONG));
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
        let ru = pts.iter().map(|p| (*p - c0).dot(u).abs()).fold(0.0f32, f32::max) * 0.9;
        let rv = pts.iter().map(|p| (*p - c0).dot(v).abs()).fold(0.0f32, f32::max) * 0.9;
        let len = ru.min(rv) * flare;
        // Outer shell from the buried throat to the lip, then back down inside.
        let profile = [(0.0, 0.8), (0.35, 0.86), (0.75, 0.96), (1.0, 1.0), (1.0, 0.86), (0.6, 0.72), (0.3, 0.6)];
        let rings: Vec<Vec<u32>> = profile
            .iter()
            .map(|&(z, sc)| {
                (0..AROUND)
                    .map(|i| {
                        let (si, co) = (i as f32 * TAU / AROUND as f32).sin_cos();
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
            for i in 0..AROUND {
                let j = (i + 1) % AROUND;
                b.push_face(vec![rings[r][i], rings[r + 1][i], rings[r + 1][j], rings[r][j]], tag);
            }
        }
        b.push_face(rings[0].clone(), FaceTag::Metal);
        b.push_face(rings[rings.len() - 1].iter().copied().rev().collect(), FaceTag::EngineCore);
        glows.push(glow(Engine, c0 + n * (len * 0.9), pal.engine_color, ru.max(rv) * 0.95));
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

/// Inset thin light strips into flank faces, in a rhythm along the hull.
fn lamps(s: &mut Sculpt, c: &HullCtx, sym: Sym, seed: u64, r: f32) {
    let p = lerp(0.05, 0.22, c.lang.get(DETAIL));
    let picks: Vec<usize> = (0..s.faces.len())
        .filter(|&f| {
            let (q, n) = (s.face_center(f), s.face_normal(f));
            s.faces[f].tag == FaceTag::Hull && n.y.abs() < 0.35 && n.z.abs() < 0.5 && s.inradius(f) > r * 0.02 && cell_hash(seed ^ 0x1a3b, sym, q, r * 0.12) < p
        })
        .collect();
    for f in picks {
        s.inset_face(f, 0.8, 0.14, -r * 0.002, FaceTag::Recess, FaceTag::Lamp);
    }
}

/// Raise armour plates, sink panels and cut seams, patch by patch.
fn plating(s: &mut Sculpt, c: &HullCtx, sym: Sym, seed: u64, r: f32) {
    let cell = r * lerp(0.24, 0.1, c.lang.get(DETAIL));
    let raise = lerp(0.15, 0.35, c.lang.get(SQUARE));
    let sink = raise + lerp(0.05, 0.2, c.lang.get(DECAY));
    let seam = sink + 0.35;
    let picks: Vec<(usize, f32)> = (0..s.faces.len())
        .filter(|&f| matches!(s.faces[f].tag, FaceTag::Hull | FaceTag::Wing) && s.inradius(f) > r * 0.012)
        .map(|f| (f, cell_hash(seed ^ 0x9a7e, sym, s.face_center(f), cell)))
        .collect();
    for (f, h) in picks {
        let tag = s.faces[f].tag;
        if h < raise {
            s.inset_face(f, 0.9, 0.9, r * 0.004, FaceTag::Recess, tag);
        } else if h < sink {
            s.inset_face(f, 0.86, 0.86, -r * 0.005, FaceTag::Recess, tag);
        } else if h < seam {
            s.inset_face(f, 0.95, 0.95, 0.0, FaceTag::Recess, tag);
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

/// Machinery: clusters of boxes on recess floors and on some decks, clear
/// of the sockets, and antennae over the bridge. Added to `out`.
fn greebles(out: &mut Sculpt, s: &Sculpt, c: &HullCtx, sym: Sym, seed: u64, r: f32, sockets: &[Socket]) {
    let p = lerp(0.04, 0.16, c.lang.get(DETAIL));
    let clear = |q: Vec3| sockets.iter().all(|so| so.pos.distance(q) > so.size * 1.8);
    let hosts: Vec<usize> = (0..s.faces.len())
        .filter(|&f| {
            let (q, n) = (s.face_center(f), s.face_normal(f));
            let ir = s.inradius(f);
            let floor = s.faces[f].tag == FaceTag::Recess && ir > r * 0.012;
            let deck = s.faces[f].tag == FaceTag::Hull && n.y.abs() > 0.5 && ir > r * 0.015 && cell_hash(seed ^ 0x6e3c, sym, q, r * 0.1) < p;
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
        for i in 0..1 + (h(0) * 3.0) as i64 {
            let k = i * 8 + 1;
            let at = q + u * ((h(k) - 0.5) * ir) + v * ((h(k + 1) - 0.5) * ir * handed);
            let tag = if h(k + 5) < 0.5 { FaceTag::Metal } else { FaceTag::Recess };
            out.push_box(at, u, v, n, ir * lerp(0.08, 0.28, h(k + 2)), ir * lerp(0.08, 0.28, h(k + 3)), ir * lerp(0.06, 0.4, h(k + 4)), tag);
        }
    }
    // Antennae over the bridge: the highest canopy or crown face on the centreline.
    let top = sym.mirror.then(|| s.best(|f| (matches!(s.faces[f].tag, FaceTag::Metal | FaceTag::CanopyFrame) && s.on_axis(sym, f) && s.face_normal(f).y > 0.6).then(|| s.face_center(f).y))).flatten();
    if let Some(f) = top {
        let (q, ir) = (s.face_center(f), s.inradius(f));
        let n = hash01(seed, 5, 0, 0);
        let xs: Vec<f32> = if n < 0.4 { vec![0.0] } else if n < 0.75 { vec![-0.5, 0.5] } else { vec![-0.6, 0.0, 0.6] };
        for (i, x) in xs.into_iter().enumerate() {
            let h = r * lerp(0.05, 0.16, hash01(seed, 6, (x.abs() * 10.0) as i64, i as i64 % 2));
            let w = (r * 0.004).min(ir * 0.1);
            out.push_box(q + Vec3::X * (x * ir), Vec3::Z, Vec3::NEG_X, Vec3::Y, w, w, h, FaceTag::Metal);
        }
    }
}

// ---- hardpoints ---------------------------------------------------------------------

// DECISION hull-sockets [deliberate]: Each hull carries one weapon socket per high slot and one utility socket per mid slot, on exposed faces, spread out and in symmetric pairs where they fit. The renderer stands each fitted weapon, and each mid module that works from the surface, on its socket; low-slot and internal modules show nothing.
//   why: EVE-like limited slots, with what's fitted visible on the hull.

/// Choose `n` sockets of `kind`: exposed faces, spread out, whole symmetry
/// orbits where they fit, each raised on a metal pad when the face is big
/// enough to take one.
fn place_sockets(s: &mut Sculpt, sym: Sym, kind: SocketKind, n: usize, r: f32, taken: &[Socket]) -> Vec<Socket> {
    let size = r * if kind == SocketKind::Weapon { 0.13 } else { 0.1 } / (1.0 + 0.12 * n as f32);
    // Strict first; looser spacing and steeper or smaller faces until all fit.
    let pick = |s: &Sculpt, spread: f32, loose: bool| -> Vec<usize> {
        let score = |f: usize| -> Option<f32> {
            let (p, nn) = (s.face_center(f), s.face_normal(f));
            let tags = matches!(s.faces[f].tag, FaceTag::Hull | FaceTag::Wing) || loose && s.faces[f].tag == FaceTag::Trim;
            let ok = tags && nn.z.abs() < if loose { 0.95 } else { 0.75 } && s.inradius(f) > size * if loose { 0.08 } else { 0.5 };
            ok.then(|| match kind {
                SocketKind::Weapon => nn.y - p.z / r * 0.35 + (s.inradius(f) / size).min(1.2) * 0.3,
                SocketKind::Utility => nn.y.abs() * 0.8 + p.z / r * 0.3 + (s.inradius(f) / size).min(1.2) * 0.3,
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
    let chosen = [(2.6, false), (1.8, false), (1.8, true), (1.0, true)]
        .into_iter()
        .map(|(spread, loose)| pick(s, spread, loose))
        .find(|c| c.len() >= n)
        .unwrap_or_else(|| pick(s, 0.0, true));
    chosen
        .into_iter()
        .map(|f| {
            let ir = s.inradius(f);
            let sz = size.min(ir * 0.85).max(size * 0.6);
            let f = if ir > sz * 1.25 {
                let k = sz * 1.15 / ir;
                s.inset_face(f, k, k, sz * 0.15, FaceTag::Metal, FaceTag::Metal)
            } else {
                f
            };
            Socket { kind, pos: s.face_center(f), up: s.face_normal(f), fwd: Vec3::NEG_Z, size: sz }
        })
        .collect()
}

// ---- the design ---------------------------------------------------------------------

/// The genome's symmetry: radial for the lowest SYM, mirror otherwise.
fn symmetry(c: &HullCtx) -> Sym {
    if c.x(SYM) < 0.24 { Sym { m: 3 + (c.x(FACETS) * 3.99) as usize, mirror: false } } else { Sym { m: 2, mirror: true } }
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

/// Sculpt, smooth, fit to size, dress and fit out the hull for `key`.
fn build(key: DesignKey, pal: Palette) -> Built {
    let d = Design::of(key);
    let seed = seed_of(key);
    let c = context(key);
    let sym = symmetry(&c);
    let mut g = Gen::seeded(seed);
    let mut s = sculpt(&c, &mut g, sym);
    if c.x(ROUND) > 0.58 {
        s.subdivide_creased();
    }
    // Fit the gameplay radius, so what you see is what you hit.
    let r = d.hull.radius;
    s.normalize_to_radius(r * 1.05);
    // Sockets claim clean faces first; the dressing goes round them.
    let weapons = place_sockets(&mut s, sym, SocketKind::Weapon, c.high as usize, r, &[]);
    let utility = place_sockets(&mut s, sym, SocketKind::Utility, c.mid as usize, r, &weapons);
    let sockets: Vec<Socket> = weapons.into_iter().chain(utility).collect();
    lamps(&mut s, &c, sym, seed, r);
    plating(&mut s, &c, sym, seed, r);
    let (mut kit, engine_glows) = bells(&s, &c, pal);
    greebles(&mut kit, &s, &c, sym, seed, r, &sockets);
    // Running lights on the outermost points to port and starboard.
    let (port, stbd) = s.verts.iter().fold((Vec3::ZERO, Vec3::ZERO), |(a, b), &p| (if p.x < a.x { p } else { a }, if p.x > b.x { p } else { b }));
    let nav_r = 0.26 * (r / 9.0).max(0.8).sqrt();
    let nav = [(port, -1.0, vec3(1.0, 0.2, 0.18)), (stbd, 1.0, vec3(0.2, 1.0, 0.4))]
        .into_iter()
        .filter(|&(p, side, _)| p.x * side > r * 0.3)
        .map(|(p, side, col)| glow(Blink, p + vec3(side * nav_r * 0.5, 0.0, 0.0), col, nav_r));
    Built { hull: s, kit, glows: engine_glows.into_iter().chain(nav).collect(), sockets }
}

/// Build the model for `key`. Pure and deterministic.
pub fn design(key: DesignKey) -> Model {
    let d = Design::of(key);
    let f = Faction::of(key.faction);
    let pal = palette(&f, d.has(Motif::Chrome) && f.language.metal > 0.35);
    let c = context(key);
    let b = build(key, pal);
    let r = d.hull.radius;
    let ship_hull = ShipHull { seed: seed_of(key), win_style: c.win_style(), win_tint: c.win_tint(), crewed: c.crewed || c.role == Role::Courier || c.x(DETAIL) > 0.45 };
    let m = Model::new()
        .with(mesh_part(b.hull.finalize(lerp(24.0, 58.0, c.x(ROUND)), pal, c.lamp), pal.hull))
        .with(mesh_part(b.kit.finalize(40.0, pal, c.lamp), pal.metal))
        .uv_scale((13.0 / r).clamp(0.55, 2.5))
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
