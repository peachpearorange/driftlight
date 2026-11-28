// Finds ship parts that float free of the rest: connected components of parts
// whose convex hulls come within `tol` of touching. `cargo run --release --example gaps`
use driftlight::content::{build, ModelKey};
use driftlight::geom::hull::convex_hull;
use driftlight::sim::data::*;
use glam::Vec3;

fn sdf(h: &driftlight::geom::hull::Hull, p: Vec3) -> f32 {
    (0..h.tris.len()).map(|t| h.normal(t).dot(p - h.verts[h.tris[t][0] as usize])).fold(f32::MIN, f32::max)
}

fn main() {
    let w = driftlight::sim::gen::new_world(1);
    let n: u32 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(200);
    let mut bad = 0;
    let only: Option<u32> = std::env::args().nth(2).and_then(|s| s.parse().ok());
    for i in 0..n {
        if only.is_some_and(|o| o != i) { continue; }
        let k = DesignKey { faction: FactionId((i % 40) as u16), role: Role::ALL[i as usize % 6], tier: (i % 3) as u8, seed: i * 7919 };
        let m = build(ModelKey::Ship(k), &w.galaxy);
        let hulls: Vec<_> = m.parts.iter().map(|p| convex_hull(&p.shape.points)).collect();
        let scale = m.parts.iter().flat_map(|p| p.shape.points.iter()).fold(0.0f32, |a, p| a.max(p.length()));
        let tol = scale * std::env::args().nth(3).and_then(|s| s.parse().ok()).unwrap_or(0.01f32);
        // Sample points: vertices and edge midpoints of each part.
        let samples: Vec<Vec<Vec3>> = hulls.iter().map(|h| match h {
            Some(h) => h.verts.iter().copied().chain(h.tris.iter().map(|t| { let v = t.map(|i| h.verts[i as usize]); (v[0] + v[1] + v[2]) / 3.0 })).collect(),
            None => vec![],
        }).collect();
        let boxes: Vec<(Vec3, Vec3)> = samples.iter().map(|v| v.iter().fold((Vec3::splat(1e9), Vec3::splat(-1e9)), |(l, h), p| (l.min(*p), h.max(*p)))).collect();
        let np = m.parts.len();
        let mut comp: Vec<usize> = (0..np).collect();
        fn find(c: &mut Vec<usize>, i: usize) -> usize { if c[i] != i { let r = find(c, c[i]); c[i] = r; } c[i] }
        for a in 0..np {
            for b in a + 1..np {
                let (Some(ha), Some(hb)) = (&hulls[a], &hulls[b]) else { continue };
                if (boxes[a].0 - Vec3::splat(tol)).cmpgt(boxes[b].1).any() || (boxes[b].0 - Vec3::splat(tol)).cmpgt(boxes[a].1).any() { continue; }
                if find(&mut comp, a) == find(&mut comp, b) { continue; }
                let touch = samples[a].iter().any(|&p| sdf(hb, p) < tol) || samples[b].iter().any(|&p| sdf(ha, p) < tol);
                if touch { let (ra, rb) = (find(&mut comp, a), find(&mut comp, b)); comp[ra] = rb; }
            }
        }
        let mut roots: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
        for i in 0..np { if hulls[i].is_some() { let r = find(&mut comp, i); roots.entry(r).or_default().push(i); } }
        if roots.len() > 1 {
            bad += 1;
            let mut sizes: Vec<_> = roots.values().map(|v| v.len()).collect();
            sizes.sort();
            let small: Vec<String> = roots.values().filter(|v| v.len() < np / 2).take(3).map(|v| {
                let p = &m.parts[v[0]];
                let c = p.shape.points.iter().copied().sum::<Vec3>() / p.shape.points.len() as f32;
                format!("{}x{:?}@{:.0?}", v.len(), p.mat, c)
            }).collect();
            if only.is_some() {
                let main = roots.values().max_by_key(|v| v.len()).unwrap().clone();
                for v in roots.values().filter(|v| v.len() < main.len()) {
                    for &pi in v.iter().take(6) {
                        let p = &m.parts[pi];
                        let (lo, hi) = p.shape.points.iter().fold((Vec3::splat(1e9), Vec3::splat(-1e9)), |(l, h), q| (l.min(*q), h.max(*q)));
                        // distance from this part's samples to the main component
                        let d = samples[pi].iter().map(|&q| main.iter().filter_map(|&mi| hulls[mi].as_ref()).map(|h| sdf(h, q)).fold(f32::MAX, f32::min)).fold(f32::MAX, f32::min);
                        println!("  part {pi} {:?} r{} soft{} [{:.2?}..{:.2?}] gap {:.3}", p.mat, p.round, p.soft, lo, hi, d);
                    }
                    println!("  --");
                }
            }
            if bad <= 25 { println!("#{i} {:?} {} comps {:?} scale {:.0}: {}", k.role, roots.len(), sizes, scale, small.join(" ")); }
        }
    }
    println!("{bad} of {n} designs have floating parts");
}
