//! The calls of the register loop: a call enters the callee's frame on the stack when it can, and
//! otherwise goes through `invoke`; a tail call replaces the frame; a return leaves the frame.

use super::{Code, Cursor, Frame, Opnd, Reg, arguments, code_of, frame_in, frame_up, read, write};
use crate::domain::Domain;
use crate::repr::word::{Boxed, Shape};
use crate::residual::exec::{Args, Callee, Exit, Flow, Program, State, invoke};

/// A call in the loop: the callee's frame is taken on the stack when the loop can enter it, and
/// the caller is saved; otherwise the call goes through `invoke` and its value is stored.
#[inline(always)]
pub(super) fn descend<'p>(prog: &'p Program, st: &mut State, cur: &mut Cursor<'p>, callee: Callee, at: u32, n: u16, dst: Reg) -> Result<(), Flow> {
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
pub(super) fn tail<'p>(prog: &'p Program, st: &mut State, cur: &mut Cursor<'p>, mark: usize, callee: Callee, at: u32, n: u16) -> Result<Option<Boxed>, Flow> {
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
#[inline(always)]
pub(super) fn enter_frame(prog: &Program, st: &mut State, base: usize, args: &[Opnd], callee: Callee) -> Option<(u32, usize)> {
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
    if g.variadic {
        for &a in args {
            let v = read(&st.stack, base, a);
            st.stack.push(v);
        }
        let list = st.heap.list(&st.stack[start..]);
        st.stack.truncate(start);
        st.stack.push(list);
        if let Some(c) = closure {
            st.stack.extend_from_slice(st.heap.closure(c).captured);
        }
        frame_up(st, code, start);
        return Some((func, start));
    }
    let captured = closure.map_or(&[][..], |c| st.heap.closure(c).captured);
    let len = start + usize::from(code.konst) + code.consts.len();
    st.stack.reserve(len - start);
    let nil = st.nil();
    // SAFETY: the reserve above makes room for the whole frame; the arguments are slots of the
    // caller's frame at `base` (`Code::in_range`), below `start`. Every slot up to `len` is written
    // before the length covers it: the arguments and captures (which fit below `konst`, the
    // frame's layout), nil for the locals, then the constants.
    unsafe {
        let p = st.stack.as_mut_ptr();
        let caller = p.add(base);
        let mut q = p.add(start);
        for &a in args {
            q.write(*caller.add(usize::from(a)));
            q = q.add(1);
        }
        for &c in captured {
            q.write(c);
            q = q.add(1);
        }
        let locals_end = p.add(start + usize::from(code.konst));
        while q < locals_end {
            q.write(nil);
            q = q.add(1);
        }
        for &c in code.consts.iter() {
            q.write(c);
            q = q.add(1);
        }
        st.stack.set_len(len);
    }
    Some((func, start))
}

/// Calls `callee` through `invoke` on the arguments read from the frame at `base`: the slow path.
pub(super) fn invoke_args(prog: &Program, st: &mut State, base: usize, args: &[Opnd], callee: Callee) -> Result<Boxed, Flow> {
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
#[inline(always)]
pub(super) fn switch<'p>(prog: &'p Program, st: &mut State, cur: &mut Cursor<'p>, func: u32, base: usize) {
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
#[inline(always)]
pub(super) fn leave<'p>(prog: &'p Program, st: &mut State, cur: &mut Cursor<'p>, mark: usize, v: Boxed) -> Option<Boxed> {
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
pub(super) fn exit_tail(code: &Code, stack: &[Boxed], base: usize, callee: Callee, at: u32, n: u16) -> Flow {
    let values: Args = arguments(code, at, n).iter().map(|&a| read(stack, base, a)).collect();
    Box::new(Exit::Tail(callee, values))
}

