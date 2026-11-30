//! REngine Editor — Unity-like shell over the same App used by games.
//! Run with `cargo run -p rengine_editor`.

mod components;
mod editor;
mod history;
mod registry;

use editor::Editor;
use rengine::prelude::Renderer;
use std::path::PathBuf;
use std::sync::Arc;
use winit::event::{Event, WindowEvent};
use winit::event_loop::{ControlFlow, EventLoop};
use winit::raw_window_handle::HasDisplayHandle;
use winit::window::WindowBuilder;

fn main() {
    let project_dir = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Work\REngineProjects\Sandbox"));
    let project_name = project_dir
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| "Sandbox".to_string());

    let event_loop = EventLoop::new().expect("event loop creation failed");
    let window = Arc::new(
        WindowBuilder::new()
            .with_title(format!("REngine Editor — {project_name}"))
            .with_inner_size(winit::dpi::LogicalSize::new(1280u32, 720u32))
            .build(&event_loop)
            .expect("window creation failed"),
    );

    let renderer = match Renderer::new(window.clone()) {
        Ok(renderer) => renderer,
        Err(error) => {
            eprintln!("[rengine] {error}");
            return;
        }
    };

    let format = renderer.config().format;
    let max_texture_side = renderer.device().limits().max_texture_dimension_2d as usize;
    let egui_ctx = egui::Context::default();
    let egui_state = egui_winit::State::new(
        egui_ctx.clone(),
        egui::ViewportId::ROOT,
        &*window as &dyn HasDisplayHandle,
        None,
        Some(max_texture_side),
    );
    let egui_renderer = egui_wgpu::Renderer::new(renderer.device(), format, None, 1);

    if let Err(error) = std::fs::create_dir_all(project_dir.join("scenes")) {
        eprintln!("[rengine] cannot create project folder: {error}");
        return;
    }

    let mut editor = Editor::new(egui_state, egui_renderer, renderer, project_dir);

    event_loop.set_control_flow(ControlFlow::Poll);
    event_loop
        .run(move |event, elwt| match event {
            Event::WindowEvent { event, .. } => {
                editor.on_gizmo_event(&window, &event);
                let _consumed = editor.on_window_event(&window, &event);
                if let WindowEvent::Resized(size) = &event {
                    editor.renderer.resize(size.width, size.height);
                }
                if matches!(event, WindowEvent::CloseRequested) {
                    elwt.exit();
                }
            }
            Event::AboutToWait => {
                editor.tick();
                let pixels_per_point = window.scale_factor() as f32;
                let raw_input = editor.take_input(&window);
                let full_output = egui_ctx.run(raw_input, |ctx| editor.ui(ctx));
                editor.handle_output(&window, full_output.platform_output);
                let paint_jobs = egui_ctx.tessellate(full_output.shapes, pixels_per_point);
                editor.set_paint(paint_jobs, full_output.textures_delta);
                editor.render_frame(pixels_per_point);
            }
            _ => {}
        })
        .expect("event loop stopped with an error");
}
