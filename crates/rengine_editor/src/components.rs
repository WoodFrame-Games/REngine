//! Inspector bindings. Local types are demo components; the 3D types come
//! from `rengine_scene` and implement the local `Inspectable` trait.

use egui::Ui;
use rengine::prelude::{Camera3D, Component, Light3D, MeshRenderer, Transform3D};

pub trait Inspectable: Component {
    fn display_name() -> &'static str;
    /// Returns true when a value was edited.
    fn draw_ui(&mut self, ui: &mut Ui) -> bool;
}

#[derive(Clone, Debug, PartialEq)]
pub struct Name(pub String);

impl Default for Name {
    fn default() -> Self {
        Self("Entity".to_string())
    }
}

impl Inspectable for Name {
    fn display_name() -> &'static str {
        "Name"
    }

    fn draw_ui(&mut self, ui: &mut Ui) -> bool {
        ui.text_edit_singleline(&mut self.0).changed()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Velocity {
    pub x: f32,
    pub y: f32,
}

impl Inspectable for Velocity {
    fn display_name() -> &'static str {
        "Velocity"
    }

    fn draw_ui(&mut self, ui: &mut Ui) -> bool {
        let mut changed = false;
        ui.horizontal(|ui| {
            changed |= ui
                .add(egui::DragValue::new(&mut self.x).prefix("vx ").speed(0.02))
                .changed();
            changed |= ui
                .add(egui::DragValue::new(&mut self.y).prefix("vy ").speed(0.02))
                .changed();
        });
        changed
    }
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

impl Inspectable for Rotator {
    fn display_name() -> &'static str {
        "Rotator"
    }

    fn draw_ui(&mut self, ui: &mut Ui) -> bool {
        ui.add(
            egui::DragValue::new(&mut self.radians_per_second)
                .speed(0.02)
                .suffix(" rad/s"),
        )
        .changed()
    }
}

impl Inspectable for Transform3D {
    fn display_name() -> &'static str {
        "Transform"
    }

    fn draw_ui(&mut self, ui: &mut Ui) -> bool {
        let mut changed = false;
        ui.label("Position");
        ui.horizontal(|ui| {
            changed |= ui
                .add(
                    egui::DragValue::new(&mut self.translation.x)
                        .prefix("x ")
                        .speed(0.02),
                )
                .changed();
            changed |= ui
                .add(
                    egui::DragValue::new(&mut self.translation.y)
                        .prefix("y ")
                        .speed(0.02),
                )
                .changed();
            changed |= ui
                .add(
                    egui::DragValue::new(&mut self.translation.z)
                        .prefix("z ")
                        .speed(0.02),
                )
                .changed();
        });
        ui.label("Scale");
        ui.horizontal(|ui| {
            changed |= ui
                .add(
                    egui::DragValue::new(&mut self.scale.x)
                        .prefix("sx ")
                        .speed(0.02),
                )
                .changed();
            changed |= ui
                .add(
                    egui::DragValue::new(&mut self.scale.y)
                        .prefix("sy ")
                        .speed(0.02),
                )
                .changed();
            changed |= ui
                .add(
                    egui::DragValue::new(&mut self.scale.z)
                        .prefix("sz ")
                        .speed(0.02),
                )
                .changed();
        });
        changed
    }
}

impl Inspectable for MeshRenderer {
    fn display_name() -> &'static str {
        "MeshRenderer"
    }

    fn draw_ui(&mut self, ui: &mut Ui) -> bool {
        let mut changed = false;
        changed |= ui
            .add(
                egui::DragValue::new(&mut self.mesh)
                    .prefix("mesh ")
                    .speed(1),
            )
            .changed();
        ui.horizontal(|ui| {
            for (index, channel) in self.color.iter_mut().enumerate().take(3) {
                changed |= ui
                    .add(
                        egui::DragValue::new(channel)
                            .prefix(["r ", "g ", "b "][index])
                            .speed(0.01)
                            .range(0.0..=1.0),
                    )
                    .changed();
            }
        });
        changed
    }
}

impl Inspectable for Light3D {
    fn display_name() -> &'static str {
        "Light"
    }

    fn draw_ui(&mut self, ui: &mut Ui) -> bool {
        let mut changed = false;
        ui.horizontal(|ui| {
            changed |= ui
                .add(
                    egui::DragValue::new(&mut self.direction.x)
                        .prefix("x ")
                        .speed(0.02),
                )
                .changed();
            changed |= ui
                .add(
                    egui::DragValue::new(&mut self.direction.y)
                        .prefix("y ")
                        .speed(0.02),
                )
                .changed();
            changed |= ui
                .add(
                    egui::DragValue::new(&mut self.direction.z)
                        .prefix("z ")
                        .speed(0.02),
                )
                .changed();
        });
        changed |= ui
            .add(
                egui::DragValue::new(&mut self.intensity)
                    .prefix("intensity ")
                    .speed(0.01)
                    .range(0.0..=2.0),
            )
            .changed();
        changed
    }
}

impl Inspectable for Camera3D {
    fn display_name() -> &'static str {
        "Camera"
    }

    fn draw_ui(&mut self, ui: &mut Ui) -> bool {
        let mut changed = false;
        changed |= ui
            .add(
                egui::DragValue::new(&mut self.fov_y)
                    .prefix("fov ")
                    .speed(0.01)
                    .range(0.1..=3.0),
            )
            .changed();
        changed |= ui
            .add(
                egui::DragValue::new(&mut self.near)
                    .prefix("near ")
                    .speed(0.01),
            )
            .changed();
        changed |= ui
            .add(
                egui::DragValue::new(&mut self.far)
                    .prefix("far ")
                    .speed(0.5),
            )
            .changed();
        changed
    }
}
