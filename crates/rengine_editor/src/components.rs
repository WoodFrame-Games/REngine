//! Demo components with Inspector bindings. M2 will move them into gameplay
//! crates and generate these bindings with a derive macro.

use egui::Ui;
use rengine::prelude::Component;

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

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        }
    }
}

impl Inspectable for Transform {
    fn display_name() -> &'static str {
        "Transform"
    }

    fn draw_ui(&mut self, ui: &mut Ui) -> bool {
        let mut changed = false;
        ui.horizontal(|ui| {
            changed |= ui
                .add(egui::DragValue::new(&mut self.x).prefix("x ").speed(0.02))
                .changed();
            changed |= ui
                .add(egui::DragValue::new(&mut self.y).prefix("y ").speed(0.02))
                .changed();
            changed |= ui
                .add(egui::DragValue::new(&mut self.z).prefix("z ").speed(0.02))
                .changed();
        });
        changed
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
