//! What an instruction means to the compiled tiers, classified from the shared decode.
//!
//! A classification asks the operation the record performs (`performed`: the staged decode of the
//! record without its result flags, so a record that also returns or writes `this` is classified by
//! its operation). Each decoded operation belongs to one opcode family, so a decoded operation
//! outside the family is an exact no, and a record with no staged operation is no member of any
//! family. Nothing here asks the opcode's identity.

use crate::compiled::performed;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::bytecode::{Op, Register, WideInstruction};
use quench_runtime::staged::{NumberOperation, Operation, Protocol};

pub(crate) use quench_runtime::staged::CallForm;

/// The call form `instruction` makes (`CallForm::of`, the staged module's form of every
/// call-family record, eval calls and array constructions included).
pub(crate) fn call_form(instruction: WideInstruction) -> Option<CallForm> {
    CallForm::of(instruction)
}

/// A plain call through a callee register and a window (`Call`).
pub(crate) fn is_call(instruction: WideInstruction) -> bool {
    call_form(instruction).is_some_and(|form| form == CallForm::Plain)
}

/// A call of a function the record names (`CallKnown`).
pub(crate) fn is_call_known(instruction: WideInstruction) -> bool {
    call_form(instruction).is_some_and(|form| form == CallForm::Known)
}

/// A `JumpBinaryFalse`: a branch where the comparison of its two operands fails.
#[inline(always)]
// HAND-WRITTEN [Operation CompareJump; dispatches per opcode or row]
// Why: matches the CompareJump opcode by name to recognize a fused compare-and-jump record.
// Delete by: a jump-kind query on the staged row (staged/meaning.rs) answers this without naming the opcode.
pub(crate) fn is_jump_binary_false(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::CompareJump { .. }) => true,
        _ => false,
    }
}

/// A read of a binding by name (`LoadName`, `LoadNameCall`, `LoadNameTypeof`): the catalog's
/// `loads_name`. The name reads are proved rows (`decode_load_name`), which take a proof, so
/// the name read is classified through that decode, and `typeof` through the global-typeof row.
// HAND-WRITTEN [Operation GlobalTypeof; dispatches per opcode or row]
// Why: checks the name-read decode and the GlobalTypeof opcode by hand to classify a binding read.
// Delete by: a loads-name query on the staged row (staged/names.rs) should answer, not this decode plus match.
pub(crate) fn loads_name(instruction: WideInstruction) -> bool {
    if Operation::<(), ()>::decode_load_name(instruction, ()).is_some() {
        return true;
    }
    match performed(instruction) {
        Some(Operation::GlobalTypeof { .. }) => true,
        _ => false,
    }
}

/// An ordinary call: a plain call or a call of a spread array (`Call`, `CallArray`).
#[inline(always)]
pub(crate) fn is_ordinary_call(instruction: WideInstruction) -> bool {
    call_form(instruction).is_some_and(|form| matches!(form, CallForm::Plain | CallForm::Array))
}

/// A call whose one argument register holds the array to apply.
pub(crate) fn is_call_array(instruction: WideInstruction) -> bool {
    call_form(instruction).is_some_and(|form| form == CallForm::Array)
}

/// A construction, plain or `super(...)`.
#[inline(always)]
pub(crate) fn is_construct(instruction: WideInstruction) -> bool {
    call_form(instruction).is_some_and(|form| matches!(form, CallForm::Construct | CallForm::Super))
}

/// A binary operation of two operands (`Binary`): its equality row or the VM's operator.  // AUDIT(TOD-2539 #20) open work order (do it, then delete this comment; never delete it unfixed): Derive from one Operation::meaning() in staged/meaning.rs; keep Equality|Binary as its narrower row set and delete this per-predicate match.
// HAND-WRITTEN [Meaning Binary; Operation Binary; Operation Equality; dispatches per opcode or row]
// Why: names the Equality and Binary opcodes to decide whether a record is a binary operation.
// Delete by: Meaning Binary on the staged row (staged/meaning.rs) alone should answer; drop the opcode match.
pub(crate) fn is_binary(instruction: WideInstruction) -> bool {
    // A record that also completes the frame (`return a * b`) has no plain decode; it is a binary
    // record by the staged meaning, whatever operation its plain form decodes to.
    match crate::compiled::decoded(instruction) {
        Some(Operation::Equality { .. } | Operation::Binary { .. }) => true,
        Some(_) => false,
        None => quench_runtime::staged::meaning::means(
            instruction,
            quench_runtime::staged::meaning::Meaning::Binary,
        ),
    }
}

/// A binary arithmetic operation whose operator `binary_operator` names: the equality row or the
/// VM's operator of a `Binary` record.
// HAND-WRITTEN [Meaning NumericBinary; Operation Binary; Operation Equality; Operation Number; dispatches per opcode or row]
// Why: names the Equality, Binary and Number opcodes to pick numeric binary records by hand.
// Delete by: the NumericBinary meaning on the staged row (staged/meaning.rs) should answer for every record shape.
pub(crate) fn is_binary_arithmetic(instruction: WideInstruction) -> bool {
    // As `is_binary`: a completing record is one by the staged meaning (`Meaning::NumericBinary`), and so is
    // a plain one that decodes to its Number operation (`numeric::binary_operation`): `a * b`, `x | 0`.
    match crate::compiled::decoded(instruction) {
        Some(Operation::Equality { .. } | Operation::Binary { .. }) => true,
        Some(Operation::Number(_)) => quench_runtime::staged::meaning::means(
            instruction,
            quench_runtime::staged::meaning::Meaning::NumericBinary,
        ),
        Some(_) => false,
        None => quench_runtime::staged::meaning::means(
            instruction,
            quench_runtime::staged::meaning::Meaning::NumericBinary,
        ),
    }
}

/// A unary operation (`Unary`): a logical not, a `typeof` index, `void` or a bitwise not.
// HAND-WRITTEN [Operation LogicalNot; Operation Number; Operation TypeofIndex; Operation Unary; Operation Void; dispatches per opcode or row]
// Why: lists the LogicalNot, TypeofIndex, Void, Unary and bitwise-not opcodes to recognize unary records.
// Delete by: a unary meaning query on the staged row (staged/meaning.rs) replaces this opcode list.
pub(crate) fn is_unary(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(
            Operation::LogicalNot { .. }
            | Operation::TypeofIndex { .. }
            | Operation::Void { .. }
            | Operation::Unary { .. }
            | Operation::Number(NumberOperation::BitwiseNot { .. }),
        ) => true,
        _ => false,
    }
}

/// A numeric increment or decrement (`IncDec`), into a register or a numeric local.
// HAND-WRITTEN [Operation IncDecLocal; Operation Number; dispatches per opcode or row]
// Why: matches the IncDec number operation and the IncDecLocal opcode to find increment records.
// Delete by: the Number IncDec row decode (staged/numeric.rs) or a numeric meaning query should own this match.
pub(crate) fn is_inc_dec(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::Number(NumberOperation::IncDec { .. }) | Operation::IncDecLocal { .. }) => {
            true
        }
        _ => false,
    }
}

/// A conversion to a numeric value (`ToNumeric`).
// HAND-WRITTEN [Operation Number; dispatches per opcode or row]
// Why: matches the ToNumeric number operation by hand to find conversion-to-number records.
// Delete by: a numeric meaning query on the staged row (staged/numeric.rs) should answer this.
pub(crate) fn is_to_numeric(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::Number(NumberOperation::ToNumeric { .. })) => true,
        _ => false,
    }
}

/// An indexed read of an array (`GetIndex`), of a register or of a local operand.
// HAND-WRITTEN [Operation ElementRead; Operation ElementReadOperand; dispatches per opcode or row]
// Why: names the ElementRead and ElementReadOperand opcodes to recognize indexed array reads.
// Delete by: an element-read query on the staged row (staged/element_rows.rs) should answer instead of this opcode match.
pub(crate) fn is_get_index(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::ElementRead { .. } | Operation::ElementReadOperand { .. }) => true,
        _ => false,
    }
}

/// An indexed store into an array (`SetIndex`).
// HAND-WRITTEN [Operation ElementWrite; dispatches per opcode or row]
// Why: names the ElementWrite opcode to recognize indexed array stores.
// Delete by: an element-write query on the staged row (staged/element_rows.rs) should answer this.
pub(crate) fn is_set_index(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::ElementWrite { .. }) => true,
        _ => false,
    }
}

/// A named property read (`GetField`).
#[inline(always)]
// HAND-WRITTEN [Operation GetField; dispatches per opcode or row]
// Why: names the GetField opcode to recognize named property reads.
// Delete by: a property-read meaning on the staged row (staged/property.rs) should answer, not this opcode test.
pub(crate) fn is_get_field(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::GetField { .. }) => true,
        _ => false,
    }
}

/// A copy of a register into another (`Move`).  // AUDIT(TOD-2539 #20) open work order (do it, then delete this comment; never delete it unfixed): Derive from the shared Operation::meaning() in staged/meaning.rs, not a per-opcode match; delete this predicate.
// HAND-WRITTEN [Operation Move; dispatches per opcode or row]
// Why: names the Move opcode to recognize register copies for the inliner.
// Delete by: a copy meaning query on the staged row (staged/meaning.rs) should answer this.
pub(crate) fn is_move(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::Move { .. }) => true,
        _ => false,
    }
}

/// A read of a capture (`LoadCapture`), whose result flags the decode takes as none.  // AUDIT(TOD-2539 #20) open work order (do it, then delete this comment; never delete it unfixed): Derive from the shared Operation::meaning() in staged/meaning.rs, not a per-opcode match; delete this predicate.
// HAND-WRITTEN [Operation LoadCapture; dispatches per opcode or row]
// Why: names the LoadCapture opcode to recognize capture reads.
// Delete by: a capture-read meaning on the staged row (staged/captures.rs) should answer this.
pub(crate) fn is_load_capture(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::LoadCapture { .. }) => true,
        _ => false,
    }
}

/// A write of a capture (`StoreCapture`).
// HAND-WRITTEN [Operation StoreCapture; dispatches per opcode or row]
// Why: names the StoreCapture opcode to recognize capture writes.
// Delete by: a capture-write meaning on the staged row (staged/captures.rs) should answer this.
pub(crate) fn is_store_capture(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::StoreCapture { .. }) => true,
        _ => false,
    }
}

/// A read of an environment-resident local (`LoadEnvLocal`).
// HAND-WRITTEN [Operation LoadEnvLocal; dispatches per opcode or row]
// Why: names the LoadEnvLocal opcode to recognize environment-resident local reads.
// Delete by: an environment read query on the staged row (staged/environment.rs) should answer this.
pub(crate) fn is_load_env_local(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::LoadEnvLocal { .. }) => true,
        _ => false,
    }
}

/// A read of `this` (`LoadThis`).
// HAND-WRITTEN [Operation LoadThis; dispatches per opcode or row]
// Why: names the LoadThis opcode to recognize reads of this.
// Delete by: a this-read meaning on the staged row (staged/meaning.rs) should answer, not this opcode test.
pub(crate) fn is_load_this(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::LoadThis { .. }) => true,
        _ => false,
    }
}

/// A `RequireObjectCoercible` check of a register.
// HAND-WRITTEN [Operation RequireObjectCoercible; dispatches per opcode or row]
// Why: names the RequireObjectCoercible opcode to recognize the coercibility check record.
// Delete by: a check meaning query on the staged row (staged/meaning.rs) should answer this.
pub(crate) fn is_require_object_coercible(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::RequireObjectCoercible { .. }) => true,
        _ => false,
    }
}

/// An unconditional jump (`Jump`).
// HAND-WRITTEN [Operation Jump; dispatches per opcode or row]
// Why: names the Jump opcode to recognize unconditional jumps.
// Delete by: a jump-kind query on the staged row (staged/flow.rs) should answer this.
pub(crate) fn is_jump(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::Jump) => true,
        _ => false,
    }
}

/// A jump on a register's truthiness, taken where the register is truthy (`JumpTrue`).
// HAND-WRITTEN [Operation JumpIf]
// Why: matches the JumpIf opcode and its taken flag by hand to recognize jump-if-truthy records.
// Delete by: a jump-on-truthiness query on the staged row (staged/flow.rs) should answer, not this opcode match.
pub(crate) fn is_jump_true(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::JumpIf { taken, .. }) => taken,
        _ => false,
    }
}

/// A jump on a register's truthiness, taken where the register is falsy (`JumpFalse`).
// HAND-WRITTEN [Operation JumpIf]
// Why: matches the JumpIf opcode and its taken flag by hand to recognize jump-if-falsy records.
// Delete by: a jump-on-truthiness query on the staged row (staged/flow.rs) should answer, not this opcode match.
pub(crate) fn is_jump_false(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::JumpIf { taken, .. }) => !taken,
        _ => false,
    }
}

/// A record that does nothing (`Nop`).
// HAND-WRITTEN [Operation Nop; dispatches per opcode or row]
// Why: names the Nop opcode to recognize records that do nothing.
// Delete by: the does-nothing query on the staged row (staged/meaning.rs) should answer this.
pub(crate) fn is_nop(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::Nop) => true,
        _ => false,
    }
}

/// A return of a register (`Return`).
// HAND-WRITTEN [Operation Return; dispatches per opcode or row]
// Why: names the Return opcode to recognize return records.
// Delete by: a return meaning query on the staged row (staged/control.rs) should answer this.
pub(crate) fn is_return(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::Return { .. }) => true,
        _ => false,
    }
}

/// A raise of its operand (`Throw`): the owned step that throws the register.
// HAND-WRITTEN [Operation Throw; dispatches per opcode or row]
// Why: names the Throw opcode to recognize raise records.
// Delete by: a throw meaning query on the staged row (staged/control.rs) should answer this.
pub(crate) fn is_throw(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::Throw { .. }) => true,
        _ => false,
    }
}

/// A read of a frame-resident local (`LoadLocal`, `LoadLocalPlain`), the catalog's `loads_frame_local`.
// HAND-WRITTEN [Operation LoadLocalPlain; Operation Protocol; dispatches per opcode or row]
// Why: names LoadLocalPlain and the owned LoadLocal step by hand to classify frame-local reads.
// Delete by: a frame-local read query on the staged row (staged/frame.rs) should answer, not this match.
pub(crate) fn loads_frame_local(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(
            Operation::LoadLocalPlain { .. }
            | Operation::Protocol {
                step:
                    Protocol::Owned(quench_runtime::staged::protocol_owned::OwnedVarStep::LoadLocal {
                        ..
                    }),
                ..
            },
        ) => true,
        _ => false,
    }
}

/// A record a stitched inline admits: a register move, a conversion to a number, a constant load,
/// a binary or unary operation, an increment or decrement, a jump, a return or a capture read.
pub(crate) fn stitchable(instruction: WideInstruction) -> bool {
    is_move(instruction)
        || is_to_numeric(instruction)
        || is_binary_arithmetic(instruction)
        || is_inc_dec(instruction)
        || is_unary(instruction)
        || is_jump_binary_false(instruction)
        || is_jump_true(instruction)
        || is_jump_false(instruction)
        || stitchable_control(instruction)
}

/// The jumps, returns, capture reads and constant loads a stitched inline admits (`stitchable`).
fn stitchable_control(instruction: WideInstruction) -> bool {
    is_jump(instruction)
        || is_return(instruction)
        || is_load_capture(instruction)
        || quench_runtime::staged::Operation::<(), ()>::decode_constant_load(instruction).is_some()
}

/// A store of a binding by name (`StoreName`), which the global store row decodes.
// HAND-WRITTEN [Operation GlobalWrite; dispatches per opcode or row]
// Why: names the GlobalWrite opcode to recognize global name stores.
// Delete by: a global-write meaning on the staged row (staged/global.rs) should answer this.
pub(crate) fn stores_name(instruction: WideInstruction) -> bool {
    match performed(instruction) {
        Some(Operation::GlobalWrite { .. }) => true,
        _ => false,
    }
}

/// A binary operation of the numeric lowering (the catalog's numeric-binary denotation): the catalog's property
/// of the opcode, which `numeric_binary` rows and the stage admit by their operator.
#[inline(always)]
// HAND-WRITTEN [Meaning NumericBinary]
// Why: wraps the NumericBinary meaning test by hand so the lowering asks each record on its own.
// Delete by: callers should read the NumericBinary meaning from the staged row directly, and this wrapper goes away.
pub(crate) fn is_numeric_binary(instruction: WideInstruction) -> bool {
    quench_runtime::staged::meaning::means(
        instruction,
        quench_runtime::staged::meaning::Meaning::NumericBinary,
    )
}

/// A unary operation of the numeric lowering (the catalog's numeric-unary denotation), as `is_numeric_binary`.
#[inline(always)]
// HAND-WRITTEN [Meaning NumericUnary]
// Why: wraps the NumericUnary meaning test by hand so the lowering asks each record on its own.
// Delete by: callers should read the NumericUnary meaning from the staged row directly, and this wrapper goes away.
pub(crate) fn is_numeric_unary(instruction: WideInstruction) -> bool {
    quench_runtime::staged::meaning::means(
        instruction,
        quench_runtime::staged::meaning::Meaning::NumericUnary,
    )
}

/// Whether a region rejection's opcode is a plain call (`Operation::encode_call`), the stop the inliner takes over
/// once the call site is hot (`RegionAnalysisFailure::is_call_boundary`).
#[inline(always)]
pub(crate) fn is_call_rejection(opcode: u16) -> bool {
    quench_runtime::staged::Operation::<u64, ()>::is_call_index(opcode)
}

/// The record that reads a named field into `a` through the base in `b`, the lookup in `c` and the
/// atom in `imm` (`GetField`). A rewrite builds its reads with this, not by naming the opcode.
#[inline(always)]
pub(crate) fn field_read_record(a: Register, b: u16, c: u16, imm: u32) -> WideInstruction {
    quench_runtime::staged::Operation::<u64, ()>::encode_get_field(a, b, c, imm)
}

/// The record that stores `a` into the `this` field named by the site in `c` and atom `imm`
/// (`SetThisField`), the sink of a fused read.
#[inline(always)]
pub(crate) fn this_field_store_record(a: Register, b: u16, c: u16, imm: u32) -> WideInstruction {
    quench_runtime::staged::Operation::<u64, ()>::encode_set_this_field(a, b, c, imm)
}

/// The record that stores `a` into a field of the object in `b` through the lookup in `c` and atom
/// `imm` (`SetField`).
#[inline(always)]
pub(crate) fn field_store_record(a: u16, b: u16, c: u16, imm: u32) -> WideInstruction {
    quench_runtime::staged::Operation::<u64, ()>::encode_set_field(a, b, c, imm)
}

/// The record that copies register `b` into `a` (`Move`).
#[inline(always)]
pub(crate) fn move_record(a: Register, b: Register) -> WideInstruction {
    quench_runtime::staged::Operation::<u64, ()>::encode_move(a, b)
}

/// The record that jumps unconditionally to the PC `target` (`Jump`).
#[inline(always)]
pub(crate) fn jump_record(target: u32) -> WideInstruction {
    quench_runtime::staged::Operation::<u64, ()>::encode_jump(target)
}

/// The record that reads a capture into `a` at the depth and slot its immediate `imm` names
/// (`LoadCapture`), through the operands in `b` and `c`.
#[inline(always)]
pub(crate) fn capture_load_record(a: u16, b: u16, c: u16, imm: u32) -> WideInstruction {
    quench_runtime::staged::Operation::<u64, ()>::encode_load_capture(a, b, c, imm)
}

/// The record that does nothing (`Nop`): a marker a rewrite leaves or a slot a residual clears.
#[inline(always)]
pub(crate) fn nop_record() -> WideInstruction {
    quench_runtime::staged::Operation::<u64, ()>::encode_nop()
}

/// The plain call record: callee in `b`, result in `a`, receiver and arguments from `c` as the
/// immediate `imm` lays them out (`Call`).
#[inline(always)]
pub(crate) fn call_record(a: Register, b: u16, c: u16, imm: u32) -> WideInstruction {
    quench_runtime::staged::Operation::<u64, ()>::encode_call(a, b, c, imm)
}

/// The construct record over the same operands as the original construction (`Construct`).
#[inline(always)]
pub(crate) fn construct_record(a: Register, b: u16, c: u16, imm: u32) -> WideInstruction {
    quench_runtime::staged::Operation::<u64, ()>::encode_construct(a, b, c, imm)
}

/// The site-lookup field read record (`GetField`) with result flags folded into `a`.
#[inline(always)]
pub(crate) fn get_field_record(a: Register, b: u16, c: u16, imm: u32) -> WideInstruction {
    field_read_record(a, b, c, imm)
}

/// Whether the record is a `super(...)` construction (the catalog's own trait for it).
#[inline(always)]
pub(crate) fn is_super_construct(instruction: WideInstruction) -> bool {
    instruction.is_super_construct()
}

/// Whether the record's `a` operand names a register it writes (the catalog's field layout).
#[inline(always)]
pub(crate) fn writes_register_a(instruction: WideInstruction) -> bool {
    instruction
        .op()
        .field_layout(quench_runtime::bytecode::InstructionField::A)
        .is_register_field()
}

/// The number of catalog opcodes: one past the last opcode index, the index a table keeps for a
/// dynamic (non-catalog) operation.
pub(crate) const OPCODE_COUNT: usize = Op::COUNT;

const WASM_WORD: usize = u64::BITS as usize;

/// The Wasm opcodes (catalog names that begin `Wasm`), by opcode index. A Wasm function has its
/// own compiler, which owns the linear memory, tables and typed registers these opcodes read.
const WASM_OPCODES: [u64; Op::COUNT.div_ceil(WASM_WORD)] = {
    const PREFIX: &[u8] = b"Wasm";
    let mut table = [0; Op::COUNT.div_ceil(WASM_WORD)];
    let mut index = 0;
    while index < Op::COUNT {
        let name = Op::NAMES[index].as_bytes();
        let mut at = 0;
        let mut named = name.len() >= PREFIX.len();
        while named && at < PREFIX.len() {
            named = name[at] == PREFIX[at];
            at += 1;
        }
        table[index / WASM_WORD] |= (named as u64) << (index % WASM_WORD);
        index += 1;
    }
    table
};

/// Whether the record is a Wasm opcode, which no JS tier compiles.
#[inline(always)]
pub(crate) fn is_wasm(instruction: WideInstruction) -> bool {
    let index = instruction.op() as usize;
    WASM_OPCODES[index / WASM_WORD] >> (index % WASM_WORD) & 1 != 0
}

#[cfg(test)]
mod tests {
    use oxc_ast::ast::BinaryOperator;
    use quench_runtime::bytecode::{Op, Operand, RETURN_REGISTER, WideInstruction};

    #[test]
    fn a_plain_numeric_binary_is_stitchable_as_its_completing_form_is() {
        // `a * b` into a temporary decodes to its Number operation; a stitched inline admits it as it admits
        // the same record returning (c_call_leaf's callee: `(a * b) | 0`).
        let (b, c) = (Operand::register(0).0, Operand::register(1).0);
        let plain =
            WideInstruction::new(Op::Binary, 2, b, c, BinaryOperator::Multiplication as u32);
        let returning = WideInstruction::new(
            Op::Binary,
            RETURN_REGISTER | 2,
            b,
            c,
            BinaryOperator::BitwiseOR as u32,
        );
        assert!(super::is_binary_arithmetic(plain) && super::stitchable(plain));
        assert!(super::is_binary_arithmetic(returning) && super::stitchable(returning));
    }
}
