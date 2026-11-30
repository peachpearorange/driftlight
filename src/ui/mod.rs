//! The interface, Elm-style: `view` renders a world to widgets, `update`
//! applies a message, and `input` turns raw events into messages.

pub mod camera;
pub mod input;
pub mod map;
pub mod msg;
pub mod radial;
pub mod tweaks;
pub mod update;
pub mod view;
pub mod widgets;

use crate::fp::Pipe;
use crate::sim::world::World;

// DECISION elm-ui [deliberate]: The UI is Elm-shaped: input becomes messages, `update` applies each message to the world, `view` draws the world as widgets, and then the sim steps.
//   why: every screen and every player action is a pure function, testable without a window.
/// One frame of gameplay: messages, piloting, then `n` fixed sim steps.
pub fn frame(w: World, input: &input::Input, msgs: Vec<msg::Msg>, steps: usize, dt: f32) -> World {
    let real = dt * steps.max(1) as f32;
    let w = w.fold_in(msgs, update::update).pipe(|w| input::pilot(w, input, real)).pipe(|w| map::animate(w, real)).pipe(|w| upkeep(w, real));
    // The targeting computer slows time to a crawl.
    let dt = if w.view.tacs.is_some() { dt * crate::tweak::tweaks().tacs.time_scale } else { dt };
    (0..steps).fold(w, |w, _| crate::sim::step::step(w, dt))
}

/// Interface housekeeping each frame: radial menus unfold (and close when
/// you leave the screen they were on), direct control ends off the flight
/// screen, and the autopilot docks when it has brought you to a station
/// you asked to dock at.
fn upkeep(w: World, real_dt: f32) -> World {
    use crate::sim::world::{Mode, Radial, Target, View};
    let flying = w.view.mode == Mode::Flight;
    let w = match w.view.radial {
        Some(r) if matches!(w.view.mode, Mode::Flight | Mode::Map) => w.with_view(|v| View { radial: Some(Radial { age: r.age + real_dt, ..r }), ..v }),
        Some(_) => w.with_view(|v| View { radial: None, ..v }),
        None => w,
    };
    let w = if !flying && w.view.mouse_steer { update::update(w, msg::Msg::Direct(false)) } else { w };
    if !w.view.dock_on_arrival || !flying || w.view.autopilot {
        return if w.view.dock_on_arrival && !w.view.autopilot { w.with_view(|v| View { dock_on_arrival: false, ..v }) } else { w };
    }
    let here = update::nearest_station(&w).map(|s| s.id);
    let w = w.with_view(|v| View { dock_on_arrival: false, ..v });
    match w.view.target {
        Some(Target::Station(id)) if here == Some(id) => update::update(w, msg::Msg::Dock),
        _ => w,
    }
}
