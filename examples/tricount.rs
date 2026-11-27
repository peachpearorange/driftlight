// Triangles per material and rounding for one design (debugging budgets).
use driftlight::content::{build, ModelKey};
use driftlight::gfx::model::Model;
use driftlight::sim::data::*;
fn main() {
    let a: Vec<u64> = std::env::args().skip(1).map(|s| s.parse().unwrap()).collect();
    let roles = Role::ALL;
    let key = ModelKey::Ship(DesignKey { faction: FactionId(a[0] as u16), role: roles[a[1] as usize], tier: a[2] as u8, seed: a[3] as u32 });
    let w = driftlight::sim::gen::new_world(1);
    let m = build(key, &w.galaxy);
    let atlas = driftlight::gfx::atlas::bake_atlas(&driftlight::gfx::materials::Mat::all());
    let mut acc: std::collections::BTreeMap<String, (usize, usize)> = Default::default();
    for p in &m.parts {
        let one = Model { parts: vec![p.clone()], ..Model::new() };
        let t = driftlight::gfx::mesh::bake_mesh(&one, &atlas.info).verts.len() / 3;
        let k = format!("{:?} round={} n={}", p.mat, if p.round > 0.0 { "y" } else { "n" }, p.shape.points.len().min(40));
        let e = acc.entry(k).or_default();
        e.0 += 1;
        e.1 += t;
    }
    let mut v: Vec<_> = acc.into_iter().collect();
    v.sort_by_key(|x| std::cmp::Reverse(x.1 .1));
    for (k, (n, t)) in v.iter().take(15) {
        println!("{t:7} tris {n:4} parts  {k}");
    }
}
