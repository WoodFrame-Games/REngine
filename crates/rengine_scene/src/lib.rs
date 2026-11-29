//! Scene layer: ECS components and frame extraction for 3D rendering.

pub mod components;
pub mod frame;
pub mod scene_file;

pub use components::{Camera3D, Light3D, MeshRenderer, Name, Rotator, Transform3D, Velocity};
pub use frame::collect_frame;
pub use scene_file::{demo_scene, load_scene, save_scene, ProjectFile, SceneFile};
