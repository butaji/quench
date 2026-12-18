//! Constant operands. The pool's constants are operands of the printed code with a marker bit
//! (`CONST_BIT`); once the frame's size is known they move to their slots above the temporaries.

use super::{CONST_BIT, Ins, Opnd, Reg};

/// Moves a constant operand of the pool into its frame slot: the pool's `k` is slot `konst + k`.
pub(super) fn in_frame(op: &mut Opnd, konst: Reg) {
    if *op & CONST_BIT != 0 {
        *op = konst + (*op & !CONST_BIT);
    }
}

/// `in_frame` for each operand of an instruction.
pub(super) fn in_frame_ins(ins: &mut Ins, konst: Reg) {
    let f = |o: &mut Opnd| in_frame(o, konst);
    if let Some(args) = ins.bin_args_mut() {
        f(&mut args.a);
        f(&mut args.b);
        return;
    }
    match ins {
        Ins::Mov { src, .. } | Ins::Ret { src } | Ins::Abort { src } => f(src),
        Ins::Branch { c, .. } => f(c),
        Ins::CmpBranch { a, b, .. } => {
            f(a);
            f(b);
        }
        Ins::Heap1 { a, .. } => f(a),
        Ins::Heap2 { a, b, .. } => {
            f(a);
            f(b);
        }
        Ins::Heap3 { a, b, c, .. } => {
            f(a);
            f(b);
            f(c);
        }
        Ins::CallValue { callee, .. } | Ins::TailValue { callee, .. } => f(callee),
        Ins::Row { .. } | Ins::Call { .. } | Ins::Tail { .. } | Ins::Closure { .. } | Ins::Jump { .. } | Ins::Enter { .. } | Ins::Leave => {}
        Ins::Add(_) | Ins::Sub(_) | Ins::Mul(_) | Ins::Lt(_) | Ins::Le(_) | Ins::Eq(_) => unreachable!("binary operands are handled above"),
    }
}
