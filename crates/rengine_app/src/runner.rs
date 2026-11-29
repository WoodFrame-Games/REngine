use crate::App;
use rengine_core::Result;

pub trait Runner {
    fn run(&mut self, app: &mut App) -> Result<()>;
}

/// Drives a fixed number of frames without a window or GPU.
/// Use it for unit tests, headless simulation and CI smoke runs.
pub struct HeadlessRunner {
    pub frames: u64,
}

impl Runner for HeadlessRunner {
    fn run(&mut self, app: &mut App) -> Result<()> {
        for _ in 0..self.frames {
            app.tick();
        }
        Ok(())
    }
}
