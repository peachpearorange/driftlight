// Triangle counts across a spread of designs (checks the bevel budget).
use driftlight::content::{build, ModelKey};
use driftlight::sim::data::*;
fn main() {
    let w = driftlight::sim::gen::new_world(1);
    let atlas = driftlight::gfx::atlas::bake_atlas(&driftlight::gfx::materials::Mat::all());
    let mut v = vec![];
    for f in 0..24u16 {
        for &role in Role::ALL.iter() {
            let key = ModelKey::Ship(DesignKey { faction: FactionId(f), role, tier: (f % 3) as u8, seed: f as u32 * 7 });
            let m = build(key, &w.galaxy);
            v.push((driftlight::gfx::mesh::bake_mesh(&m, &atlas.info).verts.len() / 3, f, role));
        }
    }
    v.sort_by_key(|x| x.0);
    let n = v.len();
    println!("n={n} min={:?} median={} p90={} max={:?}", v[0], v[n / 2].0, v[n * 9 / 10].0, v[n - 1]);
}
