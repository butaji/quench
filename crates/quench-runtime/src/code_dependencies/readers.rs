//! The readers of every owner space: each published code that read an owner (a slot owner, a shape, a layout, a
//! global cell, a root constant, a prototype value) is an entry of one memo, keyed by (code, owner) and resting on the
//! owner as `Dep::owner(space, owner)` in the one registry (`quench_rows::Dependencies`). A change of the owner
//! retires the readers resting on it, and the memo hands back the code each one held, which is then retired. One
//! table serves the thread (`READERS`), so an owner number names its owner within its space: a change retires every
//! reader of that number, which may over-retire across holders of one thread.

use super::DependentCode;
use quench_rows::lifecycle::{self, AffectedFrames, Change};
use quench_rows::memo::Memo;
use quench_rows::registry::{FrameId, Registry};
use quench_rows::cost::DependencyClass;
use quench_rows::{Dep, Dependencies, Space, Stamp};
use crate::trace::Channel;
use crate::vm::cost_facts;
use std::rc::{Rc, Weak};

/// A published code object's id in the table: allocated once, at its first subscribe, and kept by the code. Addresses
/// are not used, since a freed code's address is reused.
type CodeId = u64;

/// A reader: a code and an owner it read. One entry per pair.
type Reader = (CodeId, Dep);

type Code = Weak<dyn DependentCode>;

thread_local! {
    /// This thread's one reader table (every owner space of `code_dependencies::space`).
    static READERS: std::cell::RefCell<CodeReaders> = std::cell::RefCell::new(CodeReaders::default());
}

#[derive(Default)]
pub struct CodeReaders {
    /// The readers' code, by reader; an entry is live while its frame rests on its owner.
    readers: Memo<Reader, Code>,
    registry: Dependencies,
    /// The last id handed out; ids start at 1, so a code whose id is 0 has none yet.
    last_id: CodeId,
}

impl CodeReaders {
    pub(crate) fn memory_bytes(&self) -> usize {
        self.readers.memory_bytes()
    }

    /// The id of `code`, given at its first subscribe.
    fn id_of(&mut self, code: &Rc<dyn DependentCode>) -> CodeId {
        let id = code.reader_id();
        if id.get() == 0 {
            self.last_id += 1;
            id.set(self.last_id);
        }
        id.get()
    }

    /// Subscribes `code` to `owner` of `space`, once: a code already a reader of the owner is not subscribed again. A
    /// reader whose code is gone is reclaimed at the next sweep or invalidation.
    pub fn subscribe(&mut self, space: Space, owner: u32, code: &Rc<dyn DependentCode>) -> bool {
        let dependency = Dep::owner(space, owner);
        let reader = (self.id_of(code), dependency);
        if self.readers.contains(&reader) {
            return true;
        }
        if self.registry.sweep_due(dependency) {
            self.release_dead(dependency);
        }
        let stamp = Stamp { dependency, generation: self.registry.generation(dependency) };
        match lifecycle::publish(Rc::downgrade(code), &[stamp], &mut self.registry) {
            Ok(entry) => {
                self.readers.insert(reader, entry);
                true
            }
            Err(_) => false,
        }
    }

    /// Releases the readers of `dependency` whose code is gone: their frames and entries are freed.
    fn release_dead(&mut self, dependency: Dep) {
        let dead: Vec<FrameId> = self
            .registry
            .resting_on(dependency)
            .filter(|frame| self.readers.residual_of(*frame).is_some_and(|code| code.strong_count() == 0))
            .collect();
        for frame in dead {
            self.readers.drop_frame(frame);
            self.registry.release(frame);
        }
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

    /// Advances `dependency` and takes the code of each reader it retires, alive ones only.
    fn invalidate(&mut self, dependency: Dep) -> Vec<Rc<dyn DependentCode>> {
        self.change(dependency).1
    }

    /// Advances `dependency` once in the one registry, takes its readers' live code, and gives what the change
    /// retired, for the registry's other memos (the interpreter's specializations) to follow.
    pub(crate) fn change(&mut self, dependency: Dep) -> (AffectedFrames, Vec<Rc<dyn DependentCode>>) {
        let (affected, evicted) = self.readers.retire(&mut self.registry, &Change { dependency });
        report_retire(&affected);
        (affected, evicted.into_iter().filter_map(|code| code.upgrade()).collect())
    }
}

/// `QUENCH_TRACE=laws`: one `QUENCH_RETIRE` line per retirement, after its dependency's generation bump. The
/// quench-rows crate names no trace channel, so the runtime, where every retirement passes, prints it.
#[cold]
#[inline(never)]
fn report_retire(affected: &AffectedFrames) {
    if !Channel::Laws.on() {
        return;
    }
    let dep = affected.dependency;
    eprintln!(
        "QUENCH_RETIRE dep={}:{} generation={}",
        dep.space().0,
        dep.index(),
        affected.generation.0
    );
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

/// Runs `work` on this thread's one registry (`quench_rows::Dependencies`): the registry the reader table and the
/// interpreter's specializations (`vm::specializations`) both stamp against, so a change either side makes (a shape
/// departure, a hook installed) advances the dependency for both. Retiring code is never done inside `work`.
pub(crate) fn registry<R>(work: impl FnOnce(&mut Dependencies) -> R) -> R {
    READERS.with(|table| work(&mut table.borrow_mut().registry))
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
    let codes = readers(|table| table.retire(space, owner));
    if !codes.is_empty() {
        cost_facts::count_invalidation(class_of(space));
    }
    retire_codes(codes)
}

/// The class of the dependencies of each owner space, by its number (the `space` consts): a shape, slot, layout,
/// integrity or field cache step is `Shape`, a site's feedback `Feedback`, the rest `Callee`.
const SPACE_CLASSES: [DependencyClass; 20] = [
    DependencyClass::Callee,
    DependencyClass::Shape,
    DependencyClass::Callee,
    DependencyClass::Shape,
    DependencyClass::Shape,
    DependencyClass::Callee,
    DependencyClass::Callee,
    DependencyClass::Callee,
    DependencyClass::Shape,
    DependencyClass::Callee,
    DependencyClass::Callee,
    DependencyClass::Callee,
    DependencyClass::Shape,
    DependencyClass::Feedback,
    DependencyClass::Shape,
    DependencyClass::Callee,
    DependencyClass::Callee,
    DependencyClass::Shape,
    DependencyClass::Callee,
    DependencyClass::Callee,
];

/// The class of `space`'s dependencies: `Callee` for a space the table does not name.
fn class_of(space: Space) -> DependencyClass {
    SPACE_CLASSES.get(usize::from(space.0)).copied().unwrap_or(DependencyClass::Callee)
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
