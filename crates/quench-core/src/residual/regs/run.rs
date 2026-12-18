//! The dispatch loop of register code: one `match` over the instructions of a function, run on
//! its frame. A call of register code takes the callee's frame on the same stack, so a call
//! allocates nothing: the loop switches to the callee, and a `Ret` resumes the caller at the
//! `Frame` it saved in `State::frames`. A tail call reuses the frame. Only a callee the loop
//! cannot enter (closure-printed, variadic, or of another arity) leaves it: through `invoke`, or
//! as `Exit::Tail` in tail position of the run's own frame. Outcomes are the closure printer's
//! (`Step`): a value, a fault, or a tail call for the trampoline.
//!
//! Collection runs at allocation sites and at loop back-edges (`maybe_collect`). There every live
//! value is in a frame slot, and the stack holds every frame, so the stack is the root set.

use super::{Code, Ins, Opnd, Reg};
use super::binary::{bin, op};
use crate::domain::Domain;
use crate::heap::Heap;
use crate::repr::word::{Boxed, Shape};
use crate::residual::counters;
use crate::residual::exec::{Args, Callee, Exit, Flow, Program, State, Step, fault, invoke, maybe_collect};
use crate::residual::row::{Binary, binary, test_inline};

/// A caller the loop is inside of: its function, where it resumes, its frame's base, and the
/// slot its callee's value goes to.
#[derive(Clone, Copy)]
pub struct Frame {
    func: u32,
    pc: usize,
    base: usize,
    dst: Reg,
}

/// Where the loop is: the running function and its code, its frame's base, and the next
/// instruction.
pub struct Cursor<'p> {
    pub func: u32,
    pub code: &'p Code,
    pub base: usize,
    pub pc: usize,
}

/// The value of operand `op` in the frame at `base`.
#[inline]
pub fn read(stack: &[Boxed], base: usize, op: Opnd) -> Boxed {
    let i = base + usize::from(op);
    debug_assert!(i < stack.len());
    // SAFETY: the frame of the running code is in the stack (`frame_in`), and the code names only
    // slots of its frame (`Code::in_range`, checked where the code is made), so `i` is in range.
    unsafe { *stack.get_unchecked(i) }
}

/// The instruction at `pc`. The program counter is an index of `code.ins`: `Code::in_range` checked
/// that every jump target is one and that the last instruction ends a path, and the counter only
/// falls through from a non-terminal instruction or jumps to a target.
#[inline(always)]
fn fetch(code: &Code, pc: usize) -> &Ins {
    debug_assert!(pc < code.ins.len());
    // SAFETY: as above, `pc` is an index of `code.ins`.
    unsafe { code.ins.get_unchecked(pc) }
}

/// Stores `v` in slot `dst` of the frame at `base`, under the same invariant as `read`.
#[inline]
pub fn write(stack: &mut [Boxed], base: usize, dst: Reg, v: Boxed) {
    let i = base + usize::from(dst);
    debug_assert!(i < stack.len());
    // SAFETY: as `read`: `dst` is a slot of the running frame, which is in the stack.
    unsafe { *stack.get_unchecked_mut(i) = v }
}

/// Checks that the frame of `code` at `base` is in the stack. Called where a frame becomes the
/// running one (once per call or return), so each slot access needs no check of its own.
#[inline]
fn frame_in(st: &State, base: usize, code: &Code) {
    assert!(base + code.slots <= st.stack.len(), "the running frame is in the stack");
}

/// Completes the frame whose arguments and captures are on top of the stack, from `start`: nil for
/// its locals, then the function's constants (the pool starts at `konst`). The frame's slots are
/// all written before any collection can see them.
pub fn frame_up(st: &mut State, code: &Code, start: usize) {
    let nil = st.nil();
    st.stack.resize(start + usize::from(code.konst), nil);
    st.stack.extend_from_slice(&code.consts);
}

fn code_of(prog: &Program, func: u32) -> &Code {
    prog.funcs[func as usize].regs.as_ref().expect("a register function has code")
}

/// Runs `func` (register code) on the frame at `base` of the state's stack, which is complete
/// (`frame_up`).
pub fn run(prog: &Program, st: &mut State, func: u32, base: usize) -> Step {
    let mark = st.frames.len();
    let mut cur = Cursor { func, code: code_of(prog, func), base, pc: 0 };
    frame_in(st, base, cur.code);
    let result = if counters::on() { exec::<true>(prog, st, &mut cur, mark) } else { exec::<false>(prog, st, &mut cur, mark) };
    st.frames.truncate(mark);
    result
}

/// The loop; `COUNT` is whether `QUENCH_TRACE=counters` counts each instruction (a choice of the
/// monomorphized loop, so an uncounted run carries no check).
fn exec<'p, const COUNT: bool>(prog: &'p Program, st: &mut State, cur: &mut Cursor<'p>, mark: usize) -> Step {
    loop {
        let ins = fetch(cur.code, cur.pc);
        cur.pc += 1;
        if COUNT { counters::note(&mut st.counts, cur.func, cur.code, *ins) }
        let base = cur.base;
        match *ins {
            Ins::Mov { dst, src } => { let v = read(&st.stack, base, src); write(&mut st.stack, base, dst, v) }
            Ins::Add(args) => bin::<op::Add>(prog, st, cur, args)?,
            Ins::Sub(args) => bin::<op::Sub>(prog, st, cur, args)?,
            Ins::Mul(args) => bin::<op::Mul>(prog, st, cur, args)?,
            Ins::Lt(args) => bin::<op::Lt>(prog, st, cur, args)?,
            Ins::Le(args) => bin::<op::Le>(prog, st, cur, args)?,
            Ins::Eq(args) => bin::<op::Eq>(prog, st, cur, args)?,
            Ins::Heap1 { .. } | Ins::Heap2 { .. } | Ins::Heap3 { .. } => heap_ins(st, base, *ins)?,
            Ins::Row { .. } | Ins::Closure { .. } => alloc_op(prog, st, cur, *ins)?,
            Ins::Call { func, at, n, dst } => descend(prog, st, cur, Callee::Func(func), at, n, dst)?,
            Ins::CallValue { callee, at, n, dst } => descend(prog, st, cur, Callee::Value(read(&st.stack, base, callee)), at, n, dst)?,
            Ins::Tail { func, at, n } => if let Some(v) = tail(prog, st, cur, mark, Callee::Func(func), at, n)? { return Ok(v) },
            Ins::TailValue { callee, at, n } => {
                let f = read(&st.stack, base, callee);
                if let Some(v) = tail(prog, st, cur, mark, Callee::Value(f), at, n)? { return Ok(v) }
            }
            Ins::Jump { to } => jump(prog, st, cur, to),
            Ins::Branch { c, to } => { if !st.truthy(read(&st.stack, base, c)) { cur.pc = to as usize } }
            Ins::CmpBranch { op, row, a, b, to } => {
                let (x, y) = (read(&st.stack, base, a), read(&st.stack, base, b));
                let c = match test_inline(op, x, y) {
                    Some(c) => c,
                    None => {
                        let v = binop_cold(prog, cur.code, st, op, row, x, y)?;
                        st.truthy(v)
                    }
                };
                if !c { cur.pc = to as usize }
            }
            Ins::Ret { src } => { if let Some(v) = leave(prog, st, cur, mark, read(&st.stack, base, src)) { return Ok(v) } }
        }
    }
}

/// A row's or a closure's allocation: collection runs first, where every live value is in a slot.
#[inline(always)]
fn alloc_op(prog: &Program, st: &mut State, cur: &Cursor, ins: Ins) -> Result<(), Flow> {
    maybe_collect(prog, st);
    let base = cur.base;
    let (v, dst) = match ins {
        Ins::Row { row, at, n, dst } => (row_call(cur.code, st, base, row, at, n)?, dst),
        Ins::Closure { func, at, n, dst } => (make_closure(prog, cur.code, st, base, func, at, n), dst),
        _ => unreachable!("alloc_op takes a row or a closure"),
    };
    write(&mut st.stack, base, dst, v);
    Ok(())
}

/// A back-edge (a jump to an earlier instruction) is where a loop allocates: collection runs there.
#[inline(always)]
fn jump(prog: &Program, st: &mut State, cur: &mut Cursor, to: u32) {
    if (to as usize) < cur.pc {
        maybe_collect(prog, st);
    }
    cur.pc = to as usize;
}

/// A binary operation the inline path does not cover: the generic word rule, then the row itself.
#[cold]
#[inline(never)]
pub fn binop_cold(prog: &Program, code: &Code, st: &mut State, op: Binary, row: u16, x: Boxed, y: Boxed) -> Result<Boxed, Flow> {
    match binary(op, x, y) {
        Some(v) => Ok(v),
        None => binop_row(prog, code, st, row, x, y),
    }
}

#[inline(never)]
fn binop_row(prog: &Program, code: &Code, st: &mut State, row: u16, x: Boxed, y: Boxed) -> Result<Boxed, Flow> {
    maybe_collect(prog, st);
    word(code, &mut st.heap, row, &[x, y])
}

fn word(code: &Code, heap: &mut Heap, row: u16, values: &[Boxed]) -> Result<Boxed, Flow> {
    (code.rows[usize::from(row)].1)(heap, values).map_err(fault)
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
    write(&mut st.stack, base, dst, v.map_err(fault)?);
    Ok(())
}

/// A row call: its operands are read into an inline buffer (no allocation up to its capacity)
/// and the row runs on them. A row never collects, so the operands need no stack roots.
fn row_call(code: &Code, st: &mut State, base: usize, row: u16, at: u32, n: u16) -> Result<Boxed, Flow> {
    let mut values = Args::new();
    for &a in arguments(code, at, n) {
        values.push(read(&st.stack, base, a));
    }
    word(code, &mut st.heap, row, &values)
}

/// A closure of `func` over the values of its argument-table operands; a definition used as a
/// value has none. Its arity is the function's.
fn make_closure(prog: &Program, code: &Code, st: &mut State, base: usize, func: u32, at: u32, n: u16) -> Boxed {
    let captured: Box<[Boxed]> = arguments(code, at, n).iter().map(|&a| read(&st.stack, base, a)).collect();
    let arity = prog.funcs[func as usize].arity();
    st.closure(func, arity, captured)
}

/// A call in the loop: the callee's frame is taken on the stack when the loop can enter it, and
/// the caller is saved; otherwise the call goes through `invoke` and its value is stored.
fn descend<'p>(prog: &'p Program, st: &mut State, cur: &mut Cursor<'p>, callee: Callee, at: u32, n: u16, dst: Reg) -> Result<(), Flow> {
    let args = arguments(cur.code, at, n);
    match enter_frame(prog, st, cur.base, args, callee) {
        Some((func, start)) => {
            st.frames.push(Frame { func: cur.func, pc: cur.pc, base: cur.base, dst });
            switch(prog, st, cur, func, start);
            Ok(())
        }
        None => {
            let v = invoke_args(prog, st, cur.base, args, callee)?;
            write(&mut st.stack, cur.base, dst, v);
            Ok(())
        }
    }
}

/// A tail call: the callee's frame replaces the current one, at its base, when the loop can enter
/// it. Otherwise the call is made as `descend` makes one, and its value leaves the frame; at the
/// run's own frame that is the trampoline's job (`Exit::Tail`).
fn tail<'p>(prog: &'p Program, st: &mut State, cur: &mut Cursor<'p>, mark: usize, callee: Callee, at: u32, n: u16) -> Result<Option<Boxed>, Flow> {
    let args = arguments(cur.code, at, n);
    if let Some((func, start)) = enter_frame(prog, st, cur.base, args, callee) {
        let size = code_of(prog, func).slots;
        st.stack.copy_within(start..start + size, cur.base);
        st.stack.truncate(cur.base + size);
        switch(prog, st, cur, func, cur.base);
        return Ok(None);
    }
    if st.frames.len() == mark {
        return Err(exit_tail(cur.code, &st.stack, cur.base, callee, at, n));
    }
    let v = invoke_args(prog, st, cur.base, args, callee)?;
    Ok(leave(prog, st, cur, mark, v))
}

/// Builds the frame of `callee` on top of the stack when the loop can enter it: the arguments
/// (read from the frame at `base`), then the captures of a closure, then the rest of the frame.
/// Returns the function and the frame's base; `None` sends the call down the slow path (a
/// closure-printed function, another arity, or a value that is no closure). A variadic callee's
/// arguments are packed into one list, its only parameter.
fn enter_frame(prog: &Program, st: &mut State, base: usize, args: &[Opnd], callee: Callee) -> Option<(u32, usize)> {
    let (func, closure) = match callee {
        Callee::Func(f) => (f, None),
        Callee::Value(v) => match v.shape() {
            Shape::Func(c) => (st.heap.closure(c).func, Some(c)),
            _ => return None,
        },
    };
    let g = &prog.funcs[func as usize];
    let code = match &g.regs {
        Some(code) if g.variadic || g.params == args.len() => code,
        _ => return None,
    };
    let start = st.stack.len();
    for &a in args {
        let v = read(&st.stack, base, a);
        st.stack.push(v);
    }
    if g.variadic {
        let list = st.heap.list(&st.stack[start..]);
        st.stack.truncate(start);
        st.stack.push(list);
    }
    if let Some(c) = closure {
        st.stack.extend_from_slice(st.heap.closure(c).captured);
    }
    frame_up(st, code, start);
    Some((func, start))
}

/// Calls `callee` through `invoke` on the arguments read from the frame at `base`: the slow path.
fn invoke_args(prog: &Program, st: &mut State, base: usize, args: &[Opnd], callee: Callee) -> Result<Boxed, Flow> {
    let mark = st.stack.len();
    if let Callee::Value(f) = callee {
        st.stack.push(f);
    }
    let start = st.stack.len();
    for &a in args {
        let v = read(&st.stack, base, a);
        st.stack.push(v);
    }
    let result = invoke(prog, st, callee, start);
    st.stack.truncate(mark);
    result
}

/// Makes `func` the running function in the cursor, with its frame at `base` (complete): its
/// entry is counted when profiling.
fn switch<'p>(prog: &'p Program, st: &mut State, cur: &mut Cursor<'p>, func: u32, base: usize) {
    cur.func = func;
    cur.code = code_of(prog, func);
    frame_in(st, base, cur.code);
    cur.base = base;
    cur.pc = 0;
    if let Some(counts) = st.profile.as_mut() {
        counts[func as usize] += 1;
    }
}

/// Leaves the cursor's frame with `v`. The run's own frame returns `Some(v)`; a frame the loop
/// entered is popped, the value goes to the caller's destination slot, and the caller resumes.
fn leave<'p>(prog: &'p Program, st: &mut State, cur: &mut Cursor<'p>, mark: usize, v: Boxed) -> Option<Boxed> {
    st.stack.truncate(cur.base);
    if st.frames.len() == mark {
        return Some(v);
    }
    let Some(fr) = st.frames.pop() else { return Some(v) };
    write(&mut st.stack, fr.base, fr.dst, v);
    cur.func = fr.func;
    cur.code = code_of(prog, fr.func);
    frame_in(st, fr.base, cur.code);
    cur.base = fr.base;
    cur.pc = fr.pc;
    None
}

/// The tail call's exit: the trampoline pushes the arguments after this frame is gone.
fn exit_tail(code: &Code, stack: &[Boxed], base: usize, callee: Callee, at: u32, n: u16) -> Flow {
    let values: Args = arguments(code, at, n).iter().map(|&a| read(stack, base, a)).collect();
    Box::new(Exit::Tail(callee, values))
}

fn arguments(code: &Code, at: u32, n: u16) -> &[Opnd] {
    let start = at as usize;
    &code.args[start..start + usize::from(n)]
}
