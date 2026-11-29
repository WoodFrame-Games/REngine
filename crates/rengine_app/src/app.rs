use rengine_core::{Entity, Time};
use rengine_ecs::World;
use std::mem;

pub type System = Box<dyn FnMut(&mut AppContext<'_>)>;

/// Deferred operations. Systems never mutate the world's entity table directly.
#[derive(Default)]
pub struct Commands {
    to_despawn: Vec<Entity>,
}

impl Commands {
    pub fn despawn(&mut self, entity: Entity) {
        self.to_despawn.push(entity);
    }

    fn flush(&mut self, world: &mut World) {
        for entity in self.to_despawn.drain(..) {
            world.despawn(entity);
        }
    }
}

/// What every system receives. The world is exclusive for the duration of a
/// system call, so no internal locking is needed.
pub struct AppContext<'a> {
    pub world: &'a mut World,
    pub time: &'a Time,
    pub commands: &'a mut Commands,
}

#[derive(Default)]
pub struct App {
    world: World,
    time: Time,
    plugins: Vec<String>,
    startup: Vec<System>,
    update: Vec<System>,
}

impl App {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_plugin<P: super::Plugin + 'static>(&mut self, plugin: P) -> &mut Self {
        let name = plugin.name().to_string();
        plugin.build(self);
        self.plugins.push(name);
        self
    }

    pub fn add_startup_system<F>(&mut self, system: F) -> &mut Self
    where
        F: FnMut(&mut AppContext<'_>) + 'static,
    {
        self.startup.push(Box::new(system));
        self
    }

    pub fn add_system<F>(&mut self, system: F) -> &mut Self
    where
        F: FnMut(&mut AppContext<'_>) + 'static,
    {
        self.update.push(Box::new(system));
        self
    }

    pub fn world(&self) -> &World {
        &self.world
    }

    pub fn world_mut(&mut self) -> &mut World {
        &mut self.world
    }

    pub fn time(&self) -> &Time {
        &self.time
    }

    pub fn plugin_names(&self) -> &[String] {
        &self.plugins
    }

    /// Advance one frame: startup systems run once, update systems every frame.
    pub fn tick(&mut self) {
        self.time.advance();

        let mut startup = mem::take(&mut self.startup);
        self.run_systems(&mut startup);

        let mut update = mem::take(&mut self.update);
        self.run_systems(&mut update);
        self.update = update;
    }

    fn run_systems(&mut self, systems: &mut [System]) {
        let mut commands = Commands::default();
        {
            let Self { world, time, .. } = self;
            let mut ctx = AppContext {
                world,
                time,
                commands: &mut commands,
            };
            for system in systems.iter_mut() {
                system(&mut ctx);
            }
        }
        commands.flush(&mut self.world);
    }
}

#[cfg(test)]
mod tests {
    use super::App;
    use crate::{HeadlessRunner, Plugin, Runner};
    use std::sync::{Arc, Mutex};

    #[test]
    fn startup_once_update_per_frame() {
        let counter = Arc::new(Mutex::new(0));
        let mut app = App::new();

        let startup_counter = counter.clone();
        app.add_startup_system(move |_| *startup_counter.lock().unwrap() += 100);

        let update_counter = counter.clone();
        app.add_system(move |_| *update_counter.lock().unwrap() += 1);

        HeadlessRunner { frames: 3 }.run(&mut app).unwrap();
        assert_eq!(*counter.lock().unwrap(), 103);
        assert_eq!(app.time().frame(), 3);
    }

    #[test]
    fn commands_despawn_is_deferred() {
        struct Spawner;
        impl Plugin for Spawner {
            fn name(&self) -> &'static str {
                "Spawner"
            }
            fn build(&self, app: &mut App) {
                app.add_startup_system(|ctx| {
                    let entity = ctx.world.spawn();
                    ctx.world.insert(entity, 42u32).unwrap();
                });
            }
        }

        let mut app = App::new();
        app.add_plugin(Spawner);
        app.add_system(|ctx| {
            for (entity, _) in ctx.world.query_one::<u32>() {
                ctx.commands.despawn(entity);
            }
        });

        HeadlessRunner { frames: 1 }.run(&mut app).unwrap();
        assert_eq!(app.world().alive_count(), 0);
        assert_eq!(app.plugin_names(), ["Spawner".to_string()]);
    }
}
