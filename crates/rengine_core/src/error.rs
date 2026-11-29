use crate::id::Entity;
use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// Entity was despawned or belongs to another world.
    InvalidEntity(Entity),
    /// Requested component type is not attached to the entity.
    MissingComponent(&'static str),
    /// GPU device or surface could not be created.
    RendererInit(String),
    /// Swap chain needs to be reconfigured before the next frame.
    SurfaceLost,
    /// Invalid engine configuration value.
    Config(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidEntity(e) => write!(f, "invalid entity {}:{}", e.index(), e.generation()),
            Self::MissingComponent(name) => write!(f, "missing component `{name}`"),
            Self::RendererInit(msg) => write!(f, "renderer init failed: {msg}"),
            Self::SurfaceLost => write!(f, "surface lost; reconfigure required"),
            Self::Config(msg) => write!(f, "invalid config: {msg}"),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;
