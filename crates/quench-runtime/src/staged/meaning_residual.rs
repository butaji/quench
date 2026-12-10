//! Staged queries the residual tier code asks instead of naming opcodes or matching `Operation` variants.
//! Each query asks the record's own opcode, whatever result flags it carries, so the residual tier
//! names no opcode: the staged layer owns the opcode-to-meaning mapping, and the residual reads it here.

use crate::bytecode::{Traits, WideInstruction};

/// Whether `instruction` is a `LoadConst` record, whatever the constant it loads.
pub fn is_load_const_opcode(instruction: WideInstruction) -> bool {
    instruction.op().is_load_const()
}

/// Whether `instruction` is a `Move` record (a register-to-register copy).
pub fn is_move_opcode(instruction: WideInstruction) -> bool {
    instruction.op().is_move()
}

/// Whether `instruction` is a `Unary` record, whatever operator it names.
pub fn is_unary_opcode(instruction: WideInstruction) -> bool {
    instruction.op().is_unary()
}

/// Whether `instruction` is an `IncDec` record.
pub fn is_inc_dec_opcode(instruction: WideInstruction) -> bool {
    instruction.op().is_inc_dec()
}

/// Whether `instruction` is a `LoadThis` record (a read of the frame's `this`).
pub fn is_load_this_opcode(instruction: WideInstruction) -> bool {
    instruction.op().is_load_this()
}

/// Whether `instruction` is a `GetField` record (a named property read).
pub fn is_get_field_opcode(instruction: WideInstruction) -> bool {
    instruction.op().is_get_field()
}

/// Whether `instruction` is a `GetIndex` record (an element read).
pub fn is_get_index_opcode(instruction: WideInstruction) -> bool {
    instruction.op().is_get_index()
}

/// Whether `instruction` is a `ForInStart` record (the key iterator of a `for-in`'s object).
pub fn is_for_in_start_opcode(instruction: WideInstruction) -> bool {
    instruction.op().is_for_in_start()
}

/// Whether `instruction` is a `ForInNext` record (a `for-in`'s next key, or its exit).
pub fn is_for_in_next_opcode(instruction: WideInstruction) -> bool {
    instruction.op().is_for_in_next()
}

/// Whether `instruction` is a `GetEnumerated` record (`object[key]` of a key its `for-in` enumerates).
pub fn is_get_enumerated_opcode(instruction: WideInstruction) -> bool {
    instruction.op().is_get_enumerated()
}

/// Whether `instruction` is a `MakeObject` record (an empty object literal, whose `DefineField`s follow).
pub fn is_make_object_opcode(instruction: WideInstruction) -> bool {
    instruction.op().is_make_object()
}

/// Whether `instruction` is a `DefineField` record (a literal's key defined on the object in `b`).
pub fn is_define_field_opcode(instruction: WideInstruction) -> bool {
    instruction.op().is_define_field()
}

/// Whether `instruction` makes a call or a construction, which runs code that may reach any object it holds.
pub fn makes_call(instruction: WideInstruction) -> bool {
    let traits = instruction.op().traits();
    traits.has(Traits::MAKES_CALL) || instruction.op().is_construct()
}

/// Whether `instruction` reads `register` in a register or operand field (a window it passes is not such a field).
pub fn reads_register(instruction: WideInstruction, register: crate::bytecode::Register) -> bool {
    read_registers(instruction).contains(&register)
}

/// The registers `instruction` reads in its register and operand fields (a window it passes is not such a field).
pub fn read_registers(instruction: WideInstruction) -> Vec<crate::bytecode::Register> {
    crate::bytecode::used_registers(instruction)
}

/// Whether `instruction` is a `SetField` record (a named store).
pub fn is_set_field_opcode(instruction: WideInstruction) -> bool {
    instruction.op().is_set_field()
}

/// Whether `instruction` is a `SetIndex` record (a keyed store).
pub fn is_set_index_opcode(instruction: WideInstruction) -> bool {
    instruction.op().is_set_index()
}

/// Whether `instruction` is a `Call` record, whatever its flags.
pub fn is_call_opcode(instruction: WideInstruction) -> bool {
    instruction.op().is_call()
}

/// Whether `instruction` is a call that forwards its caller's `arguments` (`f.apply(t, arguments)`), as the staged call
/// rows read it (`forwarded_call_family`).
pub fn is_forwarding_call_opcode(instruction: WideInstruction) -> bool {
    super::forwarded_call_family(instruction.op())
}

/// Whether `instruction` is a `Construct` record.
pub fn is_construct_opcode(instruction: WideInstruction) -> bool {
    instruction.op().is_construct()
}

/// Whether `instruction` is a `Jump` record (an unconditional jump).
pub fn is_jump_opcode(instruction: WideInstruction) -> bool {
    instruction.op().is_jump()
}

/// Whether `instruction` is a `JumpBinaryFalse` record (a comparison jump).
pub fn is_jump_binary_false_opcode(instruction: WideInstruction) -> bool {
    instruction.op().is_jump_binary_false()
}

/// Whether `instruction` is an `ArgumentsLength` record (the count the function's calls pass).
pub fn is_arguments_length_opcode(instruction: WideInstruction) -> bool {
    super::meaning::means(instruction, super::meaning::Meaning::ArgumentsLength)
}

/// Whether `instruction` is an `ArgumentGet` record (an `arguments[i]` read).
pub fn is_argument_get_opcode(instruction: WideInstruction) -> bool {
    super::meaning::means(instruction, super::meaning::Meaning::ArgumentGet)
}

/// Whether `instruction` is a `Return` record.
pub fn is_return_opcode(instruction: WideInstruction) -> bool {
    instruction.op().is_return()
}

/// Whether `instruction` is a `DefineArrayElement` record.
pub fn is_define_array_element_opcode(instruction: WideInstruction) -> bool {
    instruction.op().is_define_array_element()
}

/// Whether `instruction` is a `CallMethod` record (a call through its receiver's method).
pub fn is_method_call_opcode(instruction: WideInstruction) -> bool {
    super::meaning::means(instruction, super::meaning::Meaning::MethodCall)
}
/// Whether `instruction` is a `MakeClosure` record (a closure over the frame's environment).
pub fn is_make_closure_opcode(instruction: WideInstruction) -> bool {
    instruction.op().traits().has(Traits::MAKES_CLOSURE)
}
