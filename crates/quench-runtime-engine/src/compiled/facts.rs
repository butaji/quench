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
pub(crate) use immediates::{constant_number, constant_type, immediate};
pub(crate) use run::{Point, Seeds, Text, analyze_text};

#[cfg(test)]
#[path = "facts/decode_ratchet.rs"]
pub(crate) mod decode_ratchet;
