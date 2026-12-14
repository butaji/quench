//! The one registry the runtime keeps: every dependency's generation and the live frames resting on it, in flat
//! arrays indexed by the dependency's dense id (`Dep`) and the frame's (`FrameId`). `lifecycle::install` enrolls
//! into it, `lifecycle::invalidate` bumps and retires through it; inline caches, quickened forms and published code
//! all subscribe here, so a change reaches every consumer from one place.

use crate::binding::{Dep, DepKind, Generation, Stamp};
use crate::registry::{FrameId, Registry};

/// A frame slot: its occupant's epoch and whether it is live. A retired slot is reused with the next epoch, so a
/// stale mention of the slot in another dependency's list (an older epoch) names no one.
#[derive(Clone, Copy, Default)]
struct Slot {
    epoch: u32,
    live: bool,
}

/// A frame as a dependency's list names it: the slot and the epoch it was enrolled at.
#[derive(Clone, Copy)]
struct Mention {
    frame: FrameId,
    epoch: u32,
}

const KINDS: usize = DepKind::Owner as usize + 1;
const ALL_KINDS: [DepKind; KINDS] = [DepKind::Global, DepKind::Shape, DepKind::Prototype, DepKind::Owner];

#[derive(Default)]
pub struct Dependencies {
    /// Per kind (`DepKind`), per index: the dependency's generation and the frames resting on it.
    generations: [Vec<Generation>; KINDS],
    resting: [Vec<Vec<Mention>>; KINDS],
    slots: Vec<Slot>,
    free: Vec<FrameId>,
}

impl Dependencies {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether `frame` is still live (no dependency it rests on changed, and it was not released).
    pub fn live(&self, frame: FrameId) -> bool {
        self.slots[frame.0 as usize].live
    }

    fn current(&self, mention: Mention) -> bool {
        let slot = self.slots[mention.frame.0 as usize];
        slot.live && slot.epoch == mention.epoch
    }

    /// The live frames resting on `dependency`.
    pub fn resting_on(&self, dependency: Dep) -> impl Iterator<Item = FrameId> + '_ {
        self.list(dependency)
            .into_iter()
            .flatten()
            .filter(|mention| self.current(**mention))
            .map(|mention| mention.frame)
    }

    /// Whether any frame was enrolled on `dependency` since its last change: the one word a hot write path tests.
    #[inline(always)]
    pub fn rests(&self, dependency: Dep) -> bool {
        self.list(dependency).is_some_and(|frames| !frames.is_empty())
    }

    /// Every dependency some frame rests on.
    pub fn rested(&self) -> impl Iterator<Item = Dep> + '_ {
        ALL_KINDS.into_iter().flat_map(move |kind| {
            let table = &self.resting[kind as usize];
            (0..table.len() as u32).map(move |index| Dep::of_kind(kind, index))
        })
        .filter(|dependency| self.rests(*dependency))
    }

    /// Frees `frame` whose consumer is gone (its code was dropped), so the slot is reused; no change retires it.
    pub fn release(&mut self, frame: FrameId) {
        let slot = &mut self.slots[frame.0 as usize];
        if slot.live {
            slot.live = false;
            self.free.push(frame);
        }
    }

    /// Frame slots ever made (live, retired awaiting reuse, or free): the registry's footprint.
    pub fn capacity(&self) -> usize {
        self.slots.len()
    }

    fn list(&self, dependency: Dep) -> Option<&Vec<Mention>> {
        self.resting[dependency.kind() as usize].get(dependency.index() as usize)
    }

    /// The dependency's slot in its kind's tables, made on first use: (kind, index).
    fn grow(&mut self, dependency: Dep) -> (usize, usize) {
        let (kind, index) = (dependency.kind() as usize, dependency.index() as usize);
        if index >= self.generations[kind].len() {
            self.generations[kind].resize(index + 1, Generation::INITIAL);
            self.resting[kind].resize_with(index + 1, Vec::new);
        }
        (kind, index)
    }

    fn occupy(&mut self) -> Mention {
        let frame = self.free.pop().unwrap_or_else(|| {
            self.slots.push(Slot::default());
            FrameId(self.slots.len() as u32 - 1)
        });
        let slot = &mut self.slots[frame.0 as usize];
        slot.epoch = slot.epoch.wrapping_add(1);
        slot.live = true;
        Mention { frame, epoch: slot.epoch }
    }

    /// Adds `mention` to a dependency's list, first dropping the stale mentions when the list doubles, so a list
    /// holds at most twice its live frames.
    fn mention(&mut self, (kind, index): (usize, usize), mention: Mention) {
        let list = core::mem::take(&mut self.resting[kind][index]);
        let mut list = if list.len() >= 8 && list.len().is_power_of_two() {
            list.into_iter().filter(|old| self.current(*old)).collect()
        } else {
            list
        };
        list.push(mention);
        self.resting[kind][index] = list;
    }
}

impl Registry for Dependencies {
    fn generation(&self, dependency: Dep) -> Generation {
        let table = &self.generations[dependency.kind() as usize];
        table.get(dependency.index() as usize).copied().unwrap_or(Generation::INITIAL)
    }

    fn bump(&mut self, dependency: Dep) -> Generation {
        let (kind, index) = self.grow(dependency);
        let next = Generation(self.generations[kind][index].0 + 1);
        self.generations[kind][index] = next;
        next
    }

    fn enroll(&mut self, stamps: &[Stamp]) -> FrameId {
        let mention = self.occupy();
        for stamp in stamps {
            let slot = self.grow(stamp.dependency);
            self.mention(slot, mention);
        }
        mention.frame
    }

    fn retire(&mut self, dependency: Dep) -> Vec<FrameId> {
        let (kind, index) = self.grow(dependency);
        let mut retired = Vec::new();
        for mention in core::mem::take(&mut self.resting[kind][index]) {
            if self.current(mention) {
                self.release(mention.frame);
                retired.push(mention.frame);
            }
        }
        retired
    }
}

#[cfg(test)]
#[path = "dependencies/tests.rs"]
mod tests;
