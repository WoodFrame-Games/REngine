//! Turn the ECS world into one render frame. No global state, no locks.

use crate::components::{Camera3D, Light3D, MeshRenderer, Transform3D};
use rengine_core::{Mat4, Vec3};
use rengine_ecs::World;
use rengine_render::{CameraUniform, Draw, Frame};

pub fn collect_frame(world: &World, aspect: f32) -> Frame {
    let (view_proj, position) = match world.query_two::<Transform3D, Camera3D>().next() {
        Some((_, transform, camera)) => {
            let eye = transform.translation;
            let forward = transform.rotation.mul_vec3(Vec3::FORWARD);
            let up = transform.rotation.mul_vec3(Vec3::UP);
            let projection = Mat4::perspective(camera.fov_y, aspect, camera.near, camera.far);
            (projection * Mat4::look_at(eye, eye + forward, up), eye)
        }
        None => (Mat4::IDENTITY, Vec3::ZERO),
    };

    let (light, light_position) = match world.query_two::<Transform3D, Light3D>().next() {
        Some((_, transform, value)) => {
            // Direction follows the light's actual position relative to the
            // scene centre, so shading and shadows stay in sync when it moves.
            let from_position = transform.translation.normalize();
            let direction = if from_position.length() > 0.001 {
                from_position
            } else {
                value.direction.normalize()
            };
            (
                [direction.x, direction.y, direction.z, value.intensity],
                transform.translation,
            )
        }
        None => {
            let default = CameraUniform::default();
            (default.light, default.light_position)
        }
    };

    let draws = world
        .query_two::<Transform3D, MeshRenderer>()
        .map(|(_, transform, renderer)| {
            Draw::new(renderer.mesh, transform.matrix(), renderer.color)
                .with_texture(renderer.texture)
        })
        .collect();

    Frame {
        camera: CameraUniform {
            view_proj,
            position,
            light,
            light_position,
        },
        draws,
    }
}

#[cfg(test)]
mod tests {
    use super::collect_frame;
    use crate::components::{Camera3D, Light3D, MeshRenderer, Transform3D};
    use rengine_ecs::World;

    #[test]
    fn collects_camera_light_and_draws() {
        let mut world = World::new();
        let camera = world.spawn();
        world
            .insert(camera, Transform3D::at(0.0, 2.0, 6.0))
            .unwrap();
        world.insert(camera, Camera3D::default()).unwrap();
        world.insert(camera, Light3D::default()).unwrap();

        let cube = world.spawn();
        world.insert(cube, Transform3D::default()).unwrap();
        world
            .insert(cube, MeshRenderer::new(0, [1.0, 0.5, 0.2, 1.0]))
            .unwrap();

        let frame = collect_frame(&world, 16.0 / 9.0);
        assert_eq!(frame.draws.len(), 1);
        assert_eq!(frame.camera.position.y, 2.0);
        assert_ne!(frame.camera.view_proj, rengine_core::Mat4::IDENTITY);
    }
}
