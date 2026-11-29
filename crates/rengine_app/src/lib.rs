//! Application shell: plugins, system scheduler, headless runner.
//! The user-facing contract is `App` — one object to configure the engine.

mod app;
mod plugin;
mod runner;

pub use app::{App, AppContext, Commands, System};
pub use plugin::Plugin;
pub use runner::{HeadlessRunner, Runner};
