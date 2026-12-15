use super::wasm_memory::Access;
use super::wasm_simd::{Lanes, Native};
use crate::WasmType;
use crate::wasm::V128_BYTES;

/// A machine that addresses memory and calls code: loads and stores of a lane, or of an `Access`'s
/// bytes, at an address with the flags the caller proved (`Flags`), and calls of code that takes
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
