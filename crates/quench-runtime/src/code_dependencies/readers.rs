//! The readers of each owner (a shape, a slot owner, a prototype layout, a global cell): every published code that
//! read the owner is a frame of the one registry (`quench_rows::Dependencies`), resting on the owner as its `Dep`.
//! A change of the owner retires the frames resting on it, and each retires the code stored for it.

use super::DependentCode;
use quench_rows::registry::{FrameId, Registry};
use quench_rows::{Dep, Dependencies, Stamp};
use std::rc::{Rc, Weak};

type Code = Weak<dyn DependentCode>;

/// The subscriber table of one owner space: owners are dense ids, each its own dependency.
#[derive(Default)]
pub struct CodeReaders {
    /// The code of each frame, by frame id; taken when the frame retires.
    codes: Vec<Option<Code>>,
    registry: Dependencies,
}

impl CodeReaders {
    pub(crate) fn memory_bytes(&self) -> usize {
        self.codes.capacity() * size_of::<Option<Code>>()
    }

    fn held(&self, frame: FrameId) -> Option<&Code> {
        self.codes.get(frame.0 as usize)?.as_ref()
    }

    /// Subscribes `code` to `owner`'s changes, once: a code already live on the owner is not subscribed again. A
    /// reader whose code is gone is released here, so its slot is reused.
    pub fn subscribe(&mut self, owner: u32, code: &Rc<dyn DependentCode>) -> bool {
        let dependency = Dep::owner(owner);
        let weak = Rc::downgrade(code);
        let resting: Vec<FrameId> = self.registry.resting_on(dependency).collect();
        let mut subscribed = false;
        for frame in resting {
            match self.held(frame) {
                Some(held) if held.strong_count() == 0 => self.release(frame),
                Some(held) => subscribed |= Weak::ptr_eq(held, &weak),
                None => {}
            }
        }
        if !subscribed {
            let stamp = Stamp { dependency, generation: self.registry.generation(dependency) };
            let frame = self.registry.enroll(&[stamp]).0 as usize;
            if frame == self.codes.len() {
                self.codes.push(None);
            }
            self.codes[frame] = Some(weak);
        }
        true
    }

    fn release(&mut self, frame: FrameId) {
        self.codes[frame.0 as usize] = None;
        self.registry.release(frame);
    }

    /// A change of `owner`: retires every code that read it. Whether a live reader was retired.
    #[inline(always)]
    pub(crate) fn retire(&mut self, owner: u32) -> bool {
        self.registry.rests(Dep::owner(owner)) && self.retire_readers(Dep::owner(owner))
    }

    #[inline(never)]
    fn retire_readers(&mut self, dependency: Dep) -> bool {
        let codes = self.invalidate(dependency);
        let readers = !codes.is_empty();
        codes.into_iter().for_each(|code| code.retire());
        readers
    }

    /// Unlinks `owner`'s readers and gives the code still alive among them, for a caller to retire once it no longer
    /// holds the table these readers live in (`heap::Dependencies`).
    pub(crate) fn take(&mut self, owner: u32) -> Vec<Rc<dyn DependentCode>> {
        self.invalidate(Dep::owner(owner))
    }

    /// `take` of every owner: an event no owner names.
    pub(crate) fn take_all(&mut self) -> Vec<Rc<dyn DependentCode>> {
        let rested: Vec<Dep> = self.registry.rested().collect();
        rested.into_iter().flat_map(|dependency| self.invalidate(dependency)).collect()
    }

    pub(crate) fn reset(&mut self) {
        self.take_all().into_iter().for_each(|code| code.retire());
    }

    /// Advances `dependency` and takes the code of each frame it retires, alive ones only.
    fn invalidate(&mut self, dependency: Dep) -> Vec<Rc<dyn DependentCode>> {
        self.registry.bump(dependency);
        let retired = self.registry.retire(dependency);
        retired.into_iter().filter_map(|frame| self.codes[frame.0 as usize].take()?.upgrade()).collect()
    }
}

impl Drop for CodeReaders {
    fn drop(&mut self) {
        self.reset();
    }
}
