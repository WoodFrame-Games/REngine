//! Technology probe: a window, a GPU device and one triangle.
//! Run with `cargo run -p hello_window` from C:\Work\REngine.

use rengine::prelude::Renderer;
use std::sync::Arc;
use winit::event::{Event, WindowEvent};
use winit::event_loop::{ControlFlow, EventLoop};
use winit::window::WindowBuilder;

fn main() {
    let event_loop = EventLoop::new().expect("event loop creation failed");
    let window = Arc::new(
        WindowBuilder::new()
            .with_title("REngine — hello window")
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
            Event::WindowEvent {
                event: WindowEvent::RedrawRequested,
                ..
            } => renderer.render(),
            Event::AboutToWait => renderer.window().request_redraw(),
            _ => {}
        })
        .expect("event loop stopped with an error");
}
