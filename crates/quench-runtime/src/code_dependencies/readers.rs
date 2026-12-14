//! The readers of every owner space: each published code that read an owner (a slot owner, a shape, a layout, a
//! global cell, a root constant, a prototype value) is a frame of the one registry (`quench_rows::Dependencies`),
//! resting on the owner as `Dep::owner(space, owner)`. A change of the owner retires the frames resting on it, and
//! each retires the code stored for it. One table serves the thread (`READERS`), so an owner number names its owner
//! within its space: a change retires every reader of that number, which may over-retire across holders of one thread.

use super::DependentCode;
use quench_rows::registry::{FrameId, Registry};
use quench_rows::{Dep, Dependencies, Space, Stamp};
use std::rc::{Rc, Weak};

type Code = Weak<dyn DependentCode>;

thread_local! {
    /// This thread's one reader table (every owner space of `code_dependencies::space`).
    static READERS: std::cell::RefCell<CodeReaders> = std::cell::RefCell::new(CodeReaders::default());
}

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

    /// Subscribes `code` to `owner` of `space`, once: a code already live on the owner is not subscribed again. A
    /// reader whose code is gone is released here, so its slot is reused.
    pub fn subscribe(&mut self, space: Space, owner: u32, code: &Rc<dyn DependentCode>) -> bool {
        let dependency = Dep::owner(space, owner);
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

    /// A change of `owner` of `space`: the code that read it, which the caller retires once it holds no borrow of this
    /// table (`retire_codes`), as retiring drops code. Nothing is taken when no frame rests on the owner.
    #[inline(always)]
    pub(crate) fn retire(&mut self, space: Space, owner: u32) -> Vec<Rc<dyn DependentCode>> {
        let dependency = Dep::owner(space, owner);
        if self.registry.rests(dependency) { self.invalidate(dependency) } else { Vec::new() }
    }

    /// Unlinks `owner` of `space`'s readers and gives the code still alive among them, to retire as `retire` does.
    pub(crate) fn take(&mut self, space: Space, owner: u32) -> Vec<Rc<dyn DependentCode>> {
        self.invalidate(Dep::owner(space, owner))
    }

    /// `take` of every owner of `space`.
    pub(crate) fn take_all(&mut self, space: Space) -> Vec<Rc<dyn DependentCode>> {
        self.take_matching(|dependency| dependency.space() == space)
    }

    fn take_matching(&mut self, matches: impl Fn(Dep) -> bool) -> Vec<Rc<dyn DependentCode>> {
        let rested: Vec<Dep> = self.registry.rested().filter(|dependency| matches(*dependency)).collect();
        rested.into_iter().flat_map(|dependency| self.invalidate(dependency)).collect()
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
        retire_codes(self.take_matching(|_| true));
    }
}

/// Runs `work` on this thread's reader table. Retiring code is never done inside `work`: it drops code, which may
/// reach the table again.
pub(crate) fn readers<R>(work: impl FnOnce(&mut CodeReaders) -> R) -> R {
    READERS.with(|table| work(&mut table.borrow_mut()))
}

/// Retires `codes`, the readers a change took out of the table; whether there were any.
pub(crate) fn retire_codes(codes: Vec<Rc<dyn DependentCode>>) -> bool {
    let retired = !codes.is_empty();
    codes.into_iter().for_each(|code| code.retire());
    retired
}

/// Subscribes `code` to `owner` of `space` on this thread (`CodeReaders::subscribe`).
pub(crate) fn subscribe(space: Space, owner: u32, code: &Rc<dyn DependentCode>) -> bool {
    readers(|table| table.subscribe(space, owner, code))
}

/// A change of `owner` of `space` on this thread: retires its readers, whether any were.
#[inline(always)]
pub(crate) fn retire(space: Space, owner: u32) -> bool {
    retire_codes(readers(|table| table.retire(space, owner)))
}

/// Retires every reader of `space` on this thread: a holder that dies or resets calls this for its own space. Once
/// the thread's table is gone (thread exit), it has retired every reader already.
pub(crate) fn reset(space: Space) {
    let codes = READERS.try_with(|table| table.borrow_mut().take_all(space)).unwrap_or_default();
    retire_codes(codes);
}

/// The bytes of this thread's reader table: its one figure in the accounting.
pub(crate) fn memory_bytes() -> usize {
    readers(|table| table.memory_bytes())
}

#[cfg(test)]
impl CodeReaders {
    /// `retire`, with the codes retired (tests of one table).
    pub(crate) fn retire_now(&mut self, space: Space, owner: u32) -> bool {
        retire_codes(self.retire(space, owner))
    }
}
