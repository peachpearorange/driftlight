//! Driftlight — a sandbox space sim.
//!
//! Architecture in one breath: `content` declares models and materials as
//! values; `sim` evolves an immutable `World` by folding pure systems over it;
//! `ui` is an Elm-style `view: &World -> Widgets` / `update: (World, Msg) -> World`;
//! `render` (the only impure module besides `main`) draws a `&World`.

// DECISION world-is-a-value [deliberate]: The whole game state is one `World` value passed by ownership: each system takes it and returns the next one, so a frame is a fold of systems over it. Only `main` holds state and only `render` touches the GPU.
//   why: every system can be tested and reasoned about in isolation, and whole player journeys run headless in tests.
//   alt: an ECS or shared mutable game objects.
// DECISION std-collections [deliberate]: The world is built from plain std collections (`BTreeMap`, `BTreeSet`, `Vec`), not persistent ones; a system that owns the world edits it in place.
//   why: ownership passing doesn't need structural sharing, since the old world is never kept. Sorted maps keep iteration order, and so the simulation, deterministic.
//   alt: persistent collections (`im`/`imbl`), which would make snapshots cheap for undo, replays, rollback or simulating ahead.
pub mod content;
pub mod fp;
pub mod geom;
pub mod gfx;
pub mod rng;
pub mod render;
pub mod sim;
pub mod tweak;
pub mod ui;
