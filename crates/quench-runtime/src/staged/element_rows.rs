//! Element access as staged rows: `base[key]` (`GetIndex`) and `base[key] = value`
//! (`SetIndex`) over a dense array's backing. The array is proved once per access (`dense_view`:
//! a direct array record, its backing and, for a store, its sole ownership; a frame that kept
//! the proof answers it), the key's int32 is read through the frame, and the element is the
//! shared dense read or replacement (`elements`). A frame that kept the view of a typed array
//! (`ElementView::Typed`, proved once at its loop's entering edge) answers the same rows with the
//! typed element (`typed_elements`): a Number read, a Number store converted to the kind. What the dense arm cannot decide (a hole, an
//! index past the backing, a store that adds an element or needs the barrier's log, a key that
//! is no int32) is the frame's host path (`PropertyFrame::index_get_host`, `store_added`):
//! the VM's own element step, which the interpreter makes itself.
//!
//! The interpreter's reads and replacements of a record array are the same rows without a
//! frame (`elements::concrete_record_element`, `concrete_record_replace`).

use crate::bytecode::Atom;
use crate::staged::op_kind::KindGroup;
use super::elements::{DenseView, prove_view, read_element};
#[cfg(test)]
use super::elements::replace_present;
use super::property::Owner;
use super::typed_elements::{
    TypedView, typed_read, typed_read_value, typed_write, typed_write_int,
};
use super::op_kind::{admitted, route, kind_types::{ElementRead_, ElementReadOperand_, ElementWrite_, ElementReadFields, ElementReadOperandFields, ElementWriteFields}};
use super::{ElementFrame, NumericStage, Operation, ArenaStage, Stage, Step};
#[cfg(test)]
use super::Concrete;
#[cfg(not(stencil_build))]
use crate::bytecode::{Op, WideInstruction};
use crate::staged::CallKind;
use crate::bytecode::{Operand, Register};
use crate::typed_ir::Type;

#[path = "element_rows/host_steps.rs"]
mod host_steps;
use host_steps::read_host;
#[path = "element_rows/write_steps.rs"]
mod write_steps;
use write_steps::write;
pub use write_steps::write_typed;

/// An array's elements as an access reads them, once proved: a dense array's backing or a
/// typed array's elements, whose kind the proof carries.
#[derive(Clone, Copy)]
pub enum ElementView<W> {
    Dense(DenseView<W>),
    Typed(TypedView<W>),
}

#[cfg(not(stencil_build))]
impl<W, P> Operation<W, P> {
    #[cfg(not(stencil_build))]
    /// The element rows of `decode`: `GetIndex` of a register base and a register or immediate
    /// key (the tier defines the result register), and `SetIndex`; `None` where the instruction
    /// completes a frame or an operand names a local or a field.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn decode_element(instruction: WideInstruction) -> Option<Self> {
        if instruction.result_flags() != 0 {
            return None;
        }
        Some(match instruction.op() {
            Op::GetIndex => match instruction.operand_b().register_index() {
                Some(base) => Self::ElementRead {
                    base,
                    key: instruction.operand_c(),
                    destination: instruction.result_register(),
                },
                None => Self::ElementReadOperand {
                    destination: instruction.result_register(),
                    base: instruction.operand_b(),
                    key: instruction.operand_c(),
                },
            },
            Op::SetIndex => Self::ElementWrite {
                value: instruction.register_a(),
                base: instruction.register_b(),
                key: instruction.register_c(),
                strict: instruction.boolean_flag()?,
            },
            _ => return None,
        })
    }
}

/// The dense view of `base` this access proves and keeps, from the array records.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn prove_and_keep<S: ArenaStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    base: S::Word,
    writable: bool,
    miss: S::Miss,
) -> Option<DenseView<S::Word>> {
    stage.heap_read();
    frame.array_records(stage)?;
    let view = prove_view(stage, base, writable, miss)?;
    frame.keep_view(stage, base, writable, view);
    Some(view)
}


/// The distance from the tagged key to the int32 tag is the index. After subtracting
/// origin (0 or 1), a negative int32 still lands at or beyond i32::MAX. Every other
/// tag lands farther away. The span's unsigned bounds check therefore proves all
/// three facts together, provided the distance stays full width until that check.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn span_access<S: Stage>(
    stage: &mut S,
    view: DenseView<S::Word>,
    key: S::Word,
) -> (DenseView<S::Word>, S::Word) {
    let index = super::value::int_payload(stage, key);
    (DenseView { within: false, ..view }, index)
}

/// `base[key]` of a frame that keeps no views: the element of any backing in place, else the
/// host read.
// Keep the frame and arena projection visible to scalar replacement.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn read_any_backing<S: NumericStage + ArenaStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    object: S::Word,
    key: Operand,
    miss: S::Miss,
) -> Option<S::Word> {
    stage.heap_read();
    frame.array_records(stage)?;
    let Some(index) = frame.index_offset(stage, key, miss) else {
        return read_host(stage, frame, object, key, miss);
    };
    stage.heap_read();
    frame.element_probed(
        stage,
        miss,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage, _, absent| {
            super::elements::any_backing_element(stage, object, index, absent)
        },
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage, frame, miss| read_host(stage, frame, object, key, miss),
    )
}

/// `base[key]` through the view the access proved: a typed array's element, or the present dense
/// element, else the host read. The key's int32 is proved first, and leaves at the frame's miss
/// edge where it does not hold.
#[cfg_attr(not(stencil_build), inline)]
#[cfg_attr(stencil_build, inline(always))]
fn read_view<S: NumericStage + ArenaStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    view: ElementView<S::Word>,
    object: S::Word,
    key: Operand,
    miss: S::Miss,
) -> Option<S::Word> {
    // A live dense view already checks the full-width distance to the
    // end of its run. With a single miss edge this proves the key as well.
    // Host reads distinguish a bad key from a missing element.
    if let ElementView::Dense(dense) = view
        && !dense.within
        && !frame.reads_index_host()
        && let Some(word) = frame.tagged_index_word(stage, key)
    {
        stage.heap_read();
        let (span, index) = span_access(stage, dense, word);
        return read_element(stage, span, index, miss);
    }
    let index = frame.index_key(stage, key, miss)?;
    let index = stage.uextend32(index);
    match view {
        ElementView::Typed(view) if frame.typed_values() => {
            typed_read_value(stage, view, index, miss)
        }
        // An integer element that fits int32 is the int itself (`typed_read_integer`: the load,
        // with no Number made of it), so a consumer that wants an int -- a `switch`'s
        // `IntCaseIndex`, which otherwise converts a double on every dispatch -- reads it as one.
        ElementView::Typed(view) => typed_read(stage, view, index, miss),
        ElementView::Dense(view) => {
            stage.heap_read();
            frame.element_probed(
                stage,
                miss,
                #[cfg_attr(not(quench_unoptimized), inline(always))]
                |stage, _, absent| read_element(stage, view, index, absent),
                #[cfg_attr(not(quench_unoptimized), inline(always))]
                |stage, frame, miss| read_host(stage, frame, object, key, miss),
            )
        }
    }
}

/// The field lookup of `atom` on `base` that an access at a key the frame proves named is (`ElementFrame::named_key`):
/// the named access the key rule reduces it to, at no cache site of its own.
#[cfg(not(stencil_build))]
#[inline]
fn named_lookup(base: crate::bytecode::FieldBase, atom: Atom) -> crate::bytecode::FieldLookup {
    crate::bytecode::FieldLookup::Atom {
        atom,
        base,
        cache_site: crate::bytecode::SHARED_UNCACHED_SITE,
    }
}

/// `base[key]`: the present dense element, else the VM's read; a typed array's element where the
/// frame kept the view of one. The array and the key's int32 are proved first, and leave at the
/// frame's miss edge where they do not hold, so the host read only ever follows a hole or an
/// index past the backing.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn read<S: NumericStage + ArenaStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    base: Register,
    key: Operand,
) -> Option<S::Word> {
    #[cfg(not(stencil_build))]
    if let Some(atom) = frame.named_key(key) {
        let miss = frame.miss();
        let base = crate::bytecode::FieldBase::register(base);
        return super::property::get_field(stage, frame, base, named_lookup(base, atom), miss);
    }
    #[cfg(not(stencil_build))]
    if let Some(word) = frame.planned_element(stage, base, key) {
        return Some(word);
    }
    let miss = frame.miss();
    let object = frame.tagged(stage, base);
    let view = match frame.kept_view(stage, object, false) {
        Some(view) => view,
        None => match frame.proved_view(stage, object, false) {
            Some(view) => {
                let word = frame.key_word(stage, key)?;
                let (view, index) = span_access(stage, view, word);
                return read_element(stage, view, index, miss);
            }
            None if frame.reads_any_backing() => {
                return read_any_backing(stage, frame, object, key, miss);
            }
            None => ElementView::Dense(prove_and_keep(stage, frame, object, false, miss)?),
        },
    };
    read_view(stage, frame, view, object, key, miss)
}

/// `ElementRead`: the present element, else the VM's indexed read where the frame takes it
/// (`ElementFrame::element_load`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn read_step<S: NumericStage + ArenaStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    fields: ElementReadFields,
) -> Step<S::Word, F::Control> {
    let ElementReadFields { base, key, destination } = fields;
    match read(stage, frame, base, key) {
        Some(word) => Step::Value(word),
        None => load_element(stage, frame, (Operand::register(base), key), destination),
    }
}

/// `ElementReadOperand`: the VM's indexed read of an operand base.
#[cfg_attr(not(stencil_build), inline)]
#[cfg_attr(stencil_build, inline(always))]
fn load_operand_step<S: NumericStage + ArenaStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    fields: ElementReadOperandFields,
) -> Step<S::Word, F::Control> {
    let ElementReadOperandFields { destination, base, key } = fields;
    load_element(stage, frame, (base, key), destination)
}

/// `ElementWrite`: the present element replaced, else the VM's keyed store where the frame takes
/// it (`ElementFrame::element_store`). In line in every row as `read_step` is: out of line, the
/// row builds its whole frame and stage in memory for the call (~200 Ir per store).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn write_step<S: NumericStage + ArenaStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    fields: ElementWriteFields,
) -> Step<S::Word, F::Control> {
    let ElementWriteFields { value, base, key, strict } = fields;
    match write(stage, frame, (value, base, key)) {
        Some(word) => Step::Value(word),
        None => store_element(stage, frame, (base, key, value), strict),
    }
}

/// The VM's indexed read of `base[key]` into `destination`, which the frame takes where the dense
/// arm leaves it and it makes general loads (`general_loads`): a frame that makes none leaves here, in
/// line, so the cold call never takes it, and a row whose frame never escapes keeps it in registers.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn load_element<S: NumericStage + ArenaStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operands: (Operand, Operand),
    destination: Register,
) -> Step<S::Word, F::Control> {
    if !frame.general_loads() {
        return Step::Unresolved;
    }
    element_load_call(stage, frame, operands, destination)
}

/// `load_element`'s call-out.
#[cold]
#[cfg_attr(not(stencil_build), inline(never))]
#[cfg_attr(stencil_build, inline(always))]
fn element_load_call<S: NumericStage + ArenaStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (base, key): (Operand, Operand),
    destination: Register,
) -> Step<S::Word, F::Control> {
    stage.heap_read();
    stage.call(CallKind::Guest);
    let answer = frame.element_load(stage, [base, key], destination);
    super::callout::defining(stage, frame, answer, Some(destination))
}

/// The VM's keyed store of `object[index] = value`, which the frame takes where the dense arm
/// leaves it and it makes general stores (`general_stores`): a frame that makes none leaves here, in
/// line, as `load_element`'s does.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn store_element<S: NumericStage + ArenaStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operands: (Register, Register, Register),
    strict: bool,
) -> Step<S::Word, F::Control> {
    if !frame.general_stores() {
        return Step::Unresolved;
    }
    element_store_call(stage, frame, operands, strict)
}

/// `store_element`'s call-out.
#[cold]
#[cfg_attr(not(stencil_build), inline(never))]
#[cfg_attr(stencil_build, inline(always))]
fn element_store_call<S: NumericStage + ArenaStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (object, index, value): (Register, Register, Register),
    strict: bool,
) -> Step<S::Word, F::Control> {
    let store = super::KeyedStore {
        object,
        index,
        value,
        strict,
    };
    frame
        .element_store(stage, store)
        .map_or(Step::Unresolved, Step::Value)
}

/// The element rows of `step`: the word each produces, or `Unresolved` where the frame holds
/// no array records or no host path for what the dense arm leaves.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn step_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    route!(KIND, operation, ElementRead_, fields => read_step(stage, frame, fields));
    route!(KIND, operation, ElementReadOperand_, fields => load_operand_step(stage, frame, fields));
    if let Some(fields) = admitted::<KIND, ElementWrite_, _, _>(operation) {
        return write_step(stage, frame, fields);
    }
    Step::Unresolved
}

/// The interpreter's replacement of the present element `index` of a direct array among the array
/// records with `value`, which the caller's gate proved needs no barrier log: the
/// row's store arm without a frame; `false` for any other base, a backing or array that is not
/// the array's own to write in place, a hole or an index past the elements.
#[cfg_attr(not(quench_unoptimized), inline(always))]
#[cfg(test)]
pub(crate) fn concrete_record_replace(
    heap: &mut crate::heap::Heap,
    base: crate::Value,
    index: usize,
    value: crate::Value,
) -> bool {
    if !heap.holds_ordinary_elements(base) {
        return false;
    }
    let mut stage = Concrete::reading(heap);
    prove_view(&mut stage, base.to_bits(), true, ())
        .and_then(|view| replace_present(&mut stage, view, index as u64, value.to_bits(), ()))
        .is_some()
}
