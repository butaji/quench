//! The threaded loop: every opcode is a handler that does its work and jumps straight to the
//! handler of the next cell (`become`: a tail call, compiled to a jump), with the program counter
//! and the frame base in machine registers (`rust-preserve-none` keeps them there across the jump).
//! Dispatch is one load of the cell's handler address and one indirect jump (`code.rs`). An error ends the chain with `Status::Error` (the value in `Vm::err`); the
//! return of a boundary frame ends it with `Status::Done`.

use super::Vm;
use super::ops::handler;
use crate::op::{COUNT, Op};
use crate::value::Value;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Status {
    Done,
    Error,
}

/// A handler: the VM, the cell it runs (`code.rs`) and the frame's base.
pub type Handler = extern "rust-preserve-none" fn(&mut Vm, *const u64, *mut Value) -> Status;

/// Jumps to the handler of the cell at `pc`.
macro_rules! dispatch {
    ($vm:expr, $pc:expr, $base:expr) => {{
        let (pc, base): (*const u64, *mut $crate::value::Value) = ($pc, $base);
        #[cfg(feature = "prof")]
        // SAFETY: as below.
        $crate::vm::prof::count(unsafe { *pc }, base);
        // SAFETY: every frame runs translated code, whose cells start with their handler.
        let h = unsafe { std::mem::transmute::<u64, $crate::vm::run::Handler>(*pc) };
        become h($vm, pc, base)
    }};
}
pub(crate) use dispatch;

/// The handler of each opcode, derived from `ops::handler` (exhaustive over `Op`).
pub static HANDLERS: [Handler; COUNT] = {
    let mut t = [handler(Op::Move); COUNT];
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
    let (pc, base) = unsafe { ((*vm.ci).pc, (*vm.ci).base) };
    // SAFETY: as `dispatch!`.
    let h = unsafe { std::mem::transmute::<u64, Handler>(*pc) };
    #[cfg(feature = "clif")]
    if let Some(enter) = super::clif::enter_fn() {
        return enter(vm, pc, base);
    }
    #[cfg(feature = "prof")]
    super::prof::count(h as usize as u64, base);
    h(vm, pc, base)
}
