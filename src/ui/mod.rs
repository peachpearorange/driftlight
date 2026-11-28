//! The interface, Elm-style: `view` renders a world to widgets, `update`
//! applies a message, and `input` turns raw events into messages.

pub mod camera;
pub mod input;
pub mod map;
pub mod msg;
pub mod update;
pub mod view;
pub mod widgets;

use crate::fp::Pipe;
use crate::sim::world::World;

// DECISION elm-ui [deliberate]: The UI is Elm-shaped: input becomes messages, `update` applies each message to the world, `view` draws the world as widgets, and then the sim steps.
//   why: every screen and every player action is a pure function, testable without a window.
/// One frame of gameplay: messages, piloting, then `n` fixed sim steps.
pub fn frame(w: World, input: &input::Input, msgs: Vec<msg::Msg>, steps: usize, dt: f32) -> World {
    let w = w.fold_in(msgs, update::update).pipe(|w| input::pilot(w, input)).pipe(|w| map::animate(w, dt * steps.max(1) as f32));
    // The targeting computer slows time to a crawl.
    let dt = if w.view.tacs.is_some() { dt * crate::sim::world::TACS_TIME } else { dt };
    (0..steps).fold(w, |w, _| crate::sim::step::step(w, dt))
}
