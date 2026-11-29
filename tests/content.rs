//! Every model in the game bakes into a sane mesh.

use driftlight::content::{build, ModelKey};
use driftlight::gfx::atlas::bake_atlas;
use driftlight::gfx::materials::Mat;
use driftlight::gfx::mesh::bake_mesh;
use driftlight::sim::data::*;
use driftlight::sim::gen::new_world;
use driftlight::sim::world::CreatureKind;

#[test]
fn all_models_bake() {
    let atlas = bake_atlas(&Mat::all());
    let w = new_world(1);
    let mut keys = vec![ModelKey::Gate, ModelKey::Creature(CreatureKind::LumenRay), ModelKey::Creature(CreatureKind::VoidEel), ModelKey::Star(0), ModelKey::Planet(0, 0), ModelKey::Planet(0, 1)];
    // A few hundred designs across many generated factions, every role and tier.
    keys.extend((0..300u32).map(|i| ModelKey::Ship(DesignKey { faction: FactionId((i * 7) as u16 % 997), role: Role::ALL[i as usize % 6], tier: (i / 6 % 3) as u8, seed: i.wrapping_mul(2654435761) })));
    keys.extend([StationKind::Hub, StationKind::Refinery, StationKind::Shipyard, StationKind::Farm, StationKind::Foundry, StationKind::Outpost, StationKind::Den].map(|k| ModelKey::Station(k, w.galaxy.factions[0])));
    keys.extend(FacilityKind::ALL.map(ModelKey::Facility));
    keys.extend((0..8).flat_map(|v| [Commodity::Ore, Commodity::Ice, Commodity::Crystal].map(|c| ModelKey::Asteroid(v, c))));
    for k in keys {
        let t = std::time::Instant::now();
        let m = build(k, &w.galaxy);
        assert!(m.bones.len() <= 16, "{k:?} has {} bones", m.bones.len());
        let mesh = bake_mesh(&m, &atlas.info);
        // Mesh parts are their own surface; only convex parts need a hull.
        let hulls_ok = m.parts.iter().filter(|p| p.mesh.is_some() || driftlight::geom::convex_hull(&p.shape.points).is_some()).count();
        assert_eq!(hulls_ok, m.parts.len(), "{k:?}: degenerate hull");
        assert!(!mesh.verts.is_empty(), "{k:?} is empty");
        assert!(mesh.verts.iter().all(|v| v.pos.iter().all(|c| c.is_finite())));
        println!("{k:?}: {} parts, {} tris, {:?}", m.parts.len(), mesh.verts.len() / 3, t.elapsed());
    }
}
