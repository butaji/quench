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

/// Independent owner columns. A write must advance a generation even before
/// publication, but only enrollment needs storage for readers. A read or a
/// retirement never materializes a missing row in either column.
struct Column<T>(Vec<Vec<T>>);

impl<T> Default for Column<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T> Column<T> {
    #[inline]
    fn get(&self, dependency: Dep) -> Option<&T> {
        self.0.get(dependency.space().index())?.get(dependency.index() as usize)
    }

    fn ensure(&mut self, dependency: Dep, initial: impl FnMut() -> T) -> &mut T {
        let space = dependency.space().index();
        if space >= self.0.len() {
            self.0.resize_with(space + 1, Vec::new);
        }
        let owners = &mut self.0[space];
        let index = dependency.index() as usize;
        if index >= owners.len() {
            owners.resize_with(index + 1, initial);
        }
        &mut owners[index]
    }

    fn take(&mut self, dependency: Dep) -> Option<T>
    where
        T: Default,
    {
        let owners = self.0.get_mut(dependency.space().index())?;
        owners.get_mut(dependency.index() as usize).map(core::mem::take)
    }
}

#[derive(Default)]
pub struct Dependencies {
    generations: Column<Generation>,
    resting: Column<Vec<Mention>>,
    slots: Vec<Slot>,
    free: Vec<FrameId>,
    frames: FrameMint,
    active_spaces: u64,
}

/// Bit position reserved for any dependency space whose raw index exceeds a `u64` bitmask.
const OVERFLOW_SPACE_BIT: u32 = u64::BITS - 1;

/// A resting list still more than `capacity / RETAIN_DIVISOR` full after pruning is grown to fit.
const RETAIN_DIVISOR: usize = 2;

impl Dependencies {
    const MIN_CAPACITY: usize = 8;

    pub fn new() -> Self {
        Self::default()
    }

    /// Bitmask bit representing `space` in [`Self::active_spaces`].
    #[inline]
    pub const fn space_bit(space: Space) -> u64 {
        let raw = space.raw();
        if raw < OVERFLOW_SPACE_BIT {
            1u64 << raw
        } else {
            1u64 << OVERFLOW_SPACE_BIT
        }
    }

    /// Bitmask of dependency spaces that currently hold at least one enrolled frame.
    #[inline]
    pub fn active_spaces(&self) -> u64 {
        self.active_spaces
    }

    /// Clears `space`'s active bit after every owner of `space` has been retired.
    pub fn clear_space_active(&mut self, space: Space) {
        if space.raw() < OVERFLOW_SPACE_BIT {
            self.active_spaces &= !Self::space_bit(space);
        }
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
        self.resting.get(dependency)
            .into_iter()
            .flatten()
            .filter(|mention| Self::current(&self.slots, **mention))
            .map(|mention| mention.frame)
    }

    /// Whether any frame was enrolled on `dependency` since its last change: the one word a hot write path tests.
    #[inline(always)]
    pub fn rests(&self, dependency: Dep) -> bool {
        self.resting.get(dependency).is_some_and(|frames| !frames.is_empty())
    }

    /// Before enrolling a new reader, reclaim dropped consumers eagerly on small lists
    /// and at compaction boundaries on large lists. Changes always retire immediately.
    pub fn sweep_due(&self, dependency: Dep) -> bool {
        self.resting.get(dependency).is_some_and(|list| {
            !list.is_empty() && (list.capacity() < Self::MIN_CAPACITY || list.len() == list.capacity())
        })
    }

    /// Every dependency of `space` some frame rests on.
    pub fn rested_in(&self, space: Space) -> impl Iterator<Item = Dep> + '_ {
        let owners = self.resting.0.get(space.index()).map_or(0, Vec::len);
        (0..owners as u32).map(move |index| Dep::owner(space, index)).filter(|dependency| self.rests(*dependency))
    }

    /// Every dependency some frame rests on.
    pub fn rested(&self) -> impl Iterator<Item = Dep> + '_ {
        (0..self.resting.0.len() as u32).flat_map(|space| self.rested_in(Space::from_raw(space)))
    }

    /// The frames enrolled on `dependency` since its last change, stale mentions included.
    #[cfg(test)]
    pub(crate) fn mentions(&self, dependency: Dep) -> usize {
        self.resting.get(dependency).map_or(0, Vec::len)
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
    fn mention(&mut self, dependency: Dep, mention: Mention) {
        self.active_spaces |= Self::space_bit(dependency.space());
        let list = self.resting.ensure(dependency, Vec::new);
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
        self.generations.get(dependency).copied().unwrap_or(Generation::INITIAL)
    }

    fn bump(&mut self, dependency: Dep) -> Generation {
        let generation = self.generations.ensure(dependency, || Generation::INITIAL);
        generation.0 += 1;
        *generation
    }

    fn enroll(&mut self, stamps: &[Stamp]) -> FrameId {
        let mention = self.occupy();
        for stamp in stamps {
            self.mention(stamp.dependency, mention);
        }
        mention.frame
    }

    fn retire(&mut self, dependency: Dep) -> Vec<FrameId> {
        let Some(readers) = self.resting.take(dependency) else { return Vec::new() };
        let mut retired = Vec::new();
        for mention in readers {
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
