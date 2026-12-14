//! The one registry the runtime keeps: every dependency's generation and the live frames resting on it, in flat
//! arrays indexed by the dependency's dense id (`Dep`) and the frame's (`FrameId`). `lifecycle::install` enrolls
//! into it, `lifecycle::invalidate` bumps and retires through it; inline caches, quickened forms and published code
//! all subscribe here, so a change reaches every consumer from one place.

use crate::binding::{Dep, Dependency, Generation, Stamp};
use crate::registry::{FrameId, Registry};

#[derive(Default)]
pub struct Dependencies {
    generations: Vec<Generation>,
    resting: Vec<Vec<FrameId>>,
    live: Vec<bool>,
}

impl Dependencies {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether `frame` is still live (no dependency it rests on changed).
    pub fn live(&self, frame: FrameId) -> bool {
        self.live[frame.0 as usize]
    }

    /// The live frames resting on `dependency`.
    pub fn resting_on(&self, dependency: Dep) -> impl Iterator<Item = FrameId> + '_ {
        let index = dependency.id() as usize;
        self.resting
            .get(index)
            .into_iter()
            .flatten()
            .copied()
            .filter(|frame| self.live(*frame))
    }

    /// Whether any frame was enrolled on `dependency` since its last change: the one word a hot write path tests.
    #[inline(always)]
    pub fn rests(&self, dependency: Dep) -> bool {
        self.resting.get(dependency.id() as usize).is_some_and(|frames| !frames.is_empty())
    }

    /// Every dependency some frame rests on.
    pub fn rested(&self) -> impl Iterator<Item = Dep> + '_ {
        (0..self.resting.len() as u32).map(Dep::new).filter(|dependency| self.rests(*dependency))
    }

    fn grow(&mut self, dependency: Dep) -> usize {
        let index = dependency.id() as usize;
        if index >= self.generations.len() {
            self.generations.resize(index + 1, Generation::INITIAL);
            self.resting.resize_with(index + 1, Vec::new);
        }
        index
    }
}

impl Registry for Dependencies {
    fn generation(&self, dependency: Dep) -> Generation {
        self.generations
            .get(dependency.id() as usize)
            .copied()
            .unwrap_or(Generation::INITIAL)
    }

    fn bump(&mut self, dependency: Dep) -> Generation {
        let index = self.grow(dependency);
        let next = Generation(self.generations[index].0 + 1);
        self.generations[index] = next;
        next
    }

    fn enroll(&mut self, stamps: &[Stamp]) -> FrameId {
        let frame = FrameId(self.live.len() as u32);
        self.live.push(true);
        for stamp in stamps {
            let index = self.grow(stamp.dependency);
            self.resting[index].push(frame);
        }
        frame
    }

    fn retire(&mut self, dependency: Dep) -> Vec<FrameId> {
        let index = self.grow(dependency);
        let mut retired = Vec::new();
        for frame in core::mem::take(&mut self.resting[index]) {
            if core::mem::replace(&mut self.live[frame.0 as usize], false) {
                retired.push(frame);
            }
        }
        retired
    }
}

#[cfg(test)]
#[path = "dependencies/tests.rs"]
mod tests;
