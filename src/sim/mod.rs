//! The simulation: pure functions over an immutable `World`.

pub mod ai;
pub mod boarding;
pub mod combat;
pub mod crew;
pub mod data;
pub mod demo;
pub mod design;
pub mod economy;
pub mod events;
pub mod faction;
pub mod fleets;
pub mod flight;
pub mod gen;
pub mod industry;
pub mod life;
pub mod missions;
pub mod modules;
pub mod names;
pub mod salvage;
pub mod nav;
pub mod shipyard;
pub mod sites;
pub mod spawn;
pub mod step;
pub mod tacs;
pub mod workshop;
pub mod world;

pub use world::World;
