//! Closures, mutable upvalue boxes, and uniform dynamic call dispatch.

use crate::abi::*;
use crate::gc;

pub type UniformFn = unsafe extern "C" fn(u64, usize, *const u64) -> u64;

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_upval_new(val: u64) -> u64 {
    let mark = unsafe { gc::root_mark() };
    unsafe { gc::root_push(val) };
    let ptr = unsafe { gc::alloc_bytes(UPVAL_SIZE) };
    let cur = unsafe { *mark };
    unsafe {
        *(ptr.add(UPVAL_HDR_OFF) as *mut u64) = make_hdr(KIND_UPVAL, 0, 0);
        *(ptr.add(UPVAL_VAL_OFF) as *mut u64) = cur;
        gc::root_restore(mark);
    }
    (ptr as u64 & PAYLOAD_MASK) | TAG_OBJ_BASE
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_closure_new(fn_ptr: u64, arity: u16, env_len: usize) -> u64 {
    let size = CLOSURE_ENV_OFF + env_len * PTR_ALIGN;
    let ptr = unsafe { gc::alloc_bytes(size) };
    unsafe {
        *(ptr.add(CLOSURE_HDR_OFF) as *mut u64) = make_hdr(KIND_CLOSURE, arity, env_len as u64);
        *(ptr.add(CLOSURE_FN_OFF) as *mut u64) = fn_ptr;
    }
    let mut i = 0;
    while i < env_len {
        unsafe { *(ptr.add(CLOSURE_ENV_OFF + i * PTR_ALIGN) as *mut u64) = VAL_NIL };
        i += 1;
    }
    (ptr as u64 & PAYLOAD_MASK) | TAG_FN_BASE
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_closure_set_env(closure: u64, idx: usize, val: u64) {
    let ptr = (closure & PAYLOAD_MASK) as *mut u8;
    unsafe { *(ptr.add(CLOSURE_ENV_OFF + idx * PTR_ALIGN) as *mut u64) = val };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_call(callee: u64, nargs: usize, args: *const u64) -> u64 {
    if tag_of(callee) != TAG_FN {
        unsafe { crate::stdlib::raise_msg(b"attempt to call a non-function value") };
    }
    let ptr = (callee & PAYLOAD_MASK) as *const u8;
    let fn_addr = unsafe { *(ptr.add(CLOSURE_FN_OFF) as *const u64) };
    let fun: UniformFn = unsafe { core::mem::transmute(fn_addr) };
    unsafe { fun(callee, nargs, args) }
}
