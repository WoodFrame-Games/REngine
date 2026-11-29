//! Snapshot-based undo/redo. Cheap enough for M1-scale scenes.

use rengine::prelude::World;
use std::collections::VecDeque;

pub struct History {
    frames: VecDeque<World>,
    cursor: usize,
    limit: usize,
}

impl History {
    pub fn new(limit: usize) -> Self {
        Self {
            frames: VecDeque::from([World::new()]),
            cursor: 0,
            limit,
        }
    }

    /// Store the state *before* an edit.
    pub fn checkpoint(&mut self, before: &World) {
        while self.frames.len() > self.cursor + 1 {
            self.frames.pop_back();
        }
        self.frames.push_back(before.clone());
        self.cursor += 1;
        while self.frames.len() > self.limit {
            self.frames.pop_front();
            self.cursor -= 1;
        }
    }

    pub fn undo(&mut self, world: &mut World) -> bool {
        if self.cursor == 0 {
            return false;
        }
        self.cursor -= 1;
        *world = self.frames[self.cursor].clone();
        true
    }

    pub fn redo(&mut self, world: &mut World) -> bool {
        if self.cursor + 1 >= self.frames.len() {
            return false;
        }
        self.cursor += 1;
        *world = self.frames[self.cursor].clone();
        true
    }

    pub fn reset(&mut self, world: &World) {
        self.frames.clear();
        self.frames.push_back(world.clone());
        self.cursor = 0;
    }

    pub fn can_undo(&self) -> bool {
        self.cursor > 0
    }

    pub fn can_redo(&self) -> bool {
        self.cursor + 1 < self.frames.len()
    }
}
