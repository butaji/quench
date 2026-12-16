//! An element run as staged code reaches it. An array's payload word (plain) or its extras record
//! names the run by id; the run's header is `element_run` (the ElementRuns base plus id times the
//! stride). The values always follow the header: `ELEMENT_RUN_HEADER_BYTES` past it, whatever front
//! room the allocation keeps before the header (`RunHeader::front`, before the id, never after it).
//! Every header field is read through the layout of `staged::element_run_layout`.

use super::super::region::Region;
use super::super::stage::{Family, Id, IdField, load_id};
use super::super::{ArenaStage, Stage, Table};
use crate::heap::{ELEMENT_RUN_HEADER_BYTES, ELEMENT_RUN_STRIDE};

/// The element arena's runs: the family of the ids an array's payload word and an extras record
/// name.
#[derive(Clone, Copy)]
pub(crate) struct ElementRuns;

impl Family for ElementRuns {
    const TABLE: Table = Table::ElementRuns;
    const STRIDE: u64 = ELEMENT_RUN_STRIDE;
}

/// The address of the element run `run`: the ElementRuns base plus its index times the stride
/// (`Id::resolve`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn element_run<S: ArenaStage>(stage: &mut S, run: Id<S::Word, ElementRuns>) -> S::Word {
    run.resolve(stage)
}

/// The first value of the run whose header is `header`, past the header's words.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn first_value<S: Stage>(stage: &mut S, header: S::Word) -> S::Word {
    stage.add_imm(header, ELEMENT_RUN_HEADER_BYTES as u64)
}

/// The byte offset from a run's first value to its header field at `field` (an `ELEMENT_RUN_*_OFFSET`):
/// the header sits `ELEMENT_RUN_HEADER_BYTES` before its values.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) const fn from_values(field: usize) -> i32 {
    field as i32 - ELEMENT_RUN_HEADER_BYTES as i32
}

/// The run an extras record names as its indexed store (`ExtrasRecord::elements`), where `extras`
/// is the record's address (`object::extras_record`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn extras_run<S: Stage>(stage: &mut S, extras: S::Word) -> Id<S::Word, ElementRuns> {
    load_id(
        stage,
        Region::Payload.mutable(),
        extras,
        IdField::at(crate::heap::NATIVE_ARRAY_LAYOUT.extras_elements_offset),
    )
}
