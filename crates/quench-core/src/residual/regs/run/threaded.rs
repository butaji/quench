//! The threaded loop: every opcode is a handler that does its work and jumps straight to the
//! handler of the next instruction (`become`, a sibling call that is a jump), with the program
//! counter and the frame in machine registers (`rust-preserve-none` keeps them there across the
//! jump). There is no central `match`: dispatch is one load of the opcode byte, one load from the
//! handler table and one indirect jump.
//!
//! The handlers share one signature, so a handler that cannot finish in registers (a call, a
//! return, an allocation, an escape) writes the cursor back (`frame`), runs the frame operation,
//! and reloads the registers from the cursor. A fault ends the chain with `Err`, which `run`
//! handles as before.

use super::super::binary::{bin, op};
use super::super::heap_ops::heap_ins;
use super::super::{Ins, Opnd};
use super::{Cursor, binop_cold, frame_ins, machine::Machine};
use crate::repr::word::Boxed;
use crate::residual::counters;
use crate::residual::exec::{Program, State, Step, maybe_collect};
use crate::residual::row::test_inline;

/// What a handler reads besides its registers. The references are raw because the handler type
/// cannot name the loop's lifetimes; each is valid for the whole chain (`exec`).
pub(super) struct Vm {
    prog: *const Program,
    st: *mut State,
    cur: *mut Cursor<'static>,
    mark: usize,
    ins0: *const Ins,
    falsy: [Boxed; 2],
}

type Handler = extern "rust-preserve-none" fn(&mut Vm, *const Ins, *mut Boxed) -> Step;

impl Vm {
    #[inline(always)]
    fn prog(&self) -> &'static Program {
        // SAFETY: the program outlives the chain (`Vm`).
        unsafe { &*self.prog }
    }
    #[inline(always)]
    fn st(&mut self) -> &mut State {
        // SAFETY: the chain has the only use of the state while it runs (`Vm`).
        unsafe { &mut *self.st }
    }
    #[inline(always)]
    fn cur(&mut self) -> &mut Cursor<'static> {
        // SAFETY: as `st`.
        unsafe { &mut *self.cur }
    }
}

/// The opcode of an instruction: its discriminant, the first byte (`Ins` is `repr(u8)`).
#[inline(always)]
const fn opcode(ins: *const Ins) -> usize {
    // SAFETY: `ins` points to an instruction, whose first byte is its discriminant.
    unsafe { *ins.cast::<u8>() as usize }
}

/// Reads operand `o` of the frame at `fp` (see `Machine::get`).
#[inline(always)]
fn get(fp: *mut Boxed, o: Opnd) -> Boxed {
    // SAFETY: the code names only slots of its frame (`Code::in_range`).
    unsafe { *fp.add(usize::from(o)) }
}

#[inline(always)]
fn set(fp: *mut Boxed, d: u16, v: Boxed) {
    // SAFETY: as `get`.
    unsafe { *fp.add(usize::from(d)) = v }
}

/// Jumps to the handler of the instruction at `pc`, counting it first when `COUNT`.
macro_rules! next {
    ($vm:expr, $pc:expr, $fp:expr) => {{
        let (pc, fp): (*const Ins, *mut Boxed) = ($pc, $fp);
        if COUNT {
            let (func, code) = ($vm.cur().func, $vm.cur().code);
            // SAFETY: `pc` is an instruction of the running code (`Code::in_range`).
            counters::note(&mut $vm.st().counts, func, code, unsafe { *pc });
        }
        // SAFETY: an opcode is a discriminant of `Ins`, an index of the table.
        let h = unsafe { *Table::<COUNT>::HANDLERS.get_unchecked(opcode(pc)) };
        become h($vm, pc, fp)
    }};
}

/// The instruction at `pc` as the variant the handler was chosen for.
macro_rules! this {
    ($pc:expr, $pat:pat => $e:expr) => {{
        // SAFETY: the table chose this handler by the instruction's opcode.
        match unsafe { *$pc } {
            $pat => $e,
            _ => unsafe { std::hint::unreachable_unchecked() },
        }
    }};
}

/// `this!` on an instruction already read.
macro_rules! pick {
    ($ins:expr, $pat:pat => $e:expr) => {{
        match $ins {
            $pat => $e,
            // SAFETY: the table chose this handler by the instruction's opcode.
            _ => unsafe { std::hint::unreachable_unchecked() },
        }
    }};
}

/// A handler that computes one value into a slot: `$f` maps the instruction to its destination
/// and value (or a fault).
macro_rules! value {
    ($name:ident, |$vm:ident, $ins:ident, $fp:ident| $body:expr) => {
        extern "rust-preserve-none" fn $name<const COUNT: bool>($vm: &mut Vm, pc: *const Ins, $fp: *mut Boxed) -> Step {
            // SAFETY: as `this`.
            let $ins: Ins = unsafe { *pc };
            let (d, v) = $body?;
            set($fp, d, v);
            // SAFETY: a value instruction is not the last of its code (`Code::in_range`).
            next!($vm, unsafe { pc.add(1) }, $fp)
        }
    };
}

value!(mov, |vm, ins, fp| pick!(ins, Ins::Mov { dst, src } => Ok::<_, crate::residual::exec::Flow>((dst, get(fp, src)))));
value!(add, |vm, ins, fp| pick!(ins, Ins::Add(a) => { let code = vm.cur().code; bin::<op::Add>(vm.prog(), code, vm.st(), a, |o| get(fp, o)) }));
value!(sub, |vm, ins, fp| pick!(ins, Ins::Sub(a) => { let code = vm.cur().code; bin::<op::Sub>(vm.prog(), code, vm.st(), a, |o| get(fp, o)) }));
value!(mul, |vm, ins, fp| pick!(ins, Ins::Mul(a) => { let code = vm.cur().code; bin::<op::Mul>(vm.prog(), code, vm.st(), a, |o| get(fp, o)) }));
value!(lt, |vm, ins, fp| pick!(ins, Ins::Lt(a) => { let code = vm.cur().code; bin::<op::Lt>(vm.prog(), code, vm.st(), a, |o| get(fp, o)) }));
value!(le, |vm, ins, fp| pick!(ins, Ins::Le(a) => { let code = vm.cur().code; bin::<op::Le>(vm.prog(), code, vm.st(), a, |o| get(fp, o)) }));
value!(eq, |vm, ins, fp| pick!(ins, Ins::Eq(a) => { let code = vm.cur().code; bin::<op::Eq>(vm.prog(), code, vm.st(), a, |o| get(fp, o)) }));
value!(heap, |vm, ins, fp| heap_ins(&mut vm.st().heap, ins, |o| get(fp, o)));

extern "rust-preserve-none" fn jump<const COUNT: bool>(vm: &mut Vm, pc: *const Ins, fp: *mut Boxed) -> Step {
    let to = this!(pc, Ins::Jump { to } => to as usize);
    // SAFETY: `pc` and `ins0` are in the same code.
    if to <= unsafe { pc.offset_from(vm.ins0) } as usize {
        let prog = vm.prog();
        maybe_collect(prog, vm.st());
    }
    // SAFETY: a jump target is an instruction (`Code::in_range`).
    next!(vm, unsafe { vm.ins0.add(to) }, fp)
}

extern "rust-preserve-none" fn branch<const COUNT: bool>(vm: &mut Vm, pc: *const Ins, fp: *mut Boxed) -> Step {
    let (c, to) = this!(pc, Ins::Branch { c, to } => (c, to));
    // SAFETY: the target is an instruction, and a branch is not the last one (`Code::in_range`).
    let next = if vm.falsy.contains(&get(fp, c)) { unsafe { vm.ins0.add(to as usize) } } else { unsafe { pc.add(1) } };
    next!(vm, next, fp)
}

extern "rust-preserve-none" fn cmp_branch<const COUNT: bool>(vm: &mut Vm, pc: *const Ins, fp: *mut Boxed) -> Step {
    let (op, row, a, b, to) = this!(pc, Ins::CmpBranch { op, row, a, b, to } => (op, row, a, b, to));
    let (x, y) = (get(fp, a), get(fp, b));
    let c = match test_inline(op, x, y) {
        Some(c) => c,
        None => {
            let code = vm.cur().code;
            let v = binop_cold(vm.prog(), code, vm.st(), op, row, x, y)?;
            !vm.falsy.contains(&v)
        }
    };
    // SAFETY: as `branch`.
    let next = if c { unsafe { pc.add(1) } } else { unsafe { vm.ins0.add(to as usize) } };
    next!(vm, next, fp)
}

/// Calls, returns, allocation and escapes: the cursor is written back, the frame operation runs,
/// and the registers are reloaded from the cursor it left.
extern "rust-preserve-none" fn frame<const COUNT: bool>(vm: &mut Vm, pc: *const Ins, _: *mut Boxed) -> Step {
    // SAFETY: as `this`; `pc` and `ins0` are in the same code.
    let (ins, at) = unsafe { (*pc, pc.offset_from(vm.ins0) as usize) };
    vm.cur().pc = at + 1;
    let (prog, mark) = (vm.prog(), vm.mark);
    // SAFETY: as `Vm`; the state and the cursor are distinct.
    let (st, cur) = unsafe { (&mut *vm.st, &mut *vm.cur) };
    if let Some(v) = frame_ins(prog, st, cur, mark, ins)? {
        return Ok(v);
    }
    let m = Machine::load(st, cur);
    vm.ins0 = m.ins0();
    next!(vm, m.pc(), m.fp())
}

/// The handler of each opcode, by discriminant (declaration order of `Ins`).
struct Table<const COUNT: bool>;

impl<const COUNT: bool> Table<COUNT> {
    const HANDLERS: [Handler; OPCODES] = [
        mov::<COUNT>, add::<COUNT>, sub::<COUNT>, mul::<COUNT>, lt::<COUNT>, le::<COUNT>, eq::<COUNT>,
        heap::<COUNT>, heap::<COUNT>, heap::<COUNT>, heap::<COUNT>, heap::<COUNT>, heap::<COUNT>, heap::<COUNT>, heap::<COUNT>,
        heap::<COUNT>, heap::<COUNT>, heap::<COUNT>, heap::<COUNT>,
        frame::<COUNT>, frame::<COUNT>, frame::<COUNT>, frame::<COUNT>, frame::<COUNT>, frame::<COUNT>,
        jump::<COUNT>, branch::<COUNT>, cmp_branch::<COUNT>,
        frame::<COUNT>, frame::<COUNT>, frame::<COUNT>, frame::<COUNT>,
    ];
}

/// The number of opcodes: `Ins`'s variants, the last one's discriminant plus one.
const OPCODES: usize = opcode(&Ins::Abort { src: 0 }) + 1;

/// Runs the chain from the cursor until the run's frame returns or a fault leaves it.
pub(super) fn exec<const COUNT: bool>(prog: &Program, st: &mut State, cur: &mut Cursor, mark: usize) -> Step {
    let m = Machine::load(st, cur);
    let falsy = st.falsy();
    let mut vm = Vm {
        prog,
        st,
        cur: (cur as *mut Cursor).cast::<Cursor<'static>>(),
        mark,
        ins0: m.ins0(),
        falsy,
    };
    let (pc, fp) = (m.pc(), m.fp());
    if COUNT {
        let (func, code) = (vm.cur().func, vm.cur().code);
        // SAFETY: `pc` is an instruction of the running code.
        counters::note(&mut vm.st().counts, func, code, unsafe { *pc });
    }
    // SAFETY: as `next!`.
    let h = unsafe { *Table::<COUNT>::HANDLERS.get_unchecked(opcode(pc)) };
    h(&mut vm, pc, fp)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each opcode's handler is the one its variant needs: the table follows `Ins`'s order.
    #[test]
    fn table_follows_ins() {
        assert_eq!(opcode(&Ins::Mov { dst: 0, src: 0 }), 0);
        assert_eq!(opcode(&Ins::Jump { to: 0 }), 25);
        assert_eq!(opcode(&Ins::Abort { src: 0 }), OPCODES - 1);
        assert_eq!(OPCODES, 32);
    }
}
