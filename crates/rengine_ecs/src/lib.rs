//! Sparse-set ECS. Deliberately small and dependency-free: the contract is
//! stable while the rest of the engine is being shaped.

mod world;

pub use rengine_core::Entity;
pub use world::{Component, World};
