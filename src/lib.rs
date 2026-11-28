//! Driftlight — a sandbox space sim.
//!
//! Architecture in one breath: `content` declares models and materials as
//! values; `sim` evolves an immutable `World` by folding pure systems over it;
//! `ui` is an Elm-style `view: &World -> Widgets` / `update: (World, Msg) -> World`;
//! `render` (the only impure module besides `main`) draws a `&World`.

// DECISION world-is-a-value [deliberate]: The whole game state is one immutable `World` value made of persistent collections. A frame is a fold of pure systems over it; only `main` holds state and only `render` touches the GPU.
//   why: every system can be tested and reasoned about in isolation, and whole player journeys run headless in tests.
//   alt: an ECS or mutable game objects, which are faster to write against but harder to test and replay.
pub mod content;
pub mod fp;
pub mod geom;
pub mod gfx;
pub mod rng;
pub mod render;
pub mod sim;
pub mod ui;
