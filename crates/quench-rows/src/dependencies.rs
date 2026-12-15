//! The one registry the runtime keeps: every dependency's generation and the live frames resting on it, in flat
//! arrays indexed by the dependency's dense id (`Dep`) and the frame's (`FrameId`). `lifecycle::install` enrolls
//! into it, `lifecycle::invalidate` bumps and retires through it; inline caches, quickened forms and published code
//! all subscribe here, so a change reaches every consumer from one place.

use crate::binding::{Dep, Generation, Space, Stamp};
use crate::registry::{FrameId, Registry};
use quench_edge::FrameMint;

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

/// One space's owners: each owner's generation and the frames resting on it.
#[derive(Default)]
struct Owners {
    generations: Vec<Generation>,
    resting: Vec<Vec<Mention>>,
}

#[derive(Default)]
pub struct Dependencies {
    /// Per space (`Space`), per owner: the owner's generation and the frames resting on it.
    spaces: Vec<Owners>,
    slots: Vec<Slot>,
    free: Vec<FrameId>,
    frames: FrameMint,
}

/// A resting list still more than `capacity / RETAIN_DIVISOR` full after pruning is grown to fit.
const RETAIN_DIVISOR: usize = 2;

impl Dependencies {
    const MIN_CAPACITY: usize = 8;

    pub fn new() -> Self {
        Self::default()
    }

    /// Whether `frame` is still live (no dependency it rests on changed, and it was not released).
    pub fn live(&self, frame: FrameId) -> bool {
        self.slots[frame.index()].live
    }

    fn current(slots: &[Slot], mention: Mention) -> bool {
        let slot = slots[mention.frame.index()];
        slot.live && slot.epoch == mention.epoch
    }

    /// The live frames resting on `dependency`.
    pub fn resting_on(&self, dependency: Dep) -> impl Iterator<Item = FrameId> + '_ {
        self.list(dependency)
            .into_iter()
            .flatten()
            .filter(|mention| Self::current(&self.slots, **mention))
            .map(|mention| mention.frame)
    }

    /// Whether any frame was enrolled on `dependency` since its last change: the one word a hot write path tests.
    #[inline(always)]
    pub fn rests(&self, dependency: Dep) -> bool {
        self.list(dependency).is_some_and(|frames| !frames.is_empty())
    }

    /// Before enrolling a new reader, reclaim dropped consumers eagerly on small lists
    /// and at compaction boundaries on large lists. Changes always retire immediately.
    pub fn sweep_due(&self, dependency: Dep) -> bool {
        self.list(dependency).is_some_and(|list| {
            !list.is_empty() && (list.capacity() < Self::MIN_CAPACITY || list.len() == list.capacity())
        })
    }

    /// Every dependency of `space` some frame rests on.
    pub fn rested_in(&self, space: Space) -> impl Iterator<Item = Dep> + '_ {
        let owners = self.spaces.get(space.index()).map_or(0, |owners| owners.resting.len());
        (0..owners as u32).map(move |index| Dep::owner(space, index)).filter(|dependency| self.rests(*dependency))
    }

    /// Every dependency some frame rests on.
    pub fn rested(&self) -> impl Iterator<Item = Dep> + '_ {
        (0..self.spaces.len() as u32).flat_map(|space| self.rested_in(Space::from_raw(space)))
    }

    /// The frames enrolled on `dependency` since its last change, stale mentions included.
    #[cfg(test)]
    pub(crate) fn mentions(&self, dependency: Dep) -> usize {
        self.list(dependency).map_or(0, Vec::len)
    }

    /// Frees `frame` whose consumer is gone (its code was dropped), so the slot is reused; no change retires it.
    pub fn release(&mut self, frame: FrameId) {
        let slot = &mut self.slots[frame.index()];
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
        self.spaces.get(dependency.space().index())?.resting.get(dependency.index() as usize)
    }

    /// The dependency's slot in its space's tables, made on first use: (space, index).
    fn grow(&mut self, dependency: Dep) -> (usize, usize) {
        let (space, index) = (dependency.space().index(), dependency.index() as usize);
        if space >= self.spaces.len() {
            self.spaces.resize_with(space + 1, Owners::default);
        }
        let owners = &mut self.spaces[space];
        if index >= owners.generations.len() {
            owners.generations.resize(index + 1, Generation::INITIAL);
            owners.resting.resize_with(index + 1, Vec::new);
        }
        (space, index)
    }

    fn occupy(&mut self) -> Mention {
        let frame = self.free.pop().unwrap_or_else(|| {
            self.slots.push(Slot::default());
            self.frames.mint()
        });
        let slot = &mut self.slots[frame.index()];
        slot.epoch = slot.epoch.wrapping_add(1);
        slot.live = true;
        Mention { frame, epoch: slot.epoch }
    }

    /// Compact only full buffers. Leave room for at least half a buffer of insertions before the next
    /// scan, even when just one reader churns among many stable readers.
    fn mention(&mut self, (space, index): (usize, usize), mention: Mention) {
        let list = &mut self.spaces[space].resting[index];
        let capacity = list.capacity();
        if capacity >= Self::MIN_CAPACITY && list.len() == capacity {
            list.retain(|old| Self::current(&self.slots, *old));
            if list.len() > capacity / RETAIN_DIVISOR {
                list.reserve(list.len());
            }
        }
        list.push(mention);
    }
}

impl Registry for Dependencies {
    fn generation(&self, dependency: Dep) -> Generation {
        let owners = self.spaces.get(dependency.space().index());
        owners
            .and_then(|owners| owners.generations.get(dependency.index() as usize))
            .copied()
            .unwrap_or(Generation::INITIAL)
    }

    fn bump(&mut self, dependency: Dep) -> Generation {
        let (space, index) = self.grow(dependency);
        let next = Generation(self.spaces[space].generations[index].0 + 1);
        self.spaces[space].generations[index] = next;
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
        let (space, index) = self.grow(dependency);
        let mut retired = Vec::new();
        for mention in core::mem::take(&mut self.spaces[space].resting[index]) {
            if Self::current(&self.slots, mention) {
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
