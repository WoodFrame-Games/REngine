//! Human-readable project and scene files (RON).

use crate::components::{Camera3D, Light3D, MeshRenderer, Name, Rotator, Transform3D, Velocity};
use rengine_core::{Quat, Vec3};
use rengine_ecs::World;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::fs;
use std::path::Path;

pub const SCENE_VERSION: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProjectFile {
    pub name: String,
    pub scene: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SceneFile {
    pub version: u32,
    pub entities: Vec<EntityData>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TransformData {
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CameraData {
    pub fov_y: f32,
    pub near: f32,
    pub far: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MeshData {
    /// Handle returned by `Renderer::upload_mesh` in the loader's upload order.
    pub mesh: usize,
    pub color: [f32; 4],
    pub texture: usize,
    pub texture_path: Option<String>,
    pub model: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LightData {
    pub direction: [f32; 3],
    pub intensity: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EntityData {
    pub name: Option<String>,
    pub transform: Option<TransformData>,
    pub camera: Option<CameraData>,
    pub mesh: Option<MeshData>,
    pub light: Option<LightData>,
    pub rotator: Option<f32>,
    pub velocity: Option<[f32; 2]>,
}

/// Default scene shared by the editor, the CLI template and tests.
/// Mesh handles follow the loader's upload order: 0 = cube, 1 = plane.
pub fn demo_scene(cube: usize, plane: usize) -> World {
    use crate::components::{Light3D, Rotator};
    use rengine_core::Quat;

    let mut world = World::new();
    let ground = world.spawn();
    world.insert(ground, Name("Ground".to_string())).ok();
    world
        .insert(
            ground,
            Transform3D::new(Vec3::ZERO, Quat::IDENTITY, Vec3::new(8.0, 1.0, 8.0)),
        )
        .ok();
    world
        .insert(ground, MeshRenderer::new(plane, [0.16, 0.19, 0.23, 1.0]))
        .ok();

    let positions = [(-1.0, 0.5, 0.0), (0.0, 0.5, 0.0), (1.0, 0.5, 0.0)];
    let colors = [
        [0.35, 0.65, 1.0, 1.0],
        [1.0, 0.45, 0.35, 1.0],
        [0.5, 0.9, 0.55, 1.0],
    ];
    for (index, (x, y, z)) in positions.into_iter().enumerate() {
        let entity = world.spawn();
        world
            .insert(entity, Name(format!("Cube {}", index + 1)))
            .ok();
        world.insert(entity, Transform3D::at(x, y, z)).ok();
        world
            .insert(entity, MeshRenderer::new(cube, colors[index]))
            .ok();
        world
            .insert(
                entity,
                Rotator {
                    radians_per_second: 0.4 + index as f32 * 0.3,
                },
            )
            .ok();
        if index % 2 == 0 {
            world.insert(entity, Velocity { x: 0.08, y: 0.04 }).ok();
        }
    }

    let camera = world.spawn();
    world.insert(camera, Name("Main Camera".to_string())).ok();
    world
        .insert(
            camera,
            Transform3D::new(
                Vec3::new(0.0, 2.0, 6.5),
                Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), -0.28),
                Vec3::new(1.0, 1.0, 1.0),
            ),
        )
        .ok();
    world.insert(camera, Camera3D::default()).ok();

    let light = world.spawn();
    world
        .insert(light, Name("Directional Light".to_string()))
        .ok();
    world.insert(light, Transform3D::at(-6.0, 14.0, 9.0)).ok();
    world.insert(light, Light3D::default()).ok();
    world
}

#[derive(Debug)]
pub enum SceneError {
    Io(std::io::Error),
    Ron(ron::error::SpannedError),
    UnsupportedVersion(u32),
}

impl fmt::Display for SceneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "scene IO error: {error}"),
            Self::Ron(error) => write!(f, "scene parse error: {error}"),
            Self::UnsupportedVersion(version) => {
                write!(f, "unsupported scene version {version}")
            }
        }
    }
}

impl std::error::Error for SceneError {}

impl From<std::io::Error> for SceneError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<ron::error::SpannedError> for SceneError {
    fn from(error: ron::error::SpannedError) -> Self {
        Self::Ron(error)
    }
}

pub fn save_scene(world: &World, path: &Path) -> Result<(), SceneError> {
    let mut scene = SceneFile {
        version: SCENE_VERSION,
        entities: Vec::new(),
    };

    for entity in world.entities() {
        scene.entities.push(EntityData {
            name: world.get::<Name>(entity).map(|name| name.0.clone()),
            transform: world.get::<Transform3D>(entity).map(|t| TransformData {
                position: t.translation.to_array(),
                rotation: [t.rotation.x, t.rotation.y, t.rotation.z, t.rotation.w],
                scale: [t.scale.x, t.scale.y, t.scale.z],
            }),
            camera: world.get::<Camera3D>(entity).map(|c| CameraData {
                fov_y: c.fov_y,
                near: c.near,
                far: c.far,
            }),
            mesh: world.get::<MeshRenderer>(entity).map(|m| MeshData {
                mesh: m.mesh,
                color: m.color,
                texture: m.texture,
                texture_path: m.texture_path.clone(),
                model: m.model.clone(),
            }),
            light: world.get::<Light3D>(entity).map(|l| LightData {
                direction: l.direction.to_array(),
                intensity: l.intensity,
            }),
            rotator: world.get::<Rotator>(entity).map(|r| r.radians_per_second),
            velocity: world.get::<Velocity>(entity).map(|v| [v.x, v.y]),
        });
    }

    let text = ron::ser::to_string_pretty(&scene, ron::ser::PrettyConfig::default())
        .map_err(|error| SceneError::Io(std::io::Error::other(error.to_string())))?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, text)?;
    Ok(())
}

pub fn load_scene(path: &Path) -> Result<World, SceneError> {
    let text = fs::read_to_string(path)?;
    let scene: SceneFile = ron::from_str(&text)?;
    if scene.version != SCENE_VERSION {
        return Err(SceneError::UnsupportedVersion(scene.version));
    }

    let mut world = World::new();
    for data in scene.entities {
        let entity = world.spawn();
        if let Some(name) = data.name {
            world.insert(entity, Name(name)).ok();
        }
        if let Some(t) = data.transform {
            world
                .insert(
                    entity,
                    Transform3D::new(
                        Vec3::new(t.position[0], t.position[1], t.position[2]),
                        Quat {
                            x: t.rotation[0],
                            y: t.rotation[1],
                            z: t.rotation[2],
                            w: t.rotation[3],
                        },
                        Vec3::new(t.scale[0], t.scale[1], t.scale[2]),
                    ),
                )
                .ok();
        }
        if let Some(c) = data.camera {
            world
                .insert(
                    entity,
                    Camera3D {
                        fov_y: c.fov_y,
                        near: c.near,
                        far: c.far,
                    },
                )
                .ok();
        }
        if let Some(m) = data.mesh {
            let mut renderer = MeshRenderer::new(m.mesh, m.color).with_texture(m.texture);
            if let Some(path) = m.texture_path.filter(|path| !path.is_empty()) {
                renderer = renderer.with_texture_path(path);
            }
            if let Some(path) = m.model.filter(|path| !path.is_empty()) {
                renderer = renderer.with_model(path);
            }
            world.insert(entity, renderer).ok();
        }
        if let Some(l) = data.light {
            world
                .insert(
                    entity,
                    Light3D {
                        direction: Vec3::new(l.direction[0], l.direction[1], l.direction[2]),
                        intensity: l.intensity,
                    },
                )
                .ok();
        }
        if let Some(speed) = data.rotator {
            world
                .insert(
                    entity,
                    Rotator {
                        radians_per_second: speed,
                    },
                )
                .ok();
        }
        if let Some(v) = data.velocity {
            world.insert(entity, Velocity { x: v[0], y: v[1] }).ok();
        }
    }
    Ok(world)
}

#[cfg(test)]
mod tests {
    use super::{load_scene, save_scene};
    use crate::components::{MeshRenderer, Name, Transform3D};
    use rengine_ecs::World;

    #[test]
    fn round_trip_scene() {
        let mut world = World::new();
        let entity = world.spawn();
        world.insert(entity, Name("Box".to_string())).unwrap();
        world
            .insert(entity, Transform3D::at(1.0, 2.0, 3.0))
            .unwrap();
        world
            .insert(entity, MeshRenderer::new(0, [1.0, 0.0, 0.0, 1.0]))
            .unwrap();

        let path = std::env::temp_dir().join("rengine_roundtrip.ron");
        save_scene(&world, &path).unwrap();
        let restored = load_scene(&path).unwrap();
        let restored_entity = restored.entities()[0];
        assert_eq!(restored.get::<Name>(restored_entity).unwrap().0, "Box");
        assert_eq!(
            restored
                .get::<Transform3D>(restored_entity)
                .unwrap()
                .translation
                .x,
            1.0
        );
        std::fs::remove_file(path).unwrap();
    }
}
