//! Meaning queries: what the staged rows say an opcode does, one query per meaning a tier lowers.

use super::*;

// Meaning queries: what the staged rows say `op` does, one query per meaning a tier lowers. A
// tier asks the query instead of naming opcodes; each answers exactly its row family.

/// Reads a named field (`GetField`).
#[inline(always)]
pub const fn reads_named_field(op: Op) -> bool {
    matches!(op, Op::GetField)
}
/// Reads an element by index (`GetIndex`).
#[inline(always)]
pub const fn reads_element(op: Op) -> bool {
    matches!(op, Op::GetIndex)
}
/// Stores an element by index (`SetIndex`).
#[inline(always)]
pub const fn writes_element(op: Op) -> bool {
    matches!(op, Op::SetIndex)
}
/// Reads or stores an element by a keyed index (`GetIndex`, `SetIndex`): its key register is read as
/// a Number index (`element_rows`' `index_key`).
#[inline(always)]
pub(crate) const fn keyed_element(op: Op) -> bool {
    reads_element(op) || writes_element(op)
}
/// Accesses an element through its object register as an indexed receiver (`GetIndex`,
/// `SetIndex`, `RequireObjectCoercible`).
#[inline(always)]
pub const fn indexes_receiver(op: Op) -> bool {
    op.traits().has(Traits::INDEXED_RECEIVER)
}
/// Computes a binary operator of two registers (`Binary`).
#[inline(always)]
pub const fn computes_binary(op: Op) -> bool {
    matches!(op, Op::Binary)
}
/// Computes an arithmetic binary operator (`Binary`, `NumericAdd`, `NumericMultiply`).
#[inline(always)]
pub const fn computes_arithmetic(op: Op) -> bool {
    op.traits().has(Traits::ARITHMETIC_BINARY)
}
/// Computes a unary operator (`Unary`).
#[inline(always)]
pub const fn computes_unary(op: Op) -> bool {
    matches!(op, Op::Unary)
}
/// Defines a register from a constant (`LoadConst`).
#[inline(always)]
pub const fn loads_constant(op: Op) -> bool {
    matches!(op, Op::LoadConst)
}
/// Converts a value to a Number (`ToNumeric`).
#[inline(always)]
pub const fn converts_numeric(op: Op) -> bool {
    matches!(op, Op::ToNumeric)
}
/// Increments or decrements a Number (`IncDec`).
#[inline(always)]
pub const fn increments(op: Op) -> bool {
    matches!(op, Op::IncDec)
}
/// Makes a call (`Call`).
#[inline(always)]
pub const fn calls(op: Op) -> bool {
    matches!(op, Op::Call)
}
/// Makes a call of an argument array (`CallArray`).
#[inline(always)]
pub const fn calls_array(op: Op) -> bool {
    matches!(op, Op::CallArray)
}
/// Makes an ordinary call (`Call`, `CallArray`).
#[inline(always)]
pub const fn calls_ordinary(op: Op) -> bool {
    op.traits().has(Traits::ORDINARY_CALL)
}
/// Continues at the jump target (`Jump`).
#[inline(always)]
pub const fn jumps(op: Op) -> bool {
    matches!(op, Op::Jump)
}
/// Completes the activation (`Return`).
#[inline(always)]
pub const fn returns(op: Op) -> bool {
    matches!(op, Op::Return)
}
/// Reads a captured slot (`LoadCapture`).
#[inline(always)]
pub const fn reads_capture(op: Op) -> bool {
    matches!(op, Op::LoadCapture)
}
/// Reads a binding by name (`LoadName`).
#[inline(always)]
pub const fn reads_name(op: Op) -> bool {
    matches!(op, Op::LoadName)
}
/// Reads an environment slot (`LoadEnvLocal`).
#[inline(always)]
pub const fn reads_environment_slot(op: Op) -> bool {
    matches!(op, Op::LoadEnvLocal)
}
/// Defines an element of an array literal (`DefineArrayElement`).
#[inline(always)]
pub const fn defines_array_element(op: Op) -> bool {
    matches!(op, Op::DefineArrayElement)
}
/// Refuses `null` and `undefined` (`RequireObjectCoercible`).
#[inline(always)]
pub const fn requires_object_coercible(op: Op) -> bool {
    matches!(op, Op::RequireObjectCoercible)
}
/// Writes `this` as a field (`SetThisField`).
#[inline(always)]
pub const fn writes_this_field(op: Op) -> bool {
    matches!(op, Op::SetThisField)
}
/// Makes a closure (`MakeClosure`).
#[inline(always)]
pub const fn makes_closure(op: Op) -> bool {
    matches!(op, Op::MakeClosure)
}
/// Clones the environment of an iteration (`CloneEnv`).
#[inline(always)]
pub const fn clones_environment(op: Op) -> bool {
    matches!(op, Op::CloneEnv)
}
/// Accesses a local slot of its frame or its environment: a load, a store or an initialization
/// (`LoadLocal`, `LoadLocalPlain`, `LoadEnvLocal`, `StoreLocal`, `StoreLocalPlain`, `StoreEnvLocal`,
/// `InitializeTdz`).
#[inline(always)]
pub const fn accesses_local_slot(op: Op) -> bool {
    op.traits().has(Traits::ACCESSES_LOCAL_SLOT)
}
/// Stores a local slot of its frame or its environment (`StoreLocal`, `StoreLocalPlain`, `StoreEnvLocal`).
#[inline(always)]
pub const fn stores_local_slot(op: Op) -> bool {
    op.traits().has(Traits::STORES_LOCAL_SLOT)
}
/// Stores an environment slot (`StoreEnvLocal`).
#[inline(always)]
pub const fn stores_environment_slot(op: Op) -> bool {
    matches!(op, Op::StoreEnvLocal)
}
/// Loads or stores an environment slot (`LoadEnvLocal`, `StoreEnvLocal`).
#[inline(always)]
pub const fn addresses_environment_slot(op: Op) -> bool {
    op.traits().has(Traits::ENV_LOCAL_ACCESS)
}
/// Stores a captured slot (`StoreCapture`).
#[inline(always)]
pub const fn writes_capture(op: Op) -> bool {
    matches!(op, Op::StoreCapture)
}
/// Jumps on a falsy register (`JumpFalse`).
#[inline(always)]
pub const fn jumps_when_false(op: Op) -> bool {
    matches!(op, Op::JumpFalse)
}
/// Does nothing (`Nop`): a marker that a lane skips.
#[inline(always)]
pub const fn does_nothing(op: Op) -> bool {
    matches!(op, Op::Nop)
}
/// Stores a function's `var` binding (`StoreVarBinding`), a store to its slot where the function is nested.
#[inline(always)]
pub const fn stores_var_binding(op: Op) -> bool {
    matches!(op, Op::StoreVarBinding)
}
/// Reads `this` (`LoadThis`).
#[inline(always)]
pub const fn loads_this(op: Op) -> bool {
    matches!(op, Op::LoadThis)
}
/// Makes a call through its callee register with its arguments positional (`Call`) or forwarded
/// from the caller's `arguments` (`CallForwardingArguments`).
#[inline(always)]
pub(crate) const fn calls_positional(op: Op) -> bool {
    op.traits().has(Traits::CALLS_POSITIONAL)
}
/// Makes a call through a method site (`CallMethod`), whose callee is a property of its receiver.
#[inline(always)]
pub const fn calls_method_site(op: Op) -> bool {
    matches!(op, Op::CallMethod)
}
/// Makes a call in any form that is not a construction (`Call`, `CallArray`, `CallSpread`,
/// `CallForwardingArguments`, `CallMethod`).
#[inline(always)]
pub(crate) const fn makes_call(op: Op) -> bool {
    op.traits().has(Traits::MAKES_CALL)
}
/// Whether `op` is a leaf record that only moves or computes an immediate value, or a branch a
/// leaf may hold (the catalog's `LEAF_VALUE` and `LEAF_JUMP` traits).
#[inline(always)]
pub const fn leaf_value_or_jump(op: Op) -> bool {
    op.is_leaf_value() || op.is_leaf_jump()
}
/// Whether `op` is a binary record a leaf admits with register or constant operands (`LEAF_BINARY`).
#[inline(always)]
pub const fn leaf_binary_operation(op: Op) -> bool {
    op.is_leaf_binary()
}
/// Whether `op`'s record holds its i64 and f64 operands and result as raw machine words (the
/// `*Raw` Wasm classes, `compile::liveness::raw_webs`, and a raw i64 return). Its row reads and
/// writes those registers as they are (`WasmFrame::raw_read`, `WasmFrame::raw_write`): no tag check and
/// no boxing, so a word a tag claims is an ordinary operand.
// HAND-WRITTEN [dispatches per opcode or row]
// Why: tests the opcode's class to decide raw machine words for i64 and f64 operands, instead of asking the row.
// Delete by: a raw representation flag on the staged row, set at decode (staged/decode.rs), should replace this class test.
#[inline(always)]
pub const fn raw_representation(op: Op) -> bool {
    matches!(
        op.class(),
        crate::bytecode::Class::WasmI64BinaryRaw
            | crate::bytecode::Class::WasmI64BinaryImmediateRaw
            | crate::bytecode::Class::WasmI64UnaryRaw
            | crate::bytecode::Class::WasmFloatBinary64Raw
            | crate::bytecode::Class::WasmFloatUnary64Raw
            | crate::bytecode::Class::WasmReturn64
    )
}
/// Computes a Wasm f64 unary operator (`WasmF64Unary`).
#[inline(always)]
pub const fn wasm_f64_unary(op: Op) -> bool {
    matches!(op, Op::WasmF64Unary)
}
/// Binds the instance a Wasm function runs in (`WasmInstanceBinding`).
#[inline(always)]
pub const fn wasm_instance_binding(op: Op) -> bool {
    matches!(op, Op::WasmInstanceBinding)
}
/// Fills a Wasm function's registers (`WasmFillRegisters`).
#[inline(always)]
pub const fn wasm_fill_registers(op: Op) -> bool {
    matches!(op, Op::WasmFillRegisters)
}
/// Awaits a value (`Await`).
#[inline(always)]
pub const fn awaits(op: Op) -> bool {
    matches!(op, Op::Await)
}
/// Constructs an object (`Construct`).
#[inline(always)]
pub const fn constructs(op: Op) -> bool {
    matches!(op, Op::Construct)
}
/// Selects a case by a string (`StringCaseIndex`).
#[inline(always)]
pub const fn selects_string_case(op: Op) -> bool {
    matches!(op, Op::StringCaseIndex)
}
/// Stores an environment slot (`StoreEnvLocal`).
#[inline(always)]
pub const fn writes_environment_slot(op: Op) -> bool {
    matches!(op, Op::StoreEnvLocal)
}
/// Checks an iterator result object (`RequireIteratorResult`).
#[inline(always)]
pub const fn requires_iterator_result(op: Op) -> bool {
    matches!(op, Op::RequireIteratorResult)
}
/// Names a binding (the catalog's name operations).
#[inline(always)]
pub(crate) const fn names_binding(op: Op) -> bool {
    op.is_name_operation()
}
/// Stores a field of an object (the catalog's field stores).
#[inline(always)]
pub const fn stores_field(op: Op) -> bool {
    op.is_field_store()
}
/// Computes a numeric binary operator (`JsDenotation::NumericBinary`).
#[inline(always)]
pub fn computes_numeric_binary(op: Op) -> bool {
    matches!(
        op.js_denotation(),
        crate::bytecode::JsDenotation::NumericBinary
    )
}

// Class families: the record families a tier's lowering and lane handlers select by. Each answers
// exactly its catalog class, so a family query and the class it names agree on every opcode.
/// The construction family (`Class::Construct`).
#[inline(always)]
pub const fn construction_family(op: Op) -> bool {
    matches!(op.class(), crate::bytecode::Class::Construct)
}
/// The call family (`Class::Call`).
#[inline(always)]
pub const fn call_family(op: Op) -> bool {
    matches!(op.class(), crate::bytecode::Class::Call)
}
/// The argument-array call family (`Class::CallArray`).
#[inline(always)]
pub const fn call_array_family(op: Op) -> bool {
    matches!(op.class(), crate::bytecode::Class::CallArray)
}
/// The spread call family (`Class::CallSpread`).
#[inline(always)]
pub const fn call_spread_family(op: Op) -> bool {
    matches!(op.class(), crate::bytecode::Class::CallSpread)
}
/// The known-callee call family (`Class::CallKnown`).
#[inline(always)]
pub const fn known_call_family(op: Op) -> bool {
    matches!(op.class(), crate::bytecode::Class::CallKnown)
}
/// The forwarding-arguments call family (`Class::CallForwardingArguments`).
#[inline(always)]
pub const fn forwarded_call_family(op: Op) -> bool {
    matches!(op.class(), crate::bytecode::Class::CallForwardingArguments)
}
/// The return family (`Class::Return`).
#[inline(always)]
pub const fn return_family(op: Op) -> bool {
    matches!(op.class(), crate::bytecode::Class::Return)
}
/// The private field definition family (`Class::DefinePrivateField`).
#[inline(always)]
pub const fn private_field_definition_family(op: Op) -> bool {
    matches!(op.class(), crate::bytecode::Class::DefinePrivateField)
}
/// The private name marking family (`Class::MarkPrivateName`).
#[inline(always)]
pub const fn private_name_family(op: Op) -> bool {
    matches!(op.class(), crate::bytecode::Class::MarkPrivateName)
}
/// The private brand check family (`Class::CheckPrivate`).
#[inline(always)]
pub const fn private_check_family(op: Op) -> bool {
    matches!(op.class(), crate::bytecode::Class::CheckPrivate)
}
/// The private `in` family (`Class::PrivateIn`).
#[inline(always)]
pub const fn private_in_family(op: Op) -> bool {
    matches!(op.class(), crate::bytecode::Class::PrivateIn)
}
/// The named field read family (`Class::GetField`).
#[inline(always)]
pub const fn field_read_family(op: Op) -> bool {
    matches!(op.class(), crate::bytecode::Class::GetField)
}
/// The element read family (`Class::GetIndex`).
#[inline(always)]
pub const fn element_read_family(op: Op) -> bool {
    matches!(op.class(), crate::bytecode::Class::GetIndex)
}
/// The element write family (`Class::SetIndex`).
#[inline(always)]
pub const fn element_write_family(op: Op) -> bool {
    matches!(op.class(), crate::bytecode::Class::SetIndex)
}
/// The property record definition family (`Class::DefinePropertyRecord`).
#[inline(always)]
pub const fn property_record_family(op: Op) -> bool {
    matches!(op.class(), crate::bytecode::Class::DefinePropertyRecord)
}
/// The field definition family (`Class::DefineField`).
#[inline(always)]
pub const fn field_definition_family(op: Op) -> bool {
    matches!(op.class(), crate::bytecode::Class::DefineField)
}
/// The data property copy family (`Class::CopyDataProperties`).
#[inline(always)]
pub const fn copy_properties_family(op: Op) -> bool {
    matches!(op.class(), crate::bytecode::Class::CopyDataProperties)
}
/// The property delete family (`Class::Delete`).
#[inline(always)]
pub const fn delete_family(op: Op) -> bool {
    matches!(op.class(), crate::bytecode::Class::Delete)
}
/// The constant array family (`Class::MakeConstArray`).
#[inline(always)]
pub const fn const_array_family(op: Op) -> bool {
    matches!(op.class(), crate::bytecode::Class::MakeConstArray)
}
/// The object pair family (`Class::MakeObject2`).
#[inline(always)]
pub const fn object_pair_family(op: Op) -> bool {
    matches!(op.class(), crate::bytecode::Class::MakeObject2)
}
/// The super constant array pair family (`Class::SuperConstArrayObject2`).
#[inline(always)]
pub const fn super_const_array_family(op: Op) -> bool {
    matches!(op.class(), crate::bytecode::Class::SuperConstArrayObject2)
}
/// The object literal family (`Class::MakeObjectLiteral`).
#[inline(always)]
pub const fn object_literal_family(op: Op) -> bool {
    matches!(op.class(), crate::bytecode::Class::MakeObjectLiteral)
}
/// The unary operator family (`Class::Unary`).
#[inline(always)]
pub const fn unary_family(op: Op) -> bool {
    matches!(op.class(), crate::bytecode::Class::Unary)
}
/// The binary operator family (`Class::Binary`).
#[inline(always)]
pub const fn binary_family(op: Op) -> bool {
    matches!(op.class(), crate::bytecode::Class::Binary)
}
/// The unconditional jump family (`Class::Jump`).
#[inline(always)]
pub const fn jump_family(op: Op) -> bool {
    matches!(op.class(), crate::bytecode::Class::Jump)
}
/// The local read family (`Class::LoadLocal`, `Class::LoadLocalPlain`).
// HAND-WRITTEN [dispatches per opcode or row]
// Why: tests the opcode's class to group the local read rows, a family test the row should answer for itself.
// Delete by: a local read query on the staged row (staged/effects.rs) should answer this, so the class test is removed.
#[inline(always)]
pub const fn local_read_family(op: Op) -> bool {
    matches!(
        op.class(),
        crate::bytecode::Class::LoadLocal | crate::bytecode::Class::LoadLocalPlain
    )
}
/// The Wasm register-fill and instance-binding family (`Class::WasmFillRegisters`, `Class::WasmInstanceBinding`).
// HAND-WRITTEN [dispatches per opcode or row]
// Why: tests the opcode's class to group the register-fill and instance-binding rows by hand.
// Delete by: the staged row's setup role (staged/wasm_operation.rs) should answer this, replacing the family class test.
#[inline(always)]
pub const fn wasm_setup_family(op: Op) -> bool {
    matches!(
        op.class(),
        crate::bytecode::Class::WasmFillRegisters | crate::bytecode::Class::WasmInstanceBinding
    )
}
