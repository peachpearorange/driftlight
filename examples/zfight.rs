// Finds coplanar, overlapping, same-facing triangles in a model's baked mesh:
// the surfaces that z-fight. `cargo run --release --example zfight`
use driftlight::content::{build, ModelKey};
use driftlight::sim::data::*;
use glam::{Vec2, Vec3};

fn tris(key: ModelKey, w: &driftlight::sim::world::World, info: &std::collections::HashMap<driftlight::gfx::materials::Mat, driftlight::gfx::atlas::MatInfo>) -> Vec<([Vec3; 3], u32)> {
    let m = build(key, &w.galaxy);
    // Bake each part alone so a triangle knows which part it came from.
    m.parts.iter().enumerate().flat_map(|(pi, p)| {
        let one = driftlight::gfx::model::Model { parts: vec![p.clone()], ..m.clone() };
        let d = driftlight::gfx::mesh::bake_mesh(&one, info);
        d.indices.chunks(3).map(|t| {
            let v = |i: u32| Vec3::from(d.verts[i as usize].pos);
            ([v(t[0]), v(t[1]), v(t[2])], pi as u32)
        }).collect::<Vec<_>>()
    }).collect()
}

fn overlap(a: [Vec2; 3], b: [Vec2; 3]) -> bool {
    // Separating axis on the edges of both, with a small margin so touching edges don't count.
    let axes = |t: [Vec2; 3]| (0..3).map(move |i| (t[(i + 1) % 3] - t[i]).perp().normalize_or_zero());
    axes(a).chain(axes(b)).all(|n| {
        let (amin, amax) = a.iter().map(|p| p.dot(n)).fold((f32::MAX, f32::MIN), |(l, h), x| (l.min(x), h.max(x)));
        let (bmin, bmax) = b.iter().map(|p| p.dot(n)).fold((f32::MAX, f32::MIN), |(l, h), x| (l.min(x), h.max(x)));
        amax - 0.05 > bmin && bmax - 0.05 > amin
    })
}

fn main() {
    let w = driftlight::sim::gen::new_world(1);
    let atlas = driftlight::gfx::atlas::bake_atlas(&driftlight::gfx::materials::Mat::all());
    let tol: f32 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(0.08);
    let kinds = [StationKind::Hub, StationKind::Refinery, StationKind::Shipyard, StationKind::Farm, StationKind::Foundry, StationKind::Outpost, StationKind::Den];
    let keys: Vec<ModelKey> = kinds.iter().flat_map(|&k| (0..6u16).map(move |f| ModelKey::Station(k, FactionId(f))))
        .chain([ModelKey::Gate, ModelKey::AccelGate])
        .chain(FacilityKind::ALL.iter().map(|&k| ModelKey::Facility(k)))
        .collect();
    for key in keys {
        let t = tris(key, &w, &atlas.info);
        let bones: Vec<u8> = build(key, &w.galaxy).parts.iter().map(|p| p.bone).collect();
        let planes: Vec<(Vec3, f32, f32)> = t.iter().map(|(p, _)| {
            let c = (p[1] - p[0]).cross(p[2] - p[0]);
            let n = c.normalize_or_zero();
            (n, n.dot(p[0]), c.length() * 0.5)
        }).collect();
        let mut hits = vec![];
        for i in 0..t.len() {
            if planes[i].2 < 0.5 { continue; }
            for j in i + 1..t.len() {
                let (ni, di, _) = planes[i];
                let (nj, dj, aj) = planes[j];
                if aj < 0.5 || t[i].1 == t[j].1 || bones[t[i].1 as usize] != bones[t[j].1 as usize] || ni.dot(nj) < 0.999 || (di - dj).abs() > tol { continue; }
                let u = ni.any_orthonormal_vector();
                let v = ni.cross(u);
                let pr = |p: &[Vec3; 3]| p.map(|q| Vec2::new(q.dot(u), q.dot(v)));
                if overlap(pr(&t[i].0), pr(&t[j].0)) {
                    hits.push(((t[i].1, t[j].1), t[i].0[0], (di - dj).abs(), planes[i].2.min(aj)));
                }
            }
        }
        if !hits.is_empty() {
            let m = build(key, &w.galaxy);
            let mut pairs: std::collections::BTreeMap<(u32, u32), (usize, f32, Vec3)> = Default::default();
            for h in &hits {
                let e = pairs.entry(h.0).or_insert((0, 0.0, h.1));
                e.0 += 1;
                e.1 += h.3;
            }
            println!("{key:?}: {} part pairs", pairs.len());
            for ((a, b), (n, area, at)) in pairs.iter().take(12) {
                let desc = |i: u32| {
                    let p = &m.parts[i as usize];
                    let (lo, hi) = p.shape.points.iter().fold((Vec3::MAX, Vec3::MIN), |(l, h), q| (l.min(*q), h.max(*q)));
                    format!("#{i} {:?} bone{} [{:.1},{:.1},{:.1}]..[{:.1},{:.1},{:.1}] r{}", p.mat, p.bone, lo.x, lo.y, lo.z, hi.x, hi.y, hi.z, p.round)
                };
                println!("  {n} tris {area:.0}m2 at {at:.1?}: {} | {}", desc(*a), desc(*b));
            }
        }
    }
}
