//! Driftlight — a sandbox space sim.
//!
//! Architecture in one breath: `content` declares models and materials as
//! values; `sim` evolves an immutable `World` by folding pure systems over it;
//! `ui` is an Elm-style `view: &World -> Widgets` / `update: (World, Msg) -> World`;
//! `render` (the only impure module besides `main`) draws a `&World`.

pub mod content;
pub mod fp;
pub mod geom;
pub mod gfx;
pub mod rng;
pub mod render;
pub mod sim;
pub mod ui;
