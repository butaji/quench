//! Array and boxed-number emission for the native lanes: dense and double array views, element reads and writes, and the number boxing emitters.

use super::*;

/// Compute ToBoolean for values whose truthiness is encoded without a heap
/// lookup. Strings, BigInts, and objects take the VM path at the same PC.
pub(super) fn emit_js_tagged_truthiness(
    builder: &mut FunctionBuilder<'_>,
    bits: ir::Value,
    fallback: ir::Block,
) -> ir::Value {
    let mut stage = object_slots::emit(builder);
    let (undecided, truthy) = quench_runtime::staged::value::tagged_truthiness(&mut stage, bits);
    let decided = stage.not(undecided);
    stage.guard(decided, fallback);
    truthy
}

/// Decode an already-proved Number without repeating its semantic type check.
pub(super) fn emit_known_number(builder: &mut FunctionBuilder<'_>, bits: ir::Value) -> ir::Value {
    quench_runtime::staged::value::known_number_f64(&mut object_slots::emit(builder), bits)
}

// The boxes `emit_js_box_number` made while a lowering records them (`record_boxed_numbers`):
// each tagged result with the binary64 word it boxed, which dominates it. A lowering that reads
// the Number back takes that word (`State::proofs.numbers`) instead of unboxing.
thread_local! {
    static BOXED_NUMBERS: std::cell::RefCell<Option<Vec<(ir::Value, quench_runtime::staged::Float64<ir::Value>)>>> = const { std::cell::RefCell::new(None) };
}

/// Starts recording the boxes `emit_js_box_number` makes, until `take_boxed_numbers`.
pub(crate) fn record_boxed_numbers() {
    BOXED_NUMBERS.with(|boxed| *boxed.borrow_mut() = Some(Vec::new()));
}

/// The boxes made since `record_boxed_numbers`, which stops recording.
pub(crate) fn take_boxed_numbers() -> Vec<(ir::Value, quench_runtime::staged::Float64<ir::Value>)> {
    BOXED_NUMBERS.with(|boxed| boxed.borrow_mut().take().unwrap_or_default())
}

/// Encode a Number result with `Value::number`'s integer, double and NaN
/// representations. A double with a fraction is its own bits, after one compare
/// with its truncation; a whole, signed-zero or NaN result takes the cold encoding.
pub(crate) fn emit_js_box_number(
    builder: &mut FunctionBuilder<'_>,
    proof: quench_runtime::staged::Float64<ir::Value>,
) -> ir::Value {
    let number = proof.word();
    let recording = BOXED_NUMBERS.with(|boxed| boxed.borrow().is_some());
    if !recording {
        return emit_js_box_number_word(builder, number);
    }
    // A recorded box is pure (no branch), so a lowering that reads the Number back leaves it
    // unread and it folds away.
    let result = emit_js_box_number_pure(builder, number);
    BOXED_NUMBERS.with(|boxed| {
        if let Some(boxed) = boxed.borrow_mut().as_mut() {
            boxed.push((result, proof));
        }
    });
    result
}

/// `emit_js_box_number` with no branch: the integer, double and NaN encodings, selected.
pub(super) fn emit_js_box_number_pure(
    builder: &mut FunctionBuilder<'_>,
    number: ir::Value,
) -> ir::Value {
    quench_runtime::staged::value::number_word(&mut object_slots::emit(builder), number)
}

/// The int32 a double converts to exactly, and whether it does (`staged::value::exact_int32`).
pub(super) fn emit_js_exact_int32(
    builder: &mut FunctionBuilder<'_>,
    number: ir::Value,
) -> (ir::Value, ir::Value) {
    quench_runtime::staged::value::exact_int32(&mut object_slots::emit(builder), number)
}

pub(super) fn emit_js_box_number_word(
    builder: &mut FunctionBuilder<'_>,
    number: ir::Value,
) -> ir::Value {
    let (cold, join) = (builder.create_block(), builder.create_block());
    builder.set_cold_block(cold);
    let result = builder.append_block_param(join, types::I64);
    let mut stage = object_slots::emit(builder);
    let (whole_or_nan, bits) =
        quench_runtime::staged::value::number_bits_unless_whole(&mut stage, number);
    stage.branch_if(whole_or_nan, (cold, &[]), (join, &[bits]));
    stage.builder.switch_to_block(cold);
    stage.builder.seal_block(cold);
    let encoded = quench_runtime::staged::value::number_word(&mut stage, number);
    stage.goto(join, &[encoded]);
    builder.switch_to_block(join);
    builder.seal_block(join);
    result
}

/// The ToInt32 of `number`, natively below 2^63 in magnitude; beyond, infinities and NaN
/// leave through `exit` (`EXACT_I64_TRUNCATION_LIMIT`).
pub(crate) fn emit_number_to_int32(
    builder: &mut FunctionBuilder<'_>,
    number: ir::Value,
    exit: ir::Block,
) -> ir::Value {
    // A double converted from an int32 is that int32's exact value, so its ToInt32 is the
    // int32 itself: no round trip through the double, no range guard.
    let number = builder.func.dfg.resolve_aliases(number);
    if let Some(def) = builder.func.dfg.value_def(number).inst()
        && builder.func.dfg.insts[def].opcode() == ir::Opcode::FcvtFromSint
        && let [integer] = builder.func.dfg.inst_args(def)
        && builder.func.dfg.value_type(*integer) == types::I32
    {
        return *integer;
    }
    let mut stage = object_slots::emit(builder);
    let (int32, exact) = quench_runtime::staged::value::truncate_int32(&mut stage, number);
    stage.guard(exact, exit);
    int32
}

/// Continue native code only when one guard holds. All failures share the exact-PC
/// VM fallback emitted after the direct path.
pub(super) fn emit_js_guard(
    builder: &mut FunctionBuilder<'_>,
    condition: ir::Value,
    fallback: ir::Block,
) {
    let passed = builder.create_block();
    // A test arms one guard of a compile to fail every time: both successors leave.
    #[cfg(test)]
    let taken = if forced_miss::next() {
        fallback
    } else {
        passed
    };
    #[cfg(not(test))]
    let taken = passed;
    object_slots::emit(builder).branch_if(condition, (taken, &[]), (fallback, &[]));
    builder.switch_to_block(passed);
    builder.seal_block(passed);
}

/// The array record reservation's base in the dispatch payload: fixed until the arrays change.
pub(super) fn emit_array_record_base(
    stage: &mut object_slots::Emit<'_, '_>,
    payload: ir::Value,
) -> ir::Value {
    use quench_runtime::staged::machine::Lane;
    stage.raw_load(
        Lane::I64,
        MemFlagsData::trusted(),
        payload,
        std::mem::offset_of!(JsStepDispatch, head.array_record_base) as i32,
    )
}

/// The `length` of the direct array `base`, tagged, as an int32: its dense elements' count,
/// which an array without extras has as its length (no arguments object, no sparse elements,
/// `Object::mark_sparse_elements`). Any other base, or a length past int32, leaves through
/// `fallback`.
pub(crate) fn emit_array_length_read(
    builder: &mut FunctionBuilder<'_>,
    payload: ir::Value,
    base: ir::Value,
    fallback: ir::Block,
) -> ir::Value {
    use quench_runtime::staged::machine::{Lane, Unary};
    let mut stage = object_slots::emit(builder);
    let record_base = emit_array_record_base(&mut stage, payload);
    let length =
        quench_runtime::staged::elements::array_length(&mut stage, record_base, base, fallback)
            .expect("the emit stage continues past its guards");
    stage.raw_unary(Unary::Narrow(Lane::I32), length)
}

/// A dense own array's elements as one access proved them: the backing's first value and
/// its length. Holds until something changes the array's storage (`ArrayElements`): only
/// element reads and in-place replacements may run in between.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct DenseArrayView {
    pub(crate) values: ir::Value,
    /// The backing's `u32` length, as `i32`.
    pub(crate) length: ir::Value,
    /// Whether a store may replace a present element in place: the array owns its backing
    /// alone, is not frozen and has no extras (indexed descriptors, an arguments map or a
    /// prototype watch), as `Vm::try_replace_record_element` requires.
    pub(crate) writable: bool,
    /// Whether its backing counts no values (`emit_dense_array_uncounted` ran on the edge
    /// that proved the view): a store through it then writes the element alone.
    pub(crate) uncounted: bool,
    /// The double flag of a backing the staged row's proof admitted double
    /// (`staged::elements::DenseView::double`); `None` where the view proved it wide.
    pub(crate) double: Option<ir::Value>,
}

/// The emission proofs a staged value operation carries: a dense array view with the cold
/// block a hole or miss continues at.
#[derive(Clone, Copy)]
pub(crate) enum EmitProof {
    /// `in_bounds`: the index is proved below the view's length, so only a hole leaves at `absent`.
    Index {
        view: DenseArrayView,
        absent: ir::Block,
        in_bounds: bool,
    },
    Allocation {
        miss: ir::Block,
    },
    Safepoint {
        interrupt: ir::Value,
    },
    IndexSetHelper {
        miss: ir::Block,
    },
    GlobalRead {
        miss: Option<ir::Block>,
        binding: quench_runtime::staged::GlobalBinding,
        slot: Option<(
            quench_runtime::vm::global_facts::GlobalSlot,
            quench_runtime::staged::ShapeFact,
        )>,
    },
    FieldStoreMiss {
        miss: ir::Block,
    },
}

/// The view of the dense own array `base` (tagged); `writable` also proves in-place
/// replacement. Any other base leaves through `fallback`, with nothing read.
pub(crate) fn emit_dense_array_view(
    builder: &mut FunctionBuilder<'_>,
    payload: ir::Value,
    base: ir::Value,
    writable: bool,
    fallback: ir::Block,
) -> DenseArrayView {
    use quench_runtime::staged::machine::{Lane, Unary};
    let mut stage = object_slots::emit(builder);
    let record_base = emit_array_record_base(&mut stage, payload);
    let backing =
        quench_runtime::staged::elements::array_backing(&mut stage, record_base, base, fallback)
            .expect("the emit stage continues past its guards");
    let quench_runtime::staged::elements::Backing { values, length, .. } = backing;
    if writable {
        quench_runtime::staged::elements::writable_backing(&mut stage, backing, fallback)
            .expect("the emit stage continues past its guards");
    }
    // The view's length is an `i32`, the width an int32 index has.
    let length = stage.raw_unary(Unary::Narrow(Lane::I32), length);
    DenseArrayView {
        values,
        length,
        writable,
        uncounted: false,
        double: None,
    }
}

/// The backing's first value and length of the array `base` (tagged) an earlier view
/// proved, after a helper that may have grown its backing: the array, its record and its
/// writability stay what the view proved, so only the backing is read again. The helper may
/// also have given the array extras (a sparse store's facts), which then hold the backing:
/// `staged::elements::array_header` reads it from either place.
pub(crate) fn emit_dense_array_reload(
    builder: &mut FunctionBuilder<'_>,
    payload: ir::Value,
    base: ir::Value,
) -> (ir::Value, ir::Value) {
    use quench_runtime::staged::machine::{Lane, Unary};
    let mut stage = object_slots::emit(builder);
    let record_base = emit_array_record_base(&mut stage, payload);
    let record = quench_runtime::staged::elements::array_record(&mut stage, record_base, base);
    let quench_runtime::staged::elements::Backing { values, length, .. } =
        quench_runtime::staged::elements::record_backing(&mut stage, record);
    // A helper may have changed the backing's storage form in place (narrow or double kind,
    // a flagged length word): the view then reads as empty, so every access through it
    // misses its bounds test and leaves.
    let encoded = stage.ugt_imm(
        length,
        u64::from(!quench_runtime::tier_surface::ENCODED_LEN),
    );
    let empty = stage.constant(0);
    let length = stage.select(encoded, empty, length);
    (values, stage.raw_unary(Unary::Narrow(Lane::I32), length))
}

/// The raw doubles of the array `base` (tagged) whose backing is double and holds no hole
/// (`staged::elements::double_view`): their first word and their 64-bit count, as a typed view
/// holds them; `writable` also proves in-place replacement. Any other base or backing leaves
/// through `fallback`, with nothing read.
pub(crate) fn emit_double_array_view(
    builder: &mut FunctionBuilder<'_>,
    payload: ir::Value,
    base: ir::Value,
    writable: bool,
    fallback: ir::Block,
) -> (ir::Value, ir::Value) {
    let mut stage = object_slots::emit(builder);
    let record_base = emit_array_record_base(&mut stage, payload);
    quench_runtime::staged::elements::double_view(&mut stage, record_base, base, writable, fallback)
        .expect("the emit stage continues past its guards")
}

/// `emit_dense_array_reload` of a double view (`emit_double_array_view`): the backing read again,
/// empty once it is no longer double (`staged::elements::reloaded_double_view`).
pub(crate) fn emit_double_array_reload(
    builder: &mut FunctionBuilder<'_>,
    payload: ir::Value,
    base: ir::Value,
) -> (ir::Value, ir::Value) {
    let mut stage = object_slots::emit(builder);
    let record_base = emit_array_record_base(&mut stage, payload);
    let record = quench_runtime::staged::elements::array_record(&mut stage, record_base, base);
    quench_runtime::staged::elements::reloaded_double_view(&mut stage, record)
}

/// The address of `view`'s present element `index` (an int32) and its value; an index past
/// the elements (a negative one among them, compared unsigned) or a hole leaves through
/// `fallback`.
pub(crate) fn emit_dense_element(
    builder: &mut FunctionBuilder<'_>,
    view: DenseArrayView,
    index: ir::Value,
    fallback: ir::Block,
    in_bounds: bool,
) -> (ir::Value, ir::Value) {
    debug_assert!(
        view.double.is_none(),
        "a raw element access needs a view proved wide"
    );
    let mut stage = object_slots::emit(builder);
    let element = if in_bounds {
        quench_runtime::staged::elements::present_element(&mut stage, view.values, index, fallback)
    } else {
        quench_runtime::staged::elements::dense_element(
            &mut stage,
            view.values,
            view.length,
            index,
            fallback,
        )
    };
    element.expect("the emit stage continues past its guards")
}

/// Replace the present element at `address`, whose value was `old`, with the non-heap
/// `value` through a writable view, as `ArrayElements::replace_through` does: the backing's
/// count of non-int32 values (`OTHERS_FROM_VALUES`) follows the write, and an unknown count
/// stays unknown. A non-heap value needs no generational log (`RecordSpace::store_logs`).
pub(crate) fn emit_dense_element_replace(
    builder: &mut FunctionBuilder<'_>,
    view: DenseArrayView,
    address: ir::Value,
    old: ir::Value,
    value: ir::Value,
) {
    debug_assert!(
        view.writable,
        "an in-place replacement needs a writable view"
    );
    let mut stage = object_slots::Emit {
        builder,
        property_values: None,
        gate: None,
        payload: None,
    };
    if view.uncounted {
        quench_runtime::staged::elements::replace_uncounted_element(&mut stage, address, value);
    } else {
        quench_runtime::staged::elements::replace_element(
            &mut stage,
            view.values,
            address,
            old,
            value,
        );
    }
}

/// Mark a writable view's backing as holding uncounted other values (`OTHERS_UNKNOWN`), so
/// stores through it need not keep the count (`ArrayElements::replace_through`), as
/// `osr_loop` does for the arrays a region writes; the count stays unknown until the heap
/// counts the values again.
pub(crate) fn emit_dense_array_uncounted(builder: &mut FunctionBuilder<'_>, view: DenseArrayView) {
    debug_assert!(
        view.writable,
        "only a writable view's backing is this array's own"
    );
    quench_runtime::staged::elements::uncount_backing(
        &mut object_slots::emit(builder),
        view.values,
    );
}
