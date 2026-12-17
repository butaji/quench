//! The dispatch loop of register code: one `match` over the instructions of a function, run on
//! its frame at `base`. Every outcome is the closure printer's (`Step`): a value, a fault, or a
//! tail call for the trampoline.

use super::{CONST_BIT, Code, Ins, Opnd};
use crate::heap::Heap;
use crate::repr::word::Boxed;
use crate::residual::exec::{Args, Callee, Exit, Flow, Program, State, Step, fault, invoke};
use crate::residual::row::{Binary, binary};

/// The value of operand `op` in the frame at `base`.
#[inline]
fn read(code: &Code, stack: &[Boxed], base: usize, op: Opnd) -> Boxed {
    if op & CONST_BIT != 0 { code.consts[usize::from(op & !CONST_BIT)] } else { stack[base + usize::from(op)] }
}

/// Runs `code` on the frame at `base` of the state's stack; the frame is already sized.
pub fn run(prog: &Program, st: &mut State, code: &Code, base: usize) -> Step {
    let mut pc = 0;
    loop {
        let ins = code.ins[pc];
        pc += 1;
        match ins {
            Ins::Mov { dst, src } => {
                let v = read(code, &st.stack, base, src);
                st.stack[base + usize::from(dst)] = v;
            }
            Ins::Bin { op, row, dst, a, b } => {
                let v = operate(code, st, base, op, row, a, b)?;
                st.stack[base + usize::from(dst)] = v;
            }
            Ins::Row { row, at, n, dst } => {
                let v = row_call(code, st, base, row, at, n)?;
                st.stack[base + usize::from(dst)] = v;
            }
            Ins::Call { func, at, n, dst } => {
                let v = call(prog, code, st, base, func, at, n)?;
                st.stack[base + usize::from(dst)] = v;
            }
            Ins::Tail { func, at, n } => return Err(tail(code, &st.stack, base, func, at, n)),
            Ins::Jump { to } => pc = to as usize,
            Ins::Branch { c, to } => {
                if !st.truthy(read(code, &st.stack, base, c)) {
                    pc = to as usize;
                }
            }
            Ins::CmpBranch { op, row, a, b, to } => {
                let v = operate(code, st, base, op, row, a, b)?;
                if !st.truthy(v) {
                    pc = to as usize;
                }
            }
            Ins::Ret { src } => return Ok(read(code, &st.stack, base, src)),
        }
    }
}

/// A binary operation: the words' inline fast path, or the row's own body on the operands.
#[inline]
fn operate(code: &Code, st: &mut State, base: usize, op: Binary, row: u16, a: Opnd, b: Opnd) -> Result<Boxed, Flow> {
    let (x, y) = (read(code, &st.stack, base, a), read(code, &st.stack, base, b));
    match binary(op, x, y) {
        Some(v) => Ok(v),
        None => word(code, &mut st.heap, row, &[x, y]),
    }
}

fn word(code: &Code, heap: &mut Heap, row: u16, values: &[Boxed]) -> Result<Boxed, Flow> {
    (code.rows[usize::from(row)])(heap, values).map_err(fault)
}

fn row_call(code: &Code, st: &mut State, base: usize, row: u16, at: u32, n: u16) -> Result<Boxed, Flow> {
    let mut values = Args::new();
    for &a in arguments(code, at, n) {
        values.push(read(code, &st.stack, base, a));
    }
    word(code, &mut st.heap, row, &values)
}

/// Pushes the arguments above the frame and calls `func` on them.
fn call(prog: &Program, code: &Code, st: &mut State, base: usize, func: u32, at: u32, n: u16) -> Result<Boxed, Flow> {
    let start = st.stack.len();
    for &a in arguments(code, at, n) {
        let v = read(code, &st.stack, base, a);
        st.stack.push(v);
    }
    invoke(prog, st, Callee::Func(func), start)
}

/// The tail call's exit: the trampoline pushes the arguments after this frame is gone.
fn tail(code: &Code, stack: &[Boxed], base: usize, func: u32, at: u32, n: u16) -> Flow {
    let values: Args = arguments(code, at, n).iter().map(|&a| read(code, stack, base, a)).collect();
    Box::new(Exit::Tail(Callee::Func(func), values))
}

fn arguments(code: &Code, at: u32, n: u16) -> &[Opnd] {
    let start = at as usize;
    &code.args[start..start + usize::from(n)]
}
