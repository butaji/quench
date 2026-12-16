//! What an instruction means to the compiled tiers, classified from the shared decode.
//!
//! A classification asks the operation the record performs (`performed`: the staged decode of the
//! record without its result flags, so a record that also returns or writes `this` is classified by
//! its operation). Each decoded operation belongs to one opcode family, so a decoded operation
//! outside the family is an exact no, and a record with no staged operation is no member of any
//! family. Nothing here asks the opcode's identity.

use quench_runtime::bytecode::{Register, WideInstruction};

pub use quench_runtime::staged::CallForm;
/// The name-family queries the base region still asks of a record, answered by the staged decode (`staged/meaning/families.rs`).
pub use quench_runtime::staged::meaning::{loads_name, stitchable, stores_name};

/// The call form `instruction` makes (`CallForm::of`, the staged module's form of every
/// call-family record, eval calls and array constructions included).
pub fn call_form(instruction: WideInstruction) -> Option<CallForm> {
    CallForm::of(instruction)
}

/// A call of a function the record names (`CallKnown`).
pub fn is_call_known(instruction: WideInstruction) -> bool {
    call_form(instruction).is_some_and(|form| form == CallForm::Known)
}

/// An ordinary call: a plain call or a call of a spread array (`Call`, `CallArray`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn is_ordinary_call(instruction: WideInstruction) -> bool {
    call_form(instruction).is_some_and(|form| matches!(form, CallForm::Plain | CallForm::Array))
}

/// Whether a region rejection's opcode is a plain call (`Operation::encode_call`), the stop the inliner takes over
/// once the call site is hot (`RegionAnalysisFailure::is_call_boundary`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn is_call_rejection(opcode: u16) -> bool {
    quench_runtime::staged::Operation::<u64, ()>::is_call_index(opcode)
}

/// The record that reads a named field into `a` through the base in `b`, the lookup in `c` and the
/// atom in `imm` (`GetField`). A rewrite builds its reads with this, not by naming the opcode.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn field_read_record(a: Register, b: u16, c: u16, imm: u32) -> WideInstruction {
    quench_runtime::staged::Operation::<u64, ()>::encode_get_field(a, Register::from_raw(b), c, imm)
}

/// The record that does nothing (`Nop`): a marker a rewrite leaves or a slot a residual clears.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn nop_record() -> WideInstruction {
    quench_runtime::staged::Operation::<u64, ()>::encode_nop()
}

/// The plain call record: callee in `b`, result in `a`, receiver and arguments from `c` as the
/// immediate `imm` lays them out (`Call`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn call_record(a: Register, b: u16, c: u16, imm: u32) -> WideInstruction {
    quench_runtime::staged::Operation::<u64, ()>::encode_call(a, Register::from_raw(b), c, imm)
}

/// The construct record over the same operands as the original construction (`Construct`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn construct_record(a: Register, b: u16, c: u16, imm: u32) -> WideInstruction {
    quench_runtime::staged::Operation::<u64, ()>::encode_construct(a, Register::from_raw(b), c, imm)
}

/// Whether the record is a `super(...)` construction (the catalog's own trait for it).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn is_super_construct(instruction: WideInstruction) -> bool {
    instruction.is_super_construct()
}

