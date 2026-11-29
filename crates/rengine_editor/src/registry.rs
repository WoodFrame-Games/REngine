//! Runtime map from a component TypeId to Inspector UI and default factory.

use crate::components::Inspectable;
use egui::Ui;
use rengine::prelude::{Entity, World};
use std::any::TypeId;

type DrawFn = fn(&mut World, Entity, &mut Ui) -> bool;
type AddFn = fn(&mut World, Entity);

#[derive(Default)]
pub struct ComponentRegistry {
    entries: Vec<Entry>,
}

struct Entry {
    type_id: TypeId,
    name: &'static str,
    draw: DrawFn,
    add: AddFn,
}

impl ComponentRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register<T: Inspectable + Default>(&mut self) {
        self.register_with::<T>(|world, entity| {
            let _ = world.insert(entity, T::default());
        });
    }

    /// Register a component whose default value must be supplied explicitly
    /// (e.g. a foreign type that cannot implement `Default` here).
    pub fn register_with<T: Inspectable>(&mut self, add: AddFn) {
        self.entries.push(Entry {
            type_id: TypeId::of::<T>(),
            name: T::display_name(),
            draw: |world, entity, ui| match world.get_mut::<T>(entity) {
                Some(component) => component.draw_ui(ui),
                None => false,
            },
            add,
        });
    }

    pub fn name_of(&self, type_id: TypeId) -> &'static str {
        self.entries
            .iter()
            .find(|entry| entry.type_id == type_id)
            .map_or("<unknown>", |entry| entry.name)
    }

    pub fn draw(&self, world: &mut World, entity: Entity, type_id: TypeId, ui: &mut Ui) -> bool {
        self.entries
            .iter()
            .find(|entry| entry.type_id == type_id)
            .is_some_and(|entry| (entry.draw)(world, entity, ui))
    }

    pub fn add(&self, world: &mut World, entity: Entity, type_id: TypeId) {
        if let Some(entry) = self.entries.iter().find(|entry| entry.type_id == type_id) {
            (entry.add)(world, entity);
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (TypeId, &'static str)> + '_ {
        self.entries.iter().map(|entry| (entry.type_id, entry.name))
    }
}
