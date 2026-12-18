//! Array proofs, lengths and append bind known operation fields to the staged heap steps.

use crate::bytecode::Register;
use crate::codes::{APPEND_ROW, ARRAY_ROW, LENGTH_ROW, MEM, SEQUENCE_LENGTH_ROW, TYPED_LENGTH_ROW};
use crate::layout::{JS_STEP_LOOP_ENTRY, LOOP_ENTRY_ARRAY_COUNT_AT};
use crate::places::{DEST, LEFT, Places, View, deliver, finish, finish_fast};
use crate::places_view::ELEMENT_SITES;
use crate::stage::{StencilStage, bound_stage, stage_site};
use crate::staged::op_kind::kind_types::{
    ArrayAppendFields, ArrayLength_, DirectArrayFields, TypedLengthFields,
};
use crate::staged::{
    Concrete, ElementFrame, Frame, Operation, Step, array_append_step, direct_array_step,
    elements, entry, heap_step_of, step_sequence_length_of, string_length, typed_length_step,
    value,
};
use crate::typed_ir::Rep;
use crate::words::{HOLE_A, Out, S, hop, int_bits, payload, word_at};

#[inline(always)]
pub(super) fn run<const KIND: u8, const D: u8, const A: u8>(s: S) -> Out {
    dispatch_static! { KIND,
        ARRAY_ROW => array_row(s),
        LENGTH_ROW => length_row::<D>(s),
        TYPED_LENGTH_ROW => typed_length_row::<D>(s),
        APPEND_ROW => append_row::<A>(s),
        SEQUENCE_LENGTH_ROW => sequence_length_row::<D>(s),
        _ => unreachable!(),
    }
}

#[inline(always)]
fn array_row(s: S) -> Out {
    let mut frame = Places::new::<MEM, MEM, MEM>(s);
    let fields = DirectArrayFields { source: LEFT };
    let step = direct_array_step(&mut bound_stage(&s, 0), &mut frame, fields);
    finish(frame, matches!(step, Step::Value(_)))
}

#[inline(always)]
fn typed_length_row<const D: u8>(s: S) -> Out {
    let mut frame = Places::new::<D, MEM, MEM>(s);
    let fields = TypedLengthFields { destination: DEST, source: LEFT };
    let step = typed_length_step(&mut bound_stage(&s, HOLE_A), &mut frame, fields);
    finish(frame, matches!(step, Step::Value(_)))
}

/// A string's length is the fallback where the array operation does not hold.
/// Keep the heap dispatch here. Direct field binding changes the generated fallback branches.
#[inline(always)]
fn length_row<const D: u8>(s: S) -> Out {
    let mut frame = Places::new::<D, MEM, MEM>(s);
    let operation = Operation::ArrayLength { destination: DEST, source: LEFT };
    let step = heap_step_of::<ArrayLength_, _, _>(&mut bound_stage(&s, 0), &mut frame, operation);
    if matches!(step, Step::Value(_)) {
        return finish(frame, true);
    }
    let mut stage = StencilStage::with_payload(0, payload(&s) as u64);
    let base = frame.read(&mut stage, LEFT);
    deliver::<D>(frame.s, need!(frame.s, string_length::length_of(&mut stage, base, ())))
}

/// Lua sequence length (`#x`) fast arm; skips slow helper via `hop` on hit.
#[inline(always)]
fn sequence_length_row<const D: u8>(s: S) -> Out {
    let mut frame = Places::new::<D, MEM, MEM>(s);
    let mut stage = bound_stage(&s, 0);
    let base = frame.read(&mut stage, LEFT);
    let word = need!(frame.s, step_sequence_length_of(&mut stage, base, ()));
    hop(deliver::<D>(frame.s, word))
}

/// A successful append skips the site's fallback.
#[inline(always)]
fn append_row<const A: u8>(s: S) -> Out {
    let mut frame = Places::new::<MEM, A, MEM>(s);
    let fields = ArrayAppendFields { array: DEST, value: LEFT };
    let step = array_append_step(&mut bound_stage(&s, ELEMENT_SITES), &mut frame, fields);
    finish_fast(frame, matches!(step, Step::Value(_)))
}

impl<V: View> Places<V> {
    /// `Frame::direct_array`: whether the register `source` holds a direct array.
    #[inline(always)]
    pub(crate) fn heap_direct_array(
        &mut self,
        stage: &mut Concrete,
        source: Register,
    ) -> Option<()> {
        let base = self.tagged(stage, source);
        value::is_kind(stage, base, value::Kind::DirectArray).then_some(())
    }

    /// `Frame::array_length`: the length of the direct array in `source`, as its int32 word, where
    /// it has a plain dense backing (`elements::array_length`).
    #[inline(always)]
    pub(crate) fn heap_array_length(
        &mut self,
        stage: &mut Concrete,
        source: Register,
    ) -> Option<(u64, Rep)> {
        self.array_records(stage)?;
        let base = self.tagged(stage, source);
        let length = elements::array_length(stage, base, ())?;
        Some((length, Rep::Tagged))
    }

    /// `Frame::typed_length`: the count of the typed array the loop's entry proved, whose entry
    /// words lie at the site the row's stage names (hole 1 for the `TypedLength` row), as an int32.
    /// The entry proves the register's array, so `source` is not read.
    #[inline(always)]
    pub(crate) fn heap_typed_length(
        &mut self,
        stage: &mut Concrete,
        _source: Register,
    ) -> Option<(u64, Rep)> {
        let offset = stage_site(stage);
        let record = word_at(payload(&self.s), JS_STEP_LOOP_ENTRY);
        let length = entry::entry_word(stage, record, offset + LOOP_ENTRY_ARRAY_COUNT_AT);
        Some((int_bits(length as u32 as i32), Rep::Tagged))
    }

    /// `Frame::array_append`: `value` appended to the array in `array` as the element at its length, through
    /// the staged addition (`elements::store_added`), which reads no integrity bit. The gate admits the value's barrier log,
    /// and the row rests on the ordinary-elements proof (`rests_on_ordinary`).
    #[inline(always)]
    pub(crate) fn heap_array_append(
        &mut self,
        stage: &mut Concrete,
        array: Register,
        value: u64,
    ) -> Option<()> {
        self.addition_records(stage)?;
        let base = self.tagged(stage, array);
        let length = elements::array_length(stage, base, ())?;
        self.array_store_gate(stage, base, value, ())?;
        let chain = self.index_free_chain(stage)?;
        let clear_shape = self.lookup_clear_shape(stage);
        elements::store_added(stage, (chain, clear_shape), (base, length, value), ())
    }
}
