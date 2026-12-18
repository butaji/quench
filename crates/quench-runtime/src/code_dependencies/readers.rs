//! The readers of every owner space: each published code that read an owner (a slot owner, a shape, a layout, a
//! global cell, a root constant, a prototype value) is an entry of one memo, keyed by (code, owner) and resting on the
//! owner as `Dep::owner(space, owner)` in the one registry (`quench_rows::Dependencies`). A change of the owner
//! retires the readers resting on it, and the memo hands back the code each one held, which is then retired. One
//! table serves the thread (`READERS`), so an owner number names its owner within its space: a change retires every
//! reader of that number, which may over-retire across holders of one thread.

use super::DependentCode;
use super::space;
use quench_rows::lifecycle::{self, AffectedFrames, Change};
use quench_rows::depth_state::Full;
use quench_rows::memo::Memo;
use quench_rows::registry::FrameId;
use quench_rows::residual::{Certificate, Installed};
use quench_rows::cost::DependencyClass;
use quench_rows::{Dep, Dependencies, Space, Stamp};
use crate::trace::Trace;
use crate::vm::cost_facts;
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::{Rc, Weak};

/// A reader: a code, by its allocation's address, and an owner it read. One entry per pair. The entry's `Weak` keeps the
/// allocation reserved until the entry leaves the memo, so no other code can take the address while the key is live.
type Reader = (usize, Dep);

/// The address of `code`'s allocation: the reader key of the code.
fn code_key(code: &Rc<dyn DependentCode>) -> usize {
    Rc::as_ptr(code).cast::<u8>() as usize
}

type Code = Weak<dyn DependentCode>;

thread_local! {
    /// This thread's one reader table (every owner space of `code_dependencies::space`).
    static READERS: OnceCell<RefCell<CodeReaders>> = const { OnceCell::new() };
    /// Bitmask of dependency spaces with at least one enrolled frame in `READERS`.
    static ACTIVE_SPACES: Cell<u64> = const { Cell::new(0) };
}

/// Whether any frame is currently enrolled on `space` on this thread.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn space_active(space: Space) -> bool {
    ACTIVE_SPACES
        .try_with(|bits| bits.get() & Dependencies::space_bit(space) != 0)
        .unwrap_or(false)
}

#[derive(Default)]
pub struct CodeReaders {
    /// The readers' code, by reader; an entry is live while its frame rests on its owner.
    readers: Memo<Reader, Full, Code>,
    registry: Dependencies,
    /// The Jones census of the thread's installed residuals: the one sum over every installed code that keeps exits,
    /// the bodies and loop regions alike. Each published code holds a lease in it (`PublishedCode::count_exits`).
    installed: Installed,
}

impl CodeReaders {
    pub(crate) fn memory_bytes(&self) -> usize {
        self.readers.memory_bytes()
    }

    /// Subscribes `code` to each of `stamps`, one reader per dependency; whether all took. A code already a reader of a
    /// dependency is not subscribed to it again. A stamp whose generation moved refuses the code (`lifecycle::publish`).
    pub fn subscribe_stamps(&mut self, stamps: &[Stamp], code: &Rc<dyn DependentCode>) -> bool {
        stamps.iter().all(|stamp| self.subscribe_stamp(*stamp, code))
    }

    fn subscribe_stamp(&mut self, stamp: Stamp, code: &Rc<dyn DependentCode>) -> bool {
        let reader = (code_key(code), stamp.dependency);
        if self.readers.contains(&reader) {
            return true;
        }
        if self.registry.sweep_due(stamp.dependency) {
            self.release_dead(stamp.dependency);
        }
        match lifecycle::publish(Rc::downgrade(code), Certificate::exact(), std::slice::from_ref(&stamp), &mut self.registry) {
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn retire(&mut self, space: Space, owner: u32) -> Vec<Rc<dyn DependentCode>> {
        let dependency = Dep::owner(space, owner);
        if self.registry.rests(dependency) { self.change(dependency).1 } else { Vec::new() }
    }

    /// Unlinks `owner` of `space`'s readers and gives the code still alive among them, to retire as `retire` does.
    pub(crate) fn take(&mut self, space: Space, owner: u32) -> Vec<Rc<dyn DependentCode>> {
        self.change(Dep::owner(space, owner)).1
    }

    /// `take` of every owner of `space`.
    pub(crate) fn take_all(&mut self, space: Space) -> Vec<Rc<dyn DependentCode>> {
        let rested: Vec<Dep> = self.registry.rested_in(space).collect();
        let codes = self.take_deps(rested);
        self.registry.clear_space_active(space);
        codes
    }

    /// Changes each of `dependencies` in turn, and takes the live code its changes retire.
    fn take_deps(&mut self, dependencies: Vec<Dep>) -> Vec<Rc<dyn DependentCode>> {
        dependencies.into_iter().flat_map(|dependency| self.change(dependency).1).collect()
    }

    /// Advances `dependency` once in the one registry, takes its readers' live code, and gives what the change
    /// retired, for the registry's other memos (the interpreter's specializations) to follow.
    pub(crate) fn change(&mut self, dependency: Dep) -> (AffectedFrames, Vec<Rc<dyn DependentCode>>) {
        let (affected, evicted) = self.readers.retire(&mut self.registry, &Change { dependency });
        report_retire(&affected);
        (affected, evicted.into_iter().filter_map(|(_, code)| code.upgrade()).collect())
    }
}

/// `QUENCH_TRACE=laws`: one `QUENCH_RETIRE` line per retirement, after its dependency's generation bump. The
/// quench-rows crate names no trace channel, so the runtime, where every retirement passes, prints it.
#[cold]
#[inline(never)]
fn report_retire(affected: &AffectedFrames) {
    if !Trace::Laws.on() {
        return;
    }
    let dep = affected.dependency;
    eprintln!(
        "QUENCH_RETIRE dep={}:{} generation={}",
        dep.space().raw(),
        dep.index(),
        affected.generation.0
    );
}

impl Drop for CodeReaders {
    fn drop(&mut self) {
        let rested: Vec<Dep> = self.registry.rested().collect();
        retire_codes(self.take_deps(rested));
        let _ = ACTIVE_SPACES.try_with(|bits| bits.set(0));
    }
}

/// Runs `work` on this thread's reader table. Retiring code is never done inside `work`: it drops code, which may
/// reach the table again.
pub(crate) fn readers<R>(work: impl FnOnce(&mut CodeReaders) -> R) -> R {
    READERS.with(|slot| {
        let mut table = slot.get_or_init(RefCell::default).borrow_mut();
        let result = work(&mut table);
        ACTIVE_SPACES.with(|bits| bits.set(table.registry.active_spaces()));
        result
    })
}

/// Runs `work` on this thread's one registry (`quench_rows::Dependencies`): the registry the reader table and the
/// interpreter's specializations (`vm::specializations`) both stamp against, so a change either side makes (a shape
/// departure, a hook installed) advances the dependency for both. Retiring code is never done inside `work`.
pub(crate) fn registry<R>(work: impl FnOnce(&mut Dependencies) -> R) -> R {
    readers(|table| work(&mut table.registry))
}

/// Observation and enrollment create the table. A query or a retirement of
/// resting readers cannot find any before that, or after thread teardown.
/// Unconditional generation changes still use `readers`, even on a cold thread.
#[inline]
fn existing<R>(work: impl FnOnce(&RefCell<CodeReaders>) -> R) -> Option<R> {
    READERS.try_with(|slot| slot.get().map(work)).ok().flatten()
}

/// Retires `codes`, the readers a change took out of the table; whether there were any.
pub(crate) fn retire_codes(codes: Vec<Rc<dyn DependentCode>>) -> bool {
    let retired = !codes.is_empty();
    codes.into_iter().for_each(|code| code.retire());
    retired
}

/// The Jones census of this thread's installed residuals: the exit edges they keep. Zero once the thread's table is
/// gone (thread exit), which has retired every residual already.
pub fn jones_count() -> usize {
    existing(|table| table.borrow().installed.jones_count()).unwrap_or(0)
}

/// This thread's census handle, which a published code's exit lease is made from (`PublishedCode::count_exits`). Once
/// the thread's table is gone, the handle is a fresh census nothing reads.
pub(crate) fn installed() -> Installed {
    READERS.try_with(|slot| slot.get_or_init(RefCell::default).borrow().installed.clone()).unwrap_or_default()
}

/// Subscribes `code` to `stamps` on this thread (`CodeReaders::subscribe_stamps`).
pub(crate) fn subscribe_stamps(stamps: &[Stamp], code: &Rc<dyn DependentCode>) -> bool {
    readers(|table| table.subscribe_stamps(stamps, code))
}

/// The stamp of `dependency` at the generation it holds now: what a fact observed now rests on. Its stamp is
/// subscribed by `subscribe_stamps`, which refuses it once the dependency has moved on.
pub(crate) fn current_stamp(dependency: Dep) -> Stamp {
    registry(|registry| Stamp::at(dependency, registry))
}

/// Subscribes `code` to `owner` of `space` now, as the stamp `current_stamp` takes of it.
pub(crate) fn subscribe(space: Space, owner: u32, code: &Rc<dyn DependentCode>) -> bool {
    subscribe_stamps(&[current_stamp(Dep::owner(space, owner))], code)
}

/// A change of `owner` of `space` on this thread: retires its readers, whether any were.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn retire(space: Space, owner: u32) -> bool {
    if !space_active(space) {
        return false;
    }
    retire_active(space, owner)
}

#[inline(never)]
fn retire_active(space: Space, owner: u32) -> bool {
    let Some(codes) = existing(|table| table.borrow_mut().retire(space, owner)) else {
        return false;
    };
    if !codes.is_empty() {
        cost_facts::count_invalidation(class_of(space));
    }
    retire_codes(codes)
}

/// The class of `space`'s dependencies: a shape, slot, layout, integrity, field cache or table is `Shape`, a site's
/// feedback `Feedback`, the rest `Callee`.
fn class_of(space: Space) -> DependencyClass {
    match space {
        space::SHAPE
        | space::SLOT
        | space::LAYOUT
        | space::GLOBAL_LAYOUT
        | space::PROTOTYPE_LAYOUT
        | space::FIELD_CACHE
        | space::INTEGRITY
        | space::FIELD_TABLE => DependencyClass::Shape,
        space::SITE_FEEDBACK => DependencyClass::Feedback,
        _ => DependencyClass::Callee,
    }
}

/// Retires every reader of `space` on this thread: a holder that dies or resets calls this for its own space. Once
/// the thread's table is gone (thread exit), it has retired every reader already.
pub(crate) fn reset(space: Space) {
    let codes = existing(|table| {
        let mut table = table.borrow_mut();
        let codes = table.take_all(space);
        ACTIVE_SPACES.with(|bits| bits.set(table.registry.active_spaces()));
        codes
    })
    .unwrap_or_default();
    retire_codes(codes);
}

/// The bytes of this thread's reader table: its one figure in the accounting.
pub(crate) fn memory_bytes() -> usize {
    existing(|table| table.borrow().memory_bytes()).unwrap_or_default()
}

#[cfg(test)]
impl CodeReaders {
    /// `retire`, with the codes retired (tests of one table).
    pub(crate) fn retire_now(&mut self, space: Space, owner: u32) -> bool {
        retire_codes(self.retire(space, owner))
    }
    /// `subscribe_stamps` of the stamp `owner` of `space` has now (tests of one table).
    pub(crate) fn subscribe(&mut self, space: Space, owner: u32, code: &Rc<dyn DependentCode>) -> bool {
        let stamp = Stamp::at(Dep::owner(space, owner), &self.registry);
        self.subscribe_stamps(&[stamp], code)
    }
}

#[test]
fn cold_retirements_leave_the_table_dormant_until_observation() {
    use super::PublishedCode;

    std::thread::spawn(|| {
        assert!(!retire(space::SHAPE, 7));
        reset(space::SHAPE);
        assert_eq!(memory_bytes(), 0);
        assert_eq!(jones_count(), 0);
        assert!(existing(|_| ()).is_none());

        let stamp = current_stamp(Dep::owner(space::SHAPE, 7));
        let code: Rc<dyn DependentCode> = Rc::new(PublishedCode::new(()));
        assert!(subscribe_stamps(&[stamp], &code));
        assert!(!retire(space::SHAPE, 8));
        assert!(code.is_published());
        assert!(retire(space::SHAPE, 7));
        assert!(!code.is_published());
        let replacement: Rc<dyn DependentCode> = Rc::new(PublishedCode::new(()));
        assert!(!subscribe_stamps(&[stamp], &replacement));
        assert!(subscribe(space::SHAPE, 7, &replacement));
        reset(space::SHAPE);
        assert!(!replacement.is_published());
    })
    .join()
    .unwrap();
}
