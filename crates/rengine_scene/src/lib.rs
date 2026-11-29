//! Scene layer: ECS components and frame extraction for 3D rendering.

pub mod components;
pub mod frame;

pub use components::{Camera3D, Light3D, MeshRenderer, Transform3D};
pub use frame::collect_frame;
