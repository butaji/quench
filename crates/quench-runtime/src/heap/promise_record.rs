//! A promise's state ([[PromiseState]], [[PromiseResult]], its reactions and the host's view
//! of it), owned by its `Cell::Promise` so a collection traces it with the promise and frees it
//! with the promise.
use super::promise_rejection_state::{PromiseRejectionPhase, PromiseRejectionState};
use super::promise_abandoned::AbandonedHostContexts;
use super::promise_host_context::StoredHostContext;
use super::slab::Slab;
use super::{Object, Value};
use std::num::{NonZeroU32, NonZeroU64};

/// The slab of `PromiseRare` that each promise record's `rare` names (`None` for none). The
/// heap owns it (`Heap::promise_rare`), and a promise's slot is freed when the promise dies.
pub(crate) type PromiseRareTable = Slab<PromiseRare>;

/// Bytes of zeroed padding between a promise's object and its record.
const PAD_BYTES: usize = 4;

/// What a `Cell::Promise` owns, in one allocation: the promise's ordinary object and its
/// state. Two boxes cost a promise an allocation header and a rounding more (200k live
/// promises: 177 -> 186 MiB).
#[derive(Debug)]
#[repr(C)]
pub struct PromiseCell {
    pub(crate) object: Object,
    /// Zeroed padding from the object's 4-byte alignment to the record's 8, so an image never
    /// carries uninitialised bytes.
    pad: [u8; PAD_BYTES],
    pub(crate) record: PromiseRecord,
}

impl PromiseCell {
    #[inline]
    pub(crate) fn new(object: Object, record: PromiseRecord) -> Self {
        Self {
            object,
            pad: [0; PAD_BYTES],
            record,
        }
    }
}

// SAFETY: a promise cell is field by field: `object` is an `Object` (no address, `Relocatable`);
// `pad` is zeroed by `new`; `record` is a `PromiseRecord` (its own impl below). `repr(C)` lays
// `object` at 0, the pad at 12 and `record` at 16, with no gap. No drop glue.
unsafe impl crate::heap::side_arena::Relocatable for PromiseCell {}
const _: () = assert!(size_of::<PromiseCell>() == 48);

// SAFETY: a promise record is field by field: `first` is three `Value` words (no address, every
// bit pattern valid); `rare` is an `Option<NonZeroU32>` (every bit pattern valid: zero is `None`),
// whose slot `has_valid_codes` checks;
// `state`, `phase`, `has_first` and `module_evaluation` are codes or 0-or-1 flags, checked by
// `has_valid_codes`. `repr(C)` lays them at 0, 24, 28, 29, 30 and 31 with no gap. No drop glue.
unsafe impl crate::heap::side_arena::Relocatable for PromiseRecord {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PromiseState {
    Pending,
    Fulfilled,
    Rejected,
}

impl PromiseState {
    const ALL: [Self; 3] = [Self::Pending, Self::Fulfilled, Self::Rejected];

    /// The `u8` code a promise record keeps the state as; `from_code` takes it back.
    #[inline]
    pub(crate) const fn code(self) -> u8 {
        self as u8
    }

    /// The state with this code, `None` for an unknown one.
    #[inline]
    pub(crate) fn from_code(code: u8) -> Option<Self> {
        Self::ALL.get(usize::from(code)).copied()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct PromiseReaction {
    pub(crate) on_fulfilled: Value,
    pub(crate) on_rejected: Value,
    pub(crate) next: Value,
    pub(crate) execution_context: StoredHostContext,
}
/// A promise's reactions, as they leave a record that settles. Most promises gain one `then`
/// before they settle, which the record keeps inline.
pub(crate) type PromiseReactions = smallvec::SmallVec<[PromiseReaction; 1]>;

/// A promise's [[PromiseState]], [[PromiseResult]], reactions, rejection tracking and host
/// context, in 32 bytes. A pending promise has reactions and no result or rejection
/// identifier; a settled one has a result, maybe an identifier, and no reactions: the two
/// share `first`. Host contexts, the promise's and its first reaction's, and the reactions
/// after the first, which most promises lack, live in a slab slot the heap owns
/// (`PromiseRare`), named by `rare`: a slot id rather than a box keeps the record at 32 bytes
/// and holds the rare part beside the other records, where a snapshot can write it.
#[derive(Debug)]
#[repr(C)]
pub struct PromiseRecord {
    /// Pending: the first reaction's values, when `has_first`. Settled: `on_fulfilled` is
    /// the result, `on_rejected` is undefined, and `next` holds the rejection's identifier
    /// as a number (undefined for none), never a heap value.
    first: FirstReaction, // AUDIT(TOD-2542 #63b) open work order (do it, then delete this comment; never delete it unfixed): replace the overloaded first slot with enum {Pending{first, rare}, Settled{result, rejection}}.
    /// The id of the record's `PromiseRare` in `PromiseRareTable`: the host contexts and, while
    /// pending, the reactions after the first. `None` when there is none.
    rare: Option<NonZeroU32>,
    /// The `PromiseState` code (`PromiseState::code`).
    state: u8,
    /// The `PromiseRejectionPhase` code (`PromiseRejectionPhase::code`).
    phase: u8,
    /// 1 when `first` holds a pending promise's first reaction, else 0.
    has_first: u8,
    /// 1 when a module's async evaluation waits on this promise: settling it makes module
    /// advancement due (`PromiseRuntime::async_module_settled`), else 0.
    module_evaluation: u8,
}

// The fields pack with no gap: three `Value` words, then the id and four one-byte fields.
const _: () = assert!(size_of::<PromiseRecord>() == size_of::<FirstReaction>() + 8);

/// The values of a pending promise's first reaction, or a settled promise's result and
/// rejection identifier (`PromiseRecord::first`); its host context is rare.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub(crate) struct FirstReaction {
    pub(crate) on_fulfilled: Value,
    pub(crate) on_rejected: Value,
    pub(crate) next: Value,
}

const NO_FIRST: FirstReaction = FirstReaction {
    on_fulfilled: Value::UNDEFINED,
    on_rejected: Value::UNDEFINED,
    next: Value::UNDEFINED,
};

/// The reactions of a promise past its first, boxed as one word in `PromiseRare`.
#[derive(Clone, Debug, Default)]
pub(crate) struct PendingReactions(Vec<PromiseReaction>);

impl std::ops::Deref for PendingReactions {
    type Target = Vec<PromiseReaction>;

    fn deref(&self) -> &Vec<PromiseReaction> {
        &self.0
    }
}

impl std::ops::DerefMut for PendingReactions {
    fn deref_mut(&mut self) -> &mut Vec<PromiseReaction> {
        &mut self.0
    }
}

/// What few promises keep (`PromiseRecord::rare`), in a slot of the heap's `PromiseRareTable`.
#[derive(Debug)]
pub(crate) struct PromiseRare {
    pub(crate) host_context: StoredHostContext,
    /// Pending: the first reaction's host context.
    pub(crate) first_context: StoredHostContext,
    /// Pending: the reactions after the first, in order. Boxed behind one word, `None` until
    /// the second reaction arrives: a `Vec` inline would take 24 bytes from every slot.
    pub(crate) more: Option<Box<PendingReactions>>,
}

impl PromiseRare {
    /// The part of a promise made under `host_context`, with no reaction kept.
    fn of(host_context: StoredHostContext) -> Self {
        Self {
            host_context,
            first_context: StoredHostContext::NONE,
            more: None,
        }
    }
}

impl PromiseRecord {
    /// Stores a rare part in the table, its id. The table's id range is never exhausted in
    /// practice; past it the heap cannot hold the promise.
    fn insert_rare(table: &mut PromiseRareTable, rare: PromiseRare) -> NonZeroU32 {
        table
            .insert(rare)
            .and_then(NonZeroU32::new)
            .expect("the promise rare table is full")
    }

    /// A pending promise with no reactions under `host_context`.
    pub(crate) fn pending(table: &mut PromiseRareTable, host_context: StoredHostContext) -> Self {
        let rare = if host_context.get().is_some() {
            Some(Self::insert_rare(table, PromiseRare::of(host_context)))
        } else {
            None
        };
        Self {
            first: NO_FIRST,
            rare,
            state: PromiseState::Pending.code(),
            phase: PromiseRejectionPhase::Unobserved.code(),
            has_first: 0,
            module_evaluation: 0,
        }
    }

    /// Whether the codes and their combination decode, for a restored record: a settled promise
    /// has no first reaction, its rejection phase takes the identifier it carries, and the rare
    /// part it names is live. A snapshot writes no module evaluation promise, so none restores.
    pub(crate) fn has_valid_codes(&self, table: &PromiseRareTable) -> bool {
        let Some(state) = PromiseState::from_code(self.state) else {
            return false;
        };
        let Some(phase) = PromiseRejectionPhase::from_code(self.phase) else {
            return false;
        };
        let settled = state != PromiseState::Pending;
        let id = if settled { self.rejection_id() } else { None };
        self.has_first <= 1
            && self.module_evaluation == 0
            && !(settled && self.has_first == 1)
            && self.rare.is_none_or(|id| table.get(id.get()).is_some())
            && PromiseRejectionState::from_parts(phase, id).is_some()
    }

    /// The record's rare part, where it has one.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn rare_ref<'a>(&self, table: &'a PromiseRareTable) -> Option<&'a PromiseRare> {
        table.get(self.rare?.get())
    }

    /// The record's rare part, made on first use.
    fn rare_mut<'a>(&mut self, table: &'a mut PromiseRareTable) -> &'a mut PromiseRare {
        let id = *self
            .rare
            .get_or_insert_with(|| Self::insert_rare(table, PromiseRare::of(StoredHostContext::NONE)));
        table
            .get_mut(id.get())
            .expect("a promise's rare part is live")
    }

    /// The host context the promise was created under.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn host_context(&self, table: &PromiseRareTable) -> StoredHostContext {
        self.rare_ref(table)
            .map_or(StoredHostContext::NONE, |rare| rare.host_context)
    }

    /// [[PromiseState]], decoded from its code.
    #[inline]
    pub fn state(&self) -> PromiseState {
        match PromiseState::from_code(self.state) {
            Some(state) => state,
            None => unreachable!("a promise record holds an unknown state code"),
        }
    }

    #[inline]
    pub(crate) fn set_state(&mut self, state: PromiseState) {
        self.state = state.code();
    }

    /// The rejection phase, decoded from its code.
    #[inline]
    pub(crate) fn phase(&self) -> PromiseRejectionPhase {
        match PromiseRejectionPhase::from_code(self.phase) {
            Some(phase) => phase,
            None => unreachable!("a promise record holds an unknown phase code"),
        }
    }

    #[inline]
    pub(crate) fn set_phase(&mut self, phase: PromiseRejectionPhase) {
        self.phase = phase.code();
    }

    #[inline]
    pub(crate) fn has_first(&self) -> bool {
        self.has_first != 0
    }

    #[inline]
    pub(crate) fn set_has_first(&mut self, has_first: bool) {
        self.has_first = u8::from(has_first);
    }

    /// Whether a module's async evaluation waits on this promise.
    #[inline]
    pub(crate) fn module_evaluation(&self) -> bool {
        self.module_evaluation != 0
    }

    #[inline]
    pub(crate) fn set_module_evaluation(&mut self, waits: bool) {
        self.module_evaluation = u8::from(waits);
    }

    /// [[PromiseResult]]: undefined while pending.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn result(&self) -> Value {
        if self.state() == PromiseState::Pending {
            Value::UNDEFINED
        } else {
            self.first.on_fulfilled
        }
    }

    /// The identifier `set_rejection` wrote, exact as a number below 2^53.
    fn rejection_id(&self) -> Option<NonZeroU64> {
        self.first
            .next
            .as_number()
            .and_then(|id| NonZeroU64::new(id as u64))
    }

    pub(crate) fn rejection(&self) -> PromiseRejectionState {
        let id = if self.state() == PromiseState::Pending {
            None
        } else {
            self.rejection_id()
        };
        PromiseRejectionState::from_parts(self.phase(), id)
            .expect("a reported rejection keeps its identifier")
    }

    /// Records where the rejection is in the host's reporting. Only a settled promise's
    /// rejection carries an identifier.
    pub(crate) fn set_rejection(&mut self, rejection: PromiseRejectionState) {
        let (phase, id) = rejection.parts();
        if self.state() != PromiseState::Pending {
            self.first.next = id.map_or(Value::UNDEFINED, |id| Value::number(id.get() as f64));
        } else {
            assert!(
                id.is_none(),
                "a pending promise's rejection has no identifier"
            );
        }
        self.set_phase(phase);
    }

    /// Adds a reaction to a pending promise.
    pub(crate) fn push_reaction(&mut self, table: &mut PromiseRareTable, reaction: PromiseReaction) {
        debug_assert_eq!(self.state(), PromiseState::Pending);
        if self.has_first() {
            self.rare_mut(table)
                .more
                .get_or_insert_with(Default::default)
                .push(reaction);
            return;
        }
        let PromiseReaction {
            on_fulfilled,
            on_rejected,
            next,
            execution_context,
        } = reaction;
        self.first = FirstReaction {
            on_fulfilled,
            on_rejected,
            next,
        };
        if execution_context.get().is_some() {
            self.rare_mut(table).first_context = execution_context;
        }
        self.set_has_first(true);
    }

    /// The pending promise's first reaction, with its host context.
    fn first_reaction(&self, table: &PromiseRareTable) -> PromiseReaction {
        let FirstReaction {
            on_fulfilled,
            on_rejected,
            next,
        } = self.first;
        let execution_context = self
            .rare_ref(table)
            .map_or(StoredHostContext::NONE, |rare| rare.first_context);
        PromiseReaction {
            on_fulfilled,
            on_rejected,
            next,
            execution_context,
        }
    }

    /// The pending promise's reactions, in order; none once it settled.
    pub(crate) fn reactions<'a>(
        &'a self,
        table: &'a PromiseRareTable,
    ) -> impl Iterator<Item = PromiseReaction> + 'a {
        let pending = self.state() == PromiseState::Pending;
        let first = (pending && self.has_first()).then(|| self.first_reaction(table));
        let more: &[PromiseReaction] = match self.rare_ref(table) {
            Some(rare) if pending => match &rare.more {
                Some(more) => more.as_slice(),
                None => &[],
            },
            _ => &[],
        };
        first.into_iter().chain(more.iter().copied())
    }

    /// Settles a pending promise with `result`, handing back its reactions. The rare part
    /// keeps the host context alone, or its slot is freed.
    pub(crate) fn settle(
        &mut self,
        table: &mut PromiseRareTable,
        state: PromiseState,
        result: Value,
    ) -> PromiseReactions {
        debug_assert_eq!(self.state(), PromiseState::Pending);
        debug_assert_ne!(state, PromiseState::Pending);
        let mut reactions = PromiseReactions::new();
        if self.has_first() {
            reactions.push(self.first_reaction(table));
        }
        if let Some(rare) = self.rare.and_then(|id| table.get_mut(id.get()))
            && let Some(more) = rare.more.as_mut()
        {
            reactions.extend(more.drain(..));
        }
        let host_context = self.host_context(table);
        if let Some(id) = self.rare {
            if host_context.get().is_some() {
                *table
                    .get_mut(id.get())
                    .expect("a promise's host context is in its rare part") =
                    PromiseRare::of(host_context);
            } else {
                table.remove(id.get());
                self.rare = None;
            }
        }
        self.set_has_first(false);
        self.set_state(state);
        self.first = FirstReaction {
            on_fulfilled: result,
            on_rejected: Value::UNDEFINED,
            next: Value::UNDEFINED,
        };
        reactions
    }

    /// Frees a dead promise's rare part after abandoning its host contexts to `abandoned`.
    /// The record is dead and is not read again, so its `rare` id is released exactly once.
    pub(crate) fn release(
        &self,
        table: &mut PromiseRareTable,
        abandoned: &mut AbandonedHostContexts,
    ) {
        abandoned.abandon(self, table);
        if let Some(id) = self.rare {
            table.remove(id.get());
        }
    }

    /// The rare part's id, which a parallel sweep lists for release in its settlement.
    pub(crate) fn rare_id(&self) -> Option<NonZeroU32> {
        self.rare
    }

    /// Bytes the reactions hold outside the record.
    pub(crate) fn reaction_heap_bytes(&self, table: &PromiseRareTable) -> usize {
        self.rare_ref(table).map_or(0, |rare| {
            let more = rare.more.as_deref().map_or(0, |more| {
                size_of::<Vec<PromiseReaction>>() + more.capacity() * size_of::<PromiseReaction>()
            });
            size_of::<PromiseRare>() + more
        })
    }

    pub(crate) fn append_roots(&self, table: &PromiseRareTable, roots: &mut Vec<Value>) {
        roots.push(self.result());
        for reaction in self.reactions(table) {
            roots.push(reaction.on_fulfilled);
            roots.push(reaction.on_rejected);
            roots.push(reaction.next);
        }
    }
}
