//! The primitives that return a code (`vm/wire.rs`): the entry each one's row names. It calls the
//! Rust method the runtime also calls, and encodes its `Option` or `Result` as the code and slot the
//! printed calls and the Cranelift printer read.

use crate::heap::func::Func;
use crate::heap::str::Str;
use crate::heap::table::Grow;
use crate::value::Value;
use crate::vm::Vm;
use crate::vm::arith::{Arith, Order};
use crate::vm::site::Site;
use crate::vm::wire::{Out, Wire};

impl Vm {
    #[inline(always)]
    pub(crate) extern "rust-preserve-none" fn js_alloc_prim(&mut self, ctor: Value, mts: Value, out: *mut Out) -> u64 {
        self.js_alloc(ctor, mts).put(out)
    }

    #[inline(always)]
    pub(crate) extern "rust-preserve-none" fn for_prep_prim(&mut self, base: *mut Value, a: usize, out: *mut Out) -> u64 {
        self.for_prep(base, a).put(out)
    }

    #[inline(always)]
    pub(crate) extern "rust-preserve-none" fn arith_prim(&mut self, op: Arith, a: Value, b: Value, out: *mut Out) -> u64 {
        self.arith(op, a, b).put(out)
    }

    #[inline(always)]
    pub(crate) extern "rust-preserve-none" fn js_to_i32_prim(&mut self, v: Value, out: *mut Out) -> u64 {
        self.js_to_i32(v).put(out)
    }

    #[inline(always)]
    pub(crate) extern "rust-preserve-none" fn equal_prim(&mut self, a: Value, b: Value, out: *mut Out) -> u64 {
        self.equal(a, b).put(out)
    }

    #[inline(always)]
    pub(crate) extern "rust-preserve-none" fn order_prim(&mut self, ord: Order, a: Value, b: Value, out: *mut Out) -> u64 {
        self.order(ord, a, b).put(out)
    }

    #[inline(always)]
    pub(crate) extern "rust-preserve-none" fn index_str_prim(&mut self, t: Value, key: *mut Str, s: *mut Site, cell: *mut u64, out: *mut Out) -> u64 {
        self.index_str(t, key, s, cell).put(out)
    }

    #[inline(always)]
    pub(crate) extern "rust-preserve-none" fn set_field_prim(&mut self, t: Value, key: *mut Str, v: Value, s: *mut Site, out: *mut Out) -> u64 {
        self.set_field(t, key, v, s).put(out)
    }

    #[inline(always)]
    pub(crate) extern "rust-preserve-none" fn index_prim(&mut self, t: Value, k: Value, out: *mut Out) -> u64 {
        self.index(t, k).put(out)
    }

    #[inline(always)]
    pub(crate) extern "rust-preserve-none" fn newindex_prim(&mut self, t: Value, k: Value, v: Value, grow: Grow, out: *mut Out) -> u64 {
        self.newindex(t, k, v, grow).put(out)
    }

    #[inline(always)]
    pub(crate) extern "rust-preserve-none" fn len_prim(&mut self, v: Value, out: *mut Out) -> u64 {
        self.len(v).put(out)
    }

    #[inline(always)]
    pub(crate) extern "rust-preserve-none" fn concat_regs_prim(&mut self, base: *mut Value, b: usize, c: usize, out: *mut Out) -> u64 {
        self.concat_regs(base, b, c).put(out)
    }

    #[inline(always)]
    pub(crate) extern "rust-preserve-none" fn vararg_prim(&mut self, base: *mut Value, a: usize, c: usize, out: *mut Out) -> u64 {
        self.vararg(base, a, c).put(out)
    }

    #[inline(always)]
    pub(crate) extern "rust-preserve-none" fn call_lua_prim(&mut self, next: *const u64, fp: *mut Func, func: *mut Value, nargs: usize, want: i32, out: *mut Out) -> u64 {
        self.call_lua(next, fp, func, nargs, want).put(out)
    }

    #[inline(always)]
    pub(crate) extern "rust-preserve-none" fn invoke_prim(&mut self, next: *const u64, base: *mut Value, func: *mut Value, nargs: usize, want: i32, out: *mut Out) -> u64 {
        self.invoke(next, base, func, nargs, want).put(out)
    }

    #[inline(always)]
    pub(crate) extern "rust-preserve-none" fn tail_prim(&mut self, next: *const u64, base: *mut Value, func: *mut Value, nargs: usize, out: *mut Out) -> u64 {
        self.tail(next, base, func, nargs).put(out)
    }

    #[inline(always)]
    pub(crate) extern "rust-preserve-none" fn tfor_call_prim(&mut self, next: *const u64, base: *mut Value, a: usize, c: usize, out: *mut Out) -> u64 {
        self.tfor_call(next, base, a, c).put(out)
    }

    #[inline(always)]
    pub(crate) extern "rust-preserve-none" fn ret_frame_prim(&mut self, base: *mut Value, src: *const Value, n: usize, out: *mut Out) -> u64 {
        self.ret_frame(base, src, n).put(out)
    }
}
