//! 3D scene components. ECS data only — no GPU types leak in here.

use rengine_core::{Mat4, Quat, Vec3};

#[derive(Clone, Debug, PartialEq)]
pub struct Name(pub String);

impl Default for Name {
    fn default() -> Self {
        Self("Entity".to_string())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Velocity {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rotator {
    pub radians_per_second: f32,
}

impl Default for Rotator {
    fn default() -> Self {
        Self {
            radians_per_second: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform3D {
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Default for Transform3D {
    fn default() -> Self {
        Self {
            translation: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::new(1.0, 1.0, 1.0),
        }
    }
}

impl Transform3D {
    pub fn new(translation: Vec3, rotation: Quat, scale: Vec3) -> Self {
        Self {
            translation,
            rotation,
            scale,
        }
    }

    pub fn at(x: f32, y: f32, z: f32) -> Self {
        Self {
            translation: Vec3::new(x, y, z),
            ..Self::default()
        }
    }

    pub fn matrix(self) -> Mat4 {
        Mat4::translation(self.translation.x, self.translation.y, self.translation.z)
            * self.rotation.to_mat4()
            * Mat4::scaling(self.scale.x, self.scale.y, self.scale.z)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera3D {
    pub fov_y: f32,
    pub near: f32,
    pub far: f32,
}

impl Default for Camera3D {
    fn default() -> Self {
        Self {
            fov_y: std::f32::consts::FRAC_PI_3,
            near: 0.1,
            far: 100.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MeshRenderer {
    /// Handle returned by `Renderer::upload_mesh`.
    pub mesh: usize,
    pub color: [f32; 4],
    /// Texture handle; 0 is the built-in white texture.
    pub texture: usize,
    /// Source model file, kept for re-import on scene load.
    pub model: Option<String>,
    /// Source texture file, kept for re-import on scene load.
    pub texture_path: Option<String>,
}

impl MeshRenderer {
    pub fn new(mesh: usize, color: [f32; 4]) -> Self {
        Self {
            mesh,
            color,
            texture: 0,
            model: None,
            texture_path: None,
        }
    }

    pub fn with_texture(mut self, texture: usize) -> Self {
        self.texture = texture;
        self
    }

    pub fn with_texture_path(mut self, path: impl Into<String>) -> Self {
        self.texture_path = Some(path.into());
        self
    }

    pub fn with_model(mut self, path: impl Into<String>) -> Self {
        self.model = Some(path.into());
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light3D {
    /// Points toward the light source.
    pub direction: Vec3,
    pub intensity: f32,
}

impl Default for Light3D {
    fn default() -> Self {
        Self {
            direction: Vec3::new(-0.4, 1.0, 0.6),
            intensity: 0.85,
        }
    }
}
