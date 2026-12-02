//! Part of the OSR loop analysis (split out of `osr_loop.rs`).

use super::*;
#[path = "webs_flow/record.rs"]
mod record;
use record::*;

/// The observations a compilation starts from: the holderless own-data field reads
/// the native OSR reader may load directly, by region field index.
pub(crate) struct Observation<'a> {
    pub(crate) native_field_loads: &'a [Vec<NativeFieldLoad>],
    /// The own entries of each store site whose receiver the region redefines
    /// (`LoopRegion::dynamic_field_stores`), by cache site: the shapes its in-place arms take.
    pub(crate) store_loads: &'a [(u16, Vec<NativeFieldLoad>)],
    /// The registers holding arrays whose sampled elements were all int32s, or all Numbers, at
    /// entry, with that type: reads through them have it, leaving where one does not.
    pub(crate) number_arrays: &'a [(Register, quench_runtime::typed_ir::Type)],
    /// The element reads that left again after their observation widened to Numbers: typed no more.
    pub(crate) abandoned: &'a [usize],
    /// The registers holding int32s at entry, whose loop may keep them as int32s where every
    /// definition in it yields one (`RegionSpecializer::int_entries`).
    pub(crate) int_entries: &'a [(Register, quench_runtime::typed_ir::IntRange)],
    /// The depth-zero capture slots holding typed arrays when compiled: a loop's array read
    /// through such a capture is viewed as a typed array (`LoopArray::views`).
    pub(crate) typed_captures: &'a [u16],
    /// The type each register held where the compile began, by register (`Type::INT32` for an int32,
    /// `Type::NUMBER` for another Number, `Type::ANY` otherwise); a register past the slice is `Type::ANY`.
    pub(crate) entry_types: &'a [Type],
    /// The registers holding strings where the compile began: a loop's element read through one
    /// takes the string row, with no hoisted view (`RegionSpecializer::string_entries`).
    pub(crate) string_entries: &'a [Register],
    /// What each instruction of the region, from its header, met where its int32 handler
    /// declined (`Vm::region_operand_kinds`): the feedback the representations start from,
    /// which the sample of the live registers above completes.
    pub(crate) operand_kinds: &'a [crate::dispatch_fast::operand_feedback::OperandKinds],
    /// The typed array kind each instruction of the region, from its header, observed where its
    /// interpreter record is a typed element row (`dispatch_fast::is_typed_element_row`): an element
    /// row no loop entry proves then proves the view for that kind alone (`base_region::function::typed_rows`).
    pub(crate) typed_rows: &'a [Option<quench_runtime::tier_surface::TypedArrayKind>],
    /// The depth-zero capture slots holding int32s when compiled: a read of such a capture
    /// takes the checked integer view where its uses are integer arithmetic.
    pub(crate) int_captures: &'a [u16],
    /// The typed arrays the region's arrays hold at entry, by register (`Vm::typed_array_kind`):
    /// an array read or written through one is viewed at that kind, one arm per access instead of
    /// `typed_elements::by_word`'s walk over every kind (`LoopArray::views`).
    pub(crate) typed_kinds: &'a [(Register, quench_runtime::tier_surface::TypedArrayKind)],
    /// Whether loops may version their bounds on entry (`RegionPlan::entry_bounds`).
    pub(crate) entry_bounds: bool,
    /// Per inlined frame of the region (`Inlining::frames`), the dense capture slots of its
    /// callee's environment (`Vm::callee_capture_slots`): where the frame's own capture reads
    /// load, its identity guard fixing the environment.
    pub(crate) frame_captures: &'a [(usize, usize)],
    /// The construct plan each construction record holds now, by function and PC
    /// (`VmFacts::construct_plans`).
    pub(crate) construct_plans:
        Option<&'a dyn Fn(u32, u32) -> Option<super::super::ScalarConstructPlan>>,
}

/// A definition of a tracked register: its value at entry, by its index in
/// `LoopRegion::entry_registers`, or the instruction at a PC offset from the header.
pub(crate) type Definition = usize;

/// The region's values as webs: the definitions that reach a common read (an operand, or a
/// register written back where native code leaves) form one web, which native code holds in
/// one SSA variable with one representation. A register reused for unrelated values (an
/// index, then an element) gets a web for each, so one does not widen the other. Definitions
/// are bits of one state (`quench_runtime::webs`): the entry values first, then one per instruction.
pub(crate) struct Webs {
    /// The definitions reaching each instruction, by PC offset (`Reaching::reached`: those
    /// reachable from the header before an exact-PC VM exit).
    pub(crate) flow: quench_runtime::webs::Reaching,
    /// Per register, the definitions that write it, as a state's bits.
    pub(crate) written: std::collections::BTreeMap<Register, Vec<u64>>,
    /// Union-find over definitions.
    pub(crate) sets: quench_runtime::webs::DefSets,
    /// Per leave PC and live register, a definition of the web written back there.
    pub(crate) leaves: std::collections::BTreeMap<(u32, Register), Definition>,
    /// Whether the value a register holds at entry is read (its web reaches a read).
    pub(crate) entry_read: Vec<bool>,
}

impl Webs {
    pub(crate) fn find(&self, definition: Definition) -> Definition {
        self.sets.find(definition)
    }

    pub(crate) fn union(&mut self, left: Definition, right: Definition) {
        self.sets.union(left, right);
    }

    /// The definitions there are.
    pub(crate) fn definitions(&self) -> usize {
        self.sets.len()
    }

    /// Whether control from the header reaches the instruction at `offset`.
    pub(crate) fn reachable(&self, offset: usize) -> bool {
        self.flow.reached[offset]
    }

    /// The definitions of `register` reaching the instruction at `offset`, ascending.
    pub(crate) fn reaching(&self, offset: usize, register: Register) -> Vec<Definition> {
        let Some(written) = self.written.get(&register) else {
            return Vec::new();
        };
        let row = self.flow.row(offset);
        quench_runtime::webs::members(written)
            .filter(|definition| quench_runtime::webs::has(row, *definition))
            .collect()
    }

    /// The web `register` holds before the instruction at `pc`; a PC no path from the header
    /// reaches reads the entry value.
    pub(crate) fn read(&self, region: &LoopRegion, pc: u32, register: Register) -> Definition {
        let entry = || {
            region
                .entry_registers()
                .position(|number| number == register)
                .unwrap_or(0)
        };
        let definition = self
            .reaching((pc - region.header) as usize, register)
            .first()
            .copied()
            .unwrap_or_else(entry);
        self.find(definition)
    }

    /// The register a web's definitions write: every definition reaching a common read
    /// writes the register read.
    pub(crate) fn register(&self, region: &LoopRegion, web: Definition) -> Register {
        match region.entry_register(web) {
            Some(register) => register,
            None => number_definition(region.instructions[web - region.entry_count()])
                .expect("a web's definitions write Number registers"),
        }
    }

    /// The web of the instruction at `pc`'s result.
    pub(crate) fn defined(&self, region: &LoopRegion, pc: u32) -> Definition {
        self.find(region.entry_count() + (pc - region.header) as usize)
    }
}

/// The Number registers an instruction reads.
pub(crate) fn number_reads(instruction: WideInstruction) -> Vec<Register> {
    if exits_before_effects(instruction)
        || reads_type(instruction)
        || !instruction.op().reads_values()
    {
        return Vec::new();
    }
    instruction.value_registers().collect()
}

/// SSA operands and their semantic requirements. Entry-pinned heap views have
/// their own guard plan; other receivers read a guest register here.
pub(crate) fn value_reads(region: &LoopRegion, offset: usize) -> Vec<(Register, Type)> {
    let instruction = region.instructions[offset];
    let pc = region.header + offset as u32;
    let expected = expected_number_type(region, instruction, pc);
    let mut reads: Vec<_> = number_reads(instruction)
        .into_iter()
        .map(|register| (register, expected))
        .collect();
    if reads_type(instruction) {
        reads.push((instruction.register_b(), Type::ANY));
    }
    if let Some(register) = object_reads(instruction) {
        if object_read_is_dynamic(region, instruction, offset, register) {
            reads.push((register, Type::ANY));
        }
    }
    if admitted_store(instruction) {
        let store = region
            .field_stores
            .get(&(offset as u32))
            .map(|index| &region.field_store_sites[*index]);
        let expected = store.map_or(Type::ANY, |store| region.field_store_type(store));
        reads.push((instruction.register_a(), expected));
    }
    reads
}

/// The type a Number read of `instruction` expects: Number, or Any where the instruction reads any value (a move, a truthiness
/// test, an identity branch, or a strict test against a Number constant).
pub(crate) fn expected_number_type(
    region: &LoopRegion,
    instruction: WideInstruction,
    pc: u32,
) -> Type {
    let strict_number_test = quench_runtime::staged::compare_jump(instruction.op())
        && quench_runtime::vm::operations::equality_operator(instruction.binary_operator_field())
            .is_some_and(|(strict, _)| strict)
        && [instruction.operand_b(), instruction.operand_c()]
            .iter()
            .any(|operand| operand.kind() == Some(OperandKind::Constant));
    if is_move_row(instruction)
        || is_truthiness_row(instruction)
        || region.identity_branches.contains_key(&pc)
        || strict_number_test
    {
        Type::ANY
    } else {
        Type::NUMBER
    }
}

/// Whether the object `register` the instruction at `offset` reads is read dynamically (through the receiver's current slot,
/// or as an array the region does not hold as one).
pub(crate) fn object_read_is_dynamic(
    region: &LoopRegion,
    instruction: WideInstruction,
    offset: usize,
    register: Register,
) -> bool {
    match instruction.op() {
        opcode if quench_runtime::staged::reads_named_field(opcode) => {
            region.dynamic_field_reads.contains_key(&(offset as u32))
        }
        opcode if quench_runtime::staged::reads_element(opcode) => {
            region.dynamic_arrays.contains(&register)
                || !region.arrays.iter().any(|array| array.register == register)
        }
        _ if instruction.field_store_register().is_some() => {
            region.dynamic_field_stores.contains_key(&(offset as u32))
        }
        _ => region.dynamic_arrays.contains(&register),
    }
}

// HAND-WRITTEN [Operation Move]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
/// Whether `instruction` is a register move, by its staged row (`Operation::Move`).
// HAND-WRITTEN [Operation Move]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
pub(crate) fn is_move_row(instruction: WideInstruction) -> bool {
    matches!(
        Operation::<(), ()>::decode(instruction, DecodeContext::EMPTY),
        Some(Operation::Move { .. })
    )
}

// HAND-WRITTEN [Operation JumpIf]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
/// Whether `instruction` jumps on its register's truthiness, by its staged row (`Operation::JumpIf`).
// HAND-WRITTEN [Operation JumpIf]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
pub(crate) fn is_truthiness_row(instruction: WideInstruction) -> bool {
    matches!(
        Operation::<(), ()>::decode(instruction, DecodeContext::EMPTY),
        Some(Operation::JumpIf { .. })
    )
}

// HAND-WRITTEN [Operation LoadCapture]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
/// Whether `instruction` reads a capture, by its staged row (`Operation::LoadCapture`, which the
/// row decodes only where the instruction has no result flags).
// HAND-WRITTEN [Operation LoadCapture]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
pub(crate) fn is_load_capture_row(instruction: WideInstruction) -> bool {
    matches!(
        Operation::<(), ()>::decode(instruction, DecodeContext::EMPTY),
        Some(Operation::LoadCapture { .. })
    )
}

/// The value register an instruction defines, numeric or tagged.
pub(crate) fn number_definition(instruction: WideInstruction) -> Option<Register> {
    instruction
        .op()
        .defines_loop_result()
        .then(|| instruction.result_register())
}

/// The instructions this tier lowers to native code (`admit`): those of the lane specializer's
/// (`lane_region::Lowering::instruction`) that a loop's entry facts support.
/// Every other one leaves at its exact PC before its effects and the interpreter runs its own
/// definition, so the tier covers every opcode; analysis and emission keep that boundary.
pub(crate) fn lowered_natively(instruction: WideInstruction) -> bool {
    let op = instruction.op();
    admitted_store(instruction)
        || stores_binding(instruction)
        || if comparison_jump(instruction) {
            // A conditional jump only on a relation or a bitwise and, so one on `in` or
            // `instanceof` is an exit.
            quench_runtime::vm::operations::NumberRelation::from_operator(
                instruction.binary_operator_field(),
            )
            .is_some()
                || bitwise_condition(instruction).is_some()
        } else {
            op.lowers_in_loop()
        }
}

/// The registers an allocation of `instructions` defines, which also hold the Numbers a
/// register reuse writes to them.
pub(crate) fn boxed(instructions: &[WideInstruction]) -> std::collections::BTreeSet<Register> {
    instructions
        .iter()
        .filter(|instruction| instruction.op().allocates())
        .map(|instruction| instruction.result_register())
        .collect()
}

/// A `typeof` of its operand: the type-name index or a fused test (`bytecode::typeof_test`).
pub(crate) fn reads_type(instruction: WideInstruction) -> bool {
    quench_runtime::staged::computes_unary(instruction.op())
        && (instruction.unary_operator() == quench_runtime::bytecode::UNARY_TYPEOF_INDEX
            || quench_runtime::bytecode::typeof_test(instruction.unary_operator()).is_some())
}

pub(crate) fn exits_before_effects(instruction: WideInstruction) -> bool {
    !lowered_natively(instruction)
}

/// The register a native run defines at an instruction: an exit's definition is the VM's.
pub(crate) fn native_definition(at: WideInstruction) -> Option<Register> {
    at.defined_register().filter(|_| lowered_natively(at))
}

/// The most successors an instruction has: a conditional jump's taken and fall-through PCs.
pub(crate) const MAX_SUCCESSORS: usize = 2;

/// The region PCs control continues at from the instruction at `pc`, and the PCs outside it
/// where the lane resumes; as lowered.
pub(crate) fn successors(region: &LoopRegion, pc: u32) -> Vec<u32> {
    let instruction = region.instructions[(pc - region.header) as usize];
    if exits_before_effects(instruction) {
        return Vec::new();
    }
    let mut successors = Vec::with_capacity(MAX_SUCCESSORS);
    quench_runtime::bytecode::for_each_instruction_successor(
        pc as usize,
        instruction,
        |successor| {
            successors.push(successor as u32);
        },
    );
    successors
}

pub(crate) fn webs(region: &LoopRegion) -> Webs {
    use std::collections::BTreeMap;
    let count = region.instructions.len();
    let entries = region.entry_count();
    let bits = entries + count;
    let words = bits.div_ceil(quench_runtime::bitset::WORD_BITS);
    let (written, seed) = written_definitions(region, entries, words);
    let flow = solve_flow(region, entries, bits, &written, &seed);
    let mut webs = Webs {
        flow,
        written,
        sets: quench_runtime::webs::DefSets::new(bits),
        leaves: BTreeMap::new(),
        entry_read: vec![false; entries],
    };
    let mut reads: Vec<Definition> = Vec::new();
    for offset in 0..count {
        if !webs.reachable(offset) {
            continue;
        }
        let pc = region.header + offset as u32;
        for (register, _) in value_reads(region, offset) {
            let definitions = webs.reaching(offset, register);
            unify(&mut webs, definitions, &mut reads);
        }
        // Native code may leave at any instruction of the region, before its effects, and
        // resumes the lane where a jump leaves the region; each writes back what is live.
        record_leave(
            region,
            &mut webs,
            (offset, entries),
            (pc, false),
            &mut reads,
        );
        record_successor_leaves(region, &mut webs, offset, entries, pc, &mut reads);
    }
    set_entry_reads(&mut webs, entries, &reads);
    webs
}

/// Whether `pc` lies in the region's span, from its header to its backedge.
pub(crate) fn inside(region: &LoopRegion, pc: u32) -> bool {
    (region.header..=region.backedge).contains(&pc)
}

/// The definitions that write each register, as the bits of a state (`Webs::written`), and the seed of the flow: the
/// definitions the entry registers hold at the header.
pub(crate) fn written_definitions(
    region: &LoopRegion,
    entries: usize,
    words: usize,
) -> (std::collections::BTreeMap<Register, Vec<u64>>, Vec<u64>) {
    let mut written: std::collections::BTreeMap<Register, Vec<u64>> =
        std::collections::BTreeMap::new();
    let mut seed = vec![0; words];
    for (index, register) in region.entry_registers().enumerate() {
        quench_runtime::webs::set(
            written.entry(register).or_insert_with(|| vec![0; words]),
            index,
        );
        quench_runtime::webs::set(&mut seed, index);
    }
    for (offset, instruction) in region.instructions.iter().enumerate() {
        if let Some(register) = number_definition(*instruction) {
            quench_runtime::webs::set(
                written.entry(register).or_insert_with(|| vec![0; words]),
                entries + offset,
            );
        }
    }
    (written, seed)
}

/// The definitions reaching each instruction of the region (`quench_runtime::webs::solve`).
pub(crate) fn solve_flow(
    region: &LoopRegion,
    entries: usize,
    bits: usize,
    written: &std::collections::BTreeMap<Register, Vec<u64>>,
    seed: &[u64],
) -> quench_runtime::webs::Reaching {
    // An instruction's definition replaces every other of its register.
    let transfer = |offset: usize, out: &mut [u64]| {
        if let Some(register) = number_definition(region.instructions[offset]) {
            for (word, kill) in out.iter_mut().zip(&written[&register]) {
                *word &= !kill;
            }
            quench_runtime::webs::set(out, entries + offset);
        }
    };
    let next = |offset: usize, deliver: &mut dyn FnMut(quench_runtime::webs::Next)| {
        for pc in successors(region, region.header + offset as u32) {
            deliver(if inside(region, pc) {
                quench_runtime::webs::Next::Row((pc - region.header) as usize)
            } else {
                quench_runtime::webs::Next::Leave(pc)
            });
        }
    };
    quench_runtime::webs::solve(
        region.instructions.len(),
        bits,
        seed,
        &transfer,
        &next,
        false,
    )
}

/// Unifies the definitions a read reaches into one web, recording the read in `reads`; `None` where they join no web.
pub(crate) fn unify(
    webs: &mut Webs,
    definitions: Vec<Definition>,
    reads: &mut Vec<Definition>,
) -> Option<Definition> {
    let first = webs.sets.join_all(definitions)?;
    reads.push(first);
    Some(first)
}

/// Records the web written back at a leave: at the PC `at` (`pc_after`: its successor after the instruction at `offset`, else
/// the instruction's own PC), each entry register live there gets the web of its definitions reaching the instruction.
pub(crate) fn record_leave(
    region: &LoopRegion,
    webs: &mut Webs,
    (offset, entries): (usize, usize),
    (at, after): (u32, bool),
    reads: &mut Vec<Definition>,
) {
    let instruction = region.instructions[offset];
    for register in region
        .entry_registers()
        .filter(|register| region.is_live(at, *register))
    {
        let mut definitions: std::collections::BTreeSet<Definition> =
            if after && number_definition(instruction) == Some(register) {
                std::collections::BTreeSet::from([entries + offset])
            } else {
                webs.reaching(offset, register).into_iter().collect()
            };
        if let Some(previous) = webs.leaves.get(&(at, register)) {
            definitions.insert(*previous);
        }
        if let Some(first) = unify(webs, definitions.into_iter().collect(), reads) {
            webs.leaves.insert((at, register), first);
        }
    }
}
