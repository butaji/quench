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
#[cfg(not(stencil_build))]
use super::wasm_memory::Access;
#[cfg(not(stencil_build))]
use super::wasm_simd::{Lanes, Native};
use crate::WasmTrap;
#[cfg(not(stencil_build))]
use crate::WasmType;
#[cfg(not(stencil_build))]
use crate::wasm::V128_BYTES;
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

/// A machine that addresses memory and calls code: loads and stores of a lane, or of an `Access`'s
/// bytes, at an address with the flags the caller proved (`Flags`), and calls of code that takes
// The stencil build runs the operator layer only; access, flow and vectors are the backends'.
#[cfg(not(stencil_build))]
/// and returns words. Open to extension: the rules over it name no layout.
pub trait MachineAccess: MachineScalar {
    /// What an access carries beside its address: its alias region and whether it may trap.
    type Flags: Copy;
    /// The `lane` `offset` bytes from `base`.
    fn raw_load(
        &mut self, staged: Staged,
        lane: Lane,
        flags: Self::Flags,
        base: Self::Word,
        offset: i32,
    ) -> Self::Word;
    /// The `from` cell `offset` bytes from `base` extended into the lane `to`.
    fn raw_load_extended(
        &mut self, staged: Staged,
        from: Lane,
        extend: Extend,
        to: Lane,
        flags: Self::Flags,
        base: Self::Word,
        offset: i32,
    ) -> Self::Word;
    /// A store of the low `lane` bits of `stored.0`; `stored.1` marks one no other thread observes, which
    /// the backend may defer to an exit.
    fn raw_store(
        &mut self, staged: Staged,
        lane: Lane,
        flags: Self::Flags,
        stored: (Self::Word, bool),
        base: Self::Word,
        offset: i32,
    );
    /// The `access` at `address`, narrow bytes extended as the access asks, in its type.
    fn load_access(
        &mut self, staged: Staged,
        access: Access,
        flags: Self::Flags,
        address: Self::Word,
    ) -> Self::Word;
    /// The low bytes of `value` as `access` at `address`.
    fn store_access(
        &mut self, staged: Staged,
        access: Access,
        flags: Self::Flags,
        address: Self::Word,
        value: Self::Word,
    );
    /// An atomic load of the `lane` that `base` addresses: neither merged nor dropped.
    fn raw_atomic_load(&mut self, staged: Staged, lane: Lane, flags: Self::Flags, base: Self::Word) -> Self::Word;
    /// The stack pointer.
    fn stack_pointer(&mut self, staged: Staged) -> Self::Word;
    /// The `width` word `offset` bytes from `base`.
    fn load_word(
        &mut self, staged: Staged,
        width: Width,
        flags: Self::Flags,
        base: Self::Word,
        offset: i32,
    ) -> Self::Word {
        self.raw_load(staged, width.into(), flags, base, offset)
    }
    /// Stores `value`, a word of its own lane, `offset` bytes from `base`.
    fn store_word(&mut self, staged: Staged, flags: Self::Flags, value: Self::Word, base: Self::Word, offset: i32) {
        let lane = self.raw_lane(staged, value);
        self.raw_store(staged, lane, flags, (value, false), base, offset);
    }
    /// A call of the code at `target` on word `arguments`: its word.
    fn call_words(
        &mut self, staged: Staged,
        target: CallTarget<Self::Word>,
        arguments: &[Self::Word],
    ) -> Self::Word;
    /// A call of the code at `target` whose `signature` is its parameter lanes and its result lane.
    fn call_lanes(
        &mut self, staged: Staged,
        target: CallTarget<Self::Word>,
        signature: (&[Lane], Lane),
        arguments: &[Self::Word],
    ) -> Self::Word;
    /// The entry of the slow path `leaf` as a call target.
    fn slow_path_target(&mut self, staged: Staged, leaf: impl SlowPath) -> CallTarget<Self::Word> {
        CallTarget(self.raw_const(staged, Lane::I64, leaf.address() as i64))
    }
    /// The call target `source` declares, the word `offset` bytes from `base`. With `slow_path_target`
    /// and `symbol_target`, the only ways to a target: the machine makes the read, so no other word is one.
    fn entry_target(
        &mut self, staged: Staged,
        _source: impl EntrySource,
        flags: Self::Flags,
        base: Self::Word,
        offset: i32,
    ) -> CallTarget<Self::Word> {
        CallTarget(self.load_word(staged, Width::I64, flags, base, offset))
    }
    /// The call target `source` declares at the linked `symbol` (a helper a loader resolves).
    fn symbol_target(
        &mut self, staged: Staged,
        _source: impl EntrySource,
        symbol: Self::Symbol,
    ) -> CallTarget<Self::Word> {
        CallTarget(self.symbol_address(staged, symbol))
    }
    /// `then` where `cond` holds, else `otherwise`: a target either way.
    fn select_target(
        &mut self, staged: Staged,
        cond: Self::Word,
        then: CallTarget<Self::Word>,
        otherwise: CallTarget<Self::Word>,
    ) -> CallTarget<Self::Word> {
        CallTarget(self.raw_select(staged, cond, then.0, otherwise.0))
    }
    /// A call of the slow path `leaf` on word `arguments`: its word. A leaf is one its crate's
    /// inventory declares (`slow_paths!`), never a bare address.
    fn call_leaf(&mut self, staged: Staged, leaf: impl SlowPath, arguments: &[Self::Word]) -> Self::Word {
        let target = self.slow_path_target(staged, leaf);
        self.call_words(staged, target, arguments)
    }
    /// A call of the slow path `leaf` under `signature` (parameter lanes and result lane).
    fn call_leaf_lanes(
        &mut self, staged: Staged,
        leaf: impl SlowPath,
        signature: (&[Lane], Lane),
        arguments: &[Self::Word],
    ) -> Self::Word {
        let target = self.slow_path_target(staged, leaf);
        self.call_lanes(staged, target, signature, arguments)
    }
    /// A function the machine calls directly, linked where the code is placed.
    type Function: Copy;
    /// A call of `target` on `arguments`: all of its results.
    fn call_function(
        &mut self, staged: Staged,
        target: Self::Function,
        arguments: &[Self::Word],
    ) -> Vec<Self::Word>;
    /// What a call's signature is: its parameter and result machine types.
    type Signature: Copy;
    /// A linked symbol whose address a caller reads.
    type Symbol: Copy;
    /// The address of `symbol`.
    fn symbol_address(&mut self, staged: Staged, symbol: Self::Symbol) -> Self::Word;
    /// A stack slot a caller spills words into.
    type Slot: Copy;
    /// The address `offset` bytes into `slot`.
    fn slot_address(&mut self, staged: Staged, slot: Self::Slot, offset: i32) -> Self::Word;
    /// The address of `slot` as a pointer of the `pointer` lane.
    fn slot_pointer(&mut self, staged: Staged, pointer: Lane, slot: Self::Slot) -> Self::Word;
    /// The address of `symbol` as a pointer of the `pointer` lane.
    fn symbol_pointer(&mut self, staged: Staged, pointer: Lane, symbol: Self::Symbol) -> Self::Word;
    /// The low `lane` bits of `value` into `slot`, `offset` bytes in.
    fn slot_store(&mut self, staged: Staged, slot: Self::Slot, lane: Lane, value: Self::Word, offset: i32);
    /// A call of the code at `target` under `signature`: all of its results.
    fn call_signature(
        &mut self, staged: Staged,
        signature: Self::Signature,
        target: CallTarget<Self::Word>,
        arguments: &[Self::Word],
    ) -> Vec<Self::Word>;
}

/// A machine with blocks: the transfers between them, each carrying words as the target's
// The stencil build runs the operator layer only; access, flow and vectors are the backends'.
#[cfg(not(stencil_build))]
/// parameters.
pub trait MachineFlow: MachineScalar {
    type Block: Copy;
    /// A block with no parameters, not yet entered.
    fn new_block(&mut self, staged: Staged) -> Self::Block;
    /// Continues building at `block`, whose every predecessor has been built.
    fn enter(&mut self, staged: Staged, block: Self::Block);
    /// Continues building at `block`, which may still gain predecessors until `seal_all`.
    fn enter_open(&mut self, staged: Staged, block: Self::Block);
    /// Declares that every block built has all its predecessors.
    fn seal_all(&mut self, staged: Staged);
    /// Continues at `block` with `arguments` as its parameters.
    fn goto(&mut self, staged: Staged, block: Self::Block, arguments: &[Self::Word]);
    /// What a jump table is: the targets a selector indexes, the last being the default.
    type Table: Copy;
    /// Continues at the target of `table` that `selector` indexes.
    fn dispatch(&mut self, staged: Staged, selector: Self::Word, table: Self::Table);
    /// Leaves the function with `values`.
    fn leave(&mut self, staged: Staged, values: &[Self::Word]);
    /// Ends the block: no run reaches it (after a call that never returns).
    fn unreachable(&mut self, staged: Staged);
    /// A parameter of `lane` added to `block`: the word it holds once `block` is entered.
    fn block_parameter(&mut self, staged: Staged, block: Self::Block, lane: Lane) -> Self::Word;
    /// The jump table of `cases`, which a selector indexes, past which it takes `default` with its arguments.
    fn jump_table(
        &mut self, staged: Staged,
        cases: &[Self::Block],
        default: (Self::Block, &[Self::Word]),
    ) -> Self::Table;
    /// Continues at `then` where `flag` is nonzero, else at `otherwise`, each with its arguments.
    fn branch_if(
        &mut self, staged: Staged,
        flag: Self::Word,
        then: (Self::Block, &[Self::Word]),
        otherwise: (Self::Block, &[Self::Word]),
    );
}

/// Mutable locals of an emitting machine: a value a block redefines, read where control joins.
#[cfg(not(stencil_build))]
pub trait MachineVariables: Machine {
    type Variable: Copy;
    fn declare_variable(&mut self, staged: Staged, lane: Lane) -> Self::Variable;
    fn define_variable(&mut self, staged: Staged, variable: Self::Variable, value: Self::Word);
    fn read_variable(&mut self, staged: Staged, variable: Self::Variable) -> Self::Word;
    /// The opposite comparison where `flag` is an integer comparison this machine emitted; `None` otherwise.
    fn compare_complement(&mut self, _staged: Staged, _flag: Self::Word) -> Option<Self::Word> {
        None
    }
}

/// A machine that continues in the code it calls, so the call is the end of the function: a tail
/// call of `target`, or of the code at an address under a `signature`, on `arguments`. Wasm
/// tail calls lower through it in every build that emits code, AOT support included.
#[cfg(not(stencil_build))]
pub trait MachineTail: MachineAccess + MachineFlow {
    fn tail_call(&mut self, staged: Staged, target: Self::Function, arguments: &[Self::Word]);
    fn tail_call_indirect(
        &mut self, staged: Staged,
        signature: Self::Signature,
        target: CallTarget<Self::Word>,
        arguments: &[Self::Word],
    );
}

/// A machine with vector registers: lane-wise operations by a (lane shape, operator) row, views
/// of a vector's bits in a lane shape, constants, shuffles, and moves through stack words. A
// The stencil build runs the operator layer only; access, flow and vectors are the backends'.
#[cfg(not(stencil_build))]
/// vector is a `Word` of the machine, loaded and stored as the `Lane::V128`.
pub trait MachineVector: MachineAccess {
    /// The row's operation on `left` (and `right`, a vector or a scalar shift count).
    fn operation_in_lane(
        &mut self, staged: Staged,
        native: Native,
        left: Self::Word,
        right: Option<Self::Word>,
    ) -> Self::Word;
    /// `value`, a vector, with the lane shape `shape`: the same bits.
    fn vector_view(&mut self, staged: Staged, shape: Lanes, value: Self::Word) -> Self::Word;
    /// The vector whose bits are `bits`.
    fn vector_immediate(&mut self, staged: Staged, bits: u128) -> Self::Word;
    /// The vector of the byte `lanes` selected from the concatenation of `left` and `right`.
    fn vector_shuffle_lanes(
        &mut self, staged: Staged,
        lanes: [u8; V128_BYTES],
        left: Self::Word,
        right: Self::Word,
    ) -> Self::Word;
    /// An operand into the two words of `slot` at word position `at`: a vector whole, a scalar
    /// in the low word.
    fn spill_operand(&mut self, staged: Staged, slot: Self::Slot, at: usize, value: Self::Word);
    /// The value of type `ty` the word position `at` of `slot` holds.
    fn reload_result(&mut self, staged: Staged, slot: Self::Slot, at: usize, ty: WasmType) -> Self::Word;
}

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
