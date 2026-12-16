//! Const-evaluated function selectors for `LaneFields::decode` and `step_row`, avoiding O0
//! monomorphization of unselected decoder and staged step branches.

use super::*;
use quench_runtime::bytecode::Decoder;
use quench_runtime::staged::{Arenas, DecodeContext, Fields, RowStep};

pub(super) type DecodeFn<const OP: u16, const FLAG: u8> =
    for<'a> fn(LaneFields<'a, OP, FLAG>) -> Option<Operation<u64, ()>>;

pub(super) type StepRowFn<const ACC: u8> =
    fn(&mut Concrete<Arenas>, &mut LaneFrame<ACC>, Operation<u64, ()>) -> Step<u64, LaneControl>;

#[cfg(quench_unoptimized)]
mod unopt {
    use super::*;

    macro_rules! unopt_wide_decoders {
        ($($name:ident => $method:ident),+ $(,)?) => {$(
            #[inline(never)]
            pub(super) fn $name(
                wide: quench_runtime::bytecode::WideInstruction,
            ) -> Option<Operation<u64, ()>> {
                Operation::$method(wide)
            }
        )+};
    }

    unopt_wide_decoders! {
        decode_local => decode_local,
        decode_value => decode_value,
        decode_generic => decode_generic,
        decode_wasm_int => decode_wasm_int,
        decode_wasm_jump => decode_wasm_jump,
        decode_names => decode_names,
        decode_element => decode_element,
        decode_wasm_float => decode_wasm_float,
        decode_property => decode_property,
        decode_lane => decode_lane,
    }
}

macro_rules! wide_decoders {
    ($($name:ident => $method:ident),+ $(,)?) => {$(
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        fn $name<const OP: u16, const FLAG: u8>(
            fields: LaneFields<'_, OP, FLAG>,
        ) -> Option<Operation<u64, ()>> {
            #[cfg(quench_unoptimized)]
            { unopt::$name(fields.wide()) }
            #[cfg(not(quench_unoptimized))]
            { Operation::$method(fields.wide()) }
        }
    )+};
}

macro_rules! context_decoders {
    ($($name:ident => $method:ident),+ $(,)?) => {$(
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        fn $name<const OP: u16, const FLAG: u8>(
            fields: LaneFields<'_, OP, FLAG>,
        ) -> Option<Operation<u64, ()>> {
            Operation::$method(fields, DecodeContext::EMPTY)
        }
    )+};
}

wide_decoders! {
    decode_local => decode_local,
    decode_value => decode_value,
    decode_generic => decode_generic,
    decode_wasm_int => decode_wasm_int,
    decode_wasm_jump => decode_wasm_jump,
    decode_names => decode_names,
    decode_element => decode_element,
    decode_wasm_float => decode_wasm_float,
    decode_property => decode_property,
    decode_lane => decode_lane,
}

context_decoders! {
    decode_flow => decode_flow,
    decode_wasm_state => decode_wasm_state,
    decode_wasm_memory => decode_wasm_access,
    decode_wasm_vector => decode_wasm_vector,
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn decode_counted_loop<const OP: u16, const FLAG: u8>(
    fields: LaneFields<'_, OP, FLAG>,
) -> Option<Operation<u64, ()>> {
    Operation::decode(fields.wide(), DecodeContext::EMPTY)
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn decode_literal<const OP: u16, const FLAG: u8>(
    fields: LaneFields<'_, OP, FLAG>,
) -> Option<Operation<u64, ()>> {
    Operation::decode_literal(fields.wide(), || ())
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn decode_proved<const OP: u16, const FLAG: u8>(
    fields: LaneFields<'_, OP, FLAG>,
) -> Option<Operation<u64, ()>> {
    Operation::decode_load_name(fields.wide(), ())
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn decode_none<const OP: u16, const FLAG: u8>(
    _fields: LaneFields<'_, OP, FLAG>,
) -> Option<Operation<u64, ()>> {
    None
}

const fn select_js_control_decode<const OP: u16, const FLAG: u8>(
    decoder: Option<Decoder>,
) -> Option<DecodeFn<OP, FLAG>> {
    match decoder {
        Some(Decoder::Flow) => Some(decode_flow::<OP, FLAG>),
        Some(Decoder::CountedLoop) => Some(decode_counted_loop::<OP, FLAG>),
        Some(Decoder::Local) => Some(decode_local::<OP, FLAG>),
        Some(Decoder::Value) => Some(decode_value::<OP, FLAG>),
        Some(Decoder::Generic) => Some(decode_generic::<OP, FLAG>),
        Some(Decoder::Literal) => Some(decode_literal::<OP, FLAG>),
        _ => None,
    }
}

const fn select_js_data_decode<const OP: u16, const FLAG: u8>(
    decoder: Option<Decoder>,
) -> Option<DecodeFn<OP, FLAG>> {
    match decoder {
        Some(Decoder::Names) => Some(decode_names::<OP, FLAG>),
        Some(Decoder::Element) => Some(decode_element::<OP, FLAG>),
        Some(Decoder::Property) => Some(decode_property::<OP, FLAG>),
        Some(Decoder::Lane) => Some(decode_lane::<OP, FLAG>),
        Some(Decoder::Proved) => Some(decode_proved::<OP, FLAG>),
        _ => None,
    }
}

const fn select_wasm_decode<const OP: u16, const FLAG: u8>(
    decoder: Option<Decoder>,
) -> DecodeFn<OP, FLAG> {
    match decoder {
        Some(Decoder::WasmInt) => decode_wasm_int::<OP, FLAG>,
        Some(Decoder::WasmJump) => decode_wasm_jump::<OP, FLAG>,
        Some(Decoder::WasmFloat) => decode_wasm_float::<OP, FLAG>,
        Some(Decoder::WasmState) => decode_wasm_state::<OP, FLAG>,
        Some(Decoder::WasmMemory) => decode_wasm_memory::<OP, FLAG>,
        Some(Decoder::WasmVector) => decode_wasm_vector::<OP, FLAG>,
        _ => decode_none::<OP, FLAG>,
    }
}

pub(super) const fn select_decode<const OP: u16, const FLAG: u8>() -> DecodeFn<OP, FLAG> {
    let decoder = LaneFields::<OP, FLAG>::OPCODE.staged();
    if let Some(found) = select_js_control_decode::<OP, FLAG>(decoder) {
        return found;
    }
    if let Some(found) = select_js_data_decode::<OP, FLAG>(decoder) {
        return found;
    }
    select_wasm_decode::<OP, FLAG>(decoder)
}

macro_rules! step_forwarders {
    ($($name:ident => $target:ident),+ $(,)?) => {$(
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        fn $name<const ACC: u8>(
            stage: &mut Concrete<Arenas>,
            frame: &mut LaneFrame<ACC>,
            operation: Operation<u64, ()>,
        ) -> Step<u64, LaneControl> {
            quench_runtime::staged::$target(stage, frame, operation)
        }
    )+};
}

step_forwarders! {
    step_flow_row => step_flow,
    step_local_row => step_local,
    step_number_row => step_number,
    step_value_row => step_value,
    step_names_row => step_names,
    step_generic_row => step_generic,
    step_literal_row => step_literal,
    step_arith_row => step_arith,
    step_wasm_int_row => step_wasm_int,
    step_wasm_float_row => step_wasm_float,
    step_wasm_jump_row => step_wasm_jump,
    step_wasm_state_row => step_wasm_state,
    step_wasm_access_row => step_wasm_access,
    step_wasm_vector_row => step_wasm_vector,
    step_entry_row => step_entry,
    step_out_of_line_row => step_out_of_line,
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn step_property_set_row<const ACC: u8>(
    stage: &mut Concrete<Arenas>,
    frame: &mut LaneFrame<ACC>,
    operation: Operation<u64, ()>,
) -> Step<u64, LaneControl> {
    quench_runtime::staged::step_property_of::<
        quench_runtime::staged::op_kind::kind_types::SetField_,
        _,
        _,
    >(stage, frame, operation)
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn step_property_get_row<const ACC: u8>(
    stage: &mut Concrete<Arenas>,
    frame: &mut LaneFrame<ACC>,
    operation: Operation<u64, ()>,
) -> Step<u64, LaneControl> {
    quench_runtime::staged::step_property_of::<
        quench_runtime::staged::op_kind::kind_types::GetField_,
        _,
        _,
    >(stage, frame, operation)
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn step_string_case_row<const ACC: u8>(
    stage: &mut Concrete<Arenas>,
    frame: &mut LaneFrame<ACC>,
    operation: Operation<u64, ()>,
) -> Step<u64, LaneControl> {
    quench_runtime::staged::step_of::<
        quench_runtime::staged::op_kind::kind_types::StringCaseIndex_,
        _,
        _,
    >(stage, frame, operation)
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn step_super_const_array_row<const ACC: u8>(
    stage: &mut Concrete<Arenas>,
    frame: &mut LaneFrame<ACC>,
    operation: Operation<u64, ()>,
) -> Step<u64, LaneControl> {
    quench_runtime::staged::step_of::<
        quench_runtime::staged::op_kind::kind_types::SuperConstArrayObject2_,
        _,
        _,
    >(stage, frame, operation)
}

const fn select_js_data_step<const ACC: u8>(step: RowStep) -> Option<StepRowFn<ACC>> {
    match step {
        RowStep::Local => Some(step_local_row::<ACC>),
        RowStep::Number => Some(step_number_row::<ACC>),
        RowStep::Value => Some(step_value_row::<ACC>),
        RowStep::Names => Some(step_names_row::<ACC>),
        RowStep::Keyed => Some(keyed_row::<ACC>),
        RowStep::Literal => Some(step_literal_row::<ACC>),
        RowStep::Arith => Some(step_arith_row::<ACC>),
        _ => None,
    }
}

const fn select_full_step<const ACC: u8>(op: Op) -> Option<StepRowFn<ACC>> {
    if quench_runtime::staged::selects_string_case(op) {
        Some(step_string_case_row::<ACC>)
    } else if quench_runtime::staged::super_const_array_family(op) {
        Some(step_super_const_array_row::<ACC>)
    } else {
        None
    }
}

const fn select_js_control_step<const ACC: u8>(op: Op, step: RowStep) -> Option<StepRowFn<ACC>> {
    match step {
        RowStep::Flow => Some(step_flow_row::<ACC>),
        RowStep::Property if op.is_field_store() => Some(step_property_set_row::<ACC>),
        RowStep::Property => Some(step_property_get_row::<ACC>),
        RowStep::Generic => Some(step_generic_row::<ACC>),
        RowStep::Entry => Some(step_entry_row::<ACC>),
        RowStep::Full => select_full_step::<ACC>(op),
        _ => None,
    }
}

const fn select_wasm_step<const ACC: u8>(step: RowStep) -> StepRowFn<ACC> {
    match step {
        RowStep::WasmInt => step_wasm_int_row::<ACC>,
        RowStep::WasmFloat => step_wasm_float_row::<ACC>,
        RowStep::WasmJump => step_wasm_jump_row::<ACC>,
        RowStep::WasmState => step_wasm_state_row::<ACC>,
        RowStep::WasmMemory => step_wasm_access_row::<ACC>,
        RowStep::WasmVector => step_wasm_vector_row::<ACC>,
        _ => step_out_of_line_row::<ACC>,
    }
}

pub(super) const fn select_step_row<const OP: u16, const ACC: u8>() -> StepRowFn<ACC> {
    let op = LaneFields::<OP>::OPCODE;
    let step = quench_runtime::staged::row_step(op);
    if let Some(found) = select_js_data_step::<ACC>(step) {
        return found;
    }
    if let Some(found) = select_js_control_step::<ACC>(op, step) {
        return found;
    }
    select_wasm_step::<ACC>(step)
}
