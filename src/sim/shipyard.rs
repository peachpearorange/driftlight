//! Buying ships. Your old hull is taken in part-exchange.

use super::data::*;
use super::world::*;
use glam::Vec3;

pub fn trade_in(s: &Ship) -> i64 {
    s.stats().price / 2
}

pub fn quote(w: &World, station: Id, class: ShipClass) -> Result<i64, String> {
    let st = w.stations.get(&station).ok_or("no station")?;
    let me = w.player_ship().ok_or("no ship")?;
    let spec = class.stats();
    if me.class == class {
        return Err("You already fly one.".into());
    }
    if !st.kind.sells_ships().contains(&class) {
        return Err("Not sold here.".into());
    }
    if w.player.standing(st.faction) < spec.rep_req {
        return Err(format!("Needs {:.0} standing with {}.", spec.rep_req, st.faction.short()));
    }
    Ok(spec.price - trade_in(me))
}

pub fn buy(w: World, station: Id, class: ShipClass) -> World {
    match quote(&w, station, class) {
        Err(e) => w.note(e, Vec3::new(1.0, 0.5, 0.4)),
        Ok(cost) if cost > w.player.credits => w.note("Insufficient credits.", Vec3::new(1.0, 0.5, 0.4)),
        Ok(cost) => {
            let spec = class.stats();
            let pid = w.player.ship;
            // Cargo that no longer fits is left on the dock (sold at a pittance).
            let w = w.with_ship(pid, |s| {
                let mut room = spec.cargo;
                let cargo = s.cargo.iter().filter_map(|(&c, &n)| {
                    let keep = n.min(room);
                    room -= keep;
                    (keep > 0).then_some((c, keep))
                }).collect();
                Ship { class, hull: spec.hull, shield: spec.shield, cargo, ..s }
            });
            let crew: im::Vector<CrewMember> = w.player.crew.iter().take(spec.crew as usize).cloned().collect();
            let left = w.player.crew.len() - crew.len();
            let w = w.credit(-cost).with_player(|p| Player { crew, ..p });
            let w = if left > 0 { w.note(format!("{} crew had no bunk and stayed behind.", left), Vec3::new(1.0, 0.7, 0.4)) } else { w };
            w.note(format!("Took delivery of a {}. {}", spec.name, spec.blurb), Vec3::new(0.5, 1.0, 0.6))
        }
    }
}
