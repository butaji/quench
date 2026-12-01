//! Typed facts: the first slice of the typed IR (TOD-1241, Linear TOD-1232).
//!
//! An abstract interpretation of one function's bytecode over a type lattice, run to a
//! fixpoint across its control-flow graph before any code is lowered. It names, for every
//! block leader, the type each register holds on every path into it. A lowering reads the
//! facts to choose each register's representation at block entry, so a fact proved on one
//! side of a jump is not proved again on the other.
//!
//! Entry guards discharge input requirements. Lowering conforms each edge to its target's
//! semantic type and machine view: an edge proves what its state lacks with one guard, and
//! one that cannot leaves at the target, so a fact the analysis gets wrong costs an exit,
//! never the body. Constants, definitions and joins use the one `quench_runtime::typed_ir` lattice.

#[allow(unused_imports)]
use crate::ext_traits::*;
use lengths::Relations;
use quench_runtime::bytecode::{
    Constant, ControlFlowLayout, Operand, OperandKind, Register, WideInstruction,
};
use quench_runtime::staged::{NumberOperation, Operation};
use quench_runtime::typed_ir::Type;
use std::num::NonZeroUsize;

/// Scratch storage spills for larger functions without limiting region size.
const INLINE_ANALYSIS_ITEMS: usize = 16;

/// A guarded block input contract the fixed point keeps: the register holds the type on
/// entry to the leader, which every native edge into it proves (`Lowering::conform`) and
/// every in-loop definition preserves (`loop_int32`).
pub(crate) type Contract = (usize, Register, Type);

/// The registers one instruction writes, inline: an instruction has three register fields (A, B, C).
pub(crate) type Writes = smallvec::SmallVec<[Register; 3]>;

/// The registers' types on entry to each block leader; `None` at a PC that leads no block or
/// that no path from the entry reaches.
#[derive(Default)]
pub(crate) struct Facts {
    offsets: Vec<Option<NonZeroUsize>>,
    types: Vec<Type>,
    registers: usize,
    reached: quench_runtime::dataflow::BitSet,
    /// Join of the entry's backedge inputs, without the unknown external input.
    backedge: smallvec::SmallVec<[Type; INLINE_ANALYSIS_ITEMS]>,
    contracts: Vec<Contract>,
    /// The element reads observed to hold Numbers (sorted PCs): each defines a Number the
    /// lowering proves at the read.
    observed: Vec<ObservedRead>,
    /// The length relations at each row, parallel to its types (empty where the run tracks none).
    length_of: Vec<Option<Register>>,
    below: Vec<Option<Register>>,
    under: Vec<Option<Register>>,
    atmost: Vec<Option<Register>>,
    twice: Vec<Option<Register>>,
    /// The replays `before` runs from each block leader, keyed by leader PC.
    replays: std::cell::RefCell<std::collections::BTreeMap<usize, Replay>>,
}

/// The transfer `Facts::before` replays from one block leader, kept so each instruction runs once.
struct Replay {
    /// The states before each PC from the leader through `next`, `registers` types apiece.
    rows: Vec<Type>,
    /// The PC the replay has reached: the state before it is the last row.
    next: usize,
    /// The instruction that leaves the function's native code, which ends the replay.
    leaves: Option<usize>,
}

impl Facts {
    pub(crate) fn reached(&self, pc: usize) -> bool {
        self.reached.contains(pc)
    }
    pub(crate) fn backedge(&self) -> &[Type] {
        &self.backedge
    }
    pub(crate) fn contracts(&self) -> &[Contract] {
        &self.contracts
    }

    /// A run over `blocks` PCs of `registers` registers.
    fn new(blocks: usize, registers: usize, seeds: run::Seeds<'_>) -> Self {
        Self {
            offsets: vec![None; blocks],
            registers,
            reached: quench_runtime::dataflow::BitSet::with_capacity(blocks),
            contracts: seeds.contracts.to_vec(),
            observed: seeds.observed.0.to_vec(),
            ..Self::default()
        }
    }

    /// Room for `rows` rows of types, and of length relations where the run tracks them.
    fn reserve_rows(&mut self, rows: usize, relations: bool) {
        // Capped: a unit whose rows outgrow it grows its buffers as before.
        const MAX_RESERVED_WORDS: usize = 1 << 16;
        let words = rows.saturating_mul(self.registers).min(MAX_RESERVED_WORDS);
        self.types.reserve(words);
        if relations {
            self.length_of.reserve(words);
            self.below.reserve(words);
            self.under.reserve(words);
            self.atmost.reserve(words);
            self.twice.reserve(words);
        }
    }

    /// The state on entry to the block led by `pc`.
    fn point_at(&self, pc: usize) -> run::Point {
        let start = self.offsets[pc].expect("a pending leader has facts").get() - 1;
        let relations = |rows: &[Option<Register>]| {
            rows.get(start..start + self.registers)
                .map_or_else(Vec::new, <[_]>::to_vec)
        };
        run::Point {
            types: smallvec::SmallVec::from_slice(&self.types[start..start + self.registers]),
            relations: Relations::of_rows(
                relations(&self.length_of),
                relations(&self.below),
                relations(&self.under),
                relations(&self.atmost),
                relations(&self.twice),
            ),
        }
    }

    /// The types on entry to the block led by `pc`. Rows share one flat buffer;
    /// the PC table stores element offsets, including reachable zero-register rows.
    pub(crate) fn at(&self, pc: usize) -> Option<&[Type]> {
        let start = self.offsets.get(pc)?.as_ref()?.get() - 1;
        Some(&self.types[start..start + self.registers])
    }

    /// What the entry observed of the instruction at `pc`.
    fn observed_at(&self, pc: usize) -> Option<Type> {
        Observed(&self.observed).at(pc)
    }

    /// Select a guarded block input contract. Every native edge must conform
    /// before the lowering consumes this row; this is not a source inference.
    pub(crate) fn require(&mut self, pc: usize, register: Register, required: Type) {
        let start = self.offsets[pc].expect("reachable contract block").get() - 1;
        let known = &mut self.types[start + usize::from(register)];
        if !known.is_subtype(required) {
            *known = required;
        }
        // A replay from this leader started from the row just changed.
        self.replays.get_mut().remove(&pc);
    }

    /// Project a block's entry facts to an instruction using the same transfer
    /// semantics as the fixed point. This is a representation candidate; the
    /// lowering must still discharge entry and update requirements.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn before(
        &self,
        pc: usize,
        register: Register,
        instructions: &[WideInstruction],
        leaders: &quench_runtime::dataflow::BitSet,
        constants: &[Constant],
        written: &dyn Fn(WideInstruction) -> Writes,
        native_calls: bool,
    ) -> Type {
        let Some(start) = (0..=pc).rev().find(|pc| leaders.contains(*pc)) else {
            return Type::ANY;
        };
        let Some(entry) = self.at(start) else {
            return Type::ANY;
        };
        let registers = self.registers;
        let mut replays = self.replays.borrow_mut();
        let replay = replays.entry(start).or_insert_with(|| Replay {
            rows: entry.to_vec(),
            next: start,
            leaves: None,
        });
        if replay.leaves.is_some_and(|leaves| pc > leaves) {
            return Type::ANY;
        }
        if !self.extend_replay(replay, pc, instructions, (constants, written, native_calls)) {
            return Type::ANY;
        }
        let index = usize::from(register);
        if index >= registers {
            return Type::ANY;
        }
        replay.rows[(pc.min(replay.next) - start) * registers + index]
    }

    /// Extends `replay` to `pc` (or the end of the code), running each instruction once. `false`
    /// where an instruction leaves before `pc`, which then ends the replay at that instruction.
    fn extend_replay(
        &self,
        replay: &mut Replay,
        pc: usize,
        instructions: &[WideInstruction],
        (constants, written, native_calls): (&[Constant], &dyn Fn(WideInstruction) -> Writes, bool),
    ) -> bool {
        let registers = self.registers;
        while replay.next < pc.min(instructions.len()) {
            let at = replay.next;
            let mut types: smallvec::SmallVec<[Type; INLINE_ANALYSIS_ITEMS]> =
                smallvec::SmallVec::from_slice(&replay.rows[replay.rows.len() - registers..]);
            if matches!(
                transfer_observed(
                    &mut types,
                    instructions[at],
                    constants,
                    written,
                    native_calls,
                    self.observed_at(at)
                ),
                Flow::Leaves
            ) {
                replay.leaves = Some(at);
                return false;
            }
            replay.rows.extend_from_slice(&types);
            replay.next += 1;
        }
        true
    }

    /// Project each definition in `body`'s post-state through the same transfer as the fixed
    /// point. Each block replays from its own entry row, so only the blocks reaching `body` run.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn for_each_definition(
        &self,
        instructions: &[WideInstruction],
        leaders: &quench_runtime::dataflow::BitSet,
        constants: &[Constant],
        written: &dyn Fn(WideInstruction) -> Writes,
        native_calls: bool,
        body: std::ops::RangeInclusive<usize>,
        mut visit: impl FnMut(usize, Register, Type),
    ) {
        // The block covering `body.start()` may begin earlier: replay it from its leader.
        let first = (0..=*body.start())
            .rev()
            .find(|pc| leaders.contains(*pc))
            .unwrap_or(0);
        let end = instructions.len().min((*body.end()).saturating_add(1));
        let mut types = smallvec::SmallVec::<[Type; INLINE_ANALYSIS_ITEMS]>::new();
        for start in (first..end).filter(|pc| leaders.contains(*pc)) {
            let Some(entry) = self.at(start) else {
                continue;
            };
            types.clear();
            types.extend_from_slice(entry);
            self.replay_block(
                start,
                (instructions, leaders),
                (constants, written, native_calls),
                (&mut types, &mut visit),
            );
        }
    }

    /// Replays the block that begins at `start` from its entry types, which `types` holds, visiting
    /// each definition of its instructions in order until the block ends.
    fn replay_block(
        &self,
        start: usize,
        (instructions, leaders): (&[WideInstruction], &quench_runtime::dataflow::BitSet),
        (constants, written, native_calls): (&[Constant], &dyn Fn(WideInstruction) -> Writes, bool),
        (types, visit): (
            &mut smallvec::SmallVec<[Type; INLINE_ANALYSIS_ITEMS]>,
            &mut impl FnMut(usize, Register, Type),
        ),
    ) {
        for (pc, instruction) in instructions.iter().copied().enumerate().skip(start) {
            if pc != start && leaders.contains(pc) {
                break;
            }
            let flow = transfer_observed(
                types,
                instruction,
                constants,
                written,
                native_calls,
                self.observed_at(pc),
            );
            for register in written(instruction) {
                visit(
                    pc,
                    register,
                    types
                        .get(usize::from(register))
                        .copied()
                        .unwrap_or(Type::ANY),
                );
            }
            if !matches!(flow, Flow::Next) {
                break;
            }
        }
    }

    #[cfg(test)]
    fn merge(&mut self, pc: usize, incoming: &[Type]) -> bool {
        self.replays.get_mut().clear();
        let Some(slot) = self.offsets.get(pc) else {
            return false;
        };
        let Some(offset) = *slot else {
            self.store_row(pc, incoming, [&[], &[], &[], &[], &[]]);
            let start = self.types.len() - incoming.len();
            hold_contracts(&self.contracts, pc, &mut self.types[start..]);
            return true;
        };
        let start = offset.get() - 1;
        let mut changed = join_types(
            &mut self.types[start..start + self.registers],
            incoming,
            false,
        );
        changed |= hold_contracts(
            &self.contracts,
            pc,
            &mut self.types[start..start + self.registers],
        );
        changed
    }

    /// Stores the row of the block led by `pc`, which has none: its types and the relations the
    /// run keeps (empty where it tracks none).
    fn store_row(
        &mut self,
        pc: usize,
        types: &[Type],
        [length_of, below, under, atmost, twice]: [&[Option<Register>]; 5],
    ) {
        self.offsets[pc] = NonZeroUsize::new(self.types.len() + 1);
        self.types.extend_from_slice(types);
        self.length_of.extend_from_slice(length_of);
        self.below.extend_from_slice(below);
        self.under.extend_from_slice(under);
        self.atmost.extend_from_slice(atmost);
        self.twice.extend_from_slice(twice);
    }
}
#[path = "facts/lattice.rs"]
mod lattice;
pub(crate) use lattice::*;

#[path = "facts/flow.rs"]
mod flow;
use flow::*;

#[path = "facts/observed.rs"]
mod observed;
pub(crate) use self::observed::*;

#[path = "facts/loops.rs"]
mod loops;
pub(crate) use loops::{inductive, loop_int32};

#[path = "facts/binary.rs"]
pub(crate) mod binary;
#[path = "facts/immediates.rs"]
pub(crate) mod immediates;
#[path = "facts/lengths.rs"]
pub(crate) mod lengths;
#[path = "facts/ranges.rs"]
pub(crate) mod ranges;
#[path = "facts/run.rs"]
pub(crate) mod run;
#[cfg(test)]
#[path = "facts/tests.rs"]
pub(crate) mod tests;
#[path = "facts/widen.rs"]
pub(crate) mod widen;
#[path = "facts/written.rs"]
pub(crate) mod written;
pub(crate) use binary::{heap_operator, heap_primitive_binary};
pub(crate) use immediates::{constant_number, constant_type, immediate, is_int32};
pub(crate) use lengths::IndexProof;
pub(crate) use run::{Model, Point, Raise, Seeds, Text, TypedAccess, analyze, analyze_text};

#[cfg(test)]
#[path = "facts/decode_ratchet.rs"]
pub(crate) mod decode_ratchet;
