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

use super::elements::{DenseView, prove_view, read_element, replace_present};
use super::property::Owner;
use super::typed_elements::{
    TypedView, typed_read, typed_read_value, typed_write, typed_write_int,
};
use super::{Concrete, ElementFrame, NumericStage, Operation, Stage, Step};
#[cfg(not(stencil_build))]
use crate::bytecode::{Op, WideInstruction};
use crate::bytecode::{Operand, Register};
use crate::typed_ir::Type;

#[path = "element_rows/host_steps.rs"]
mod host_steps;
use host_steps::read_host;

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
    #[inline(always)]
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
                strict: instruction.boolean_flag().unwrap_or(false),
            },
            _ => return None,
        })
    }
}

/// The dense view of `base` this access proves and keeps, from the array records.
#[inline(always)]
fn prove_and_keep<S: Stage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    base: S::Word,
    writable: bool,
    miss: S::Miss,
) -> Option<DenseView<S::Word>> {
    let records = frame.array_records(stage)?;
    let objects = frame.indexed_object_records(stage);
    let view = prove_view(stage, records, objects, base, writable, miss)?;
    frame.keep_view(stage, base, writable, view);
    Some(view)
}

/// The dense view of `base` the frame kept of an earlier access, else the one this access proves
/// and keeps.
#[inline(always)]
fn dense_view<S: Stage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    base: S::Word,
    writable: bool,
    miss: S::Miss,
) -> Option<DenseView<S::Word>> {
    if let Some(ElementView::Dense(view)) = frame.kept_view(stage, base, writable) {
        return Some(view);
    }
    prove_and_keep(stage, frame, base, writable, miss)
}

/// `base[key]` of a frame that keeps no views: the element of any backing in place, else the
/// host read.
#[cfg_attr(not(stencil_build), inline)]
#[cfg_attr(stencil_build, inline(always))]
fn read_any_backing<S: NumericStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    object: S::Word,
    key: Operand,
    miss: S::Miss,
) -> Option<S::Word> {
    let records = frame.array_records(stage)?;
    let objects = frame.indexed_object_records(stage);
    let Some(index) = frame.index_offset(stage, key, miss) else {
        return read_host(stage, frame, object, key, miss);
    };
    frame.element_probed(
        stage,
        miss,
        #[inline(always)]
        |stage, _, absent| {
            super::elements::any_backing_element(stage, records, objects, object, index, absent)
        },
        #[inline(always)]
        |stage, frame, miss| read_host(stage, frame, object, key, miss),
    )
}

/// `base[key]` through the view the access proved: a typed array's element, or the present dense
/// element, else the host read. The key's int32 is proved first, and leaves at the frame's miss
/// edge where it does not hold.
#[cfg_attr(not(stencil_build), inline)]
#[cfg_attr(stencil_build, inline(always))]
fn read_view<S: NumericStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    view: ElementView<S::Word>,
    object: S::Word,
    key: Operand,
    miss: S::Miss,
) -> Option<S::Word> {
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
        ElementView::Dense(view) => frame.element_probed(
            stage,
            miss,
            #[inline(always)]
            |stage, _, absent| read_element(stage, view, index, absent),
            #[inline(always)]
            |stage, frame, miss| read_host(stage, frame, object, key, miss),
        ),
    }
}

/// `base[key]`: the present dense element, else the VM's read; a typed array's element where the
/// frame kept the view of one. The array and the key's int32 are proved first, and leave at the
/// frame's miss edge where they do not hold, so the host read only ever follows a hole or an
/// index past the backing.
#[inline(always)]
fn read<S: NumericStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    base: Register,
    key: Operand,
) -> Option<S::Word> {
    #[cfg(not(stencil_build))]
    if let Some(word) = frame.planned_element(stage, base, key) {
        return Some(word);
    }
    let miss = frame.miss();
    let object = frame.tagged(stage, base);
    let view = match frame.kept_view(stage, object, false) {
        Some(view) => view,
        None => match frame.proved_view(stage, base, false) {
            Some(view) => ElementView::Dense(view),
            // A frame that keeps no views reads the element of any backing in place.
            None if frame.reads_any_backing() => {
                return read_any_backing(stage, frame, object, key, miss);
            }
            None => ElementView::Dense(prove_and_keep(stage, frame, object, false, miss)?),
        },
    };
    read_view(stage, frame, view, object, key, miss)
}

/// `base[key] = value` for a typed array whose view the frame kept: the Number `value` converted
/// to the element's kind. Any other value, key or index leaves at the frame's miss edge.
#[inline(always)]
fn write_typed<S: NumericStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    view: TypedView<S::Word>,
    (value, key): (Register, Register),
) -> Option<S::Word> {
    let miss = frame.miss();
    // A value the frame holds as an int32 (its facts prove it) stores its low bytes into a
    // wrapping integer kind as they are (`typed_write_int`), with no Number made and truncated.
    if let super::typed_elements::ViewKind::Static(native) = view.kind
        && native.wraps_int32()
        && let Some(int) = frame
            .held_int(stage, Operand::register(value))
            .map(super::Int32::word)
    {
        let index = frame.index_key(stage, Operand::register(key), miss)?;
        let index = stage.uextend32(index);
        typed_write_int(stage, view, index, int, miss)?;
        return Some(int);
    }
    let number = frame
        .number_operand(stage, Operand::register(value), miss)
        .map(super::Float64::word)?;
    let index = frame.index_key(stage, Operand::register(key), miss)?;
    let index = stage.uextend32(index);
    typed_write(stage, view, index, number, miss)?;
    Some(number)
}

/// The present dense element of `object` replaced in place with `word`, where the array owns its
/// backing alone and the value needs no barrier log (an immediate type, or the frame's gate).
#[cfg_attr(not(stencil_build), inline)]
#[cfg_attr(stencil_build, inline(always))]
fn store_present<S: NumericStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    fact: Type,
    (base, key): (Register, Operand),
    (object, word): (S::Word, S::Word),
    general: S::Miss,
) -> Option<()> {
    if fact.is_subtype(Type::IMMEDIATE) {
        // An immediate needs no log unless old records keep counts (`Stage::immediate_store_open`).
        let open = stage.immediate_store_open();
        stage.guard(open, general)?;
    } else {
        frame.array_store_gate(stage, object, word, general)?;
    }
    let view = match frame.proved_view(stage, base, true) {
        Some(view) => view,
        None => dense_view(stage, frame, object, true, general)?,
    };
    let index = frame.index_key(stage, key, general)?;
    let index = stage.uextend32(index);
    replace_present(stage, view, index, word, general)
}

/// `base[key] = value` adding the element (`elements::store_added`): a hole filled or the slot at
/// the length appended, in place, under the held index-free chain proof and the array's write
/// barrier; any other store leaves at `miss` for the VM.
#[inline(always)]
fn store_added<S: NumericStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (object, key, word): (S::Word, S::Word, S::Word),
    miss: S::Miss,
) -> Option<()> {
    let records = frame.array_records(stage)?;
    let chain = frame.index_free_chain(stage)?;
    frame.array_store_gate(stage, object, word, miss)?;
    super::elements::store_added(stage, records, chain, (object, key, word), miss)
}

/// `base[key] = value`: the present dense element replaced in place where the array owns its
/// backing alone and the value needs no barrier log (an immediate type, or the frame's gate),
/// else the VM's store; a typed array's element where the frame kept the view of one.
#[inline(always)]
fn write<S: NumericStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (value, base, key): (Register, Register, Register),
) -> Option<S::Word> {
    #[cfg(not(stencil_build))]
    if let Some(word) = frame.planned_element_store(stage, base, key, value) {
        return Some(word);
    }
    let miss = frame.miss();
    let object = frame.tagged(stage, base);
    if let Some(ElementView::Typed(view)) = frame.kept_view(stage, object, true) {
        return write_typed(stage, frame, view, (value, key));
    }
    let fact = frame.value_fact(value);
    let word = frame.tagged(stage, value);
    let key = Operand::register(key);
    // Every operand's tagged word is made before the paths split, so the join sees only words
    // both paths dominate.
    let tagged_key = frame.key_word(stage, key)?;
    frame.stored(
        stage,
        Owner::Register(base),
        miss,
        #[inline(always)]
        |stage, frame, general| {
            store_present(stage, frame, fact, (base, key), (object, word), general)
        },
        #[inline(always)]
        |stage, frame, miss| store_added(stage, frame, (object, tagged_key, word), miss),
    )?;
    Some(word)
}

/// `ElementRead`: the present element, else the VM's indexed read where the frame takes it
/// (`ElementFrame::element_load`).
#[cfg_attr(not(stencil_build), inline)]
#[cfg_attr(stencil_build, inline(always))]
fn read_step<const KIND: u16, S: NumericStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    base: Register,
    key: Operand,
    destination: Register,
) -> Step<S::Word, F::Control> {
    if const { super::op_kind::admits(KIND, &[super::op_kind::ELEMENT_READ]) } {
        match read(stage, frame, base, key) {
            Some(word) => Step::Value(word),
            None => load_element(stage, frame, (Operand::register(base), key), destination),
        }
    } else {
        unreachable!()
    }
}

/// `ElementReadOperand`: the VM's indexed read of an operand base.
#[cfg_attr(not(stencil_build), inline)]
#[cfg_attr(stencil_build, inline(always))]
fn load_operand_step<const KIND: u16, S: NumericStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    base: Operand,
    key: Operand,
) -> Step<S::Word, F::Control> {
    if const { super::op_kind::admits(KIND, &[super::op_kind::ELEMENT_READ_OPERAND]) } {
        load_element(stage, frame, (base, key), destination)
    } else {
        unreachable!()
    }
}

/// `ElementWrite`: the present element replaced, else the VM's keyed store where the frame takes
/// it (`ElementFrame::element_store`).
#[cfg_attr(not(stencil_build), inline)]
#[cfg_attr(stencil_build, inline(always))]
fn write_step<const KIND: u16, S: NumericStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    value: Register,
    base: Register,
    key: Register,
    strict: bool,
) -> Step<S::Word, F::Control> {
    if const { super::op_kind::admits(KIND, &[super::op_kind::ELEMENT_WRITE]) } {
        match write(stage, frame, (value, base, key)) {
            Some(word) => Step::Value(word),
            None => store_element(stage, frame, (base, key, value), strict),
        }
    } else {
        unreachable!()
    }
}

/// The VM's indexed read of `base[key]` into `destination`, which the frame takes where the dense
/// arm leaves it and it makes general loads (`general_loads`): a frame that makes none leaves here, in
/// line, so the cold call never takes it, and a row whose frame never escapes keeps it in registers.
#[inline(always)]
fn load_element<S: NumericStage, F: ElementFrame<S>>(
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
fn element_load_call<S: NumericStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (base, key): (Operand, Operand),
    destination: Register,
) -> Step<S::Word, F::Control> {
    let answer = frame.element_load(stage, [base, key], destination);
    super::callout::defining(stage, frame, answer, Some(destination))
}

/// The VM's keyed store of `object[index] = value`, which the frame takes where the dense arm
/// leaves it and it makes general stores (`general_stores`): a frame that makes none leaves here, in
/// line, as `load_element`'s does.
#[inline(always)]
fn store_element<S: NumericStage, F: ElementFrame<S>>(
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
fn element_store_call<S: NumericStage, F: ElementFrame<S>>(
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

/// The element rows of an operation no element row admits: the frame's catch-all arm.
#[cfg_attr(not(stencil_build), inline)]
#[cfg_attr(stencil_build, inline(always))]
fn unlisted_step<const KIND: u16, S: NumericStage, F: ElementFrame<S>>() -> Step<S::Word, F::Control>
{
    if const {
        super::op_kind::outside(
            KIND,
            &[
                super::op_kind::ELEMENT_READ,
                super::op_kind::ELEMENT_READ_OPERAND,
                super::op_kind::ELEMENT_WRITE,
            ],
        )
    } {
        Step::Unresolved
    } else {
        unreachable!()
    }
}

/// The element rows of `step`: the word each produces, or `Unresolved` where the frame holds
/// no array records or no host path for what the dense arm leaves.
#[inline(always)]
pub(super) fn step_of<const KIND: u16, S: NumericStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::ElementRead {
            base,
            key,
            destination,
        } => read_step::<KIND, S, F>(stage, frame, base, key, destination),
        Operation::ElementReadOperand {
            destination,
            base,
            key,
        } => load_operand_step::<KIND, S, F>(stage, frame, destination, base, key),
        Operation::ElementWrite {
            value,
            base,
            key,
            strict,
        } => write_step::<KIND, S, F>(stage, frame, value, base, key, strict),
        _ => unlisted_step::<KIND, S, F>(),
    }
}

/// The interpreter's replacement of the present element `index` of a direct array among the array
/// records at `records` with `value`, which the caller's gate proved needs no barrier log: the
/// row's store arm without a frame; `false` for any other base, a backing or array that is not
/// the array's own to write in place, a hole or an index past the elements.
#[inline(always)]
pub(crate) fn concrete_record_replace(
    records: *const crate::heap::ArrayObject,
    base: crate::Value,
    index: usize,
    value: crate::Value,
) -> bool {
    let mut stage = Concrete::new(core::ptr::null());
    prove_view(&mut stage, records as u64, None, base.to_bits(), true, ())
        .and_then(|view| replace_present(&mut stage, view, index as u64, value.to_bits(), ()))
        .is_some()
}
