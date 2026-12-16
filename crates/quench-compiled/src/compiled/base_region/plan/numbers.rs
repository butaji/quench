use super::*;
use crate::compiled::Refusal;

/// The plan of a number row: a jump that polls the interrupt on a backward edge, or the chosen arithmetic row.
pub(super) fn number_plan(
    decoded: &Decoded,
    layout: &Layout,
    pc: u32,
    (general, variant, helpers): (bool, Variant, LaneHelpers),
    [(dst, dst_hole), (a, a_hole), (b, b_hole)]: [(Place, u64); 3],
) -> Result<Planned, Refusal> {
    let polls = decoded.target.is_some_and(|target| target <= pc) && decoded.kind == Kind::Jump;
    let kind = if polls {
        layout.ending.poll()
    } else {
        decoded.kind
    };
    let ((kind, [dst, a, b]), holes_in) = folded(kind, [(dst, dst_hole), (a, a_hole), (b, b_hole)]);
    let [dst_hole, a_hole, b_hole] = holes_in;
    let (row, stencil) = chosen_row(kind, [dst, a, b], variant, general)?;
    let exits = polls || !matches!(kind, Kind::Jump | Kind::Move) || holds_number(dst);
    // A commutative row whose operands the stencil serves in the other order carries their holes swapped.
    let swapped = numeric::library::commutes(row.kind as u8)
        && numeric::library::canonical(row.code()).2 != row.code().2;
    let (a_hole, b_hole) = if swapped {
        (b_hole, a_hole)
    } else {
        (a_hole, b_hole)
    };
    let holes = number_holes(decoded, polls, [dst_hole, a_hole, b_hole]);
    let planned = Planned {
        node: Some(Node::Number(numeric::library::canonical(row.code()))),
        ..Planned::single(stencil, holes, decoded.target, exits.then_some(pc))
    };
    if decoded.generic && variant == Variant::Concat && decoded.kind == Kind::Add {
        return concat_run(decoded, layout, pc, planned, helpers);
    }
    Ok(planned)
}

/// The holes of a number row: a poll's interrupt, counter and attention words where `polls`, else the operands' holes and the
/// case slot's maximum.
pub(super) fn number_holes(
    decoded: &Decoded,
    polls: bool,
    [dst_hole, a_hole, b_hole]: [u64; 3],
) -> [u64; HOLES] {
    // A case slot's maximum rides in hole 3 (`Decoded::hole`); no other numeric row names a fourth hole.
    let bound = if decoded.kind == Kind::IntCase {
        decoded.hole
    } else {
        0
    };
    padded_holes(if polls {
        poll_holes()
    } else {
        [dst_hole, a_hole, b_hole, bound]
    })
}

/// The holes of a poll row: the interrupt word, where the run's backward-edge counter lives (`jump_row`), and the
/// process-wide attention byte, which a poll reads first (hole 3), so its common case is one byte load.
pub(in crate::compiled::base_region) fn poll_holes() -> [u64; 4] {
    let interrupt = std::mem::offset_of!(super::super::super::CallContext, head.interrupt) as u64;
    let counter = [
        std::mem::offset_of!(super::super::super::CallContext, head.adapter_payload) as u64,
        std::mem::offset_of!(super::super::super::JsStepDispatch, head.loop_entry) as u64,
    ];
    [interrupt, counter[0], counter[1], quench_runtime::execution_interrupt::attention_address()]
}

/// The run of a string `+` site (`Variant::Concat`) at `pc`: the numeric row `fast` is the fast arm, which takes Number
/// operands and writes nothing otherwise, and its miss enters the generic step helper laid out behind it, which the
/// interpreter's `+` makes (the concatenation included). The region keeps running where a leave would end it each
/// iteration; the helper is off the loop's steady path (`steps::behind`). A numeric row's hit goes on at its NEXT, the
/// part laid out after it, so a hot jump past the helper follows it: to the next instruction, or to the completion
/// where the instruction returns its result. Without it the hit would run the helper too, the `+` twice.
pub(super) fn concat_run(
    decoded: &Decoded,
    layout: &Layout,
    pc: u32,
    fast: Planned,
    helpers: LaneHelpers,
) -> Result<Planned, Refusal> {
    let slow = steps::plan_helper(layout, pc, decoded, (concat_miss(decoded), helpers))?;
    let slow_parts = 1 + slow.pre.len() + slow.post.len();
    let mut over = steps::branches::jump_to(pc + 1)?;
    // The completion follows the jump and the helper's parts in the run that `after` makes the slow one.
    over.branch = Some(if decoded.completes {
        Branch::Part(1 + slow_parts)
    } else {
        Branch::Pc(pc + 1)
    });
    let run = Planned {
        node: None,
        exits: vec![HoleKind::Ahead(2)],
        branch: None,
        ..fast
    };
    let mut run = steps::behind(run, slow.after(vec![over]));
    // The jump is the hit's own path: it stays with the hot rows.
    run.post[0].cold = false;
    Ok(run)
}

/// The helper a concatenating `+` misses to. Two register operands: the general binary operator
/// (`NumericFrame::general_binary`, `Vm::binary`, the concatenation). A constant operand has no
/// register call-out, so the generic step makes the operation.
fn concat_miss(decoded: &Decoded) -> LaneHelper {
    let registers = matches!(
        (decoded.a, decoded.b),
        (Some(Source::Register(_)), Some(Source::Register(_)))
    );
    if registers {
        LaneHelper::VmStep
    } else {
        LaneHelper::Step
    }
}

/// A number row partially evaluated on its immediate operand, the way the C compiler treats the same
/// expression: a commutative operation takes its immediate second (the form a row encodes into its
/// instruction), and an operation whose immediate is its neutral element (`x | 0`, `x + 0`) over an
/// int32 operand into an int32 home or a frame slot (which takes the int word) is the move of that operand. Only where
/// the library has the folded row: otherwise the row as decoded.
pub(super) fn folded(kind: Kind, [dst, a, b]: [(Place, u64); 3]) -> ((Kind, [Place; 3]), [u64; 3]) {
    let (a, b) = if kind.commutes() && a.0 == Place::Imm && b.0 != Place::Imm {
        (b, a)
    } else {
        (a, b)
    };
    let neutral = b.0 == Place::Imm && kind.neutral() == Some(b.1 as u32 as i32);
    let moved = (Kind::Move, [dst.0, a.0, Place::Mem]);
    let home = dst.0.holds_int32() || dst.0 == Place::Mem;
    if neutral
        && a.0.holds_int32()
        && home
        && numeric::stencil(numeric::Row {
            kind: Kind::Move,
            dst: dst.0,
            a: a.0,
            b: Place::Mem,
            speculate: true,
        })
        .is_ok()
    {
        return (moved, [dst.1, a.1, 0]);
    }
    ((kind, [dst.0, a.0, b.0]), [dst.1, a.1, b.1])
}
