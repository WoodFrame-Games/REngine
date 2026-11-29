//! Editor state: panels, history, play mode and the shared GPU frame.

use crate::components::{Name, Rotator, Velocity};
use crate::history::History;
use crate::registry::ComponentRegistry;
use egui::epaint::textures::TexturesDelta;
use rengine::prelude::{
    collect_frame, App, Camera3D, Entity, Light3D, Mesh, MeshRenderer, Quat, Renderer, Transform3D,
    Vec3, World,
};
use std::time::Instant;
use wgpu::SurfaceError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Edit,
    Play,
    Paused,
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
}

impl Editor {
    pub fn new(
        egui_state: egui_winit::State,
        egui_renderer: egui_wgpu::Renderer,
        mut renderer: Renderer,
    ) -> Self {
        let cube = renderer.upload_mesh(&Mesh::cube());
        let plane = renderer.upload_mesh(&Mesh::plane(1.0));

        let mut app = App::new();
        install_demo_systems(&mut app);
        seed_scene(&mut app, cube, plane);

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
        };
        editor.history.reset(editor.app.world());
        editor.log.push("REngine editor ready".to_string());
        editor
    }

    pub fn on_window_event(
        &mut self,
        window: &winit::window::Window,
        event: &winit::event::WindowEvent,
    ) -> bool {
        self.egui_state.on_window_event(window, event).consumed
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
    let ground = app.world_mut().spawn();
    app.world_mut()
        .insert(ground, Name("Ground".to_string()))
        .unwrap();
    app.world_mut()
        .insert(
            ground,
            Transform3D::new(Vec3::ZERO, Quat::IDENTITY, Vec3::new(8.0, 1.0, 8.0)),
        )
        .unwrap();
    app.world_mut()
        .insert(
            ground,
            MeshRenderer::new(plane_mesh, [0.16, 0.19, 0.23, 1.0]),
        )
        .unwrap();

    let positions = [(-1.0, 0.5, 0.0), (0.0, 0.5, 0.0), (1.0, 0.5, 0.0)];
    let colors = [
        [0.35, 0.65, 1.0, 1.0],
        [1.0, 0.45, 0.35, 1.0],
        [0.5, 0.9, 0.55, 1.0],
    ];
    for (index, (x, y, z)) in positions.into_iter().enumerate() {
        let entity = app.world_mut().spawn();
        app.world_mut()
            .insert(entity, Name(format!("Cube {}", index + 1)))
            .unwrap();
        app.world_mut()
            .insert(entity, Transform3D::at(x, y, z))
            .unwrap();
        app.world_mut()
            .insert(entity, MeshRenderer::new(cube_mesh, colors[index]))
            .unwrap();
        app.world_mut()
            .insert(
                entity,
                Rotator {
                    radians_per_second: 0.4 + index as f32 * 0.3,
                },
            )
            .unwrap();
        if index % 2 == 0 {
            app.world_mut()
                .insert(entity, Velocity { x: 0.08, y: 0.04 })
                .unwrap();
        }
    }

    let camera = app.world_mut().spawn();
    app.world_mut()
        .insert(camera, Name("Main Camera".to_string()))
        .unwrap();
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
    app.world_mut()
        .insert(light, Name("Directional Light".to_string()))
        .unwrap();
    app.world_mut().insert(light, Light3D::default()).unwrap();
}
