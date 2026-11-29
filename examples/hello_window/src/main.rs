//! Technology probe: window, depth buffer, lit cube and an orbit camera.
//! Run with `cargo run -p hello_window` from C:\Work\REngine.

use rengine::prelude::{CameraUniform, Draw, Frame, Mat4, Mesh, Quat, Renderer, Vec3};
use std::sync::Arc;
use std::time::Instant;
use winit::event::{Event, WindowEvent};
use winit::event_loop::{ControlFlow, EventLoop};
use winit::window::WindowBuilder;

fn main() {
    let event_loop = EventLoop::new().expect("event loop creation failed");
    let window = Arc::new(
        WindowBuilder::new()
            .with_title("REngine — lit cube")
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
    let start = Instant::now();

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
                let elapsed = start.elapsed().as_secs_f32();
                let config = renderer.config();
                let aspect = config.width as f32 / config.height.max(1) as f32;
                let eye = Vec3::new(0.0, 1.4, 4.0);
                let view_proj = Mat4::perspective(1.05, aspect, 0.1, 100.0)
                    * Mat4::look_at(eye, Vec3::ZERO, Vec3::UP);
                let spin = Quat::from_axis_angle(Vec3::UP, elapsed);
                let tilt = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), 0.35);
                let model = Mat4::IDENTITY * (spin * tilt).to_mat4();

                renderer.render(&Frame {
                    camera: CameraUniform {
                        view_proj,
                        position: eye,
                        light: [-0.4, 1.0, 0.6, 0.85],
                    },
                    draws: vec![Draw {
                        mesh: cube,
                        model,
                        color: [0.25, 0.55, 1.0, 1.0],
                    }],
                });
            }
            _ => {}
        })
        .expect("event loop stopped with an error");
}
