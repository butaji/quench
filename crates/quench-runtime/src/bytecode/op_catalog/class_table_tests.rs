use super::{Class, Op, Traits};

#[test]
fn catalog_tables_are_compact_and_the_runtime_uses_direct_predicates() {
    // One byte per opcode's class and sixteen per traits: about 5 KiB for the whole catalog,
    // read only by planning code; the per-instruction loop calls the generated
    // `is_*` predicates, which compile to direct enum comparisons.
    assert_eq!(core::mem::size_of::<Class>(), 1);
    assert_eq!(core::mem::size_of::<Traits>(), 32);
    let bytes = Op::COUNT * (core::mem::size_of::<Class>() + core::mem::size_of::<Traits>());
    assert!(bytes <= 16384, "catalog tables take {bytes} bytes");
    assert!(Op::Call.class().eq(Class::Call) && !Op::Return.class().eq(Class::Call));
    assert!(Op::Return.class().eq(Class::Return) && !Op::Call.class().eq(Class::Return));
}

/// The opcodes whose traits include `role`, in table order.
fn carriers(role: Traits) -> Vec<Op> {
    let mut ops: Vec<Op> = (0..Op::COUNT)
        .filter_map(Op::from_index)
        .filter(|op| op.traits().has(role))
        .collect();
    ops.sort_by_key(|op| *op as u16);
    ops
}

/// Asserts that exactly the `replaced` opcodes carry `role`.
fn expect_carriers(role: Traits, replaced: &[Op]) {
    let mut ops = replaced.to_vec();
    ops.sort_by_key(|op| *op as u16);
    assert_eq!(carriers(role), ops);
}

#[test]
fn role_traits_select_exactly_the_ops_they_replaced() {
    frame_and_capture_roles_select_their_ops();
    call_and_producer_roles_select_their_ops();
    wasm_family_roles_select_their_ops();
    raw_forms_are_the_raw_twins_of_their_ops();
}

/// Frame, environment, capture and element roles each select the opcodes that replace them.
fn frame_and_capture_roles_select_their_ops() {
    expect_carriers(Traits::MAKES_CLOSURE, &[Op::MakeClosure]);
    expect_carriers(Traits::NO_OP, &[Op::Nop]);
    expect_carriers(Traits::REGISTER_COPY, &[Op::Move]);
    expect_carriers(Traits::RETURN_VALUE, &[Op::Return]);
    expect_carriers(Traits::FIELD_LEAF, &[Op::GetField]);
    expect_carriers(
        Traits::FRAME_LOCAL_LOAD,
        &[Op::LoadLocal, Op::LoadLocalPlain],
    );
    expect_carriers(Traits::ENVIRONMENT_CLONE, &[Op::CloneEnv]);
    expect_carriers(Traits::ENV_LOCAL_LOAD, &[Op::LoadEnvLocal]);
    expect_carriers(Traits::ENV_LOCAL_STORE, &[Op::StoreEnvLocal]);
    expect_carriers(Traits::CAPTURE_LOAD, &[Op::LoadCapture]);
    expect_carriers(Traits::CAPTURE_STORE, &[Op::StoreCapture]);
    expect_carriers(Traits::ELEMENT_LOAD, &[Op::GetIndex]);
}

/// Call and distant-producer roles each select the opcodes that replace them.
fn call_and_producer_roles_select_their_ops() {
    expect_carriers(Traits::SPREAD_CALL, &[Op::CallSpread]);
    expect_carriers(Traits::REST_SPREAD_CALL, &[Op::CallRest]);
    expect_carriers(Traits::REST_INDEX_READ, &[Op::RestGet]);
    expect_carriers(Traits::REST_LENGTH_READ, &[Op::RestLength]);
    expect_carriers(Traits::PLAIN_CALL, &[Op::Call]);
    expect_carriers(
        Traits::DISTANT_PRODUCER,
        &[
            Op::GetIndex,
            Op::ToNumeric,
            Op::ToPropertyKey,
            Op::MakeArray,
            Op::MakeConstArray,
            Op::MakeObject,
            Op::MakeObjectLiteral,
            Op::MakeLiteralTemplate,
            Op::CreateRegExpLiteral,
            Op::LoadCallee,
            Op::LoadNameTypeof,
            Op::LoadCachedTemplateObject,
            Op::StringConcat,
            Op::ArgumentsLength,
            Op::ArgumentGet,
            Op::NumericAdd,
            Op::NumericMultiply,
            Op::PrivateIn,
            Op::Binary,
        ],
    );
}

/// The Wasm family roles each select their plain and raw opcodes.
fn wasm_family_roles_select_their_ops() {
    wasm_arithmetic_roles_select_their_ops();
    wasm_storage_roles_select_their_ops();
    expect_carriers(
        Traits::RAW_FORM,
        &[
            Op::WasmI64BinaryRaw,
            Op::WasmI64BinaryImmediateRaw,
            Op::WasmI64UnaryRaw,
            Op::WasmF64BinaryRaw,
            Op::WasmF64UnaryRaw,
            Op::WasmReturn64,
            Op::WasmStructGetRaw,
            Op::WasmStructSetRaw,
            Op::WasmArrayGetRaw,
            Op::WasmArraySetRaw,
        ],
    );
}

/// The arithmetic, unary and return families each select their plain and raw opcodes.
fn wasm_arithmetic_roles_select_their_ops() {
    expect_carriers(
        Traits::I64_BINARY_FAMILY,
        &[Op::WasmI64Binary, Op::WasmI64BinaryRaw],
    );
    expect_carriers(
        Traits::I64_BINARY_IMMEDIATE_FAMILY,
        &[Op::WasmI64BinaryImmediate, Op::WasmI64BinaryImmediateRaw],
    );
    expect_carriers(
        Traits::I64_UNARY_FAMILY,
        &[Op::WasmI64Unary, Op::WasmI64UnaryRaw],
    );
    expect_carriers(
        Traits::F64_BINARY_FAMILY,
        &[Op::WasmF64Binary, Op::WasmF64BinaryRaw],
    );
    expect_carriers(
        Traits::F64_UNARY_FAMILY,
        &[Op::WasmF64Unary, Op::WasmF64UnaryRaw],
    );
    expect_carriers(Traits::RETURN_FAMILY, &[Op::Return, Op::WasmReturn64]);
}

/// The struct and array families each select their plain and raw opcodes.
fn wasm_storage_roles_select_their_ops() {
    expect_carriers(
        Traits::STRUCT_GET_FAMILY,
        &[Op::WasmStructGet, Op::WasmStructGetRaw],
    );
    expect_carriers(
        Traits::STRUCT_SET_FAMILY,
        &[Op::WasmStructSet, Op::WasmStructSetRaw],
    );
    expect_carriers(
        Traits::ARRAY_GET_FAMILY,
        &[Op::WasmArrayGet, Op::WasmArrayGetRaw],
    );
    expect_carriers(
        Traits::ARRAY_SET_FAMILY,
        &[Op::WasmArraySet, Op::WasmArraySetRaw],
    );
}

/// The raw form of each Wasm opcode is its raw twin, and only those opcodes have one.
fn raw_forms_are_the_raw_twins_of_their_ops() {
    use crate::compile::liveness::raw_webs::raw_form;
    assert_eq!(raw_form(Op::WasmStructGet), Some(Op::WasmStructGetRaw));
    assert_eq!(raw_form(Op::WasmStructSet), Some(Op::WasmStructSetRaw));
    assert_eq!(raw_form(Op::WasmArrayGet), Some(Op::WasmArrayGetRaw));
    assert_eq!(raw_form(Op::WasmArraySet), Some(Op::WasmArraySetRaw));
    assert_eq!(raw_form(Op::WasmStructGetS), None);
    assert_eq!(raw_form(Op::WasmI64Binary), Some(Op::WasmI64BinaryRaw));
    assert_eq!(
        raw_form(Op::WasmI64BinaryImmediate),
        Some(Op::WasmI64BinaryImmediateRaw)
    );
    assert_eq!(raw_form(Op::WasmI64Unary), Some(Op::WasmI64UnaryRaw));
    assert_eq!(raw_form(Op::WasmF64Binary), Some(Op::WasmF64BinaryRaw));
    assert_eq!(raw_form(Op::WasmF64Unary), Some(Op::WasmF64UnaryRaw));
    assert_eq!(raw_form(Op::Return), Some(Op::WasmReturn64));
    assert_eq!(raw_form(Op::WasmReturn64), None);
    assert_eq!(raw_form(Op::Move), None);
}
