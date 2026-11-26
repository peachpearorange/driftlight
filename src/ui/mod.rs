//! The interface, Elm-style: `view` renders a world to widgets, `update`
//! applies a message, and `input` turns raw events into messages.

pub mod camera;
pub mod input;
pub mod msg;
pub mod update;
pub mod view;
pub mod widgets;

use crate::fp::Pipe;
use crate::sim::world::World;

/// One frame of gameplay: messages, piloting, then `n` fixed sim steps.
pub fn frame(w: World, input: &input::Input, msgs: Vec<msg::Msg>, steps: usize, dt: f32) -> World {
    w.fold_in(msgs, update::update).pipe(|w| input::pilot(w, input)).pipe(|w| (0..steps).fold(w, |w, _| crate::sim::step::step(w, dt)))
}
