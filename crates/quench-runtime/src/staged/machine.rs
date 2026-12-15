//! The primitives of a machine a specializer emits for, one set for every backend. `Machine` names
//! the word; `MachineScalar`, `MachineAccess`, `MachineFlow`, `MachineTail` and `MachineVector` are the
//! operations a stage is composed from (constants, arithmetic by op row, typed memory, control
//! transfer, vector views) and carry no layout or language meaning; `MachineStage` is the Wasm
//! operator layer the interpreter (`ConcreteWasm`) and a specializer both run. Rules written over
//! them (`staged::wasm`, `staged::wasm_float`) hold the semantics once; a machine only supplies
//! the operators. The op rows are `machine/rows.rs`; `vm/compiled/emit_machine.rs` implements the
//! traits as Cranelift instructions, the one place that builds them by hand.

// The stencil build includes this file by path, where nested modules resolve from `staged/`.
#[cfg_attr(stencil_build, path = "machine/rows.rs")]
mod rows;

#[allow(unused_imports)]
pub use rows::{Binary, Extend, Lane, MachineOperator, Order, Relation, Unary};

use super::wasm::Width;
use super::wasm_float::{Float, Truncation};
use crate::WasmTrap;
use crate::wasm::conversion::ScalarConversionOperator;
use crate::wasm::float::{F64BinaryOperator as FloatBinary, F64UnaryOperator as FloatUnary};
use crate::wasm::integer::{I64BinaryOperator as IntegerBinary, I64UnaryOperator as IntegerUnary};

/// What every machine has: a word, an integer or float of some `Lane`, or a vector. A comparison's
/// flag is a word that holds 0 or 1. Every machine also runs the integer and conversion operators
/// (`operate`, `convert`): each stage defines them once, and a `Stage` operation on 64-bit words
/// is one of them (`Stage::add` and its kin).
pub trait Machine: crate::projection::Sealed {
    type Word: Copy;
    /// `operator` on `width` operands; a comparison yields an `I32` flag word. A division's divisor
    /// is nonzero, and a signed division's quotient fits (`integer_binary` has trapped otherwise).
    fn operate(
        &mut self,
        operator: IntegerBinary,
        width: Width,
        left: Self::Word,
        right: Self::Word,
    ) -> Self::Word;
    /// `operator` on a source-typed `value`; a trapping truncation's operand is in range
    /// (`convert` has trapped otherwise) and the machine truncates it.
    fn convert(&mut self, operator: ScalarConversionOperator, value: Self::Word) -> Self::Word;
}

/// The Wasm operator layer of a machine that runs integer, float and conversion operators: what a
/// stage computes without a trap. The interpreter runs them on machine words (`ConcreteWasm`), a
/// specializer composes them from its primitives (`Emitter`, `vm/compiled/emit_machine/scalar.rs`).
pub trait MachineStage: Machine + crate::projection::Sealed {
    /// What a trap leaves with: the trap for the interpreter; nothing for a specializer, whose
    /// code branches to the trap's exit.
    type Exit;
    fn constant(&mut self, width: Width, value: i64) -> Self::Word;
    fn operate_unary(
        &mut self,
        operator: IntegerUnary,
        width: Width,
        value: Self::Word,
    ) -> Self::Word;
    /// A `float` operator on `float` operands; a comparison yields a flag. The extrema are the
    /// machine's (signed zeros ordered; a NaN operand's result is `float_binary`'s to replace).
    fn operate_float(
        &mut self,
        operator: FloatBinary,
        float: Float,
        left: Self::Word,
        right: Self::Word,
    ) -> Self::Word;
    /// A float unary operator; rounding and square root quiet a signaling NaN.
    fn operate_float_unary(
        &mut self,
        operator: FloatUnary,
        float: Float,
        value: Self::Word,
    ) -> Self::Word;
    /// The flag that `left` or `right` is a NaN.
    fn float_unordered(&mut self, float: Float, left: Self::Word, right: Self::Word) -> Self::Word;
    /// The float with IEEE bits `bits`.
    fn float_constant(&mut self, float: Float, bits: u64) -> Self::Word;
    /// `taken` where `flag` is 1, `other` where it is 0.
    fn select(&mut self, flag: Self::Word, taken: Self::Word, other: Self::Word) -> Self::Word;
    /// The flag that the float `value` truncates outside the integers of `truncation`.
    fn truncation_overflows(&mut self, truncation: Truncation, value: Self::Word) -> Self::Word;
    /// Continues where `flag` is 0; traps where it is 1.
    fn trap_when(&mut self, flag: Self::Word, trap: WasmTrap) -> Result<(), Self::Exit>;
}

/// The witness that a machine primitive is called from a staged rule: its constructor is private to the crate that
/// compiles `staged/` (the runtime, or the stencil crate that mounts it), so a backend can implement the primitives
/// but no code outside the staged rules can call them. A per-tier handler that emits by hand does not compile; it is
/// written as a staged rule over the machine traits and runs on every projection.
#[derive(Clone, Copy)]
pub struct Staged(());

impl Staged {
    /// The witness, for the staged rules alone.
    pub(crate) const WITNESS: Staged = Staged(());
}

/// The scalar primitives: constants, arithmetic, comparison, select and conversion by op row.
pub trait MachineScalar: Machine {
    /// The lane `value` holds.
    fn raw_lane(&mut self, staged: Staged, value: Self::Word) -> Lane;
    /// The `lane` constant whose bits are `bits`; a float lane reads them as its IEEE bits.
    fn raw_const(&mut self, staged: Staged, lane: Lane, bits: i64) -> Self::Word;
    fn raw_binary(&mut self, staged: Staged, operation: Binary, a: Self::Word, b: Self::Word) -> Self::Word;
    /// A signed `Add`, `Sub` or `Mul` of two integers: its wrapped result and the flag that it overflowed.
    fn raw_binary_overflow(
        &mut self, staged: Staged,
        operation: Binary,
        a: Self::Word,
        b: Self::Word,
    ) -> (Self::Word, Self::Word);
    fn raw_compare(&mut self, staged: Staged, relation: Relation, a: Self::Word, b: Self::Word) -> Self::Word;
    /// `raw_compare` against the immediate `bits` at `a`'s own width.
    fn raw_compare_imm(&mut self, staged: Staged, relation: Relation, a: Self::Word, bits: i64) -> Self::Word;
    /// `raw_binary` with the immediate `bits` at `a`'s own lane.
    fn raw_binary_imm(&mut self, staged: Staged, operation: Binary, a: Self::Word, bits: i64) -> Self::Word {
        let lane = self.raw_lane(staged, a);
        let b = self.raw_const(staged, lane, bits);
        self.raw_binary(staged, operation, a, b)
    }
    fn raw_select(
        &mut self, staged: Staged,
        cond: Self::Word,
        then: Self::Word,
        otherwise: Self::Word,
    ) -> Self::Word;
    fn raw_unary(&mut self, staged: Staged, operation: Unary, a: Self::Word) -> Self::Word;
}

// Keep the backend capabilities in this namespace. Stencil rows only use
// the scalar operators and never parse the backend interfaces.
#[cfg(not(stencil_build))]
include!("machine/backend.rs");

/// A slow path compiled code may call (TOD-2194): a helper its crate's inventory declares
/// (`slow_paths!`), the only name a leaf call (`MachineAccess::call_leaf`) takes. A bare address
/// is no slow path, so a call to any other code does not type-check.
pub trait SlowPath: Copy + slow_path_seal::Declared {
    /// The helper's entry.
    fn address(self) -> usize;
}

/// Where a call target word was read (TOD-2194): an entry its crate's inventory declares
/// (`entry_sources!`), such as a lane helper table, a context's call-out slot or a compiled body's
/// entry. Every call compiled code makes names one, or a `SlowPath`.
pub trait EntrySource: Copy + slow_path_seal::Declared {}

/// A word compiled code may call (`MachineAccess::call_words`, `call_lanes`, `call_signature`): a
/// slow path's entry (`MachineAccess::slow_path_target`), or a word the machine read from a declared
/// `EntrySource` (`entry_target`, `symbol_target`). No other word is a call target, so a call to undeclared code does not type-check.
#[derive(Clone, Copy, Debug)]
pub struct CallTarget<W>(W);

impl<W: Copy> CallTarget<W> {
    /// The target's word, for the backend that emits the call.
    #[inline]
    pub fn word(self) -> W {
        self.0
    }

    /// The same declared target, named by the word `f` makes of its word (a product stage's inner half).
    #[inline]
    pub(crate) fn map<V: Copy>(self, f: impl FnOnce(W) -> V) -> CallTarget<V> {
        CallTarget(f(self.0))
    }
}

/// The seal of `SlowPath` and `EntrySource`: implemented by the inventories alone.
#[doc(hidden)]
pub mod slow_path_seal {
    pub trait Declared {}
}

/// Declares a crate's slow paths: the enum that names each helper compiled code may call, and its
/// entry (`SlowPath`). Each crate keeps one inventory, so the helpers its compiled code reaches are
/// one list.
#[macro_export]
macro_rules! slow_paths {
    ($(#[$meta:meta])* $vis:vis enum $name:ident { $($(#[$attr:meta])* $variant:ident => $helper:path),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        $vis enum $name { $($(#[$attr])* $variant),+ }
        impl $crate::staged::machine::slow_path_seal::Declared for $name {}
        impl $crate::staged::machine::SlowPath for $name {
            #[inline]
            fn address(self) -> usize {
                match self { $(Self::$variant => $helper as *const () as usize),+ }
            }
        }
    };
}

/// Declares a crate's entry sources (`EntrySource`): where the words its compiled code calls are read.
#[macro_export]
macro_rules! entry_sources {
    ($(#[$meta:meta])* $vis:vis enum $name:ident { $($(#[$attr:meta])* $variant:ident),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        $vis enum $name { $($(#[$attr])* $variant),+ }
        impl $crate::staged::machine::slow_path_seal::Declared for $name {}
        impl $crate::staged::machine::EntrySource for $name {}
    };
}

#[cfg_attr(stencil_build, cfg(stencil_js))]
slow_paths! {
    /// The slow paths of the runtime's Number machine rows (the RegExp machine's are `regexp::machine::RegexpSlowPath`).
    pub enum RuntimeSlowPath {
        /// The Number remainder (`vm::operations::number_remainder`), which libm computes.
        NumberRemainder => crate::vm::operations::number_remainder,
    }
}
