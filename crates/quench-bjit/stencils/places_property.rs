//! The property rows' frame: a row's places wrapped with the plan its holes name and the VM
//! callout its site answers, so a property row runs its staged `Operation` (`GetField`,
//! `SetField`, `StoreField`, `FieldGetHost`) through `step_property`, the same definition the
//! interpreter and the specializers run (`staged/property.rs`, `staged/property_write.rs`).
//!
//! The frame carries its read program as a type. A linked constant and a
//! fixed sequence of IC operations use the same staged readers as dynamic
//! plans. Neither instantiates the other or the general plan interpreter.

use crate::bytecode::{FieldLookup, Operand, Register};
use crate::codes::{CHAIN_SECOND_AT, HELD_LINK_AT};
use crate::layout::{
    CONTEXT_THIS, JS_STEP_FIELD_ENTRIES, JS_STEP_LOOP_ENTRY, JS_STEP_OBJECT_RECORD_BASE,
};
use crate::places::{LEFT, Places, site_object};
use crate::stage::stage_site;
use crate::staged::ic::IcOp;
use crate::staged::object::direct_object_record;
use crate::staged::property::{self, Owner, PlanSource, PrototypeProof, ReadPlan, StorePlan};
use crate::staged::region::Region;
use crate::staged::slot_store::{own_flat_store, store_admitted};
use crate::staged::{
    ArenaStage, ArithFrame, CallFrame, Concrete, Constant, ElementFrame, Frame, GlobalBinding,
    GlobalFrame, NumericFrame, Operation, PropertyFrame, Stage, Step, entry, lexical_read,
    step_names_of,
};
use crate::typed_ir::Representation;
use crate::words::{
    HOLE_A, HOLE_B, S, context_word, hole64, is_double_bits, is_int_bits, payload, word_at,
};

/// Bits in a method-cache bitset word, as a shift.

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
    shape: u32,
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
                shape: receiver as u32,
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

/// A row's places with its plan and callout. The other families' frame hooks (elements, calls) are
/// not reached by the property operations a row runs, so their impls take the defaults. The global
/// hooks answer only where `lexical` names a global lexical binding's address (the lexical rows):
/// the name read is then `GlobalBinding::Lexical` and the store writes that binding.
pub(crate) struct PlannedPlaces<'a, P> {
    pub(crate) places: &'a mut Places,
    read: P,
    callout: Callout,
    lexical: Option<u64>,
    /// The bound receiver of a held read or an IC get.
    pub(crate) receiver: Option<u64>,
}

impl<'a, P: ReadPlan> Frame<Concrete> for PlannedPlaces<'a, P> {
    forward_places!();

    #[inline(always)]
    fn read(&mut self, stage: &mut Concrete, register: Register) -> u64 {
        match self.receiver {
            Some(receiver) if register == LEFT => receiver,
            _ => self.places.read(stage, register),
        }
    }

    #[inline(always)]
    fn tagged(&mut self, stage: &mut Concrete, register: Register) -> u64 {
        match self.receiver {
            Some(receiver) if register == LEFT => receiver,
            _ => self.places.tagged(stage, register),
        }
    }

    forward_places_locals!();

    /// The object record table, which a row's receiver and prototype reads address; a table the
    /// process has not reserved leaves.
    #[inline(always)]
    fn object_records(&mut self, stage: &mut Concrete) -> Option<u64> {
        let records = word_at(payload(&self.places.s), JS_STEP_OBJECT_RECORD_BASE);
        let present = stage.ne_imm(records, 0u32);
        stage.guard(present, ())?;
        Some(records)
    }
}

impl<'a, P: ReadPlan> crate::staged::AllocationFrame<Concrete> for PlannedPlaces<'a, P> {}

impl<'a, P: ReadPlan> ArithFrame<Concrete> for PlannedPlaces<'a, P> {
    forward_arith_places!();
}

impl<'a, P: ReadPlan> NumericFrame<Concrete> for PlannedPlaces<'a, P> {}

impl<'a, P: ReadPlan> GlobalFrame<Concrete> for PlannedPlaces<'a, P> {
    /// The lexical binding the row names (`lexical`), else the dynamic global the row's read answers.
    #[inline(always)]
    fn global_binding(&mut self, _proof: ()) -> GlobalBinding {
        match self.lexical {
            Some(address) => GlobalBinding::Lexical { address },
            None => GlobalBinding::Dynamic,
        }
    }

    /// The word of the lexical binding at `address`, read live and defined into `destination`; `None`
    /// where the binding is in its dead zone (the VM raises).
    #[inline(always)]
    fn global_lexical(
        &mut self,
        stage: &mut Concrete,
        destination: Register,
        address: u64,
        _proof: (),
    ) -> Option<()> {
        let word = lexical_read(stage, address, ())?;
        Frame::write(self, stage, destination, word, Representation::Tagged);
        Some(())
    }

    /// The store of `value` to the lexical binding the row names: the binding must be initialized
    /// (`lexical_read`), and its cell is one write (the record is a root the collector scans whole).
    #[inline(always)]
    fn global_write(
        &mut self,
        stage: &mut Concrete,
        _source: Register,
        _site: u16,
        value: u64,
        _initialize: bool,
    ) -> Option<()> {
        let address = self.lexical?;
        lexical_read(stage, address, ())?;
        stage.store_u64(Region::Cells.mutable(), address, 0, value);
        Some(())
    }
}
impl<'a, P: ReadPlan> ElementFrame<Concrete> for PlannedPlaces<'a, P> {}
impl<'a, P: ReadPlan> CallFrame<Concrete> for PlannedPlaces<'a, P> {}

impl<'a, P: ReadPlan> PropertyFrame<Concrete> for PlannedPlaces<'a, P> {
    type Plans = RowPlans<P>;

    #[inline(always)]
    fn plans(&self) -> RowPlans<P> {
        RowPlans(self.read)
    }

    /// The activation's bound receiver, from the payload (the `THIS_*` rows); a held read's receiver.
    #[inline(always)]
    fn field_this(&mut self, _stage: &mut Concrete, _miss: ()) -> Option<u64>
    where
        Self: Sized,
    {
        Some(
            self.receiver
                .unwrap_or_else(|| context_word(self.places.s.frame, CONTEXT_THIS)),
        )
    }

    /// The loop entry's field (`FIELD_ROW`): the entry record's word at hole 1.
    #[inline(always)]
    fn entry_field(&mut self, stage: &mut Concrete, _lookup: FieldLookup) -> Option<u64> {
        match self.callout {
            Callout::LoopEntry => {
                let record = word_at(payload(&self.places.s), JS_STEP_LOOP_ENTRY);
                let offset = stage_site(stage);
                Some(entry::entry_word(stage, record, offset))
            }
            _ => None,
        }
    }

    /// The VM's cached read of the site (`FieldGetHost`), through the site's cache entry.
    #[inline(always)]
    fn field_get_host(
        &mut self,
        stage: &mut Concrete,
        object: u64,
        _atom: u32,
        _site: u16,
        miss: (),
    ) -> Option<u64> {
        let Callout::SiteRead { chained } = self.callout else {
            return None;
        };
        let (entries, records) = field_tables(&self.places.s);
        // No function record table (`entry::readable_record`): a read of a function's own field misses, so
        // the call that follows runs the interpreter's builtin row (265 Ir) and not a body's native call
        // (`region_call_in_lane`, 1,250 Ir); it takes the table once a body's native call costs no more.
        let tables = (entries, records, 0);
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
        &mut self,
        stage: &mut Concrete,
        object: u64,
        _atom: u32,
        _site: u16,
        value: u64,
        miss: (),
    ) -> Option<()> {
        match self.callout {
            Callout::SiteStore { gated } => {
                let tables = field_tables(&self.places.s);
                let offset = stage_site(stage);
                entry::site_store(stage, tables, object, offset, (value, gated, None), miss)
            }
            Callout::FlatStore { int } => flat_store(stage, &self.places.s, object, value, int),
            Callout::Plan | Callout::LoopEntry | Callout::SiteRead { .. } => None,
        }
    }
}

#[inline(always)]
pub(crate) fn planned_frame<'a, P: ReadPlan>(
    places: &'a mut Places,
    read: P,
    callout: Callout,
) -> PlannedPlaces<'a, P> {
    PlannedPlaces {
        places,
        read,
        callout,
        lexical: None,
        receiver: None,
    }
}

/// The staged global-name operation `operation` (`LoadName` or `GlobalWrite`) run over `places` where
/// the name is the global lexical binding at `address` (`GlobalBinding::Lexical`): the step it made.
#[inline(always)]
pub(crate) fn run_lexical<const KIND: u16>(
    stage: &mut Concrete,
    places: &mut Places,
    address: u64,
    operation: Operation<u64, ()>,
) -> Step<u64, ()> {
    let mut frame = planned_frame(places, [], Callout::Plan);
    frame.lexical = Some(address);
    step_names_of::<KIND, _, _>(stage, &mut frame, operation)
}

/// The cache entry tables of the activation: the field entries and the object record table.
#[inline(always)]
fn field_tables(s: &S) -> (u64, u64) {
    let base = payload(s);
    (
        word_at(base, JS_STEP_FIELD_ENTRIES),
        word_at(base, JS_STEP_OBJECT_RECORD_BASE),
    )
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
    let records = word_at(base, JS_STEP_OBJECT_RECORD_BASE);
    let (id, record) = direct_object_record(stage, object, records, ())?;
    let rep = if int {
        Representation::Int32
    } else {
        Representation::Tagged
    };
    own_flat_store(
        stage,
        record,
        id,
        0,
        0,
        (value, rep, crate::typed_ir::Type::ANY),
        (),
    )
}
