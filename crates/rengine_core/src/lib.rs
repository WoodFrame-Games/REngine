//! Base types shared by every REngine crate. No external dependencies.

pub mod error;
pub mod id;
pub mod math;
pub mod time;

pub use error::{Error, Result};
pub use id::Entity;
pub use math::{Mat4, Quat, Vec2, Vec3};
pub use time::Time;
