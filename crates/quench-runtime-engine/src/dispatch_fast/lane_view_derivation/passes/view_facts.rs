//! The facts a finished lane view reads off its records and loops: the hinted record sets, the
//! backedge index, the tier prologue and the field and feedback facts.
use super::*;

/// Whether a record reads a field through `this`: the trusted rows' sites (`note_lane_this`).
pub(super) fn reads_through_this(
    decoded: &[WideInstruction],
    sites: &[quench_runtime::bytecode::FieldSite],
) -> bool {
    decoded.iter().any(|instruction| {
        instruction
            .op()
            .traits()
            .has(quench_runtime::bytecode::Traits::THIS_RECEIVER)
            || instruction.op().immediate_role()
                == quench_runtime::bytecode::ImmediateRole::FieldLookup
                && match instruction.field_lookup() {
                    Some(quench_runtime::bytecode::FieldLookup::Atom { base, .. }) => {
                        base == quench_runtime::bytecode::FieldBase::THIS
                    }
                    Some(quench_runtime::bytecode::FieldLookup::Site(index)) => sites
                        .get(index)
                        .is_none_or(|site| site.base == quench_runtime::bytecode::FieldBase::THIS),
                    None => false,
                }
            || [instruction.a(), instruction.b(), instruction.c()]
                .into_iter()
                .any(|word| {
                    let operand = Operand(word);
                    operand.kind() == Some(quench_runtime::bytecode::OperandKind::Field)
                        && sites
                            .get(usize::from(operand.payload()))
                            .is_none_or(|site| {
                                site.base == quench_runtime::bytecode::FieldBase::THIS
                            })
                })
    })
}

/// The instructions whose field hints the lane records: the field accesses (`names` false) or the
/// global name accesses (`names` true), except a hookable loop header.
pub(super) fn hinted_records(
    decoded: &[WideInstruction],
    loops: &[LoopSite],
    names: bool,
) -> Box<[u32]> {
    decoded
        .iter()
        .enumerate()
        .filter(|&(pc, instruction)| {
            holds_field_hint(instruction.op())
                && is_global_name_access(instruction.op()) == names
                && !loops
                    .iter()
                    .any(|site| site.hookable && site.header as usize == pc)
        })
        .map(|(pc, _)| pc as u32)
        .collect()
}

/// The loops' backedges, each with the first loop closing there, sorted by backedge.
pub(super) fn loop_backedge_index(loops: &[LoopSite]) -> Box<[(u32, u32)]> {
    let mut loop_at_backedge: Vec<(u32, u32)> = loops
        .iter()
        .enumerate()
        .map(|(index, site)| (site.backedge, index as u32))
        .collect();
    loop_at_backedge.sort_unstable();
    loop_at_backedge.dedup_by_key(|&mut (backedge, _)| backedge);
    loop_at_backedge.into_boxed_slice()
}

/// The lane's prologue record: an empty instruction that the lane runs before the first one.
pub(super) fn fresh_prologue() -> std::cell::UnsafeCell<LaneInstruction> {
    std::cell::UnsafeCell::new(LaneInstruction::detached(
        std::ptr::null(),
        0,
        LaneOperand { imm: 0 },
        NO_CALL_LINK,
    ))
}

/// The number of plain backward jumps in the body.
pub(super) fn plain_backward_jump_count(decoded: &[WideInstruction]) -> usize {
    decoded
        .iter()
        .enumerate()
        .filter(|(pc, instruction)| {
            quench_runtime::staged::jumps(instruction.op())
                && instruction.jump_target() <= *pc as u32
        })
        .count()
}

/// Whether any instruction's operator carries operand feedback bytes (`Records::new`).
pub(super) fn has_operand_feedback_in(decoded: &[WideInstruction]) -> bool {
    decoded
        .iter()
        .any(|instruction| has_operand_feedback(instruction.op()))
}

/// The regions the loop tier rejected, as the view keeps them: none when it rejected none.
pub(super) fn osr_table(
    rejections: Vec<(crate::compiled::RegionRejection, usize)>,
) -> Option<Box<[(crate::compiled::RegionRejection, usize)]>> {
    (!rejections.is_empty()).then(|| rejections.into_boxed_slice())
}

/// The loop kernels and case chains, type-erased as the view holds them (`LaneView::_loop_kernels`).
pub(super) fn kernel_handles(
    kernels: Box<[Box<loop_kernel::LoopKernel>]>,
    chains: Vec<Box<case_chain::CaseChain>>,
) -> Box<[Box<dyn std::any::Any>]> {
    kernels
        .into_iter()
        .map(|kernel| kernel as Box<dyn std::any::Any>)
        .chain(chains.into_iter().map(|chain| chain as Box<dyn std::any::Any>))
        .collect()
}
