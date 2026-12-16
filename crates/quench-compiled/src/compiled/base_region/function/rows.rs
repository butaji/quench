//! The rows a function's instructions lower to: each instruction's row (`lowered`, `cover`), the expanded
//! compare-and-jump rows (`expanded`), the facts those rows decode by (`decode_facts`), and the caller's rows collected
//! from the planned calls and the rest (`parts`).

use super::super::callees::Feedback;
use super::*;

/// The method call `instruction` at `pc` as a `Method` chain, its callee read into the scratch register past the
/// function's own (`Sites::scratch`), where the call is a method call of a window of consecutive registers (`call_plan::method_shape`).
fn method_call(
    sites: &Sites,
    pc: u32,
    instruction: WideInstruction,
    returning: bool,
) -> Option<CallShape> {
    let scratch = sites.scratch;
    super::super::call_plan::method_shape(sites.known.program, instruction, pc, scratch, returning)
}

/// The row of `instruction` at `pc`, which carries no result flag (`cover` strips the return flag
/// of a returning one, `returning`): a `Return` of a register, a `throw` a handler of the function
/// catches natively (`throws::caught`), a call of a form no stitch plans (`Sites::plans`: the
/// construct and stepped forms, the call planner's chain), else what the loop regions' decode covers
/// (a leave where nothing does).
pub fn lowered(
    region: &LoopRegion,
    pc: u32,
    sites: &Sites,
    (instruction, returning): (WideInstruction, bool),
    (facts, helpers): (Facts, LaneHelpers),
) -> Decoded {
    if instruction.op().raises()
        && let Some(caught) = throws::caught(sites.function, (pc, Register::from_raw(sites.registers)), instruction)
    {
        return caught;
    }
    if let Some(form) = CallForm::of(instruction) {
        return called(sites, pc, (instruction, form), returning);
    }
    if let Some(source) = returned_source(sites, instruction) {
        return returned(source);
    }
    Decoded {
        own_step: own_step(instruction),
        ..local_or_decode(region, pc, sites, instruction, facts, helpers)
    }
}

/// Bodies and loop regions share the activation's local binding proof.
fn local_or_decode(
    region: &LoopRegion,
    pc: u32,
    sites: &Sites,
    instruction: WideInstruction,
    facts: Facts,
    helpers: LaneHelpers,
) -> Decoded {
    locals::fast_row(sites.function, sites.id, instruction, sites.ending)
        .unwrap_or_else(|| decode(region, (facts, sites.known), pc, instruction, helpers))
}

/// The row of a call of `form`: the method chain a window of consecutive registers makes
/// (`method_call`), else the call's own shape.
fn called(
    sites: &Sites,
    pc: u32,
    (instruction, form): (WideInstruction, CallForm),
    returning: bool,
) -> Decoded {
    let shape = method_call(sites, pc, instruction, returning).unwrap_or_else(|| CallShape {
        returning,
        ..CallShape::of(pc, instruction, form)
    });
    super::calls::called_row(sites, pc, shape)
}

/// The register a `Return` without result flags returns, where it is one of the function's own.
fn returned_source(sites: &Sites, instruction: WideInstruction) -> Option<Register> {
    let performed = quench_runtime::staged::meaning::performed(instruction);
    quench_runtime::staged::meaning_facts::returned_register(performed.as_ref())
        .filter(|&source| instruction.result_flags() == 0 && source < Register::from_raw(sites.registers))
}

/// Whether the row is a fast arm of its instruction: a fast step, a constant written as it is, the value a Stable
/// fact folded (`Decoded::folded`), or a global lexical binding's word read or written in place.
#[cfg(feature = "test-support")]
pub fn is_fast(row: &Decoded) -> bool {
    matches!(row.step, Some(Step::Fast(_) | Step::Guard(_)))
        || matches!(row.a, Some(Source::Value(_)))
        || row.folded.is_some()
        || row.lexical.is_some()
}

/// The typed helper that makes `instruction`'s step, where one does (`Decoded::own_step`).
fn own_step(instruction: WideInstruction) -> Option<crate::compiled::LaneHelper> {
    use crate::compiled::LaneHelper;
    use quench_runtime::staged;
    let plain = instruction.without_return();
    if plain.op().steps_on_owner() {
        return Some(LaneHelper::OwnerStep);
    }
    // A value step over registers and constants alone (`value_steps::activation_value_step` reads no local in a frame).
    if value_operands(plain) && instruction.result_flags() == 0 {
        return Some(LaneHelper::ValueStep);
    }
    if instruction.result_flags() != 0 {
        return None;
    }
    // A closure captures its owner's binding environment, a frame's or an activation's (`base_body::closure_step`).
    if plain.op().makes_closure() {
        return Some(LaneHelper::ClosureStep);
    }
    // An array literal's element define (`base_body::define_element_step`).
    if staged::meaning_facts::define_element_parts(
        staged::Operation::<(), ()>::decode_literal(instruction, || ()).as_ref(),
    )
    .is_some()
    {
        return Some(LaneHelper::DefineElementStep);
    }
    // An allocation the lane's allocator makes (`base_body::allocation_step`).
    if staged::Allocation::decode(instruction, &[]).is_some() {
        return Some(LaneHelper::AllocationStep);
    }
    // Any other host step the staged row leaves (`Operation::host_step`, not a decision a jump reads) is the VM's step
    // over the running frame (`base_body::call_out_step`).
    if call_out_step(instruction, plain) {
        return Some(LaneHelper::CallOutStep);
    }
    staged::row_facts::RowFacts::of(instruction).load_constant.then_some(LaneHelper::ConstantStep)
}

/// Whether the operands of `plain` are a value step's: a unary step always, else its operands are registers or constants.
fn value_operands(plain: WideInstruction) -> bool {
    let held = |operand: quench_runtime::bytecode::Operand| {
        matches!(
            operand.kind(),
            Some(
                quench_runtime::bytecode::OperandKind::Register
                    | quench_runtime::bytecode::OperandKind::Constant
            )
        )
    };
    match plain.op().value_step() {
        Some(quench_runtime::bytecode::ValueStep::Unary) => true,
        Some(_) => held(plain.operand_b()) && held(plain.operand_c()),
        None => false,
    }
}

/// Whether `instruction` is a call-out step: a staged row that leaves a host step and takes no jump.
fn call_out_step(instruction: WideInstruction, plain: WideInstruction) -> bool {
    !plain.op().control_flow_layout().jumps()
        && crate::compiled::decoded(instruction).is_some_and(|row| row.host_step().is_some())
}

/// Whether a row may be followed by the completion of the activation with its result: it falls
/// through to what follows it, and writes the register the completion reads.
pub fn completable(row: &Decoded) -> bool {
    row.dst.is_some()
        && row.target.is_none()
        && row.step.is_none_or(|step| {
            matches!(
                step,
                Step::Helper | Step::Allocate | Step::Fast(_) | Step::Call(_)
            )
        })
}

impl Sites<'_> {
    /// Whether the stitch plans `instruction` as a call: a body's chain makes every plain call
    /// `callees::chains` admits (a returning one with its completion); a region makes the plain calls
    /// it can run in place (`calls_in_place`), which complete no activation. The other forms are rows
    /// of their own (`lowered`).
    pub fn plans(&self, instruction: WideInstruction, helpers: LaneHelpers) -> bool {
        match self.ending {
            Ending::Body => chains(instruction),
            Ending::Region => calls_in_place(instruction, helpers),
        }
    }
}

/// The rows of an instruction made in the scratch register past the function's own (`scratch`): a store to `this` through
/// its receiver read there (`decode::this_store_rows`), and in a body the comparison and the jump on it of an `instanceof`
/// or `in` jump (`sites::compare_jump`); a region reads that comparison's entry record, and leaves it to `cover`.
pub fn expanded(sites: &Sites, pc: u32, instruction: WideInstruction) -> Option<Vec<What>> {
    (sites.scratch.raw() < quench_runtime::bytecode::REGISTER_MASK).then_some(())?;
    let rows = this_store_rows(sites.known, instruction, sites.scratch)
        .map(Vec::from)
        .or_else(|| {
            (sites.ending == Ending::Body)
                .then(|| compare_jump(sites.known, pc, instruction, sites.scratch))
                .flatten()
        })?;
    #[cfg(feature = "test-support")]
    note_fast(instruction.op());
    Some(rows.into_iter().map(What::Row).collect())
}

/// The registers the rows name above the function's own `registers`: the scratch the rows of `expanded` write, and inlined windows, whose
/// frame slots the body's recovery room covers (`LaneRecoverySpace::reaching`).
pub fn scratch(rows: &[Decoded], registers: u16) -> usize {
    let method = rows.iter().filter_map(|row| match row.step {
        Some(Step::Call(shape)) => shape.method.map(|method| method.scratch),
        _ => None,
    });
    let reach = rows
        .iter()
        .flat_map(Decoded::registers)
        .chain(method)
        .map(|register| register.index() + 1)
        .max()
        .unwrap_or(0);
    reach.saturating_sub(usize::from(registers))
}

/// The facts the rows of the instructions that are no planned call decode by: a body's read the heap
/// by its tables; a region's read its entry record, but for what a call row it keeps may change
/// (`Facts::Entry::calls`: a call stitched in changes nothing), and what its stores stale.
pub fn decode_facts(
    region: &LoopRegion,
    sites: &Sites,
    calls: &[Option<Vec<What>>],
) -> Facts {
    if sites.ending == Ending::Body {
        return Facts::Site;
    }
    let kept = calls
        .iter()
        .flatten()
        .flatten()
        .any(|what| matches!(what, What::Row(row) if matches!(row.step, Some(Step::Call(_)))));
    let stores = region
        .instructions()
        .iter()
        .any(|instruction| stores_field(sites.known, *instruction) || stores_name(*instruction));
    Facts::Entry {
        views: if kept { Views::Frame } else { sites.views },
        writes: stores || kept,
    }
}

/// The row of `instruction` at `pc` where a fold of its type or branch decides it.
fn folded_row(sites: &Sites, pc: u32, instruction: WideInstruction) -> Option<Decoded> {
    super::declared::typeof_fold(sites.known.guards, instruction).or_else(|| {
        super::declared::branch_fold(sites.known.guards, sites.known.constants, pc, instruction)
    })
}

/// The row of the instruction at `pc` that is no planned call: in a body, what it lowers to
/// (`lowered`), where an instruction that carries the return flag (`return a + b`, `return o.p`)
/// lowers as the one without it, followed by the completion with its result
/// (`Decoded::completes`); in a region what the loop regions' decode covers. An instruction no row
/// takes leaves at its PC as it is, flag and all, for the interpreter.
pub fn cover(
    region: &LoopRegion,
    pc: u32,
    sites: &Sites,
    instruction: WideInstruction,
    (facts, helpers): (Facts, LaneHelpers),
) -> What {
    if let Some(folded) = folded_row(sites, pc, instruction) {
        return What::Row(folded);
    }
    if sites.ending == Ending::Region {
        return What::Row(local_or_decode(region, pc, sites, instruction, facts, helpers));
    }
    let (plain, returning) = instruction.split_return();
    let row = lowered(region, pc, sites, (plain, returning), (facts, helpers));
    if returning && !completable(&row) {
        return What::Row(Decoded::step(Step::Leave, None));
    }
    #[cfg(feature = "test-support")]
    if is_fast(&row) {
        note_fast(instruction.op());
    }
    What::Row(Decoded {
        completes: returning,
        ..row
    })
}

/// The rows whose int32 speculation failed, by row index `k` (the origin's position, which `repr::row_widened`
/// tests): those of the caller's instructions at the `widened` PCs, and of the inlined callees' at the `widened`
/// keys (`inlined_exit_key`).
pub fn widened_rows(
    origins: &[Origin],
    frames: &[InlinedCall],
    widened: &[usize],
) -> Vec<usize> {
    let widens = |origin: &Origin| match origin {
        Origin::Caller(pc) => widened.contains(&(*pc as usize)),
        Origin::Inlined { frame, pc } => {
            widened.contains(&inlined_exit_key(frames[*frame].call, *pc))
        }
    };
    origins
        .iter()
        .enumerate()
        .filter(|(_, origin)| widens(origin))
        .map(|(k, _)| k)
        .collect()
}

/// What each row's site saw of its operands: the caller's instructions' (`specializations`, from the region's
/// header), and an inlined callee's (`frames`, by frame, which the stitch keeps with each frame's feedback).
pub fn row_kinds(
    region: &LoopRegion,
    origins: &[Origin],
    specializations: &[quench_rows::specialization::Specialization],
    frames: &[std::rc::Rc<Feedback>],
) -> Vec<Option<OperandKinds>> {
    origins
        .iter()
        .map(|origin| match origin {
            Origin::Caller(pc) => specializations
                .get((*pc - region.header) as usize)
                .and_then(OperandKinds::of_specialization),
            Origin::Inlined { frame, pc } => frames[*frame]
                .kinds
                .get(*pc as usize)
                .and_then(OperandKinds::of_specialization),
        })
        .collect()
}

/// The calls of the region's instructions, planned first: a call's rows by its instruction, with the native field
/// reads that fold into a call (`fold::pairs`), which plan no rows of their own and are returned as `reads`.
fn planned_calls(
    region: &LoopRegion,
    sites: &mut Sites,
    helpers: LaneHelpers,
) -> (Vec<Option<Vec<What>>>, Vec<u32>) {
    let at = |k: usize| region.header + k as u32;
    let planned: Vec<(usize, WideInstruction)> = region
        .instructions()
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, instruction)| sites.plans(*instruction, helpers))
        .collect();
    // A native method's field read folds into its call (`fold`): the read plans no row, the call's rows leave at the read.
    let mut folds = fold::pairs(region, sites.known, |instruction| {
        sites.plans(instruction, helpers)
    });
    let reads: Vec<u32> = folds.iter().map(|pair| pair.read).collect();
    let mut calls: Vec<Option<Vec<What>>> = region.instructions().iter().map(|_| None).collect();
    for (k, instruction) in planned {
        calls[k] = Some(match folds.iter().position(|pair| pair.call == at(k)) {
            Some(index) => {
                let mut pair = folds.swap_remove(index);
                // The Number rows between the read and the call leave at the read, as the call's row does.
                for (j, row) in std::mem::take(&mut pair.arithmetic) {
                    calls[j] = Some(vec![What::Resume(row, pair.read)]);
                }
                pair.whats()
            }
            None => call(region, at(k), sites, instruction),
        });
    }
    inlined_method_calls(region, sites, &reads, &mut calls);
    (calls, reads)
}

/// The calls of the instructions no planned call took, which the inlined method calls (`calls::method_call_inlined`)
/// plan, except the native field reads that fold into a call.
fn inlined_method_calls(
    region: &LoopRegion,
    sites: &mut Sites,
    reads: &[u32],
    calls: &mut [Option<Vec<What>>],
) {
    let at = |k: usize| region.header + k as u32;
    for (k, instruction) in region.instructions().iter().enumerate() {
        if calls[k].is_none() && !reads.contains(&at(k)) {
            calls[k] = calls::method_call_inlined(region, at(k), sites, *instruction);
        }
    }
}

/// Every caller instruction as its parts: its row, or its call's site, and a returning call's
/// completion. The calls are planned first: which a site takes decides what the rest decode by
/// (`decode_facts`).
pub fn parts(region: &LoopRegion, sites: &mut Sites, helpers: LaneHelpers) -> Vec<Part> {
    let at = |k: usize| region.header + k as u32;
    let (mut calls, reads) = planned_calls(region, sites, helpers);
    let facts = decode_facts(region, sites, &calls);
    let parts: Vec<Part> = region
        .instructions()
        .iter()
        .enumerate()
        .flat_map(|(k, instruction)| {
            let pc = at(k);
            let whats = calls[k]
                .take()
                .or_else(|| reads.contains(&pc).then(|| vec![What::Folded]))
                .or_else(|| expanded(sites, pc, *instruction))
                .unwrap_or_else(|| vec![cover(region, pc, sites, *instruction, (facts, helpers))]);
            whats.into_iter().map(move |what| Part { pc, what })
        })
        .collect();
    parts
}

/// An element row no loop entry proves (`Heap::Index`, `Heap::Store` with no entry hole) whose interpreter
/// record observed a native typed kind becomes that kind's typed row, which proves the array's view for
/// the kind on each access (`TYPED_INDEX_ROW`, `TYPED_STORE_ROW` without entry) instead of dispatching on it.
pub fn typed_rows(
    region: &LoopRegion,
    origins: &[crate::compiled::lane_unit::Origin],
    typed: &[Option<quench_runtime::tier_surface::TypedArrayKind>],
    rows: &mut [Decoded],
) {
    for (row, origin) in rows.iter_mut().zip(origins) {
        let crate::compiled::lane_unit::Origin::Caller(pc) = origin else {
            continue;
        };
        let Some(Some(kind)) = typed.get((*pc - region.header) as usize) else {
            continue;
        };
        if row.hole != 0 || quench_runtime::staged::typed_elements::NativeKind::new(*kind).is_none()
        {
            continue;
        }
        row.heap = match row.heap {
            // An integer kind's read delivers a double (`TYPED_INDEX_ROW`'s Float destination), which an index or
            // bitwise use would convert back: only a float kind's read takes the typed row.
            Some(Heap::Index)
                if matches!(
                    kind,
                    quench_runtime::tier_surface::TypedArrayKind::Float64
                        | quench_runtime::tier_surface::TypedArrayKind::Float32
                ) =>
            {
                Some(Heap::TypedIndex(*kind as u8))
            }
            Some(Heap::Store) => Some(Heap::TypedStore(*kind as u8)),
            other => other,
        };
    }
}

/// Admits a packed helper row only where its site's feedback admits its direct arm (`family_helpers::admits`):
/// a binary site met Number operands only, an element site met a dense or typed element. Another site would
/// run the general step on every execution. An inlined row has no site of its own, and is not admitted.
pub fn feedback_admits(
    decoded: &mut [Decoded],
    kinds: &[Option<OperandKinds>],
    fields: Option<&dyn Fn(u16) -> bool>,
) {
    for (row, site) in decoded.iter_mut().zip(kinds) {
        if let Some(words) = row.packed
            && !crate::compiled::lane_interface::family_admits(words, *site, fields)
        {
            row.packed = None;
        }
    }
}
