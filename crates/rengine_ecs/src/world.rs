use rengine_core::{Entity, Error, Result};
use std::any::{Any, TypeId};
use std::collections::HashMap;

/// Everything that can live in a `World` must be clonable: snapshots are used
/// by the editor for Undo/Redo and for restoring state after Play.
pub trait Component: Any + Clone {}
impl<T: Any + Clone> Component for T {}

trait Storage: Any {
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
    fn clear_at(&mut self, index: usize);
    fn has(&self, index: usize) -> bool;
    fn remove_at(&mut self, index: usize) -> bool;
    fn clone_box(&self) -> Box<dyn Storage>;
}

impl Clone for Box<dyn Storage> {
    fn clone(&self) -> Self {
        self.clone_box()
    }
}

#[derive(Clone)]
struct Components<T: Component> {
    slots: Vec<Option<T>>,
}

impl<T: Component> Storage for Components<T> {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn clear_at(&mut self, index: usize) {
        if let Some(slot) = self.slots.get_mut(index) {
            *slot = None;
        }
    }

    fn has(&self, index: usize) -> bool {
        self.slots.get(index).is_some_and(Option::is_some)
    }

    fn remove_at(&mut self, index: usize) -> bool {
        self.slots.get_mut(index).and_then(Option::take).is_some()
    }

    fn clone_box(&self) -> Box<dyn Storage> {
        Box::new(self.clone())
    }
}

#[derive(Clone, Copy)]
struct Meta {
    generation: u32,
    alive: bool,
}

/// Owns entities and their components. Entity handles carry a generation,
/// so a stale handle never addresses a recycled slot.
#[derive(Clone, Default)]
pub struct World {
    meta: Vec<Meta>,
    free: Vec<u32>,
    storages: HashMap<TypeId, Box<dyn Storage>>,
}

impl World {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn spawn(&mut self) -> Entity {
        let (index, generation) = match self.free.pop() {
            Some(index) => {
                let meta = &mut self.meta[index as usize];
                meta.alive = true;
                (index, meta.generation)
            }
            None => {
                let index = self.meta.len() as u32;
                self.meta.push(Meta {
                    generation: 1,
                    alive: true,
                });
                (index, 1)
            }
        };
        Entity::new(index, generation)
    }

    pub fn contains(&self, entity: Entity) -> bool {
        self.meta
            .get(entity.index() as usize)
            .is_some_and(|meta| meta.alive && meta.generation == entity.generation())
    }

    pub fn despawn(&mut self, entity: Entity) -> bool {
        if !self.contains(entity) {
            return false;
        }
        let index = entity.index() as usize;
        let meta = &mut self.meta[index];
        meta.alive = false;
        meta.generation = meta.generation.wrapping_add(1);
        self.free.push(entity.index());
        for storage in self.storages.values_mut() {
            storage.clear_at(index);
        }
        true
    }

    pub fn alive_count(&self) -> usize {
        self.meta.iter().filter(|m| m.alive).count()
    }

    pub fn entities(&self) -> Vec<Entity> {
        self.meta
            .iter()
            .enumerate()
            .filter(|(_, m)| m.alive)
            .map(|(index, m)| Entity::new(index as u32, m.generation))
            .collect()
    }

    /// Component types attached to an entity — used by the Inspector.
    pub fn component_types(&self, entity: Entity) -> Vec<TypeId> {
        if !self.contains(entity) {
            return Vec::new();
        }
        let index = entity.index() as usize;
        self.storages
            .iter()
            .filter(|(_, storage)| storage.has(index))
            .map(|(id, _)| *id)
            .collect()
    }

    pub fn insert<T: Component>(&mut self, entity: Entity, value: T) -> Result<Option<T>> {
        if !self.contains(entity) {
            return Err(Error::InvalidEntity(entity));
        }
        let storage = self
            .storages
            .entry(TypeId::of::<T>())
            .or_insert_with(|| Box::new(Components::<T> { slots: Vec::new() }));
        let slots = &mut storage
            .as_any_mut()
            .downcast_mut::<Components<T>>()
            .expect("TypeId maps to the matching component storage")
            .slots;
        let index = entity.index() as usize;
        if slots.len() <= index {
            slots.resize_with(index + 1, || None);
        }
        Ok(slots[index].replace(value))
    }

    pub fn get<T: Component>(&self, entity: Entity) -> Option<&T> {
        if !self.contains(entity) {
            return None;
        }
        self.storage::<T>()
            .and_then(|s| s.slots.get(entity.index() as usize))
            .and_then(Option::as_ref)
    }

    pub fn get_mut<T: Component>(&mut self, entity: Entity) -> Option<&mut T> {
        if !self.contains(entity) {
            return None;
        }
        self.storage_mut::<T>()
            .and_then(|s| s.slots.get_mut(entity.index() as usize))
            .and_then(Option::as_mut)
    }

    pub fn remove<T: Component>(&mut self, entity: Entity) -> Result<T> {
        let name = std::any::type_name::<T>();
        let slot = self
            .storage_mut::<T>()
            .and_then(|s| s.slots.get_mut(entity.index() as usize))
            .and_then(Option::take)
            .ok_or(Error::MissingComponent(name))?;
        Ok(slot)
    }

    /// Type-erased removal for the Inspector's "Remove Component" action.
    pub fn remove_by_id(&mut self, entity: Entity, type_id: TypeId) -> bool {
        if !self.contains(entity) {
            return false;
        }
        self.storages
            .get_mut(&type_id)
            .is_some_and(|s| s.remove_at(entity.index() as usize))
    }

    pub fn clear(&mut self) {
        self.meta.clear();
        self.free.clear();
        self.storages.clear();
    }

    fn storage<T: Component>(&self) -> Option<&Components<T>> {
        self.storages
            .get(&TypeId::of::<T>())
            .and_then(|s| s.as_any().downcast_ref())
    }

    fn storage_mut<T: Component>(&mut self) -> Option<&mut Components<T>> {
        self.storages
            .get_mut(&TypeId::of::<T>())
            .and_then(|s| s.as_any_mut().downcast_mut())
    }

    /// Iterate entities that have `T`.
    pub fn query_one<T: Component>(&self) -> impl Iterator<Item = (Entity, &T)> + '_ {
        let Self { meta, storages, .. } = self;
        let storage = storages
            .get(&TypeId::of::<T>())
            .and_then(|s| s.as_any().downcast_ref::<Components<T>>());
        meta.iter().enumerate().filter_map(move |(index, m)| {
            if !m.alive {
                return None;
            }
            let value = storage?.slots.get(index)?.as_ref()?;
            Some((Entity::new(index as u32, m.generation), value))
        })
    }

    /// Mutable iteration; borrows one component storage, not the whole world.
    pub fn query_mut<T: Component>(&mut self) -> impl Iterator<Item = (Entity, &mut T)> + '_ {
        let meta = &self.meta;
        let storage = self
            .storages
            .get_mut(&TypeId::of::<T>())
            .and_then(|s| s.as_any_mut().downcast_mut::<Components<T>>());
        let slots: &mut [Option<T>] = match storage {
            Some(components) => &mut components.slots,
            None => &mut [],
        };
        slots
            .iter_mut()
            .enumerate()
            .filter_map(move |(index, slot)| {
                let m = meta.get(index)?;
                if !m.alive {
                    return None;
                }
                let value = slot.as_mut()?;
                Some((Entity::new(index as u32, m.generation), value))
            })
    }

    /// Natural join over two component types.
    pub fn query_two<A: Component, B: Component>(
        &self,
    ) -> impl Iterator<Item = (Entity, &A, &B)> + '_ {
        let Self { meta, storages, .. } = self;
        let a = storages
            .get(&TypeId::of::<A>())
            .and_then(|s| s.as_any().downcast_ref::<Components<A>>());
        let b = storages
            .get(&TypeId::of::<B>())
            .and_then(|s| s.as_any().downcast_ref::<Components<B>>());
        meta.iter().enumerate().filter_map(move |(index, m)| {
            if !m.alive {
                return None;
            }
            let av = a?.slots.get(index)?.as_ref()?;
            let bv = b?.slots.get(index)?.as_ref()?;
            Some((Entity::new(index as u32, m.generation), av, bv))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::World;

    #[derive(Debug, PartialEq, Clone)]
    struct Position(f32);
    #[derive(Clone)]
    struct Velocity;

    #[test]
    fn spawn_insert_query() {
        let mut world = World::new();
        let e = world.spawn();
        world.insert(e, Position(4.0)).unwrap();
        assert_eq!(world.get::<Position>(e), Some(&Position(4.0)));
        assert_eq!(world.query_one::<Position>().count(), 1);
    }

    #[test]
    fn stale_handle_cannot_touch_recycled_slot() {
        let mut world = World::new();
        let old = world.spawn();
        world.insert(old, Position(1.0)).unwrap();
        assert!(world.despawn(old));
        let new = world.spawn();
        assert_eq!(new.index(), old.index());
        assert_ne!(new.generation(), old.generation());
        assert!(!world.contains(old));
        assert!(world.get::<Position>(old).is_none());
        assert!(world.insert(old, Position(9.0)).is_err());
        assert!(world.get::<Position>(new).is_none());
    }

    #[test]
    fn query_two_joins_and_mutation_works() {
        let mut world = World::new();
        let e1 = world.spawn();
        let e2 = world.spawn();
        world.insert(e1, Position(0.0)).unwrap();
        world.insert(e1, Velocity).unwrap();
        world.insert(e2, Position(7.0)).unwrap();

        assert_eq!(world.query_two::<Position, Velocity>().count(), 1);
        for (_, p) in world.query_mut::<Position>() {
            p.0 += 1.0;
        }
        assert_eq!(world.get::<Position>(e1), Some(&Position(1.0)));
        assert_eq!(world.get::<Position>(e2), Some(&Position(8.0)));
    }

    #[test]
    fn snapshot_and_type_erased_removal() {
        let mut world = World::new();
        let e = world.spawn();
        world.insert(e, Position(3.0)).unwrap();
        let id = std::any::TypeId::of::<Position>();

        let snapshot = world.clone();
        assert_eq!(world.component_types(e), vec![id]);
        assert!(world.remove_by_id(e, id));
        assert!(world.get::<Position>(e).is_none());

        let restored = snapshot;
        assert_eq!(restored.get::<Position>(e), Some(&Position(3.0)));
    }
}
