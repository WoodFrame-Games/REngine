//! REngine facade. `use rengine::prelude::*` is the intended entry point.

pub use rengine_app as app;
pub use rengine_core as core;
pub use rengine_ecs as ecs;
#[cfg(feature = "render")]
pub use rengine_render as render;

pub mod prelude {
    pub use rengine_app::{App, AppContext, Commands, HeadlessRunner, Plugin, Runner};
    pub use rengine_core::{Entity, Mat4, Quat, Time, Vec3};
    pub use rengine_ecs::{Component, World};
    #[cfg(feature = "render")]
    pub use rengine_render::Renderer;
}
