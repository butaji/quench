use super::*;

#[path = "loop_scans/scans.rs"]
mod scans;

/// A string element read whose unit its next instruction compares with a one-unit constant
/// (`Lowering::unit_compare`): the register the read would define, the unit it read, and the
/// constant unit and sense of the comparison.
#[derive(Clone, Copy)]
pub(super) struct PendingUnit {
    pub(super) pc: usize,
    pub(super) register: Register,
    pub(super) unit: ir::Value,
    pub(super) constant: u16,
    pub(super) negated: bool,
}

/// The PCs that begin basic blocks: the entry, every jump target and every instruction
/// after a jump.
pub(crate) fn leaders(instructions: &[WideInstruction]) -> BitSet {
    let mut leaders = BitSet::with_capacity(instructions.len());
    if !instructions.is_empty() {
        leaders.insert(0);
    }
    for (pc, instruction) in instructions.iter().enumerate() {
        let layout = instruction.op().control_flow_layout();
        if layout == ControlFlowLayout::BranchTable || layout.jumps() {
            // Every successor of a branch (a branch table's `Jump` rows included) starts a block,
            // and so does the instruction after a jump.
            let jump = layout.jumps().then_some(pc + 1);
            for target in successors(pc, *instruction)
                .into_iter()
                .chain(jump)
                .filter(|t| *t < instructions.len())
            {
                leaders.insert(target);
            }
        }
    }
    leaders
}

/// The register whose value `register` copies at the comparison at `pc`: following the moves and
/// nops back to `header` within one block, so copies share the comparison's SSA value.
// HAND-WRITTEN [Operation Move; Operation Nop; dispatches per opcode or row]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
pub(super) fn move_root(
    instructions: &[WideInstruction],
    leaders: &BitSet,
    (header, pc): (usize, usize),
    mut register: Register,
) -> Register {
    for at in (header..pc).rev() {
        if at + 1 < pc && leaders.contains(at + 1) {
            break;
        }
        let instruction = instructions[at];
        match () {
            _ if matches!(
                super::super::decoded(instruction),
                Some(quench_runtime::staged::Operation::Move { .. })
            ) && instruction.result_flags() == 0 =>
            {
                if instruction.register_a() == register {
                    register = instruction.register_b();
                }
            }
            _ if matches!(
                super::super::decoded(instruction),
                Some(quench_runtime::staged::Operation::Nop)
            ) => {}
            _ => break,
        }
    }
    register
}

/// Whether `instruction` can change no heap value natively: anything else it would do (a
/// non-Number operand, a missed cache) leaves the body first.
// HAND-WRITTEN [Meaning NumericBinary; Operation ElementRead; Operation Number; Operation RequireObjectCoercible; dispatches per opcode or row]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
pub(super) fn reads_only(
    constants: &[quench_runtime::bytecode::Constant],
    instruction: WideInstruction,
) -> bool {
    reads_slot(constants, instruction).unwrap_or_else(|| match () {
        // ToNumeric of a Number is the Number; any other operand leaves (`Lowering::instruction`). A
        // dense element is read natively, any other leaving (`emit_dense_element_read`); a null or
        // undefined operand leaves before any effect (`staged::require_object_coercible`).
        _ if matches!(
            crate::compiled::decoded(instruction),
            Some(quench_runtime::staged::Operation::Number(
                quench_runtime::staged::NumberOperation::ToNumeric { .. }
            ))
        ) || matches!(
            crate::compiled::performed(instruction),
            Some(quench_runtime::staged::Operation::ElementRead { .. })
        ) || matches!(
            crate::compiled::decoded(instruction),
            Some(quench_runtime::staged::Operation::RequireObjectCoercible { .. })
        ) =>
        {
            !instruction.returns_from_frame()
        }
        // A Number operator of a Number; any other operand leaves before any effect (`Lowering::unary`).
        // A dense switch's case slot and its branch table read one frame register; an operand that
        // is no int leaves before any effect (`Lowering::int_case_index`, `Lowering::branch_table`).
        _ if matches!(
            crate::compiled::decoded(instruction),
            Some(quench_runtime::staged::Operation::Number(
                quench_runtime::staged::NumberOperation::IntCase { .. }
            ))
        ) =>
        {
            instruction.result_flags() == 0
        }
        _ if instruction.op().control_flow_layout()
            == quench_runtime::bytecode::ControlFlowLayout::BranchTable =>
        {
            instruction.result_flags() == 0
        }
        _ if instruction.op().immediate_role()
            == quench_runtime::bytecode::ImmediateRole::UnaryOperator
            && crate::compiled::number_unary(instruction, instruction.unary_operator())
                .is_some() =>
        {
            instruction.result_flags() == 0 && !instruction.writes_current_this()
        }
        _ => {
            quench_runtime::staged::meaning::means(
                instruction,
                quench_runtime::staged::meaning::Meaning::NumericBinary,
            ) && !instruction.returns_from_frame()
        }
    })
}

/// Whether the constant `instruction` loads is an immediate.
fn loaded_immediate(
    constants: &[quench_runtime::bytecode::Constant],
    instruction: WideInstruction,
) -> bool {
    constants
        .get(instruction.constant_index())
        .and_then(super::super::facts::immediate)
        .is_some()
}

/// Whether `instruction` reads only a frame slot, a constant, a capture or a field, where it is
/// one; `None` for the other instructions.
// HAND-WRITTEN [Meaning IncDec; Meaning LoadConst; Operation GetField; Operation LoadCapture; dispatches per opcode or row]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
pub(super) fn reads_slot(
    constants: &[quench_runtime::bytecode::Constant],
    instruction: WideInstruction,
) -> Option<bool> {
    Some(match () {
        _ if instruction.op().traits().has(Traits::FRAME_ONLY) => true,
        _ if quench_runtime::staged::meaning::means(
            instruction,
            quench_runtime::staged::meaning::Meaning::LoadConst,
        ) =>
        {
            loaded_immediate(constants, instruction)
        }
        _ if quench_runtime::staged::meaning::means(
            instruction,
            quench_runtime::staged::meaning::Meaning::IncDec,
        ) =>
        {
            instruction.numeric_local_target().is_none()
        }
        _ if matches!(
            crate::compiled::performed(instruction),
            Some(quench_runtime::staged::Operation::LoadCapture { .. })
        ) =>
        {
            instruction.result_flags() == 0 && instruction.capture_depth() == 0
        }
        _ if matches!(
            crate::compiled::performed(instruction),
            Some(quench_runtime::staged::Operation::GetField { .. })
        ) =>
        {
            !instruction.writes_current_this() && !instruction.returns_from_frame()
        }
        _ => return None,
    })
}

/// Whether `instruction` is a store natively: of its atom, into a slot the object already
/// has, so it changes no shape, layout or other property; anything else leaves first.
// HAND-WRITTEN [Operation SetField]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
pub(super) fn stores_own(instruction: WideInstruction) -> bool {
    matches!(
        crate::compiled::decoded(instruction),
        Some(quench_runtime::staged::Operation::SetField { .. })
    ) && !instruction.returns_from_frame()
}

/// Whether `instruction` is an element store natively: into a record array, whose elements
/// no named field read, capture or object shape observes (`Lowering::element_write`); anything
/// else leaves first.
// HAND-WRITTEN [Operation ElementWrite]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
pub(super) fn stores_element(instruction: WideInstruction) -> bool {
    matches!(
        crate::compiled::performed(instruction),
        Some(quench_runtime::staged::Operation::ElementWrite { .. })
    ) && !instruction.returns_from_frame()
}

/// Whether an array view (`LocalProofs::arrays`) survives `instruction`: it reads no heap
/// value but an element, or replaces one in place (`Lowering::element_write` retires the views
/// itself on its general path), so no array's storage changes.
// HAND-WRITTEN [Operation ElementWrite; Operation GetField; Operation LoadCapture; dispatches per opcode or row]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
pub(super) fn retains_array_views(
    constants: &[quench_runtime::bytecode::Constant],
    instruction: WideInstruction,
) -> bool {
    match () {
        _ if matches!(
            crate::compiled::performed(instruction),
            Some(
                quench_runtime::staged::Operation::GetField { .. }
                    | quench_runtime::staged::Operation::LoadCapture { .. }
            )
        ) =>
        {
            false
        }
        _ if matches!(
            crate::compiled::performed(instruction),
            Some(quench_runtime::staged::Operation::ElementWrite { .. })
        ) =>
        {
            true
        }
        _ => reads_only(constants, instruction),
    }
}

/// Whether a loop may hold `instruction` natively: a read, an own-field or element store, or a
/// call lowered as an intrinsic the loop holds (`native_calls::holds_in_loop`).
pub(super) fn stays_native(
    constants: &[Constant],
    instruction: WideInstruction,
    intrinsic: bool,
) -> bool {
    intrinsic
        || reads_only(constants, instruction)
        || stores_own(instruction)
        || stores_element(instruction)
}

/// Loops with one external entry and no interior entry, whose native operations
/// only read or replace existing own fields and array elements. Misses leave before guest effects.
/// A sole native entry at the header can supply the same entry proofs.
pub(super) fn local_loops(
    unit: &super::super::lane_unit::Unit,
    constants: &[quench_runtime::bytecode::Constant],
    start: usize,
    intrinsics: &native_calls::Intrinsics,
    global_reads: &quench_runtime::vm::global_facts::GlobalReads,
) -> Vec<(usize, usize)> {
    let mut loops = Vec::new();
    for (back, header) in quench_runtime::bytecode::back_edges_of(unit.instructions.iter().copied())
    {
        let entry_header = start == header;
        if (loop_entries(unit, header) != 1 && !entry_header)
            || loop_has_side_edge(unit, (header, back))
            || (header + 1..=back).contains(&start)
            || !loop_stays_native(unit, constants, (header, back), intrinsics, global_reads)
        {
            continue;
        }
        loops.push((header, back));
    }
    loops
}

/// The edges that enter the loop at `header`: the fall-through into it and the jumps before it that name it.
pub(super) fn loop_entries(unit: &super::super::lane_unit::Unit, header: usize) -> usize {
    let instructions = &unit.instructions;
    usize::from(
        header > 0
            && quench_runtime::bytecode::falls_into_next(header - 1, instructions[header - 1]),
    ) + instructions[..header]
        .iter()
        .filter(|candidate| quench_runtime::bytecode::jump_edge(**candidate) == Some(header))
        .count()
}

/// Whether an instruction outside the loop `(header, back)` jumps into its body, or a later one to its header.
pub(super) fn loop_has_side_edge(
    unit: &super::super::lane_unit::Unit,
    (header, back): (usize, usize),
) -> bool {
    unit.instructions.iter().enumerate().any(|(pc, candidate)| {
        !(header..=back).contains(&pc)
            && quench_runtime::bytecode::jump_edge(*candidate)
                .is_some_and(|to| (header + 1..=back).contains(&to) || (to == header && pc > back))
    })
}

/// Whether every instruction of the loop `(header, back)` stays native (`stays_native`).
pub(super) fn loop_stays_native(
    unit: &super::super::lane_unit::Unit,
    constants: &[quench_runtime::bytecode::Constant],
    (header, back): (usize, usize),
    intrinsics: &native_calls::Intrinsics,
    global_reads: &quench_runtime::vm::global_facts::GlobalReads,
) -> bool {
    unit.instructions[header..=back]
        .iter()
        .enumerate()
        .all(|(offset, candidate)| {
            let pc = header + offset;
            stays_native(
                constants,
                *candidate,
                native_calls::holds_in_loop(intrinsics, pc)
                    || native_calls::scalar_name_read(global_reads, pc),
            )
        })
}

/// The invariant reads of the inlined captures in a loop's `body`, which start at `header`. An inlined capture
/// belongs to the actual closure admitted at its marker, not merely to a function body or an observed environment.
/// Its invariant callee read must run first on the entry edge.
fn capture_reads(
    scan: &LoopScan<'_>,
    header: usize,
    body: &[WideInstruction],
    reads: &[InvariantRead],
) -> Vec<InvariantRead> {
    body.iter()
        .enumerate()
        .filter_map(|(offset, instruction)| {
            scan.capture_at(header + offset, instruction, body, reads)
        })
        .collect()
}

pub(super) fn invariant_reads(
    program: &ResidualProgram,
    unit: &super::super::lane_unit::Unit,
    loops: &[(usize, usize)],
    intrinsics: &native_calls::Intrinsics,
    quiet_store: &dyn Fn(usize) -> bool,
    global_reads: &quench_runtime::vm::global_facts::GlobalReads,
) -> BTreeMap<usize, Vec<InvariantRead>> {
    let mut hoists = BTreeMap::new();
    let boundaries = leaders(&unit.instructions);
    for &(header, back) in loops {
        let body = &unit.instructions[header..=back];
        let scan = LoopScan::of(
            (program, unit, global_reads),
            header,
            body,
            (intrinsics, quiet_store),
            &boundaries,
        );
        let mut reads: Vec<InvariantRead> = body
            .iter()
            .enumerate()
            .filter_map(|(offset, candidate)| scan.read_at(header + offset, candidate))
            .collect();
        let captures = capture_reads(&scan, header, body, &reads);
        reads.extend(captures);
        if !reads.is_empty() {
            hoists.insert(header, reads);
        }
    }
    hoists
}

/// What `invariant_reads` knows of one loop while it scans the loop's body: the registers and atoms the body writes
/// and stores, and whether it may resize an array.
pub(super) struct LoopScan<'a> {
    pub(super) program: &'a ResidualProgram,
    pub(super) unit: &'a super::super::lane_unit::Unit,
    pub(super) global_reads: &'a quench_runtime::vm::global_facts::GlobalReads,
    pub(super) header: usize,
    pub(super) boundaries: &'a BitSet,
    pub(super) written: BTreeSet<Register>,
    pub(super) stored: BTreeSet<Atom>,
    pub(super) resizes: bool,
}

impl<'a> LoopScan<'a> {
    /// The invariant read the loop's instruction `candidate` at `pc` makes: a caller's capture read, or a field read
    /// of a receiver the loop neither writes nor stores through.
    // HAND-WRITTEN [Operation GetField; Operation LoadCapture]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(super) fn read_at(&self, pc: usize, candidate: &WideInstruction) -> Option<InvariantRead> {
        let unit = self.unit;
        if matches!(
            crate::compiled::performed(candidate),
            Some(quench_runtime::staged::Operation::LoadCapture { .. })
        ) && matches!(unit.origins[pc], super::super::lane_unit::Origin::Caller(_))
        {
            return Some(InvariantRead {
                pc,
                owner: None,
                rooted: self.stored.is_empty(),
                callee: None,
            });
        }
        if !matches!(
            crate::compiled::performed(candidate),
            Some(quench_runtime::staged::Operation::GetField { .. })
        ) {
            return None;
        }
        // A native method's read folds to the function its holder holds (`fold_native_member`): its receiver,
        // a string primitive for `charCodeAt`, is no object whose field the entry would hoist.
        if matches!(
            self.global_reads.get(&pc),
            Some(quench_runtime::vm::global_facts::GlobalRead::NativeMember { .. })
        ) {
            return None;
        }
        match candidate.field_lookup() {
            Some(FieldLookup::Atom { atom, base, .. })
                if !self.stored.contains(&atom)
                    && !(self.resizes && names_length(self.program, atom)) =>
            {
                let owner = invariant_field_owner(
                    unit,
                    self.header,
                    pc,
                    base.register_index()?,
                    &self.written,
                    self.boundaries,
                )?;
                Some(InvariantRead {
                    pc,
                    owner: Some(owner),
                    rooted: false,
                    callee: None,
                })
            }
            _ => None,
        }
    }

    /// The inlined capture read of `instruction` at `pc`, where the callee it belongs to is read invariantly among `reads`
    /// or held at entry.
    // HAND-WRITTEN [Operation LoadCapture]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(super) fn capture_at(
        &self,
        pc: usize,
        instruction: &WideInstruction,
        body: &[WideInstruction],
        reads: &[InvariantRead],
    ) -> Option<InvariantRead> {
        let unit = self.unit;
        let super::super::lane_unit::Origin::Inlined { frame, .. } = unit.origins[pc] else {
            return None;
        };
        if !matches!(
            crate::compiled::performed(instruction),
            Some(quench_runtime::staged::Operation::LoadCapture { .. })
        ) {
            return None;
        }
        let read = invariant_callee_read(
            unit,
            reads.iter().map(|read| read.pc),
            frame,
            self.boundaries,
        )
        .is_some();
        // A function-bound callee the loop neither writes nor reads again is held at entry.
        let callee = (!read)
            .then(|| entry_callee(unit, frame, &self.written, body))
            .flatten();
        (read || callee.is_some()).then_some(InvariantRead {
            pc,
            owner: None,
            rooted: false,
            callee,
        })
    }
}

/// The register that holds, before `instruction`, what `register` holds after it, where `instruction` leaves it alone
/// or only copies into it (a `Move`); `None` where it writes it any other way.
// HAND-WRITTEN [Operation Move; dispatches per opcode or row]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
pub(super) fn before_copy(instruction: WideInstruction, register: Register) -> Option<Register> {
    if !writes(instruction).contains(&register) {
        return Some(register);
    }
    if !matches!(
        super::super::decoded(instruction),
        Some(quench_runtime::staged::Operation::Move { .. })
    ) || instruction.result_register() != register
    {
        return None;
    }
    Some(instruction.register_b())
}

/// Resolve only block-local receiver copies to a caller home unchanged by the
/// whole loop. A branch or implicit frame initialization ends this proof.
pub(super) fn invariant_field_owner(
    unit: &super::super::lane_unit::Unit,
    header: usize,
    pc: usize,
    mut owner: Register,
    written: &BTreeSet<Register>,
    boundaries: &BitSet,
) -> Option<Register> {
    for at in (header..pc).rev() {
        if owner < unit.caller_registers && !written.contains(&owner) {
            return Some(owner);
        }
        let instruction = unit.instructions[at];
        if boundaries.contains(at + 1)
            || unit.markers.contains(&at)
            || instruction.op().control_flow_layout() != ControlFlowLayout::Fallthrough
        {
            return None;
        }
        owner = before_copy(instruction, owner)?;
    }
    (owner < unit.caller_registers && !written.contains(&owner)).then_some(owner)
}

/// The caller register a function-bound inlined frame's closure sits in, where the loop writes
/// it nowhere and stores no capture: the closure it holds at loop entry is every iteration's
/// callee, so its captures are read once on the entry edge (`Lowering::admitted_callee_read`).
/// `None` for an identity-bound or alternative frame, or a callee the loop may change.
// HAND-WRITTEN [Operation StoreCapture]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
pub(super) fn entry_callee(
    unit: &super::super::lane_unit::Unit,
    frame: usize,
    written: &BTreeSet<Register>,
    body: &[WideInstruction],
) -> Option<Register> {
    let call = unit.frames[frame];
    let marker = unit.markers[frame];
    let register = call.callee_register;
    (call.target.callee == CalleeBinding::Function
        && call.alternative.is_none()
        && !unit
            .frames
            .iter()
            .any(|other| other.alternative == Some(marker))
        && register < unit.caller_registers
        && !written.contains(&register)
        && !body.iter().any(|instruction| {
            matches!(
                crate::compiled::performed(instruction),
                Some(quench_runtime::staged::Operation::StoreCapture { .. })
            )
        }))
    .then_some(register)
}

/// A monomorphic frame whose callee comes from an entry read through only
/// block-local copies. Other markers implicitly initialize scratch homes.
pub(super) fn invariant_callee_read(
    unit: &super::super::lane_unit::Unit,
    reads: impl IntoIterator<Item = usize>,
    frame: usize,
    boundaries: &BitSet,
) -> Option<usize> {
    let call = unit.frames[frame];
    let marker = unit.markers[frame];
    if call.alternative.is_some()
        || unit
            .frames
            .iter()
            .any(|other| other.alternative == Some(marker))
    {
        return None;
    }
    reads
        .into_iter()
        .find(|&pc| callee_read_reaches(unit, boundaries, pc, (marker, call.callee_register)))
}

/// Whether the read at `pc` is the value the register `source` holds at the call's `marker`, through block-local copies.
pub(super) fn callee_read_reaches(
    unit: &super::super::lane_unit::Unit,
    boundaries: &BitSet,
    pc: usize,
    (marker, mut source): (usize, Register),
) -> bool {
    if pc >= marker || (pc + 1..=marker).any(|at| boundaries.contains(at)) {
        return false;
    }
    for at in (pc + 1..marker).rev() {
        let instruction = unit.instructions[at];
        if unit.markers.contains(&at)
            || instruction.op().control_flow_layout() != ControlFlowLayout::Fallthrough
        {
            return false;
        }
        let Some(before) = before_copy(instruction, source) else {
            return false;
        };
        source = before;
    }
    unit.instructions[pc].result_register() == source
}

#[cfg(test)]
pub(super) fn record_field_forward(cache_site: u16) {
    FIELD_VALUE_FORWARDS.with(|count| count.set(count.get() + 1));
    FIELD_FORWARD_SITE.with(|site| {
        if let Some((expected, count)) = site.get()
            && expected == cache_site
        {
            site.set(Some((expected, count + 1)));
        }
    });
}

/// One authoritative alias plan; lowering derives entry probes and typed SSA
/// homes from it. Different stable roots are not proofs of disjoint objects.
pub(super) struct LoopField {
    pub(super) header: usize,
    pub(super) owner: Register,
    pub(super) atom: Atom,
    pub(super) reads: smallvec::SmallVec<[usize; INLINE_FIELD_BINDINGS]>,
    pub(super) stores: smallvec::SmallVec<[usize; INLINE_FIELD_BINDINGS]>,
    /// Conditional on this field's packed/no-extras entry admission.
    pub(super) store_ranges: smallvec::SmallVec<[Option<IntRange>; INLINE_FIELD_BINDINGS]>,
}

/// The successors of `instruction` at `pc`: a branch table's entries, else its fall-through and jump target.
pub(super) fn successors(
    pc: usize,
    instruction: WideInstruction,
) -> smallvec::SmallVec<[usize; 2]> {
    let mut targets = smallvec::SmallVec::new();
    quench_runtime::bytecode::for_each_instruction_successor(pc, instruction, |target| {
        targets.push(target)
    });
    targets
}

/// Forward must-alias analysis through inline argument copies and branch joins.
/// Only a single backedge is admitted, so every incoming state is complete when
/// visited. Unknown writes decline promotion; no runtime alias cache is needed.
pub(super) fn loop_fields(
    program: &ResidualProgram,
    unit: &super::super::lane_unit::Unit,
    loops: &[(usize, usize)],
) -> Vec<LoopField> {
    let mut fields: Vec<LoopField> = Vec::new();
    for &(header, back) in loops {
        if !loop_admits_aliases(unit, loops, (header, back)) {
            continue;
        }
        let first_field = fields.len();
        let stores = walk_loop_aliases(program, unit, (header, back), &mut fields);
        for field in &mut fields[first_field..] {
            if stores
                .iter()
                .any(|(owner, atom, _)| *atom == field.atom && *owner != Some(field.owner))
            {
                continue;
            }
            field.stores.extend(
                stores
                    .iter()
                    .filter_map(|(_, atom, pc)| (*atom == field.atom).then_some(*pc)),
            );
        }
        fields.retain(|field| !field.stores.is_empty());
        for field in fields.iter_mut().filter(|field| field.header == header) {
            field.store_ranges = packed_ranges::analyze(program, unit, field, back);
        }
    }
    fields
}

/// Whether the loop `(header, back)` has the shape `loop_fields` follows: no overlapping loop, no backedge but its own,
/// and no alternative frame inside.
pub(super) fn loop_admits_aliases(
    unit: &super::super::lane_unit::Unit,
    loops: &[(usize, usize)],
    (header, back): (usize, usize),
) -> bool {
    !(loops
        .iter()
        .any(|&(other, end)| (other, end) != (header, back) && other <= back && header <= end)
        || (header..=back).any(|pc| {
            successors(pc, unit.instructions[pc])
                .into_iter()
                .any(|target| target <= pc && (pc, target) != (back, header))
        })
        || unit
            .markers
            .iter()
            .zip(&unit.frames)
            .any(|(marker, frame)| (header..=back).contains(marker) && frame.alternative.is_some()))
}

/// The registers' aliases through the loop `(header, back)`, in program order: the field reads it adds to `fields` and
/// the own-field stores it returns, each with its receiver's root, atom and PC.
pub(super) fn walk_loop_aliases(
    program: &ResidualProgram,
    unit: &super::super::lane_unit::Unit,
    (header, back): (usize, usize),
    fields: &mut Vec<LoopField>,
) -> Vec<(Option<Register>, Atom, usize)> {
    let mut written: BitSet = BitSet::with_capacity(usize::from(unit.registers));
    for instruction in &unit.instructions[header..=back] {
        for register in writes(*instruction) {
            written.insert(usize::from(register));
        }
    }
    let roots: Vec<Option<Register>> = (0..unit.registers)
        .map(|register| {
            (register < unit.caller_registers && !written.contains(usize::from(register)))
                .then_some(register)
        })
        .collect();
    let mut incoming = vec![None; back - header + 1];
    incoming[0] = Some(roots);
    let first_field = fields.len();
    let mut stores = Vec::new();
    for pc in header..=back {
        let Some(mut aliases) = incoming[pc - header].take() else {
            continue;
        };
        enter_frame_aliases(program, unit, pc, &mut aliases);
        let instruction = unit.instructions[pc];
        note_field_read(unit, fields, first_field, (header, pc), &aliases);
        if stores_own(instruction) {
            stores.push(own_field_store(unit, pc, &aliases));
        }
        copy_aliases(instruction, &mut aliases);
        join_successor_aliases(&mut incoming, (header, back), (pc, instruction), aliases);
    }
    stores
}

/// The aliases an inlined call's marker at `pc` makes: its frame's registers are none, then the passed registers copy
/// their sources'.
pub(super) fn enter_frame_aliases(
    program: &ResidualProgram,
    unit: &super::super::lane_unit::Unit,
    pc: usize,
    aliases: &mut [Option<Register>],
) {
    if let Some(frame) = unit
        .markers
        .iter()
        .position(|marker| *marker == pc)
        .map(|index| unit.frames[index])
    {
        for register in frame.base..frame.base + frame.registers {
            aliases[usize::from(register)] = None;
        }
        for (destination, source) in
            frame.passed_registers(program.function(frame.target.function as usize))
        {
            aliases[usize::from(destination)] = aliases[usize::from(source)];
        }
    }
}

/// Notes the named read at `pc` of a receiver the loop at `header` keeps an alias of: a read of a field already found, or a new field.
// HAND-WRITTEN [Operation GetField]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
pub(super) fn note_field_read(
    unit: &super::super::lane_unit::Unit,
    fields: &mut Vec<LoopField>,
    first_field: usize,
    (header, pc): (usize, usize),
    aliases: &[Option<Register>],
) {
    let instruction = unit.instructions[pc];
    if matches!(
        crate::compiled::decoded(instruction),
        Some(quench_runtime::staged::Operation::GetField { .. })
    ) && instruction.result_flags() == 0
        && let Some(FieldLookup::Atom { atom, base, .. }) = instruction.field_lookup()
        && let Some(owner) = base
            .register_index()
            .and_then(|register| aliases[usize::from(register)])
    {
        if let Some(field) = fields[first_field..]
            .iter_mut()
            .find(|field| field.owner == owner && field.atom == atom)
        {
            field.reads.push(pc);
        } else {
            fields.push(LoopField {
                header,
                owner,
                atom,
                reads: smallvec::smallvec![pc],
                stores: smallvec::SmallVec::new(),
                store_ranges: smallvec::SmallVec::new(),
            });
        }
    }
}

/// The own-field store at `pc`: the root of its receiver, its atom and its PC.
pub(super) fn own_field_store(
    unit: &super::super::lane_unit::Unit,
    pc: usize,
    aliases: &[Option<Register>],
) -> (Option<Register>, Atom, usize) {
    let instruction = unit.instructions[pc];
    let receiver = match instruction.field_store_register() {
        Some(register) => Some(register),
        None => match unit.origins[pc] {
            super::super::lane_unit::Origin::Inlined { frame, .. } => {
                Some(unit.frames[frame].receiver)
            }
            _ => None,
        },
    };
    (
        receiver.and_then(|register| aliases[usize::from(register)]),
        instruction.atom_index(),
        pc,
    )
}

/// The aliases after `instruction`: its writes are none, but a `Move` copies its source's.
// HAND-WRITTEN [Operation Move; dispatches per opcode or row]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
pub(super) fn copy_aliases(instruction: WideInstruction, aliases: &mut [Option<Register>]) {
    let copied = (matches!(
        super::super::decoded(instruction),
        Some(quench_runtime::staged::Operation::Move { .. })
    ))
    .then(|| aliases[usize::from(instruction.register_b())])
    .flatten();
    for register in writes(instruction) {
        aliases[usize::from(register)] = None;
    }
    if matches!(
        super::super::decoded(instruction),
        Some(quench_runtime::staged::Operation::Move { .. })
    ) {
        aliases[usize::from(instruction.result_register())] = copied;
    }
}

/// Passes `aliases` to the successors of `instruction` at `pc` within the loop, meeting those they already have.
pub(super) fn join_successor_aliases(
    incoming: &mut [Option<Vec<Option<Register>>>],
    (header, back): (usize, usize),
    (pc, instruction): (usize, WideInstruction),
    mut aliases: Vec<Option<Register>>,
) {
    let mut targets = successors(pc, instruction)
        .into_iter()
        .filter(|target| *target > pc && *target <= back)
        .peekable();
    while let Some(target) = targets.next() {
        // Linear control transfers ownership of its flat state; only a
        // branch needs a second copy for the second successor.
        let incoming_roots = if targets.peek().is_some() {
            aliases.clone()
        } else {
            std::mem::take(&mut aliases)
        };
        let slot = &mut incoming[target - header];
        if let Some(known) = slot {
            for (known, root) in known.iter_mut().zip(incoming_roots) {
                if *known != root {
                    *known = None;
                }
            }
        } else {
            *slot = Some(incoming_roots);
        }
    }
}

/// What a region specializer is asked to produce: how much of the unit must run, how its
/// runs end, and which element views it may assume. The division and the facts it folds are
/// `VmFacts`, so AOT (`Frozen`) and JIT (`Online`) are two plans over one lowering.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RegionPlan {
    pub(crate) coverage: Coverage,
    pub(crate) completion: Completion,
    pub(crate) views: ElementViews,
    /// Whether loops may version their bounds on entry (`int_ranges::prove_loops`): an OSR site
    /// whose entries kept missing compiles again without (`LoopTier::missed_entry`).
    pub(crate) entry_bounds: bool,
}

/// The loads of field-cache `site`, if it has any.
pub(crate) fn site_loads(fields: &FieldSites, site: u16) -> Option<&Vec<NativeFieldLoad>> {
    fields.get(usize::from(site))?.as_ref()
}
