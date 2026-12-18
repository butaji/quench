//! The threaded loop: every opcode is a handler that does its work and jumps straight to the
//! handler of the next instruction (`become`: a tail call, compiled to a jump), with the program
//! counter, the frame base and the constants in machine registers (`rust-preserve-none` keeps them
//! there across the jump). Dispatch is one load of the opcode byte, one load from the handler table
//! and one indirect jump. An error ends the chain with `Status::Error` (the value in `Vm::err`); the
//! return of a boundary frame ends it with `Status::Done`.

use super::Vm;
use super::ops::*;
use crate::op::{COUNT, Ins, Op};
use crate::value::Value;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Status {
    Done,
    Error,
}

pub type Handler = extern "rust-preserve-none" fn(&mut Vm, *const Ins, *mut Value, *const Value) -> Status;

/// Jumps to the handler of the instruction at `pc`.
macro_rules! dispatch {
    ($vm:expr, $pc:expr, $base:expr, $k:expr) => {{
        let (pc, base, k): (*const $crate::op::Ins, *mut $crate::value::Value, *const $crate::value::Value) = ($pc, $base, $k);
        // SAFETY: loaded code has only valid opcodes (`Fun::load`), and every frame's code ends
        // in a return, so `pc` is an instruction.
        let h = unsafe { *$crate::vm::run::HANDLERS.get_unchecked((*pc).code() as usize) };
        become h($vm, pc, base, k)
    }};
}
pub(crate) use dispatch;

/// Continues at `next` (from a frame operation) or ends the chain with the error.
macro_rules! resume {
    ($vm:expr, $r:expr) => {{
        match $r {
            Ok((pc, base, k)) => $crate::vm::run::dispatch!($vm, pc, base, k),
            Err(()) => return $crate::vm::run::Status::Error,
        }
    }};
}
pub(crate) use resume;

const fn handler(op: Op) -> Handler {
    match op {
        Op::Move => op_move,
        Op::LoadK => op_loadk,
        Op::LoadI => op_loadi,
        Op::LoadNil => op_loadnil,
        Op::LoadBool => op_loadbool,
        Op::GetUpval => op_getupval,
        Op::SetUpval => op_setupval,
        Op::GetGlobal => op_getglobal,
        Op::SetGlobal => op_setglobal,
        Op::GetField => op_getfield,
        Op::SetField => op_setfield,
        Op::GetIndex => op_getindex,
        Op::SetIndex => op_setindex,
        Op::GetIndexI => op_getindexi,
        Op::SetIndexI => op_setindexi,
        Op::SelfOp => op_self,
        Op::NewTable => op_newtable,
        Op::SetList => op_setlist,
        Op::Add => op_add,
        Op::Sub => op_sub,
        Op::Mul => op_mul,
        Op::Div => op_div,
        Op::IDiv => op_idiv,
        Op::Mod => op_mod,
        Op::Pow => op_pow,
        Op::AddI => op_addi,
        Op::AddK => op_addk,
        Op::SubK => op_subk,
        Op::MulK => op_mulk,
        Op::ModK => op_modk,
        Op::BAnd => op_band,
        Op::BOr => op_bor,
        Op::BXor => op_bxor,
        Op::Shl => op_shl,
        Op::Shr => op_shr,
        Op::Unm => op_unm,
        Op::BNot => op_bnot,
        Op::Not => op_not,
        Op::Len => op_len,
        Op::Concat => op_concat,
        Op::Jeq => op_jeq,
        Op::Jlt => op_jlt,
        Op::Jle => op_jle,
        Op::JeqK => op_jeqk,
        Op::JeqI => op_jeqi,
        Op::JltI => op_jlti,
        Op::JleI => op_jlei,
        Op::JgtI => op_jgti,
        Op::JgeI => op_jgei,
        Op::Test => op_test,
        Op::TestSet => op_testset,
        Op::Jmp => op_jmp,
        Op::Call => op_call,
        Op::TailCall => op_tailcall,
        Op::Return => op_return,
        Op::Return0 => op_return0,
        Op::Return1 => op_return1,
        Op::ForPrep => op_forprep,
        Op::ForLoop => op_forloop,
        Op::TForPrep => op_tforprep,
        Op::TForCall => op_tforcall,
        Op::TForLoop => op_tforloop,
        Op::Closure => op_closure,
        Op::VarArg => op_vararg,
        Op::Close => op_close,
    }
}

/// The handler of each opcode, derived from `handler` (exhaustive over `Op`).
pub static HANDLERS: [Handler; COUNT] = {
    let mut t = [op_move as Handler; COUNT];
    let mut i = 0;
    while i < COUNT {
        t[i] = match Op::from_u8(i as u8) {
            Some(op) => handler(op),
            None => unreachable!(),
        };
        i += 1;
    }
    t
};

/// Runs the chain from the running frame's saved pc until a boundary frame returns or an error.
pub(crate) fn execute(vm: &mut Vm) -> Status {
    // SAFETY: the running frame is live, and is a Lua frame (pushed by `push_lua`).
    let (pc, base, k) = unsafe { ((*vm.ci).pc, (*vm.ci).base, (*vm.ci).k) };
    // SAFETY: as `dispatch!`.
    let h = unsafe { *HANDLERS.get_unchecked((*pc).code() as usize) };
    h(vm, pc, base, k)
}
