//! 3D demo: lit cube over a ground plane, driven entirely by ECS components.
//! Run with `cargo run -p hello_3d` from C:\Work\REngine.

use rengine::prelude::{
    collect_frame, App, Camera3D, Entity, Light3D, Mesh, MeshRenderer, Quat, Renderer, Transform3D,
    Vec3,
};
use std::sync::Arc;
use winit::event::{Event, WindowEvent};
use winit::event_loop::{ControlFlow, EventLoop};
use winit::window::WindowBuilder;

#[derive(Clone, Copy)]
struct Spin(f32);

fn main() {
    let event_loop = EventLoop::new().expect("event loop creation failed");
    let window = Arc::new(
        WindowBuilder::new()
            .with_title("REngine — 3D scene")
            .with_inner_size(winit::dpi::LogicalSize::new(960u32, 540u32))
            .build(&event_loop)
            .expect("window creation failed"),
    );

    let mut renderer = match Renderer::new(window.clone()) {
        Ok(renderer) => renderer,
        Err(error) => {
            eprintln!("[rengine] {error}");
            return;
        }
    };
    let cube = renderer.upload_mesh(&Mesh::cube());
    let plane = renderer.upload_mesh(&Mesh::plane(1.0));

    let mut app = App::new();
    app.add_system(|ctx| {
        let delta = ctx.time.delta_seconds();
        let turns: Vec<(Entity, Quat)> = ctx
            .world
            .query_one::<Spin>()
            .map(|(entity, spin)| (entity, Quat::from_axis_angle(Vec3::UP, spin.0 * delta)))
            .collect();
        for (entity, turn) in turns {
            if let Some(transform) = ctx.world.get_mut::<Transform3D>(entity) {
                transform.rotation = turn * transform.rotation;
            }
        }
    });

    let ground = app.world_mut().spawn();
    app.world_mut()
        .insert(
            ground,
            Transform3D::new(Vec3::ZERO, Quat::IDENTITY, Vec3::new(8.0, 1.0, 8.0)),
        )
        .unwrap();
    app.world_mut()
        .insert(ground, MeshRenderer::new(plane, [0.16, 0.19, 0.23, 1.0]))
        .unwrap();

    let cube_entity = app.world_mut().spawn();
    app.world_mut()
        .insert(cube_entity, Transform3D::at(0.0, 0.5, 0.0))
        .unwrap();
    app.world_mut()
        .insert(cube_entity, MeshRenderer::new(cube, [0.35, 0.65, 1.0, 1.0]))
        .unwrap();
    app.world_mut().insert(cube_entity, Spin(0.9)).unwrap();

    let camera = app.world_mut().spawn();
    app.world_mut()
        .insert(
            camera,
            Transform3D::new(
                Vec3::new(0.0, 2.0, 6.5),
                Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), -0.28),
                Vec3::new(1.0, 1.0, 1.0),
            ),
        )
        .unwrap();
    app.world_mut().insert(camera, Camera3D::default()).unwrap();

    let light = app.world_mut().spawn();
    app.world_mut().insert(light, Light3D::default()).unwrap();

    event_loop.set_control_flow(ControlFlow::Poll);
    event_loop
        .run(move |event, elwt| match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => elwt.exit(),
            Event::WindowEvent {
                event: WindowEvent::Resized(size),
                ..
            } => renderer.resize(size.width, size.height),
            Event::AboutToWait => {
                app.tick();
                let config = renderer.config();
                let aspect = config.width as f32 / config.height.max(1) as f32;
                renderer.render(&collect_frame(app.world(), aspect));
            }
            _ => {}
        })
        .expect("event loop stopped with an error");
}
