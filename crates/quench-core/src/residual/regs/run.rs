//! The dispatch loop of register code: one `match` over the instructions of a function, run on
//! its frame at `base`. Every outcome is the closure printer's (`Step`): a value, a fault, or a
//! tail call for the trampoline.

use super::{Code, Ins, Opnd};
use crate::heap::Heap;
use crate::repr::word::Boxed;
use crate::residual::exec::{Args, Callee, Exit, Flow, Program, State, Step, fault, invoke};
use crate::residual::row::{Binary, binary};

/// The value of operand `op` in the frame at `base`.
#[inline]
fn read(stack: &[Boxed], base: usize, op: Opnd) -> Boxed {
    stack[base + usize::from(op)]
}

/// Copies the function's constants into their slots of the frame at `base`.
#[inline]
fn load_consts(code: &Code, stack: &mut [Boxed], base: usize) {
    let at = base + usize::from(code.konst);
    stack[at..at + code.consts.len()].copy_from_slice(&code.consts);
}

/// Runs `code` on the frame at `base` of the state's stack; the frame is already sized.
pub fn run(prog: &Program, st: &mut State, code: &Code, base: usize) -> Step {
    load_consts(code, &mut st.stack, base);
    let mut pc = 0;
    loop {
        let ins = code.ins[pc];
        pc += 1;
        match ins {
            Ins::Mov { dst, src } => st.stack[base + usize::from(dst)] = read(&st.stack, base, src),
            Ins::Bin { op, row, dst, a, b } => {
                let v = operate(code, st, base, op, row, a, b)?;
                st.stack[base + usize::from(dst)] = v;
            }
            Ins::Heap1 { .. } | Ins::Heap2 { .. } | Ins::Heap3 { .. } => heap_ins(st, base, ins)?,
            Ins::Row { row, at, n, dst } => {
                let v = row_call(code, st, base, row, at, n)?;
                st.stack[base + usize::from(dst)] = v;
            }
            Ins::Call { func, at, n, dst } => {
                let v = call(prog, code, st, base, func, at, n)?;
                st.stack[base + usize::from(dst)] = v;
            }
            Ins::Tail { func, at, n } => return Err(tail(code, &st.stack, base, Callee::Func(func), at, n)),
            Ins::Closure { func, at, n, dst } => st.stack[base + usize::from(dst)] = make_closure(prog, code, st, base, func, at, n),
            Ins::CallValue { callee, at, n, dst } => {
                let v = call_value(prog, code, st, base, callee, at, n)?;
                st.stack[base + usize::from(dst)] = v;
            }
            Ins::TailValue { callee, at, n } => return Err(tail(code, &st.stack, base, Callee::Value(read(&st.stack, base, callee)), at, n)),
            Ins::Jump { to } => pc = to as usize,
            Ins::Branch { c, to } => {
                if !st.truthy(read(&st.stack, base, c)) {
                    pc = to as usize;
                }
            }
            Ins::CmpBranch { op, row, a, b, to } => {
                let v = operate(code, st, base, op, row, a, b)?;
                if !st.truthy(v) {
                    pc = to as usize;
                }
            }
            Ins::Ret { src } => return Ok(read(&st.stack, base, src)),
        }
    }
}

/// A binary operation: the words' inline fast path, or the row's own body on the operands.
#[inline]
fn operate(code: &Code, st: &mut State, base: usize, op: Binary, row: u16, a: Opnd, b: Opnd) -> Result<Boxed, Flow> {
    let (x, y) = (read(&st.stack, base, a), read(&st.stack, base, b));
    match binary(op, x, y) {
        Some(v) => Ok(v),
        None => word(code, &mut st.heap, row, &[x, y]),
    }
}

fn word(code: &Code, heap: &mut Heap, row: u16, values: &[Boxed]) -> Result<Boxed, Flow> {
    (code.rows[usize::from(row)])(heap, values).map_err(fault)
}

/// A hot heap row's instruction: the row runs on its operands, read in place, and its result is
/// stored in the destination slot.
#[inline]
fn heap_ins(st: &mut State, base: usize, ins: Ins) -> Result<(), Flow> {
    let (v, dst) = match ins {
        Ins::Heap1 { row, dst, a } => (row.call(&mut st.heap, &[read(&st.stack, base, a)]), dst),
        Ins::Heap2 { row, dst, a, b } => (row.call(&mut st.heap, &[read(&st.stack, base, a), read(&st.stack, base, b)]), dst),
        Ins::Heap3 { row, dst, a, b, c } => {
            let args = [read(&st.stack, base, a), read(&st.stack, base, b), read(&st.stack, base, c)];
            (row.call(&mut st.heap, &args), dst)
        }
        _ => unreachable!("heap_ins takes a heap row"),
    };
    st.stack[base + usize::from(dst)] = v.map_err(fault)?;
    Ok(())
}

/// A row call: its operands are pushed above the frame (roots while the row runs) and the row
/// reads them there, so no argument list is copied into a Rust buffer.
fn row_call(code: &Code, st: &mut State, base: usize, row: u16, at: u32, n: u16) -> Result<Boxed, Flow> {
    let start = st.stack.len();
    for &a in arguments(code, at, n) {
        let v = read(&st.stack, base, a);
        st.stack.push(v);
    }
    let result = word(code, &mut st.heap, row, &st.stack[start..]);
    st.stack.truncate(start);
    result
}

/// Pushes the arguments above the frame and calls `func` on them.
fn call(prog: &Program, code: &Code, st: &mut State, base: usize, func: u32, at: u32, n: u16) -> Result<Boxed, Flow> {
    let start = st.stack.len();
    for &a in arguments(code, at, n) {
        let v = read(&st.stack, base, a);
        st.stack.push(v);
    }
    invoke(prog, st, Callee::Func(func), start)
}

/// A closure of `func` over the values of its argument-table operands; a definition used as a
/// value has none. Its arity is the function's.
fn make_closure(prog: &Program, code: &Code, st: &mut State, base: usize, func: u32, at: u32, n: u16) -> Boxed {
    let captured: Box<[Boxed]> = arguments(code, at, n).iter().map(|&a| read(&st.stack, base, a)).collect();
    let arity = prog.funcs[func as usize].arity();
    st.closure(func, arity, captured)
}

/// A call of the closure in slot `callee`: the callee is pushed (a root while the arguments are
/// pushed), then the call is made as `call` makes one.
fn call_value(prog: &Program, code: &Code, st: &mut State, base: usize, callee: Opnd, at: u32, n: u16) -> Result<Boxed, Flow> {
    let mark = st.stack.len();
    let f = read(&st.stack, base, callee);
    st.stack.push(f);
    let start = st.stack.len();
    for &a in arguments(code, at, n) {
        let v = read(&st.stack, base, a);
        st.stack.push(v);
    }
    let result = invoke(prog, st, Callee::Value(f), start);
    st.stack.truncate(mark);
    result
}

/// The tail call's exit: the trampoline pushes the arguments after this frame is gone.
fn tail(code: &Code, stack: &[Boxed], base: usize, callee: Callee, at: u32, n: u16) -> Flow {
    let values: Args = arguments(code, at, n).iter().map(|&a| read(stack, base, a)).collect();
    Box::new(Exit::Tail(callee, values))
}

fn arguments(code: &Code, at: u32, n: u16) -> &[Opnd] {
    let start = at as usize;
    &code.args[start..start + usize::from(n)]
}
