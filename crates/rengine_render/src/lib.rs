//! Thin GPU layer. Owns the wgpu device, swap chain, depth target and the
//! lit-mesh pipeline shared by games and the editor.

mod mesh;
mod renderer;

pub use mesh::{gizmo, GpuMesh, Mesh, Vertex};
pub use renderer::{CameraUniform, Draw, Frame, GizmoDraw, Renderer, MAX_DRAWS, SHADOW_SIZE};
