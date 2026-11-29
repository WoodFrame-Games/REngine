//! Editor state: panels, history, play mode and the shared GPU frame.

use crate::history::History;
use crate::registry::ComponentRegistry;
use egui::epaint::textures::TexturesDelta;
use rengine::prelude::{
    collect_frame, demo_scene, load_scene, save_scene, App, Camera3D, Entity, Light3D, Mesh,
    MeshRenderer, Name, Quat, Renderer, Rotator, Transform3D, Vec3, Velocity, World,
};
use std::path::PathBuf;
use std::time::Instant;
use wgpu::SurfaceError;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::keyboard::{KeyCode, PhysicalKey};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Edit,
    Play,
    Paused,
}

#[derive(Debug)]
struct CameraInput {
    forward: i8,
    right: i8,
    up: i8,
    yaw: f32,
    pitch: f32,
    speed: f32,
    right_held: bool,
    last_cursor: Option<(f32, f32)>,
}

impl Default for CameraInput {
    fn default() -> Self {
        Self {
            forward: 0,
            right: 0,
            up: 0,
            yaw: 0.0,
            pitch: -0.28,
            speed: 3.0,
            right_held: false,
            last_cursor: None,
        }
    }
}

pub struct Editor {
    pub app: App,
    pub egui_state: egui_winit::State,
    pub egui_renderer: egui_wgpu::Renderer,
    pub renderer: Renderer,
    pub registry: ComponentRegistry,
    pub history: History,
    selected: Option<Entity>,
    mode: Mode,
    play_backup: Option<World>,
    paint_jobs: Vec<egui::epaint::ClippedPrimitive>,
    textures_delta: TexturesDelta,
    log: Vec<String>,
    dragging: bool,
    last_frame: Instant,
    fps: f32,
    fps_frames: u32,
    fps_elapsed: f32,
    project_dir: PathBuf,
    scene_path: PathBuf,
    camera_input: CameraInput,
}

impl Editor {
    pub fn new(
        egui_state: egui_winit::State,
        egui_renderer: egui_wgpu::Renderer,
        mut renderer: Renderer,
        project_dir: PathBuf,
    ) -> Self {
        let cube = renderer.upload_mesh(&Mesh::cube());
        let plane = renderer.upload_mesh(&Mesh::plane(1.0));
        let scene_path = project_dir.join("scenes").join("main.ron");

        let mut app = App::new();
        install_demo_systems(&mut app);
        let loaded = if scene_path.exists() {
            match load_scene(&scene_path) {
                Ok(world) => {
                    *app.world_mut() = world;
                    true
                }
                Err(error) => {
                    eprintln!("[rengine] failed to load {}: {error}", scene_path.display());
                    seed_scene(&mut app, cube, plane);
                    false
                }
            }
        } else {
            seed_scene(&mut app, cube, plane);
            false
        };

        let mut registry = ComponentRegistry::new();
        registry.register::<Name>();
        registry.register::<Transform3D>();
        registry.register::<Camera3D>();
        registry.register::<Light3D>();
        registry.register_with::<MeshRenderer>(|world, entity| {
            let _ = world.insert(entity, MeshRenderer::new(0, [1.0, 1.0, 1.0, 1.0]));
        });
        registry.register::<Velocity>();
        registry.register::<Rotator>();

        let mut editor = Self {
            app,
            egui_state,
            egui_renderer,
            renderer,
            registry,
            history: History::new(64),
            selected: None,
            mode: Mode::Edit,
            play_backup: None,
            paint_jobs: Vec::new(),
            textures_delta: TexturesDelta::default(),
            log: Vec::new(),
            dragging: false,
            last_frame: Instant::now(),
            fps: 0.0,
            fps_frames: 0,
            fps_elapsed: 0.0,
            project_dir,
            scene_path,
            camera_input: CameraInput::default(),
        };
        editor.history.reset(editor.app.world());
        editor.log.push(format!(
            "{} — {}",
            if loaded {
                "scene loaded"
            } else {
                "REngine editor ready"
            },
            editor.project_dir.display()
        ));
        editor
    }

    pub fn on_window_event(&mut self, window: &winit::window::Window, event: &WindowEvent) -> bool {
        let consumed = self.egui_state.on_window_event(window, event).consumed;
        let input = &mut self.camera_input;
        match event {
            WindowEvent::KeyboardInput { event: key, .. } => {
                let value = if key.state == ElementState::Pressed {
                    1
                } else {
                    -1
                };
                match key.physical_key {
                    PhysicalKey::Code(KeyCode::KeyW) => input.forward += value,
                    PhysicalKey::Code(KeyCode::KeyS) => input.forward -= value,
                    PhysicalKey::Code(KeyCode::KeyD) => input.right += value,
                    PhysicalKey::Code(KeyCode::KeyA) => input.right -= value,
                    PhysicalKey::Code(KeyCode::KeyE) => input.up += value,
                    PhysicalKey::Code(KeyCode::KeyQ) => input.up -= value,
                    _ => {}
                }
                input.forward = input.forward.clamp(-1, 1);
                input.right = input.right.clamp(-1, 1);
                input.up = input.up.clamp(-1, 1);
            }
            WindowEvent::Focused(false) => {
                input.forward = 0;
                input.right = 0;
                input.up = 0;
                input.right_held = false;
            }
            WindowEvent::MouseInput {
                button: MouseButton::Right,
                state,
                ..
            } => {
                input.right_held = *state == ElementState::Pressed;
                input.last_cursor = None;
            }
            WindowEvent::CursorMoved { position, .. } => {
                let current = (position.x as f32, position.y as f32);
                if input.right_held {
                    if let Some(previous) = input.last_cursor {
                        input.yaw -= (current.0 - previous.0) * 0.004;
                        input.pitch -= (current.1 - previous.1) * 0.004;
                        input.pitch = input.pitch.clamp(-1.5, 1.5);
                    }
                }
                input.last_cursor = Some(current);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let steps = match delta {
                    MouseScrollDelta::LineDelta(_, y) => *y,
                    MouseScrollDelta::PixelDelta(position) => position.y as f32 * 0.02,
                };
                input.speed = (input.speed * 1.1_f32.powf(steps)).clamp(0.2, 60.0);
            }
            _ => {}
        }
        consumed
    }

    pub fn take_input(&mut self, window: &winit::window::Window) -> egui::RawInput {
        self.egui_state.take_egui_input(window)
    }

    pub fn handle_output(&mut self, window: &winit::window::Window, output: egui::PlatformOutput) {
        self.egui_state.handle_platform_output(window, output);
    }

    pub fn set_paint(
        &mut self,
        paint_jobs: Vec<egui::epaint::ClippedPrimitive>,
        textures_delta: TexturesDelta,
    ) {
        self.paint_jobs = paint_jobs;
        self.textures_delta = textures_delta;
    }

    pub fn tick(&mut self) {
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_frame).as_secs_f32();
        self.last_frame = now;
        self.apply_camera_input(elapsed.min(0.1));
        self.fps_elapsed += elapsed;
        self.fps_frames += 1;
        if self.fps_elapsed >= 0.5 {
            self.fps = self.fps_frames as f32 / self.fps_elapsed;
            self.fps_frames = 0;
            self.fps_elapsed = 0.0;
        }

        if self.mode == Mode::Play {
            self.app.tick();
        }
    }

    pub fn ui(&mut self, ctx: &egui::Context) {
        if ctx.input(|input| input.key_pressed(egui::Key::Delete)) {
            if let Some(entity) = self.selected {
                self.delete_selected(entity);
            }
        }

        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Play").clicked() {
                    self.play();
                }
                if ui.button("Pause").clicked() {
                    self.pause();
                }
                if ui.button("Stop").clicked() {
                    self.stop();
                }
                ui.separator();
                let editing = self.mode == Mode::Edit;
                if ui
                    .add_enabled(
                        editing && self.history.can_undo(),
                        egui::Button::new("Undo"),
                    )
                    .clicked()
                {
                    let world = self.app.world_mut();
                    self.history.undo(world);
                }
                if ui
                    .add_enabled(
                        editing && self.history.can_redo(),
                        egui::Button::new("Redo"),
                    )
                    .clicked()
                {
                    let world = self.app.world_mut();
                    self.history.redo(world);
                }
                ui.separator();
                let save = ui.button("Save").clicked()
                    || ctx.input(|input| input.modifiers.ctrl && input.key_pressed(egui::Key::S));
                if save {
                    self.save_scene();
                }
                if ui.button("Load").clicked() {
                    self.load_scene();
                }
                ui.separator();
                ui.label(format!(
                    "{:?} | {:.0} FPS | {} entities",
                    self.mode,
                    self.fps,
                    self.app.world().alive_count()
                ));
            });
        });

        egui::SidePanel::left("hierarchy")
            .default_width(210.0)
            .show(ctx, |ui| {
                ui.heading("Hierarchy");
                ui.separator();
                if ui.button("+ Entity").clicked() {
                    let before = self.app.world().clone();
                    let entity = self.app.world_mut().spawn();
                    self.app
                        .world_mut()
                        .insert(entity, Name::default())
                        .unwrap();
                    self.app
                        .world_mut()
                        .insert(entity, Transform3D::default())
                        .unwrap();
                    self.selected = Some(entity);
                    self.history.checkpoint(&before);
                    self.log.push(format!("spawned entity #{}", entity.index()));
                }
                ui.separator();
                let entities = self.app.world().entities();
                for entity in entities {
                    let name = self
                        .app
                        .world()
                        .get::<Name>(entity)
                        .map(|name| name.0.clone())
                        .unwrap_or_else(|| format!("Entity {}", entity.index()));
                    let label = format!("{}  #{}", name, entity.index());
                    if ui
                        .selectable_label(self.selected == Some(entity), label)
                        .clicked()
                    {
                        self.selected = Some(entity);
                    }
                }
            });

        egui::SidePanel::right("inspector")
            .default_width(280.0)
            .show(ctx, |ui| {
                ui.heading("Inspector");
                ui.separator();
                let Some(entity) = self.selected else {
                    ui.label("Select an entity in Hierarchy");
                    return;
                };
                if !self.app.world().contains(entity) {
                    self.selected = None;
                    ui.label("Entity no longer exists");
                    return;
                }

                let before = self.app.world().clone();
                let types = self.app.world().component_types(entity);
                let mut changed = false;

                for type_id in types {
                    let name = self.registry.name_of(type_id).to_string();
                    egui::CollapsingHeader::new(name)
                        .default_open(true)
                        .show(ui, |ui| {
                            {
                                let registry = &self.registry;
                                let world = self.app.world_mut();
                                if registry.draw(world, entity, type_id, ui) {
                                    changed = true;
                                }
                            }
                            if ui.small_button("Remove").clicked() {
                                self.app.world_mut().remove_by_id(entity, type_id);
                                changed = true;
                            }
                        });
                }

                ui.menu_button("Add Component", |ui| {
                    let components: Vec<_> = self.registry.iter().collect();
                    for (type_id, name) in components {
                        if ui.button(name).clicked() {
                            let registry = &self.registry;
                            let world = self.app.world_mut();
                            registry.add(world, entity, type_id);
                            changed = true;
                            ui.close_menu();
                        }
                    }
                });

                if changed && !self.dragging && self.mode == Mode::Edit {
                    if self.history.can_undo() {
                        self.history.checkpoint(&before);
                    } else {
                        self.history.reset(&before);
                    }
                    self.dragging = true;
                }
            });

        egui::TopBottomPanel::bottom("console")
            .default_height(120.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.heading("Console");
                    if ui.button("Clear").clicked() {
                        self.log.clear();
                    }
                });
                egui::ScrollArea::vertical()
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        for line in &self.log {
                            ui.monospace(line);
                        }
                    });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::none())
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.heading("Game");
                    ui.label(format!("{:?}", self.mode));
                });
                let size = ui.available_size_before_wrap();
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                let painter = ui.painter_at(rect);
                painter.rect_stroke(
                    rect,
                    0.0,
                    egui::Stroke::new(1.0, egui::Color32::from_gray(60)),
                );
                let caption = self
                    .selected
                    .and_then(|entity| self.app.world().get::<Name>(entity))
                    .map(|name| name.0.clone())
                    .unwrap_or_else(|| "3D viewport".to_string());
                painter.text(
                    rect.min + egui::vec2(12.0, 10.0),
                    egui::Align2::LEFT_TOP,
                    caption,
                    egui::FontId::proportional(13.0),
                    egui::Color32::LIGHT_GRAY,
                );
            });

        if !ctx.input(|input| input.pointer.any_down()) {
            self.dragging = false;
        }
    }

    pub fn render_frame(&mut self, pixels_per_point: f32) {
        let (width, height) = {
            let config = self.renderer.config();
            (config.width.max(1), config.height.max(1))
        };

        let surface_texture = match self.renderer.surface().get_current_texture() {
            Ok(texture) => texture,
            Err(SurfaceError::Lost | SurfaceError::Outdated) => {
                self.renderer.resize(width, height);
                return;
            }
            Err(error) => {
                self.log.push(format!("swap chain error: {error:?}"));
                return;
            }
        };
        let view = surface_texture
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [width, height],
            pixels_per_point,
        };

        let scene = collect_frame(self.app.world(), width as f32 / height as f32);
        self.renderer.set_camera(scene.camera);

        let device = self.renderer.device();
        let queue = self.renderer.queue();
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("editor encoder"),
        });

        {
            let renderer = &mut self.egui_renderer;
            for (id, image) in &self.textures_delta.set {
                renderer.update_texture(device, queue, *id, image);
            }
        }
        let callbacks = {
            let renderer = &mut self.egui_renderer;
            renderer.update_buffers(device, queue, &mut encoder, &self.paint_jobs, &screen)
        };

        // Scene pass: clears color and depth, draws the 3D world.
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("editor scene pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.055,
                            g: 0.067,
                            b: 0.094,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: self.renderer.depth_view(),
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            self.renderer.draw_scene(&mut pass, &scene.draws);
        }

        // UI pass: loads color, no depth — egui has no depth state.
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("editor ui pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            self.egui_renderer
                .render(&mut pass, &self.paint_jobs, &screen);
        }

        for id in &self.textures_delta.free {
            self.egui_renderer.free_texture(id);
        }

        queue.submit(
            callbacks
                .into_iter()
                .chain(std::iter::once(encoder.finish())),
        );
        surface_texture.present();
    }

    /// Free-fly camera: WASD moves along view axes, QE moves vertically,
    /// right-drag looks around and the wheel changes speed.
    fn apply_camera_input(&mut self, delta: f32) {
        let camera = self
            .app
            .world()
            .query_one::<Camera3D>()
            .next()
            .map(|(entity, _)| entity);
        let Some(camera) = camera else {
            return;
        };

        let input = &self.camera_input;
        if let Some(transform) = self.app.world_mut().get_mut::<Transform3D>(camera) {
            step_camera(transform, input, delta);
        }
    }

    fn save_scene(&mut self) {
        match save_scene(self.app.world(), &self.scene_path) {
            Ok(()) => self
                .log
                .push(format!("saved {}", self.scene_path.display())),
            Err(error) => self.log.push(format!("save failed: {error}")),
        }
    }

    fn load_scene(&mut self) {
        match load_scene(&self.scene_path) {
            Ok(world) => {
                *self.app.world_mut() = world;
                self.selected = None;
                self.history.reset(self.app.world());
                self.log
                    .push(format!("loaded {}", self.scene_path.display()));
            }
            Err(error) => self.log.push(format!("load failed: {error}")),
        }
    }

    fn play(&mut self) {
        if self.mode == Mode::Edit {
            self.play_backup = Some(self.app.world().clone());
            self.history.reset(self.app.world());
        }
        self.mode = Mode::Play;
        self.log.push("Play".to_string());
    }

    fn pause(&mut self) {
        if self.mode == Mode::Play {
            self.mode = Mode::Paused;
            self.log.push("Paused".to_string());
        }
    }

    fn stop(&mut self) {
        if let Some(backup) = self.play_backup.take() {
            *self.app.world_mut() = backup;
        }
        self.mode = Mode::Edit;
        self.selected = None;
        self.history.reset(self.app.world());
        self.log.push("Stop — scene restored".to_string());
    }

    fn delete_selected(&mut self, entity: Entity) {
        let before = self.app.world().clone();
        if self.app.world_mut().despawn(entity) {
            self.history.checkpoint(&before);
            self.selected = None;
            self.log
                .push(format!("despawned entity #{}", entity.index()));
        }
    }
}

fn step_camera(transform: &mut Transform3D, input: &CameraInput, delta: f32) {
    let step = input.speed * delta;
    let yaw = Quat::from_axis_angle(Vec3::UP, input.yaw);
    let pitch = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), input.pitch);
    let rotation = yaw * pitch;

    let forward = rotation.mul_vec3(Vec3::FORWARD) * input.forward as f32 * step;
    let right = rotation.mul_vec3(Vec3::new(1.0, 0.0, 0.0)) * input.right as f32 * step;
    let vertical = Vec3::UP * input.up as f32 * step;

    transform.rotation = rotation;
    transform.translation = transform.translation + forward + right + vertical;
}

fn install_demo_systems(app: &mut App) {
    app.add_system(|ctx| {
        let delta = ctx.time.delta_seconds();
        let rotations: Vec<(Entity, Quat)> = ctx
            .world
            .query_one::<Rotator>()
            .map(|(entity, rotator)| {
                (
                    entity,
                    Quat::from_axis_angle(Vec3::UP, rotator.radians_per_second * delta),
                )
            })
            .collect();
        for (entity, turn) in rotations {
            if let Some(transform) = ctx.world.get_mut::<Transform3D>(entity) {
                transform.rotation = turn * transform.rotation;
            }
        }

        let motions: Vec<(Entity, f32, f32)> = ctx
            .world
            .query_one::<Velocity>()
            .map(|(entity, velocity)| (entity, velocity.x, velocity.y))
            .collect();
        for (entity, vx, vy) in motions {
            if let Some(transform) = ctx.world.get_mut::<Transform3D>(entity) {
                transform.translation.x += vx * delta;
                transform.translation.y += vy * delta;
            }
        }
    });
}

fn seed_scene(app: &mut App, cube_mesh: usize, plane_mesh: usize) {
    *app.world_mut() = demo_scene(cube_mesh, plane_mesh);
}

#[cfg(test)]
mod tests {
    use super::{step_camera, CameraInput};
    use rengine::prelude::Transform3D;

    #[test]
    fn forward_moves_along_view_direction() {
        let input = CameraInput {
            pitch: 0.0,
            forward: 1,
            speed: 2.0,
            ..Default::default()
        };
        let mut transform = Transform3D::default();
        step_camera(&mut transform, &input, 0.5);
        assert!((transform.translation.z + 1.0).abs() < 1e-6);
    }

    #[test]
    fn yaw_changes_orientation_and_strafe_direction() {
        let input = CameraInput {
            right: 1,
            yaw: std::f32::consts::FRAC_PI_2,
            speed: 1.0,
            ..Default::default()
        };
        let mut transform = Transform3D::default();
        step_camera(&mut transform, &input, 1.0);
        // Right vector after a 90-degree yaw points down -Z.
        assert!((transform.translation.z + 1.0).abs() < 1e-6);
    }
}
