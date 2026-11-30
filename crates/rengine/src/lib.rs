//! REngine facade. `use rengine::prelude::*` is the intended entry point.

pub use rengine_app as app;
#[cfg(feature = "asset")]
pub use rengine_asset as asset;
pub use rengine_core as core;
pub use rengine_ecs as ecs;
#[cfg(feature = "render")]
pub use rengine_render as render;
#[cfg(feature = "scene")]
pub use rengine_scene as scene;

pub mod prelude {
    pub use rengine_app::{App, AppContext, Commands, HeadlessRunner, Plugin, Runner};
    pub use rengine_core::{Entity, Mat4, Quat, Time, Vec3};
    pub use rengine_ecs::{Component, World};
    #[cfg(feature = "render")]
    pub use rengine_render::{CameraUniform, Draw, Frame, GizmoDraw, Mesh, Renderer};
    #[cfg(feature = "scene")]
    pub use rengine_scene::{
        collect_frame, demo_scene, load_scene, save_scene, Camera3D, Light3D, MeshRenderer, Name,
        Rotator, SceneFile, Transform3D, Velocity,
    };
}
