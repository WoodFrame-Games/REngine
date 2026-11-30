//! Editor state: panels, history, play mode and the shared GPU frame.

use crate::history::History;
use crate::registry::ComponentRegistry;
use egui::epaint::textures::TexturesDelta;
use rengine::prelude::{
    collect_frame, demo_scene, load_scene, save_scene, App, Camera3D, Entity, GizmoDraw, Light3D,
    Mat4, Mesh, MeshRenderer, Name, Quat, Renderer, Rotator, Transform3D, Vec3, Velocity, World,
};
use rengine_asset::{load_gltf, load_image};
use std::fs;
use std::path::{Path, PathBuf};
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BottomTab {
    Project,
    Console,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GizmoMode {
    Move,
    Rotate,
    Scale,
}

impl GizmoMode {
    fn name(self) -> &'static str {
        match self {
            Self::Move => "Move",
            Self::Rotate => "Rotate",
            Self::Scale => "Scale",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AssetKind {
    Scene,
    Folder,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GizmoAxis {
    X,
    Y,
    Z,
}

impl GizmoAxis {
    fn vector(self) -> Vec3 {
        match self {
            Self::X => Vec3::new(1.0, 0.0, 0.0),
            Self::Y => Vec3::UP,
            Self::Z => Vec3::new(0.0, 0.0, 1.0),
        }
    }

    fn index(self) -> usize {
        match self {
            Self::X => 0,
            Self::Y => 1,
            Self::Z => 2,
        }
    }
}

/// Unity's own axis colours (`Handles.s_XAxisColor` and friends), in the sRGB
/// values the editor declares. The renderer wants linear, so they are converted
/// before upload — otherwise the handles wash out.
const AXIS_SRGB: [[u8; 3]; 3] = [[219, 62, 29], [154, 243, 72], [58, 122, 248]];
/// Hover tint Unity applies to the axis under the cursor.
const HIGHLIGHT_SRGB: [u8; 3] = [255, 235, 40];
const CENTER_SRGB: [u8; 3] = [184, 199, 224];

/// Screen distance in points at which an axis counts as hit.
const GIZMO_HIT_RADIUS: f32 = 12.0;
/// Gizmo world radius per unit of camera distance (Unity counter-scales the
/// same way so the handles keep a stable on-screen size).
const GIZMO_SCREEN_FACTOR: f32 = 0.20;

#[derive(Clone, Copy, Debug)]
struct GizmoHit {
    axis: GizmoAxis,
    screen_direction: egui::Vec2,
    gizmo_scale: f32,
    center: egui::Pos2,
}

#[derive(Debug)]
struct GizmoDrag {
    axis: GizmoAxis,
    mode: GizmoMode,
    start_translation: Vec3,
    start_rotation: Quat,
    start_scale: Vec3,
    gizmo_scale: f32,
    screen_direction: egui::Vec2,
    start_cursor: egui::Pos2,
    center: egui::Pos2,
    start_angle: f32,
    rotate_sign: f32,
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
    game_view_rect: egui::Rect,
    cursor_pos: Option<(f32, f32)>,
    pending_click: Option<(f32, f32)>,
    ignore_next_click: bool,
    move_x: i8,
    move_z: i8,
    shift_held: bool,
    object_moving: bool,
    gizmo_drag: Option<GizmoDrag>,
    import_path: String,
    new_asset_name: String,
    new_asset_dialog: Option<(AssetKind, PathBuf)>,
    bottom_height: f32,
    bottom_tab: BottomTab,
    context_target: Option<Entity>,
    pending_right_click: Option<(f32, f32)>,
    gizmo_mode: GizmoMode,
    hovered_axis: Option<GizmoAxis>,
    rename_target: Option<Entity>,
    project_selected: PathBuf,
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
            scene_path,
            camera_input: CameraInput::default(),
            game_view_rect: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::ZERO),
            cursor_pos: None,
            pending_click: None,
            ignore_next_click: false,
            move_x: 0,
            move_z: 0,
            shift_held: false,
            object_moving: false,
            gizmo_drag: None,
            import_path: String::new(),
            new_asset_name: String::new(),
            new_asset_dialog: None,
            bottom_height: 260.0,
            bottom_tab: BottomTab::Project,
            context_target: None,
            pending_right_click: None,
            gizmo_mode: GizmoMode::Move,
            hovered_axis: None,
            rename_target: None,
            project_selected: project_dir.clone(),
            project_dir,
        };
        editor.ensure_light_transform();
        editor.repair_mesh_handles();
        editor.reimport_assets();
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
                    PhysicalKey::Code(KeyCode::ArrowRight) => self.move_x += value,
                    PhysicalKey::Code(KeyCode::ArrowLeft) => self.move_x -= value,
                    PhysicalKey::Code(KeyCode::ArrowUp) => self.move_z += value,
                    PhysicalKey::Code(KeyCode::ArrowDown) => self.move_z -= value,
                    PhysicalKey::Code(KeyCode::Digit1) => self.gizmo_mode = GizmoMode::Move,
                    PhysicalKey::Code(KeyCode::Digit2) => self.gizmo_mode = GizmoMode::Rotate,
                    PhysicalKey::Code(KeyCode::Digit3) => self.gizmo_mode = GizmoMode::Scale,
                    PhysicalKey::Code(KeyCode::ShiftLeft)
                    | PhysicalKey::Code(KeyCode::ShiftRight) => {
                        self.shift_held = key.state == ElementState::Pressed
                    }
                    _ => {}
                }
                self.move_x = self.move_x.clamp(-1, 1);
                self.move_z = self.move_z.clamp(-1, 1);
                input.forward = input.forward.clamp(-1, 1);
                input.right = input.right.clamp(-1, 1);
                input.up = input.up.clamp(-1, 1);
            }
            WindowEvent::Focused(false) => {
                input.forward = 0;
                input.right = 0;
                input.up = 0;
                input.right_held = false;
                self.move_x = 0;
                self.move_z = 0;
                self.shift_held = false;
            }
            WindowEvent::MouseInput {
                button: MouseButton::Right,
                state,
                ..
            } => {
                input.right_held = *state == ElementState::Pressed;
                input.last_cursor = None;
                if *state == ElementState::Pressed {
                    self.pending_right_click = self.cursor_pos;
                }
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
                self.cursor_pos = Some(current);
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

    /// Gizmo arrows: left-press grabs an axis, drag changes the 3D position.
    pub fn on_gizmo_event(&mut self, window: &winit::window::Window, event: &WindowEvent) {
        let scale = window.scale_factor() as f32;
        match event {
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state: ElementState::Pressed,
                ..
            } => {
                if let Some((x, y)) = self.cursor_pos {
                    let point = egui::pos2(x / scale, y / scale);
                    self.gizmo_drag = self.begin_gizmo_drag(point);
                    if self.gizmo_drag.is_none() && self.game_view_rect.contains(point) {
                        self.pending_click = Some((x, y));
                    }
                }
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state: ElementState::Released,
                ..
            } => {
                if self.gizmo_drag.take().is_some() {
                    self.ignore_next_click = true;
                    self.pending_click = None;
                    self.log.push("gizmo drag finished".to_string());
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let point = egui::pos2(position.x as f32 / scale, position.y as f32 / scale);
                if let Some(drag) = self.gizmo_drag.as_mut() {
                    let delta = point - drag.start_cursor;
                    // One full `screen_direction` equals one gizmo radius, so the
                    // normalized projection is a fraction of the handle length.
                    let amount = delta.dot(drag.screen_direction)
                        / drag.screen_direction.length_sq().max(1e-6);
                    let mode = drag.mode;
                    let axis = drag.axis;
                    let start_translation = drag.start_translation;
                    let start_rotation = drag.start_rotation;
                    let start_scale = drag.start_scale;
                    let gizmo_scale = drag.gizmo_scale;
                    if let Some(entity) = self.selected {
                        if let Some(transform) = self.app.world_mut().get_mut::<Transform3D>(entity)
                        {
                            match mode {
                                GizmoMode::Move => {
                                    transform.translation =
                                        start_translation + axis.vector() * (amount * gizmo_scale);
                                }
                                GizmoMode::Rotate => {
                                    let angle =
                                        (point.y - drag.center.y).atan2(point.x - drag.center.x);
                                    let turn =
                                        wrap_angle(angle - drag.start_angle) * drag.rotate_sign;
                                    transform.rotation =
                                        Quat::from_axis_angle(axis.vector(), turn) * start_rotation;
                                }
                                GizmoMode::Scale => {
                                    let factor = (1.0 + amount).max(0.05);
                                    let mut scale = start_scale;
                                    let values = [&mut scale.x, &mut scale.y, &mut scale.z];
                                    *values[axis.index()] *= factor;
                                    transform.scale = scale;
                                }
                            }
                        }
                    }
                } else {
                    self.hovered_axis = self.gizmo_hit(point).map(|hit| hit.axis);
                }
            }
            WindowEvent::Focused(false) => self.gizmo_drag = None,
            _ => {}
        }
    }

    /// Axis under the cursor, using Unity's picking rules: a segment test for
    /// Move/Scale and a ring test for Rotate.
    fn gizmo_hit(&self, point: egui::Pos2) -> Option<GizmoHit> {
        let entity = self.selected?;
        let (transform, camera_transform, camera) = {
            let world = self.app.world();
            let transform = *world.get::<Transform3D>(entity)?;
            let (_, camera_transform, camera) =
                world.query_two::<Transform3D, Camera3D>().next()?;
            (transform, *camera_transform, *camera)
        };
        let rect = self.game_view_rect;
        if !rect.contains(point) {
            return None;
        }
        let (center, _) = project_world(transform.translation, &camera_transform, &camera, rect)?;
        let distance = (transform.translation - camera_transform.translation).length();
        let gizmo_scale = (distance * GIZMO_SCREEN_FACTOR).clamp(0.3, 3.0);

        let mut best: Option<(f32, GizmoHit)> = None;
        for axis in [GizmoAxis::X, GizmoAxis::Y, GizmoAxis::Z] {
            let direction = axis.vector();
            let (hit_distance, screen_direction) = match self.gizmo_mode {
                GizmoMode::Rotate => {
                    let mut closest = f32::INFINITY;
                    let mut radial = egui::Vec2::ZERO;
                    const SAMPLES: usize = 64;
                    for step in 0..SAMPLES {
                        let angle = step as f32 / SAMPLES as f32 * std::f32::consts::TAU;
                        let (u, v) = ring_basis(direction);
                        let offset = (u * angle.cos() + v * angle.sin()) * gizmo_scale;
                        let Some((ring_point, _)) = project_world(
                            transform.translation + offset,
                            &camera_transform,
                            &camera,
                            rect,
                        ) else {
                            continue;
                        };
                        let d = (ring_point - point).length();
                        if d < closest {
                            closest = d;
                            radial = ring_point - center;
                        }
                    }
                    if closest > GIZMO_HIT_RADIUS * 1.6 {
                        continue;
                    }
                    let tangent = egui::vec2(-radial.y, radial.x);
                    (closest, tangent)
                }
                GizmoMode::Move | GizmoMode::Scale => {
                    let (tip, _) = project_world(
                        transform.translation + direction * gizmo_scale,
                        &camera_transform,
                        &camera,
                        rect,
                    )?;
                    (distance_to_segment(point, center, tip), tip - center)
                }
            };
            if hit_distance > GIZMO_HIT_RADIUS {
                continue;
            }
            if best.is_none_or(|(current, _)| hit_distance < current) {
                best = Some((
                    hit_distance,
                    GizmoHit {
                        axis,
                        screen_direction,
                        gizmo_scale,
                        center,
                    },
                ));
            }
        }

        best.map(|(_, hit)| hit)
    }

    fn begin_gizmo_drag(&mut self, point: egui::Pos2) -> Option<GizmoDrag> {
        let hit = self.gizmo_hit(point)?;
        let entity = self.selected?;
        let transform = *self.app.world().get::<Transform3D>(entity)?;
        let camera_forward = {
            let world = self.app.world();
            let (_, camera_transform, _) = world.query_two::<Transform3D, Camera3D>().next()?;
            let forward = camera_transform.rotation.mul_vec3(Vec3::FORWARD);
            forward.dot(hit.axis.vector())
        };

        let before = self.app.world().clone();
        if self.history.can_undo() {
            self.history.checkpoint(&before);
        } else {
            self.history.reset(&before);
        }

        let start_angle = (point.y - hit.center.y).atan2(point.x - hit.center.x);
        Some(GizmoDrag {
            axis: hit.axis,
            mode: self.gizmo_mode,
            start_translation: transform.translation,
            start_rotation: transform.rotation,
            start_scale: transform.scale,
            gizmo_scale: hit.gizmo_scale,
            screen_direction: hit.screen_direction,
            start_cursor: point,
            center: hit.center,
            start_angle,
            rotate_sign: if camera_forward > 0.0 { -1.0 } else { 1.0 },
        })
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
        let delta = elapsed.min(0.1);
        self.apply_camera_input(delta);
        if let Some(click) = self.pending_click.take() {
            if !self.ignore_next_click {
                self.pick_at(click);
            }
            self.ignore_next_click = false;
        }
        if let Some(click) = self.pending_right_click.take() {
            let scale_factor = self.renderer.window().scale_factor() as f32;
            let point = egui::pos2(click.0 / scale_factor, click.1 / scale_factor);
            if self.game_view_rect.contains(point) {
                self.context_target =
                    pick_object(self.app.world(), &self.renderer, self.game_view_rect, point);
                if let Some(entity) = self.context_target {
                    self.selected = Some(entity);
                }
            }
        }
        self.move_selection(delta);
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
                for mode in [GizmoMode::Move, GizmoMode::Rotate, GizmoMode::Scale] {
                    if ui
                        .selectable_label(self.gizmo_mode == mode, mode.name())
                        .clicked()
                    {
                        self.gizmo_mode = mode;
                    }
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

        egui::TopBottomPanel::bottom("bottom_dock")
            .exact_height(self.bottom_height)
            .show(ctx, |ui| {
                // Context menu on any empty part of the dock.
                let dock_rect = ui.available_rect_before_wrap();
                let dock_background = ui.interact(
                    dock_rect,
                    ui.id().with("dock_background"),
                    egui::Sense::click(),
                );
                let selected_dir = self.project_selected.clone();
                project_context_menu(&dock_background, &selected_dir, &mut self.new_asset_dialog);

                // Drag the top strip to resize only this dock, not the window.
                let rect = ui.available_rect_before_wrap();
                let handle_rect =
                    egui::Rect::from_min_max(rect.min, egui::pos2(rect.max.x, rect.min.y + 6.0));
                let handle = ui.interact(
                    handle_rect,
                    ui.id().with("dock_resize"),
                    egui::Sense::drag(),
                );
                if handle.dragged() {
                    let max_height = ctx.screen_rect().height() - 220.0;
                    self.bottom_height =
                        (self.bottom_height - handle.drag_delta().y).clamp(160.0, max_height);
                }
                ui.painter().hline(
                    rect.min.x..=rect.max.x,
                    rect.min.y + 3.0,
                    egui::Stroke::new(2.0, egui::Color32::from_gray(90)),
                );

                ui.horizontal(|ui| {
                    for (tab, name) in [
                        (BottomTab::Project, "Project"),
                        (BottomTab::Console, "Console"),
                    ] {
                        if ui.selectable_label(self.bottom_tab == tab, name).clicked() {
                            self.bottom_tab = tab;
                        }
                    }
                    ui.separator();
                    if self.bottom_tab == BottomTab::Console && ui.button("Clear").clicked() {
                        self.log.clear();
                    }
                });
                ui.separator();

                match self.bottom_tab {
                    BottomTab::Project => {
                        let root = self.project_dir.clone();
                        let selected = self.project_selected.clone();
                        if let Some(action) =
                            project_browser(ui, &root, &selected, &mut self.new_asset_dialog)
                        {
                            match action {
                                ProjectAction::Select(path) => self.project_selected = path,
                                ProjectAction::Open(path) => self.open_scene(&path),
                            }
                        }
                    }
                    BottomTab::Console => {
                        egui::ScrollArea::vertical()
                            .stick_to_bottom(true)
                            .show(ui, |ui| {
                                for line in &self.log {
                                    ui.monospace(line);
                                }
                            });
                    }
                }
            });

        egui::SidePanel::left("hierarchy")
            .default_width(220.0)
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
                let hierarchy_background = ui.interact(
                    ui.available_rect_before_wrap(),
                    ui.id().with("hierarchy_bg"),
                    egui::Sense::click(),
                );
                hierarchy_background.context_menu(|ui| {
                    if ui.button("Create Entity").clicked() {
                        let before = self.app.world().clone();
                        let entity = self.app.world_mut().spawn();
                        self.app.world_mut().insert(entity, Name::default()).ok();
                        self.app
                            .world_mut()
                            .insert(entity, Transform3D::default())
                            .ok();
                        self.selected = Some(entity);
                        self.history.checkpoint(&before);
                        ui.close_menu();
                    }
                });

                let entities = self.app.world().entities();
                for entity in entities {
                    let name = self
                        .app
                        .world()
                        .get::<Name>(entity)
                        .map(|name| name.0.clone())
                        .unwrap_or_else(|| format!("Entity {}", entity.index()));
                    let label = format!("{}  #{}", name, entity.index());
                    let response = ui.selectable_label(self.selected == Some(entity), label);
                    if response.clicked() {
                        self.selected = Some(entity);
                    }
                    response.context_menu(|ui| {
                        ui.label(name.clone());
                        ui.separator();
                        if ui.button("Rename").clicked() {
                            let target = entity;
                            self.rename_target = Some(target);
                            self.new_asset_name = name.clone();
                            ui.close_menu();
                        }
                        if ui.button("Duplicate").clicked() {
                            self.duplicate_entity(entity);
                            ui.close_menu();
                        }
                        if ui.button("Delete Entity").clicked() {
                            self.delete_selected(entity);
                            self.context_target = None;
                            ui.close_menu();
                        }
                    });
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

                ui.separator();
                ui.label("Import asset");
                ui.text_edit_singleline(&mut self.import_path);
                ui.horizontal(|ui| {
                    if ui.button("Texture").clicked() {
                        self.import_texture();
                    }
                    if ui.button("Model").clicked() {
                        self.import_model();
                    }
                });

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

        egui::CentralPanel::default()
            .frame(egui::Frame::none())
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.heading("Game");
                    ui.label(format!("{:?}", self.mode));
                });
                let size = ui.available_size_before_wrap();
                let (rect, view_response) = ui.allocate_exact_size(size, egui::Sense::click());
                self.game_view_rect = rect;
                view_response.context_menu(|ui| {
                    if let Some(entity) = self.context_target {
                        let name = self
                            .app
                            .world()
                            .get::<Name>(entity)
                            .map(|name| name.0.clone())
                            .unwrap_or_else(|| format!("#{}", entity.index()));
                        ui.label(name);
                        if ui.button("Delete Entity").clicked() {
                            self.delete_selected(entity);
                            self.context_target = None;
                            ui.close_menu();
                        }
                    } else {
                        ui.label("No entity under cursor");
                    }
                });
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

                let world = self.app.world();
                if let Some((_, camera_transform, camera)) =
                    world.query_two::<Transform3D, Camera3D>().next()
                {
                    // Light beam: source → scene centre, always visible.
                    if let Some((_, light_transform, light)) =
                        world.query_two::<Transform3D, Light3D>().next()
                    {
                        let source = light_transform.translation;
                        let direction = source.normalize();
                        let direction = if direction.length() > 0.001 {
                            direction
                        } else {
                            light.direction.normalize()
                        };
                        // Beam points where the light travels — toward the scene.
                        let end = source - direction * 4.0;
                        if let (Some((from, _)), Some((to, _))) = (
                            project_world(source, camera_transform, camera, rect),
                            project_world(end, camera_transform, camera, rect),
                        ) {
                            let color = egui::Color32::YELLOW;
                            painter.line_segment([from, to], egui::Stroke::new(2.0, color));
                            painter.circle_filled(from, 5.0, color);
                            painter.circle_stroke(to, 6.0, egui::Stroke::new(2.0, color));
                            painter.text(
                                to + egui::vec2(0.0, -14.0),
                                egui::Align2::CENTER_CENTER,
                                "light",
                                egui::FontId::proportional(11.0),
                                color,
                            );
                        }
                    }
                }
            });

        if let Some(entity) = self.rename_target {
            let mut close = false;
            let mut apply = false;
            egui::Window::new("Rename Entity")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.text_edit_singleline(&mut self.new_asset_name);
                    ui.horizontal(|ui| {
                        apply = ui.button("Rename").clicked();
                        close = ui.button("Cancel").clicked();
                    });
                });
            if apply {
                if let Some(name) = self.app.world_mut().get_mut::<Name>(entity) {
                    name.0 = self.new_asset_name.clone();
                }
                close = true;
            }
            if close {
                self.new_asset_name.clear();
                self.rename_target = None;
            }
        }

        if let Some((kind, directory)) = self.new_asset_dialog.clone() {
            let mut close = false;
            let mut create = false;
            egui::Window::new("Create asset")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label(match kind {
                        AssetKind::Scene => "New scene name:",
                        AssetKind::Folder => "New folder name:",
                    });
                    ui.text_edit_singleline(&mut self.new_asset_name);
                    ui.horizontal(|ui| {
                        create = ui.button("Create").clicked();
                        close = ui.button("Cancel").clicked();
                    });
                });
            if create {
                let name = self.new_asset_name.trim().to_string();
                if !name.is_empty() {
                    match kind {
                        AssetKind::Scene => self.create_scene(&directory, name),
                        AssetKind::Folder => {
                            let path = directory.join(name);
                            match fs::create_dir_all(&path) {
                                Ok(()) => {
                                    self.project_selected = path.clone();
                                    self.log.push(format!("folder created: {}", path.display()));
                                }
                                Err(error) => {
                                    self.log.push(format!("cannot create folder: {error}"))
                                }
                            }
                        }
                    }
                }
                close = true;
            }
            if close {
                self.new_asset_name.clear();
                self.new_asset_dialog = None;
            }
        }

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

        // The 3D scene renders into the viewport sub-rectangle, not the whole
        // surface: picking, gizmo hit-testing and `project_world` all assume the
        // camera projects into `game_view_rect`.
        let viewport = self.game_view_rect;
        let vp_width = (viewport.width() * pixels_per_point).max(1.0);
        let vp_height = (viewport.height() * pixels_per_point).max(1.0);
        let vp_x = viewport.min.x * pixels_per_point;
        let vp_y = viewport.min.y * pixels_per_point;

        let scene = collect_frame(self.app.world(), vp_width / vp_height);
        self.renderer.set_camera(scene.camera);
        self.renderer.render_shadow(&scene.draws);

        let mut gizmo_draws = Vec::new();
        if let Some(entity) = self.selected {
            if let Some(transform) = self.app.world().get::<Transform3D>(entity) {
                let distance = (transform.translation - scene.camera.position).length();
                let scale = (distance * GIZMO_SCREEN_FACTOR).clamp(0.3, 3.0);
                let model = Mat4::translation(
                    transform.translation.x,
                    transform.translation.y,
                    transform.translation.z,
                ) * Mat4::scaling(scale, scale, scale);
                let axis_color = |axis: usize| {
                    if self.hovered_axis.map(GizmoAxis::index) == Some(axis) {
                        srgb4(HIGHLIGHT_SRGB, 1.0)
                    } else {
                        srgb4(AXIS_SRGB[axis], 0.95)
                    }
                };
                for axis in 0..3 {
                    match self.gizmo_mode {
                        GizmoMode::Move => {
                            let color = axis_color(axis);
                            gizmo_draws.push(GizmoDraw::new(
                                self.renderer.gizmo_move_arrow(axis),
                                model,
                                color,
                            ));
                            let plane = [color[0], color[1], color[2], 0.42];
                            gizmo_draws.push(GizmoDraw::new(
                                self.renderer.gizmo_move_plane(axis),
                                model,
                                plane,
                            ));
                        }
                        GizmoMode::Rotate => {
                            gizmo_draws.push(GizmoDraw::new(
                                self.renderer.gizmo_ring(axis),
                                model,
                                axis_color(axis),
                            ));
                        }
                        GizmoMode::Scale => {
                            gizmo_draws.push(GizmoDraw::new(
                                self.renderer.gizmo_scale_handle(axis),
                                model,
                                axis_color(axis),
                            ));
                        }
                    }
                }
                if !matches!(self.gizmo_mode, GizmoMode::Rotate) {
                    gizmo_draws.push(GizmoDraw::new(
                        self.renderer.gizmo_center(),
                        model,
                        srgb4(CENTER_SRGB, 0.85),
                    ));
                }
            }
        }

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
            pass.set_viewport(vp_x, vp_y, vp_width, vp_height, 0.0, 1.0);
            pass.set_scissor_rect(vp_x as u32, vp_y as u32, vp_width as u32, vp_height as u32);
            self.renderer.draw_scene(&mut pass, &scene.draws);
            self.renderer.draw_gizmo(&mut pass, &gizmo_draws);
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

    fn pick_at(&mut self, physical_point: (f32, f32)) {
        let scale_factor = self.renderer.window().scale_factor() as f32;
        let point = egui::pos2(
            physical_point.0 / scale_factor,
            physical_point.1 / scale_factor,
        );
        if !self.game_view_rect.contains(point) {
            return;
        }
        let hit = pick_object(self.app.world(), &self.renderer, self.game_view_rect, point);
        self.selected = hit;
        if let Some(entity) = hit {
            let name = self
                .app
                .world()
                .get::<Name>(entity)
                .map(|name| name.0.clone())
                .unwrap_or_else(|| format!("#{}", entity.index()));
            self.log.push(format!("selected {name}"));
        }
    }

    /// Arrow keys move the selected object relative to the camera's ground plane.
    /// Hold Shift for a larger step.
    fn move_selection(&mut self, delta: f32) {
        if self.move_x == 0 && self.move_z == 0 {
            self.object_moving = false;
            return;
        }
        if self.mode != Mode::Edit {
            return;
        }
        let Some(entity) = self.selected else {
            return;
        };
        if !self.app.world().contains(entity) {
            return;
        }

        let camera = self
            .app
            .world()
            .query_one::<Camera3D>()
            .next()
            .map(|(entity, _)| entity);
        let Some(camera) = camera else {
            return;
        };
        let rotation = self
            .app
            .world()
            .get::<Transform3D>(camera)
            .map(|transform| transform.rotation)
            .unwrap_or(Quat::IDENTITY);
        let movement =
            selection_movement(rotation, self.move_x, self.move_z, self.shift_held, delta);

        if !self.object_moving {
            let before = self.app.world().clone();
            if self.history.can_undo() {
                self.history.checkpoint(&before);
            } else {
                self.history.reset(&before);
            }
            self.object_moving = true;
        }
        if let Some(transform) = self.app.world_mut().get_mut::<Transform3D>(entity) {
            transform.translation = transform.translation + movement;
        }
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

    fn asset_path(&self, path: &Path) -> String {
        path.strip_prefix(&self.project_dir)
            .unwrap_or(path)
            .to_string_lossy()
            .to_string()
    }

    fn resolve_asset(&self, path: &str) -> PathBuf {
        let candidate = PathBuf::from(path);
        if candidate.is_absolute() {
            candidate
        } else {
            self.project_dir.join(candidate)
        }
    }

    fn import_texture(&mut self) {
        let path = PathBuf::from(self.import_path.trim());
        let Some(entity) = self.selected else {
            self.log.push("select an entity first".to_string());
            return;
        };
        match load_image(&path) {
            Ok(image) => match image.handle(&mut self.renderer) {
                Ok(handle) => {
                    let stored = self.asset_path(&path);
                    if let Some(mesh) = self.app.world_mut().get_mut::<MeshRenderer>(entity) {
                        mesh.texture = handle;
                        mesh.texture_path = Some(stored);
                    }
                    self.log
                        .push(format!("texture applied to entity #{}", entity.index()));
                }
                Err(error) => self.log.push(format!("texture upload failed: {error}")),
            },
            Err(error) => self.log.push(format!("texture load failed: {error}")),
        }
    }

    fn import_model(&mut self) {
        let path = PathBuf::from(self.import_path.trim());
        match load_gltf(&path) {
            Ok(loaded) => {
                let stored = self.asset_path(&path);
                for part in loaded {
                    let texture = part
                        .texture
                        .as_ref()
                        .and_then(|image| image.handle(&mut self.renderer).ok());
                    let mesh = self.renderer.upload_mesh(&part.mesh);
                    let entity = self.app.world_mut().spawn();
                    self.app
                        .world_mut()
                        .insert(entity, Name(part.name.clone()))
                        .ok();
                    self.app
                        .world_mut()
                        .insert(entity, Transform3D::default())
                        .ok();
                    let mut renderer =
                        MeshRenderer::new(mesh, [1.0, 1.0, 1.0, 1.0]).with_model(stored.clone());
                    if let Some(texture) = texture {
                        renderer = renderer.with_texture(texture);
                    } else if let Some(image) = part.texture.as_ref() {
                        if let Ok(handle) = image.handle(&mut self.renderer) {
                            renderer = renderer.with_texture(handle);
                        }
                    }
                    self.app.world_mut().insert(entity, renderer).ok();
                }
                self.log.push(format!("model loaded: {}", path.display()));
            }
            Err(error) => self.log.push(format!("model load failed: {error}")),
        }
    }

    fn duplicate_entity(&mut self, source: Entity) {
        let before = self.app.world().clone();
        let world = self.app.world();
        let name = world.get::<Name>(source).cloned().unwrap_or_default();
        let transform = world.get::<Transform3D>(source).copied();
        let mesh = world.get::<MeshRenderer>(source).cloned();
        let rotator = world.get::<Rotator>(source).copied();
        let velocity = world.get::<Velocity>(source).copied();
        let camera = world.get::<Camera3D>(source).copied();
        let light = world.get::<Light3D>(source).copied();

        let entity = self.app.world_mut().spawn();
        let target = self.app.world_mut();
        target.insert(entity, Name(format!("{} copy", name.0))).ok();
        if let Some(value) = transform {
            target.insert(entity, value).ok();
        }
        if let Some(value) = mesh {
            target.insert(entity, value).ok();
        }
        if let Some(value) = rotator {
            target.insert(entity, value).ok();
        }
        if let Some(value) = velocity {
            target.insert(entity, value).ok();
        }
        if let Some(value) = camera {
            target.insert(entity, value).ok();
        }
        if let Some(value) = light {
            target.insert(entity, value).ok();
        }

        self.selected = Some(entity);
        if self.history.can_undo() {
            self.history.checkpoint(&before);
        } else {
            self.history.reset(&before);
        }
        self.log
            .push(format!("duplicated entity #{}", source.index()));
    }

    fn create_scene(&mut self, dir: &Path, name: String) {
        let name = name.trim();
        let path = dir.join(if name.ends_with(".ron") {
            name.to_string()
        } else {
            format!("{name}.ron")
        });
        if path.exists() {
            self.log
                .push(format!("scene already exists: {}", path.display()));
            return;
        }
        match save_scene(&demo_scene(0, 1), &path) {
            Ok(()) => {
                self.project_selected = dir.to_path_buf();
                self.log.push(format!("scene created: {}", path.display()));
                self.open_scene(&path);
            }
            Err(error) => self.log.push(format!("cannot create scene: {error}")),
        }
    }

    fn open_scene(&mut self, path: &Path) {
        self.scene_path = path.to_path_buf();
        self.load_scene();
    }

    fn ensure_light_transform(&mut self) {
        let light_entity = self
            .app
            .world()
            .query_one::<Light3D>()
            .next()
            .map(|(entity, _)| entity);
        let has_transform = light_entity
            .map(|entity| self.app.world().get::<Transform3D>(entity).is_some())
            .unwrap_or(true);
        if has_transform {
            return;
        }
        let light = self
            .app
            .world()
            .query_one::<Light3D>()
            .next()
            .map(|(entity, _)| entity);
        if let Some(entity) = light {
            self.app
                .world_mut()
                .insert(entity, Transform3D::at(-3.0, 3.0, 2.0))
                .ok();
        }
    }

    fn reimport_assets(&mut self) {
        let entities = self.app.world().entities();
        for entity in entities {
            let paths = self
                .app
                .world()
                .get::<MeshRenderer>(entity)
                .map(|renderer| (renderer.texture_path.clone(), renderer.model.clone()));
            let Some((texture_path, model_path)) = paths else {
                continue;
            };
            if let Some(path) = texture_path {
                if let Ok(image) = load_image(&self.resolve_asset(&path)) {
                    if let Ok(handle) = image.handle(&mut self.renderer) {
                        if let Some(renderer) = self.app.world_mut().get_mut::<MeshRenderer>(entity)
                        {
                            renderer.texture = handle;
                        }
                    }
                }
            }
            if let Some(path) = model_path {
                if let Ok(parts) = load_gltf(&self.resolve_asset(&path)) {
                    for part in parts {
                        let texture = part
                            .texture
                            .as_ref()
                            .and_then(|image| image.handle(&mut self.renderer).ok())
                            .unwrap_or(0);
                        let mesh = self.renderer.upload_mesh(&part.mesh);
                        if let Some(renderer) = self.app.world_mut().get_mut::<MeshRenderer>(entity)
                        {
                            renderer.mesh = mesh;
                            renderer.texture = texture;
                        }
                    }
                }
            }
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
                self.repair_mesh_handles();
                self.ensure_light_transform();
                self.reimport_assets();
                self.selected = None;
                self.history.reset(self.app.world());
                self.log
                    .push(format!("loaded {}", self.scene_path.display()));
            }
            Err(error) => self.log.push(format!("load failed: {error}")),
        }
    }

    /// Scene files store raw mesh handles. A file written while gizmo meshes
    /// shared the handle space can point past the end of the scene list; pull
    /// those back to the default cube instead of drawing nothing.
    fn repair_mesh_handles(&mut self) {
        let count = self.renderer.mesh_count().max(1);
        let entities = self.app.world().entities();
        let world = self.app.world_mut();
        for entity in entities {
            if let Some(renderer) = world.get_mut::<MeshRenderer>(entity) {
                if renderer.mesh >= count {
                    renderer.mesh = 0;
                }
            }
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

/// Project a world point into Game view points, returning its camera depth.
fn project_world(
    point: Vec3,
    camera_transform: &Transform3D,
    camera: &Camera3D,
    rect: egui::Rect,
) -> Option<(egui::Pos2, f32)> {
    let relative = point - camera_transform.translation;
    let rotation = camera_transform.rotation;
    let right = rotation.mul_vec3(Vec3::new(1.0, 0.0, 0.0));
    let up = rotation.mul_vec3(Vec3::UP);
    let forward = rotation.mul_vec3(Vec3::FORWARD);
    let depth = relative.dot(forward);
    if depth <= 0.01 || rect.width() <= 0.0 || rect.height() <= 0.0 {
        return None;
    }
    let tangent = (camera.fov_y * 0.5).tan();
    let aspect = rect.width() / rect.height();
    let ndc_x = relative.dot(right) / (depth * tangent * aspect);
    let ndc_y = relative.dot(up) / (depth * tangent);
    Some((
        egui::pos2(
            rect.min.x + (ndc_x * 0.5 + 0.5) * rect.width(),
            rect.min.y + (0.5 - ndc_y * 0.5) * rect.height(),
        ),
        depth,
    ))
}

fn distance_to_segment(point: egui::Pos2, start: egui::Pos2, end: egui::Pos2) -> f32 {
    let segment = end - start;
    let length_squared = segment.length_sq();
    if length_squared <= 1e-6 {
        return point.distance(start);
    }
    let ratio = ((point - start).dot(segment) / length_squared).clamp(0.0, 1.0);
    point.distance(start + segment * ratio)
}

/// Unity declares gizmo colours in sRGB; the surface expects linear values.
fn srgb4(color: [u8; 3], alpha: f32) -> [f32; 4] {
    let channel = |value: u8| {
        let unit = value as f32 / 255.0;
        if unit <= 0.04045 {
            unit / 12.92
        } else {
            ((unit + 0.055) / 1.055).powf(2.4)
        }
    };
    [
        channel(color[0]),
        channel(color[1]),
        channel(color[2]),
        alpha,
    ]
}

/// Two unit vectors spanning the plane orthogonal to `axis`.
fn ring_basis(axis: Vec3) -> (Vec3, Vec3) {
    let axis = axis.normalize();
    let helper = if axis.y.abs() < 0.9 {
        Vec3::UP
    } else {
        Vec3::new(1.0, 0.0, 0.0)
    };
    let u = axis.cross(helper).normalize();
    (u, axis.cross(u).normalize())
}

/// Wrap an angle difference into `-PI..PI` so a full turn never snaps.
fn wrap_angle(angle: f32) -> f32 {
    let mut value = angle;
    while value > std::f32::consts::PI {
        value -= std::f32::consts::TAU;
    }
    while value < -std::f32::consts::PI {
        value += std::f32::consts::TAU;
    }
    value
}

/// Cast a ray through a point in the Game view and select the nearest mesh.
#[derive(Clone, Debug)]
enum ProjectAction {
    Select(PathBuf),
    Open(PathBuf),
}

fn collect_files(directory: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files(&path, files);
        } else {
            files.push(path);
        }
    }
    files.sort();
}

fn project_context_menu(
    response: &egui::Response,
    directory: &Path,
    dialog: &mut Option<(AssetKind, PathBuf)>,
) -> Option<ProjectAction> {
    response.context_menu(|ui| {
        if ui.button("New Scene").clicked() {
            *dialog = Some((AssetKind::Scene, directory.to_path_buf()));
            ui.close_menu();
        }
        if ui.button("New Folder").clicked() {
            *dialog = Some((AssetKind::Folder, directory.to_path_buf()));
            ui.close_menu();
        }
    });
    None
}

fn folder_tree(
    ui: &mut egui::Ui,
    directory: &Path,
    selected: &Path,
    depth: usize,
    dialog: &mut Option<(AssetKind, PathBuf)>,
) -> Option<ProjectAction> {
    let mut entries: Vec<_> = fs::read_dir(directory)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .collect();
    entries.sort_by_key(|entry| entry.file_name());
    let mut chosen = None;
    for entry in entries {
        let path = entry.path();
        let label = entry.file_name().to_string_lossy().to_string();
        let response = ui.horizontal(|ui| {
            ui.add_space(depth as f32 * 12.0);
            ui.selectable_label(selected == path, format!("▸ {label}"))
        });
        if response.inner.clicked() {
            chosen = Some(ProjectAction::Select(path.clone()));
        }
        if let Some(action) = project_context_menu(&response.response, &path, dialog) {
            chosen = Some(action);
        }
        if let Some(inner) = folder_tree(ui, &path, selected, depth + 1, dialog) {
            chosen = Some(inner);
        }
    }
    chosen
}

fn project_browser(
    ui: &mut egui::Ui,
    root: &Path,
    selected: &Path,
    dialog: &mut Option<(AssetKind, PathBuf)>,
) -> Option<ProjectAction> {
    let width = ui.available_width();
    let left_width = width * 0.45;
    let mut chosen = None;
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(left_width, ui.available_height()),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                let background = ui.interact(
                    ui.available_rect_before_wrap(),
                    ui.id().with("folders_bg"),
                    egui::Sense::click(),
                );
                project_context_menu(&background, root, dialog);
                if background.clicked() {
                    chosen = Some(ProjectAction::Select(root.to_path_buf()));
                }
                let root_response = ui.selectable_label(selected == root, "▸ (root)");
                if root_response.clicked() {
                    chosen = Some(ProjectAction::Select(root.to_path_buf()));
                }
                project_context_menu(&root_response, root, dialog);
                if let Some(action) = folder_tree(ui, root, selected, 0, dialog) {
                    chosen = Some(action);
                }
            },
        );
        ui.separator();
        ui.allocate_ui_with_layout(
            egui::vec2((width - left_width - 8.0).max(80.0), ui.available_height()),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                let title = selected
                    .file_name()
                    .map(|name| name.to_string_lossy().to_string())
                    .unwrap_or_else(|| root.to_string_lossy().to_string());
                ui.heading(title);
                ui.separator();
                let background = ui.interact(
                    ui.available_rect_before_wrap(),
                    ui.id().with("files_bg"),
                    egui::Sense::click(),
                );
                project_context_menu(&background, selected, dialog);
                ui.label("Right-click to create scene or folder");
                egui::ScrollArea::vertical().show(ui, |ui| {
                    let mut files = Vec::new();
                    collect_files(selected, &mut files);
                    for path in files {
                        let label = path
                            .strip_prefix(selected)
                            .unwrap_or(&path)
                            .to_string_lossy()
                            .to_string();
                        let size = fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
                        let response = ui.selectable_label(false, format!("{label}  ({size} B)"));
                        project_context_menu(&response, selected, dialog);
                        if response.double_clicked()
                            && path
                                .extension()
                                .is_some_and(|ext| ext.eq_ignore_ascii_case("ron"))
                        {
                            chosen = Some(ProjectAction::Open(path));
                        }
                    }
                });
            },
        );
    });
    chosen
}

fn pick_object(
    world: &rengine::prelude::World,
    renderer: &Renderer,
    rect: egui::Rect,
    point: egui::Pos2,
) -> Option<Entity> {
    let (_, camera_transform, camera) = world.query_two::<Transform3D, Camera3D>().next()?;
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return None;
    }

    let ndc_x = (point.x - rect.min.x) / rect.width() * 2.0 - 1.0;
    let ndc_y = 1.0 - (point.y - rect.min.y) / rect.height() * 2.0;
    let aspect = rect.width() / rect.height();
    let scale = (camera.fov_y * 0.5).tan();

    let rotation = camera_transform.rotation;
    let forward = rotation.mul_vec3(Vec3::FORWARD);
    let right = rotation.mul_vec3(Vec3::new(1.0, 0.0, 0.0));
    let up = rotation.mul_vec3(Vec3::UP);
    let direction = forward + right * (ndc_x * scale * aspect) + up * (ndc_y * scale);
    let direction = direction.normalize();
    let origin = camera_transform.translation;

    let mut best: Option<(f32, Entity)> = None;
    for (entity, transform, mesh_renderer) in world.query_two::<Transform3D, MeshRenderer>() {
        let extents = renderer
            .mesh_half_extents(mesh_renderer.mesh)
            .unwrap_or([0.5, 0.5, 0.5]);
        let half = Vec3::new(
            transform.scale.x * extents[0],
            (transform.scale.y * extents[1]).max(0.02),
            transform.scale.z * extents[2],
        );
        if let Some(distance) = ray_hits_box(origin, direction, transform.translation, half) {
            if best.is_none_or(|(current, _)| distance < current) {
                best = Some((distance, entity));
            }
        }
    }
    best.map(|(_, entity)| entity)
}

/// Arrow-key movement on the ground plane relative to the camera yaw.
fn selection_movement(rotation: Quat, move_x: i8, move_z: i8, shift: bool, delta: f32) -> Vec3 {
    let forward = rotation.mul_vec3(Vec3::FORWARD);
    let right = rotation.mul_vec3(Vec3::new(1.0, 0.0, 0.0));
    let flat_forward = Vec3::new(forward.x, 0.0, forward.z).normalize();
    let flat_right = Vec3::new(right.x, 0.0, right.z).normalize();
    let step = if shift { 5.0 } else { 1.0 } * delta;
    (flat_right * move_x as f32 + flat_forward * move_z as f32) * step
}

fn ray_hits_box(origin: Vec3, direction: Vec3, center: Vec3, half: Vec3) -> Option<f32> {
    let origin_axes = [origin.x, origin.y, origin.z];
    let direction_axes = [direction.x, direction.y, direction.z];
    let center_axes = [center.x, center.y, center.z];
    let half_axes = [half.x, half.y, half.z];

    let mut near = 0.0f32;
    let mut far = f32::INFINITY;
    for axis in 0..3 {
        let direction = direction_axes[axis];
        let low = center_axes[axis] - half_axes[axis];
        let high = center_axes[axis] + half_axes[axis];
        if direction.abs() < 1e-6 {
            if origin_axes[axis] < low || origin_axes[axis] > high {
                return None;
            }
            continue;
        }
        let first = (low - origin_axes[axis]) / direction;
        let second = (high - origin_axes[axis]) / direction;
        let (entry, exit) = if first < second {
            (first, second)
        } else {
            (second, first)
        };
        near = near.max(entry);
        far = far.min(exit);
        if near > far {
            return None;
        }
    }
    Some(near)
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
    use super::{
        distance_to_segment, project_world, ray_hits_box, ring_basis, selection_movement, srgb4,
        step_camera, wrap_angle, CameraInput,
    };
    use rengine::prelude::{Camera3D, Quat, Transform3D, Vec3};

    #[test]
    fn projection_and_segment_distance() {
        let camera_transform = Transform3D::at(0.0, 2.0, 6.5);
        let camera = Camera3D::default();
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 500.0));
        let (point, depth) = project_world(Vec3::ZERO, &camera_transform, &camera, rect).unwrap();
        assert!(depth > 0.0);
        assert!(point.x > 0.0 && point.x < 1000.0);
        assert!(point.y > 0.0 && point.y < 500.0);

        let distance = distance_to_segment(
            egui::pos2(5.0, 5.0),
            egui::pos2(0.0, 0.0),
            egui::pos2(10.0, 0.0),
        );
        assert!((distance - 5.0).abs() < 1e-5);
    }

    #[test]
    fn angle_wraps_across_the_full_turn() {
        let pi = std::f32::consts::PI;
        assert!((wrap_angle(1.5 * pi) + 0.5 * pi).abs() < 1e-5);
        assert!((wrap_angle(-1.5 * pi) - 0.5 * pi).abs() < 1e-5);
        assert!((wrap_angle(0.25) - 0.25).abs() < 1e-6);
    }

    #[test]
    fn ring_basis_spans_the_axis_plane() {
        for axis in [Vec3::new(1.0, 0.0, 0.0), Vec3::UP, Vec3::new(0.0, 0.0, 1.0)] {
            let (u, v) = ring_basis(axis);
            assert!((u.length() - 1.0).abs() < 1e-5);
            assert!((v.length() - 1.0).abs() < 1e-5);
            assert!(u.dot(axis).abs() < 1e-5);
            assert!(v.dot(axis).abs() < 1e-5);
            assert!(u.dot(v).abs() < 1e-5);
        }
    }

    #[test]
    fn srgb_conversion_matches_the_transfer_function() {
        let white = srgb4([255, 255, 255], 1.0);
        assert!((white[0] - 1.0).abs() < 1e-5);
        let black = srgb4([0, 0, 0], 1.0);
        assert!(black[0].abs() < 1e-6);
        // 128/255 in sRGB decodes to ~0.2158 linear.
        assert!((srgb4([128, 128, 128], 1.0)[0] - 0.2158).abs() < 1e-3);
    }

    #[test]
    fn arrows_move_relative_to_camera() {
        let movement = selection_movement(Quat::IDENTITY, 1, 0, false, 1.0);
        assert!((movement.x - 1.0).abs() < 1e-6);
        assert!(movement.z.abs() < 1e-6);

        let forward = selection_movement(Quat::IDENTITY, 0, 1, false, 1.0);
        assert!((forward.z + 1.0).abs() < 1e-6);

        let fast = selection_movement(Quat::IDENTITY, 1, 0, true, 1.0);
        assert!((fast.x - 5.0).abs() < 1e-6);
    }

    #[test]
    fn ray_box_pick() {
        let hit = ray_hits_box(
            Vec3::new(0.0, 0.0, 5.0),
            Vec3::FORWARD,
            Vec3::ZERO,
            Vec3::new(0.5, 0.5, 0.5),
        );
        assert!(hit.is_some());
        assert!((hit.unwrap() - 4.5).abs() < 1e-5);

        let miss = ray_hits_box(
            Vec3::new(3.0, 0.0, 5.0),
            Vec3::FORWARD,
            Vec3::ZERO,
            Vec3::new(0.5, 0.5, 0.5),
        );
        assert!(miss.is_none());
    }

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
