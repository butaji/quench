//! The region's linking layout: what the linker reads of a region (`Layout`), and the spill
//! list a leave writes back (`spill_list`).

use super::*;
use crate::compiled::Refusal;
use quench_runtime::bitset::BitSet;

/// What the linker needs of the region: its span, the registers live at a row, and the entry
/// loads.
pub struct Layout<'a> {
    /// The index of the function the code is of, in its program.
    pub id: u32,
    pub span: Span<'a>,
    pub homes: Homes,
    pub webs: Webs,
    pub ending: Ending,
    /// Per caller PC, what the call there recorded of each callee it reached, latest first: the code
    /// calls each by its entry.
    pub callees: &'a [Vec<DirectFacts>],
    /// Per row of a stitched program, where the interpreter resumes if the row leaves.
    pub origins: &'a [Origin],
    /// Per inlined frame, the (parameter register, argument register) copies a leave inside it runs
    /// first: a parameter the callee never writes lives in the caller's argument register.
    pub copies: &'a [Vec<(Register, Register)>],
    /// The first row of each caller PC of the span (`Stitched::entries`), by PC.
    pub entries: &'a [(u32, u32)],
    /// The address of the invalidation word the code reads before each row that holds a Stable fact a
    /// call may have changed (`Decoded::holds_stable`): a body that folds one and makes a call.
    pub invalidation: Option<usize>,
    /// The realm the entry proves active, where the code inlines callees.
    pub realm: Option<RealmProof>,
    /// Per row, whether a proof the body established reaches it (`Decoded::relies`): no resume stub enters there.
    /// Proofs the entry seed alone reaches get a stub, whose entry rows re-run the declared guards (`guards`).
    pub relies: &'a BitSet,
    /// Per row, whether its checked operand is a Number on every path into it, so its number guard is redundant
    /// (`numbers::proven_operands`).
    pub number_held: &'a BitSet,
    /// The rows no call may have run before since entry (`numbers::facts_fresh`): their Stable facts need no `Heap::Live` check.
    pub facts_fresh: &'a BitSet,
    /// Per caller PC, the mask of the call's arguments proven Numbers (bit `k`: argument `k`, `call_args::proven_arguments`);
    /// empty where none is proven.
    pub proven_args: &'a super::call_args::ProvenArgs<'a>,
    /// The Number guards a Mem slot's entry keeps, by row (`numbers::entry_reads`).
    pub entry_reads: &'a super::numbers::EntryReads,
    /// The entry tests of the declared parameters the function never writes (`declared::entry_guards`).
    pub guards: Vec<EntryGuard>,
    /// The declared Number parameters the function never writes, which the entry's Number guards prove
    /// (`declared::entry_numbers`).
    pub numbers: Vec<Register>,
    /// The facts the body's callers prove of its arguments: the key this variant was compiled for (`BodySpec::key`). The body's
    /// entry drops the tests the key guarantees (`entry::guard_object_rows`), at its own entry only.
    pub key: super::arg_facts::ArgFacts,
    /// The class-typed parameters the function never writes, with the prototype each entry checks (`declared::class_prototypes`).
    pub prototypes: Vec<super::function::ClassProto>,
    /// The loop-invariant receivers whose exact shape the entry checks, and the proofs seed (`Known::shapes`, `Heap::Shape`).
    pub shapes: Vec<super::function::ShapeProto>,
    /// The VM's reads of a cache site (`Known::reads`), which a method call's chain reads (`plan::chain_reads`).
    pub reads: Option<&'a dyn Fn(u16) -> Vec<crate::compiled::NativeFieldLoad>>,
    /// The holders the planned chains read through, which the body subscribes to with its own (`function::assemble`).
    pub holders: &'a std::cell::RefCell<Vec<u32>>,
    /// Whether a store is admitted on the run's stores word the entry checks (`Heap::Stores`, `proofs::prove`).
    pub stores: bool,
    /// The captured declarations the body calls by identity, each with the function its entry checks (`Callees::captured_identities`).
    pub identities: Vec<(u16, u64)>,
    /// Per caller PC, the builtin its callee is, where the b-jit runs it on a row (`Callees::builtins`).
    pub builtins: &'a [Option<super::call_plan::builtin::BuiltinCall>],
    /// The keyed direct callees and demands the plans plant (`keyed_calls::choose`), owned by the body's callees.
    pub keyed: &'a super::keyed_calls::KeyedCalls,
    /// The argument kinds each call site was observed to hold, by PC (`BodySpec::observed_args`).
    pub observed_args: &'a [(u32, quench_rows::call_facts::ArgFactBits)],
    /// The frame register each parameter enters in, by parameter index (`BodySpec::param_registers`).
    pub param_registers: &'a [quench_runtime::bytecode::Register],
}

impl Layout<'_> {
    /// The argument kinds the call at caller PC `pc` was observed to hold, none where it was never observed.
    pub fn observed(&self, pc: u32) -> quench_rows::call_facts::ArgFactBits {
        self.observed_args
            .iter()
            .find(|(site, _)| *site == pc)
            .map_or(quench_rows::call_facts::ArgFactBits::NONE, |(_, bits)| *bits)
    }

    /// What the call at caller PC `pc` recorded of each callee it reached, latest first.
    pub fn callees(&self, pc: u32) -> &[DirectFacts] {
        self.callees.get(pc as usize).map_or(&[], Vec::as_slice)
    }

    /// The builtin the call at caller PC `pc` runs on its row, if its callee is one.
    pub fn builtin(&self, pc: u32) -> Option<super::call_plan::builtin::BuiltinCall> {
        self.builtins.get(pc as usize).copied().flatten()
    }

    fn origin(&self, row: u32) -> Option<Origin> {
        self.origins.get(row as usize).copied()
    }

    /// The word a leave at `row` returns: the caller's PC, or the callee's inside its inlined frame.
    pub fn exit_word(&self, row: u32) -> u64 {
        match self.origin(row) {
            Some(Origin::Caller(pc)) => crate::compiled::LaneExit::At(pc as usize),
            Some(Origin::Inlined { frame, pc }) => crate::compiled::LaneExit::Inlined { frame, pc },
            None => crate::compiled::LaneExit::At(row as usize),
        }
        .word()
    }

    /// The caller's record the instruction of `row` is: where a helper row names it and a
    /// completion records it.
    pub fn record(&self, row: u32) -> u32 {
        match self.origin(row) {
            Some(Origin::Caller(pc)) => pc,
            _ => row,
        }
    }

    /// Whether `row` is inside an inlined callee.
    pub fn inlined(&self, row: u32) -> bool {
        matches!(self.origin(row), Some(Origin::Inlined { .. }))
    }

    /// The copies a leave at `row` runs before it leaves: its inlined frame's, else none.
    pub(super) fn copies(&self, row: u32) -> &[(Register, Register)] {
        match self.origin(row) {
            Some(Origin::Inlined { frame, .. }) => &self.copies[frame],
            _ => &[],
        }
    }

    /// The pinned ints and doubles live at `pc` (the ones a stub there writes back), each with the register it writes
    /// back to; one liveness query serves both.
    pub fn live_pinned(&self, pc: u32) -> (Vec<Pin>, Vec<Pin>) {
        let live = self.webs.live_at(&self.span, pc);
        (
            self.live_homes(&self.homes.pins, &live),
            self.live_homes(&self.homes.floats, &live),
        )
    }

    /// The pins of `homes` whose web is among `live`, each with the register it writes back to.
    fn live_homes(&self, homes: &[Pin], live: &[usize]) -> Vec<Pin> {
        homes
            .iter()
            .filter(|(_, web)| live.contains(&usize::from(*web)))
            .map(|(pin, web)| (*pin, self.homes.orig[usize::from(*web)]))
            .collect()
    }

    /// The registers a leave at `pc` writes back: the live pinned doubles, then the ints.
    pub fn spills(&self, pc: u32) -> Vec<(Place, Register)> {
        let (ints, floats) = self.live_pinned(pc);
        spill_list(&ints, &floats)
    }

    /// The routine a row's exit stub jumps to: it writes the registers `spills` names back and returns the PC the stub pushed.
    pub fn routine(&self, spills: &[(Place, Register)]) -> Result<Vec<u8>, Refusal> {
        leave_chain(spills, &[], self.ending.tails().1, self.ending.holes(0))
    }
}

/// The registers a leave writes back, given the live pinned ints and doubles (`Layout::live_pinned`): the doubles, then the ints.
pub fn spill_list(ints: &[Pin], floats: &[Pin]) -> Vec<(Place, Register)> {
    let doubles = floats
        .iter()
        .map(|&(pin, register)| (Place::PinF(pin as u8), register));
    doubles
        .chain(
            ints.iter()
                .map(|&(pin, register)| (Place::Pin(pin as u8), register)),
        )
        .collect()
}
