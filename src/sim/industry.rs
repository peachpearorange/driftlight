//! Player-owned production: build a facility, it fills, it sells.

use crate::fp::MapExt;
use super::data::*;
use super::economy::{adjust, bid};
use super::world::*;
use crate::fp::map_vals;
use glam::Vec3;

// DECISION facilities-orbit-stations [inferred]: Facilities are built at a station and spiral out around it, each further out than the last. (tweaks: industry.spiral_*)
crate::tweaks! {
    pub struct Tweaks {
        /// Angle between successive facilities around a station, radians.
        spiral_step: f32 = 1.1,
        /// Angle of the first facility, radians.
        spiral_start: f32 = 0.4,
        /// Height stagger between facilities, share of their distance.
        spiral_rise: f32 = 0.15,
        /// Distance of the first facility, in station radii.
        spiral_radius: f32 = 2.6,
        /// Each further facility sits this much farther out, m.
        spiral_spacing: f32 = 25.0,
        /// Seconds between facility sales.
        sale_every: f32 = 60.0,
    }
}
pub fn build(w: World, station: Id, kind: FacilityKind) -> World {
    let Some(st) = w.stations.get(&station).cloned() else { return w };
    let (_, _, cost, rep) = kind.spec();
    if w.player.credits < cost {
        return w.note("Insufficient credits for construction.", Vec3::new(1.0, 0.5, 0.4));
    }
    if w.player.standing(st.faction) < rep {
        return w.note(format!("{} won't license that here yet (need {:.0} standing).", st.faction.name(), rep), Vec3::new(1.0, 0.5, 0.4));
    }
    let (id, w) = w.fresh_id();
    let n = w.facilities.values().filter(|f| f.station == station).count() as f32;
    let t = crate::tweak::tweaks();
    let Tweaks { spiral_step, spiral_start, spiral_rise, spiral_radius, spiral_spacing, .. } = t.industry;
    let a = n * spiral_step + spiral_start;
    let pos = st.pos + Vec3::new(a.cos(), spiral_rise * (n % 3.0 - 1.0), a.sin()) * (crate::tweak::tweaks().world.station_radius * spiral_radius + n * spiral_spacing);
    let f = Facility { id, kind, system: st.system, station, pos, stock: 0.0, sold_total: 0, health: 1.0, defense: 0 };
    World { facilities: w.facilities.update(id, f), ..w }
        .credit(-cost)
        .note(format!("Construction complete: {} at {}.", kind.name(), st.name), Vec3::new(0.5, 1.0, 0.6))
}

// DECISION facility-income [inferred]: Facilities produce continuously and sell everything to their station once a minute at its buying price, with the income credited automatically. (tweak: industry.sale_every)
//   why: passive income without managing logistics; selling into the station's stock also lowers its price.
//   alt: let the player haul facility output to better markets.
/// Accumulate output continuously; sell to the parent station every minute.
pub fn run(w: World, dt: f32) -> World {
    let facilities = map_vals(w.facilities, |_, f| {
        if f.health > 0.0 {
            Facility { stock: f.stock + f.kind.spec().1 * dt, ..f }
        } else {
            f
        }
    });
    let t = w.timers.facility_sale + dt;
    let w = World { facilities, timers: Timers { facility_sale: t, ..w.timers }, ..w };
    if t < crate::tweak::tweaks().industry.sale_every {
        return w;
    }
    let sales: Vec<(Id, Id, Commodity, f32)> = w.facilities.values().map(|f| (f.id, f.station, f.kind.spec().0, f.stock.floor())).collect();
    let (w, income) = sales.into_iter().fold((w, 0i64), |(w, inc), (fid, sid, item, qty)| {
        let Some(st) = w.stations.get(&sid) else { return (w, inc) };
        let earned = bid(st, item) * qty as i64;
        let w = w
            .with_station(sid, |st| adjust(st, item, qty))
            .pipe_facility(fid, |f| Facility { stock: f.stock - qty, sold_total: f.sold_total + earned, ..f });
        (w, inc + earned)
    });
    let w = World { timers: Timers { facility_sale: 0.0, ..w.timers }, ..w };
    if income > 0 {
        w.credit(income).note(format!("Your facilities sold goods worth {} cr.", income), Vec3::new(0.9, 0.85, 0.5))
    } else {
        w
    }
}

trait FacilityExt {
    fn pipe_facility(self, id: Id, f: impl FnOnce(Facility) -> Facility) -> Self;
}

impl FacilityExt for World {
    fn pipe_facility(self, id: Id, f: impl FnOnce(Facility) -> Facility) -> World {
        let facilities = crate::fp::update(self.facilities, &id, f);
        World { facilities, ..self }
    }
}
