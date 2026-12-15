//! A property's holes bind a read plan and its frame's VM callout. The stencil passes the
//! decoded fields directly to the interpreter's property steps (`staged/property/step.rs`).
//! The plan type fixes the read, either IC operations or a linked prototype constant.
//! `stage.site(..)` consumes the holes in the order the stitcher supplies them.

use crate::stage::{StencilStage, stage_site};
use crate::staged::{Step, stencil_rows::step_field_read_of};
use crate::bytecode::{FieldBase, FieldLookup, Register};
use crate::codes::{CHAIN_SECOND_AT, HELD_LINK_AT};
use crate::layout::{
    CONTEXT_THIS, JS_STEP_FIELD_ENTRIES, JS_STEP_LOOP_ENTRY,
};
use crate::places::{DEST, LEFT, Places, View, site_object};
use crate::staged::ic::IcOp;
use crate::staged::object::direct_object_record;
use crate::staged::property::{self, Owner, PlanSource, PrototypeProof, ReadPlan, StorePlan};
use crate::staged::region::Region;
use crate::staged::slot_store::{own_flat_store, store_admitted};
use crate::staged::{ArenaStage, Concrete, PropertyFrame, Stage, entry};
use quench_edge::id::ShapeId;
use crate::typed_ir::Rep;
use crate::words::{
    HOLE_A, HOLE_B, S, context_word, hole64, is_double_bits, is_int_bits, payload, word_at,
};

/// The VM callout a row's property frame answers beside its plan.
#[derive(Clone, Copy)]
pub(crate) enum Callout {
    /// No callout: the row's plan is the whole read.
    Plan,
    /// The loop entry's field at the entry record's byte offset (`FIELD_ROW`).
    LoopEntry,
    /// The site's cache entry read (`SITE_ROW`, `THIS_SITE_ROW`); `chained` reads a nested pair of
    /// entries (`ENTRY`).
    SiteRead { chained: bool },
    /// The site's cache entry store (`SITE_STORE_ROW`, `THIS_STORE_ROW`), through the store gate
    /// where `gated`.
    SiteStore { gated: bool },
    /// The own flat-slot store of a cache row (`IC_SET_ROW`, `IC_SET_INT_ROW`), of an int32 only
    /// where `int`.
    FlatStore { int: bool },
}

/// A prototype-held read a row folds (`HELD_ROW`), its operands read from the row's holes: the receiver
/// word, the exact shape and prototype link hole 1 packs (low and high half), and the held value (hole 2).
#[derive(Clone, Copy)]
pub(crate) struct HeldRead {
    shape: ShapeId,
    /// The prototype link paired with its held value.
    constant: [(u32, u64); 1],
}

impl HeldRead {
    /// The held read of a `HELD_ROW`: the object (the activation's receiver for an `ENTRY` row, else
    /// the site's), with its shape and prototype link (hole 1) and the link's constant (hole 2).
    #[inline(always)]
    pub(crate) fn of<const ENTRY: bool>(s: &S) -> (u64, Self) {
        let object = if ENTRY {
            context_word(s.frame, CONTEXT_THIS)
        } else {
            site_object(s)
        };
        let receiver = hole64::<HOLE_A>();
        let link = (receiver >> HELD_LINK_AT) as u32;
        (
            object,
            Self {
                shape: ShapeId::from_raw(receiver as u32),
                constant: [(link, hole64::<HOLE_B>())],
            },
        )
    }
}

impl ReadPlan for HeldRead {
    #[inline(always)]
    fn read<S: ArenaStage, F: PropertyFrame<S>>(
        self,
        stage: &mut S,
        frame: &mut F,
        owner: Owner,
        object: S::Word,
        miss: S::Miss,
    ) -> Option<S::Word> {
        let [(expected_link, _)] = self.constant;
        let proof = PrototypeProof::Linked { expected_link };
        property::inherited(
            stage,
            frame,
            (owner, false),
            object,
            (self.shape, &self.constant, proof),
            miss,
        )
    }
}

impl<const N: usize> ReadPlan for [IcOp<'static>; N] {
    #[inline(always)]
    fn read<S: ArenaStage, F: PropertyFrame<S>>(
        self,
        stage: &mut S,
        frame: &mut F,
        owner: Owner,
        object: S::Word,
        miss: S::Miss,
    ) -> Option<S::Word> {
        if const { N == 0 } {
            return None;
        }
        property::ops_read(stage, frame, (owner, false), object, &self, miss)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct RowPlans<P>(P);

impl<P: ReadPlan> PlanSource for RowPlans<P> {
    type Read<'a>
        = P
    where
        Self: 'a;

    #[inline(always)]
    fn field_plan(&self, _lookup: FieldLookup) -> Option<P> {
        Some(self.0)
    }

    /// Every store of a row is the VM's callout (`StorePlan::Host`): the row's own store is
    /// `Callout::FlatStore`, `SiteStore`, which the frame answers through `field_store_host`.
    #[inline(always)]
    fn store_plan(&self, _site: u16) -> Option<StorePlan<'_>> {
        Some(StorePlan::Host)
    }
}

/// A row's property view: the plan `read`, the callout, the lexical binding a name row reads (`lexical`),
/// and the receiver word `LEFT` reads when the row supplies it separately.
pub(crate) struct Planned<P> {
    read: P,
    pub(crate) callout: Callout,
    pub(crate) lexical: Option<u64>,
    /// The receiver word register `LEFT` reads, where the row's holes name it elsewhere than hole 1: an IC
    /// get's receiver sits above the destination in hole 0 (`site_object`), and hole 1 is the upper-word table.
    receiver: Option<u64>,
}

impl<P: ReadPlan> View for Planned<P> {
    type Plans = RowPlans<P>;

    #[inline(always)]
    fn plans(&self) -> RowPlans<P> {
        RowPlans(self.read)
    }

    #[inline(always)]
    fn read_override(&self, register: Register) -> Option<u64> {
        if register == LEFT { self.receiver } else { None }
    }

    #[inline(always)]
    fn tagged_override(&self, register: Register) -> Option<u64> {
        self.read_override(register)
    }

    #[inline(always)]
    fn lexical(&self) -> Option<u64> {
        self.lexical
    }

    /// A property row's frame has no register file of its own (`CallFrame` is not reached through it).
    #[inline(always)]
    fn call_registers(&self, _s: &S) -> Option<u64> {
        None
    }

    /// The activation's bound receiver, from the payload (the `THIS_*` rows).
    #[inline(always)]
    fn field_this(&self, s: &S) -> Option<u64> {
        Some(context_word(s.frame, CONTEXT_THIS))
    }

    /// The loop entry's field (`FIELD_ROW`): the entry record's word at hole 1.
    #[inline(always)]
    fn entry_field(&self, s: &S, stage: &mut Concrete, _lookup: FieldLookup) -> Option<u64> {
        match self.callout {
            Callout::LoopEntry => {
                let record = word_at(payload(s), JS_STEP_LOOP_ENTRY);
                let offset = stage_site(stage);
                Some(entry::entry_word(stage, record, offset))
            }
            _ => None,
        }
    }

    /// The VM's cached read of the site (`FieldGetHost`), through the site's cache entry.
    #[inline(always)]
    fn field_get_host(&self, s: &S, stage: &mut Concrete, object: u64, miss: ()) -> Option<u64> {
        let Callout::SiteRead { chained } = self.callout else {
            return None;
        };
        let entries = field_entries(s);
        // No function record table (`entry::readable_record`): a read of a function's own field misses, so
        // the call that follows runs the interpreter's builtin row (265 Ir) and not a body's native call
        // (`region_call_in_lane`, 1,250 Ir); it takes the table once a body's native call costs no more.
        let tables = (entries, 0);
        if chained {
            let offsets = hole64::<HOLE_B>();
            entry::site_chain(
                stage,
                tables,
                object,
                (offsets & u64::from(u32::MAX), offsets >> CHAIN_SECOND_AT),
                miss,
            )
        } else {
            let offset = stage_site(stage);
            entry::site_read(stage, tables, object, offset, miss)
        }
    }

    /// The VM's own-field store of `value` (the store plan's host join): the site's cache entry
    /// store, or the flat own-slot store of a cache row.
    #[inline(always)]
    fn field_store_host(
        &self,
        s: &S,
        stage: &mut Concrete,
        object: u64,
        value: u64,
        miss: (),
    ) -> Option<()> {
        match self.callout {
            Callout::SiteStore { gated } => {
                let entries = field_entries(s);
                let offset = stage_site(stage);
                entry::site_store(stage, entries, object, offset, (value, gated, None), miss)
            }
            Callout::FlatStore { int } => flat_store(stage, s, object, value, int),
            Callout::Plan | Callout::LoopEntry | Callout::SiteRead { .. } => None,
        }
    }
}

/// The planned frame for a row: `places` with the plan `read` and the callout, the frame the rows that
/// run the staged step themselves build (`site_rows`, `ic_rows`), so the row names the `Operation` it runs.
#[inline(always)]
pub(crate) fn planned_frame<P: ReadPlan>(
    places: Places,
    read: P,
    callout: Callout,
) -> Places<Planned<P>> {
    places.with_view(Planned { read, callout, lexical: None, receiver: None })
}

/// An IC or held read uses the same GetField row. The plan fixes the guards and
/// the caller provides the receiver word its holes or activation identify.
#[inline(always)]
pub(crate) fn planned_read<P: ReadPlan>(
    stage: &mut StencilStage,
    places: Places,
    receiver: u64,
    read: P,
) -> (Step<u64, ()>, S) {
    let mut frame = planned_frame(places, read, Callout::Plan);
    frame.view.receiver = Some(receiver);
    let step = step_field_read_of(
        stage,
        &mut frame,
        FieldBase::register(LEFT),
        DEST,
    );
    (step, frame.s)
}

/// The frame of a name row whose binding is the global lexical one at `address` (`GlobalBinding::Lexical`).
#[inline(always)]
pub(crate) fn lexical_frame<const D: u8, const A: u8, const B: u8>(
    s: S,
    address: u64,
) -> Places<Planned<[IcOp<'static>; 0]>> {
    let mut frame = planned_frame(Places::new::<D, A, B>(s), [], Callout::Plan);
    frame.view.lexical = Some(address);
    frame
}

/// The cache entry table of the activation: the field entries.
#[inline(always)]
fn field_entries(s: &S) -> u64 {
    word_at(payload(s), JS_STEP_FIELD_ENTRIES)
}

/// The flat own-slot store of `value` into the object `object` names (the cache row's store):
/// a number, an int32 where `int`, into a program that stores in place and whose method cache
/// names no atom it stores to (`store_admitted`), through a direct object of the exact
/// shape its entry holds. Nothing is written where it leaves.
#[inline(always)]
fn flat_store(stage: &mut Concrete, s: &S, object: u64, value: u64, int: bool) -> Option<()> {
    if !(is_int_bits(value) || is_double_bits(value)) || (int && !is_int_bits(value)) {
        return None;
    }
    let base = payload(s);
    let specialized = stage.stores_specialized(base as u64);
    store_admitted(stage, specialized, ())?;
    let (id, record) = direct_object_record(stage, object, ())?;
    let rep = if int {
        Rep::Int32
    } else {
        Rep::Tagged
    };
    own_flat_store(
        stage,
        record,
        id,
        quench_edge::ShapeId::from_raw(0),
        0,
        (value, rep, crate::typed_ir::Type::ANY),
        (),
    )
}
