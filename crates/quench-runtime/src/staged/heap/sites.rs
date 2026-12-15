//! The property-add, naming and `instanceof` operations of a staged frame, each over the frame's
//! miss edge or its operand words.

use crate::staged::op_kind::KindGroup;
use super::*;
use op_kind::{split_admitted, admitted};

/// The property-add and naming sites over the frame's miss edge: a hit defines the written word, a
/// decline leaves the record to the VM (`add::site_add`, `naming::site_name`).
#[inline(always)]
pub(super) fn site_step_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    let operation = match split_admitted::<KIND, AddSite_, _, _>(operation) {
        Ok(fields) => return add_site_step(stage, frame, fields),
        Err(operation) => operation,
    };
    let operation = match split_admitted::<KIND, NamingSite_, _, _>(operation) {
        Ok(fields) => return naming_site_step(stage, frame, fields),
        Err(operation) => operation,
    };
    match admitted::<KIND, InstanceOf_, _, _>(operation) {
        Some(fields) => instance_of_step(stage, frame, fields),
        None => Step::Unresolved,
    }
}

/// A property-add site: the written value is the word the add defines.
#[inline(always)]
fn add_site_step<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    fields: AddSiteFields<S::Word>,
) -> Step<S::Word, F::Control> {
    let AddSiteFields {
        object,
        edge,
        link,
        form,
        value,
    } = fields;
    let done = add::site_add(stage, object, (edge, link), form, value, frame.miss());
    defined_step(value, done)
}

/// A naming site: the defined word is the name.
#[inline(always)]
fn naming_site_step<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    fields: NamingSiteFields<S::Word>,
) -> Step<S::Word, F::Control> {
    let NamingSiteFields {
        function,
        naming,
        form,
        name,
    } = fields;
    let done = naming::site_name(stage, function, naming, form, name, frame.miss());
    defined_step(name, done)
}

/// `instanceof` over the frame's constructor check: the boolean it decides is written to the
/// destination, and a frame that cannot decide leaves the row.
#[inline(always)]
fn instance_of_step<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    fields: InstanceOfFields,
) -> Step<S::Word, F::Control> {
    let InstanceOfFields {
        destination,
        value,
        constructor,
    } = fields;
    let (value, constructor) = (frame.tagged(stage, value), frame.tagged(stage, constructor));
    // The chain walk reads the heap, and the VM's fallback runs `Symbol.hasInstance`, which is guest code.
    stage.heap_read();
    stage.call(CallKind::Guest);
    let Some(holds) = frame.instance_of(stage, value, constructor) else {
        return Step::Unresolved;
    };
    let (boolean, fact) = frame.boolean(stage, holds);
    frame.write(stage, destination, boolean, fact);
    Step::Value(boolean)
}
