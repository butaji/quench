//! Specialized unboxed packed arrays (`ByteBool`, `Int64`, `Float64`, `Val`).

use core::arch::asm;

use crate::abi::*;
use crate::gc;
use crate::sys;
use crate::val::to_i64_checked;

const MIN_ARR_CAP: usize = 4;
const MIN_BYTE_ARR_CAP: usize = 64;
const GROW_FACTOR: usize = 2;

#[inline]
pub fn elem_size(kind: u16) -> usize {
    if kind == ARR_BYTE_BOOL { 1 } else { PTR_ALIGN }
}

unsafe fn alloc_backing_uninit(kind: u16, cap: usize) -> *mut u8 {
    let slots = cap + 1;
    let is_vals = kind == ARR_VAL || kind == ARR_SIZED_VAL;
    let sub = if is_vals { RAW_SUB_VALS } else { RAW_SUB_BYTES };
    let meta = if is_vals { slots } else { slots * elem_size(kind) };
    let bytes = RAW_BUF_DATA_OFF + slots * elem_size(kind);
    let raw = unsafe { gc::alloc_bytes(bytes) };
    unsafe {
        *(raw.add(RAW_BUF_HDR_OFF) as *mut u64) = make_hdr(KIND_RAW_BUF, sub, meta as u64);
        raw.add(RAW_BUF_DATA_OFF)
    }
}

unsafe fn alloc_backing(kind: u16, cap: usize) -> *mut u8 {
    let data = unsafe { alloc_backing_uninit(kind, cap) };
    unsafe { init_backing(kind, data, cap + 1) };
    data
}

unsafe fn init_backing(kind: u16, data: *mut u8, slots: usize) {
    match kind {
        ARR_BYTE_BOOL => unsafe { sys::memset(data.cast(), 0, slots); },
        ARR_INT64 => fill_u64(data as *mut u64, slots, INT_NIL_SENTINEL as u64),
        _ => fill_u64(data as *mut u64, slots, VAL_NIL),
    }
}

fn fill_u64(mut ptr: *mut u64, mut count: usize, word: u64) {
    if count == 0 {
        return;
    }
    unsafe {
        asm!(
            "rep stosq",
            inout("rdi") ptr,
            inout("rcx") count,
            in("rax") word,
            options(nostack),
        );
    }
    let _ = (ptr, count);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_arr_new(kind: u16, cap: usize) -> u64 {
    let id = unsafe { gc::next_obj_id() };
    let arr = unsafe { gc::alloc_bytes(ARR_SIZE) };
    let init_len = if kind == ARR_SIZED_VAL { INT_NIL_SENTINEL } else { 0 };
    unsafe {
        *(arr.add(ARR_HDR_OFF) as *mut u64) = make_hdr(KIND_ARR, kind, id);
        *(arr.add(ARR_DATA_OFF) as *mut u64) = 0;
        *(arr.add(ARR_CAP_OFF) as *mut u64) = 0;
        *(arr.add(ARR_LEN_OFF) as *mut i64) = init_len;
    }
    let tagged = (arr as u64 & PAYLOAD_MASK) | TAG_ARR_BASE;
    if kind == ARR_SIZED_VAL && cap == 0 {
        return tagged;
    }
    let min_cap = if kind == ARR_BYTE_BOOL { MIN_BYTE_ARR_CAP } else { MIN_ARR_CAP };
    let init_cap = cap.max(min_cap);
    let mark = unsafe { gc::root_mark() };
    unsafe { gc::root_push(tagged) };
    let data = unsafe { alloc_backing(kind, init_cap) };
    unsafe {
        let cur = ((*mark) & PAYLOAD_MASK) as *mut u8;
        *(cur.add(ARR_DATA_OFF) as *mut *mut u8) = data;
        *(cur.add(ARR_CAP_OFF) as *mut u64) = init_cap as u64;
        let res = *mark;
        gc::root_restore(mark);
        res
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_sized_arr_new(init_cap: usize, n_val: i64) -> u64 {
    let id = unsafe { gc::next_obj_id() };
    let arr = unsafe { gc::alloc_bytes(ARR_SIZE) };
    unsafe {
        *(arr.add(ARR_HDR_OFF) as *mut u64) = make_hdr(KIND_ARR, ARR_SIZED_VAL, id);
        *(arr.add(ARR_DATA_OFF) as *mut u64) = 0;
        *(arr.add(ARR_CAP_OFF) as *mut u64) = 0;
        *(arr.add(ARR_LEN_OFF) as *mut i64) = n_val;
    }
    let tagged = (arr as u64 & PAYLOAD_MASK) | TAG_ARR_BASE;
    if init_cap == 0 {
        return tagged;
    }
    let mark = unsafe { gc::root_mark() };
    unsafe { gc::root_push(tagged) };
    let data = unsafe { alloc_backing(ARR_SIZED_VAL, init_cap) };
    unsafe {
        let cur = ((*mark) & PAYLOAD_MASK) as *mut u8;
        *(cur.add(ARR_DATA_OFF) as *mut *mut u8) = data;
        *(cur.add(ARR_CAP_OFF) as *mut u64) = init_cap as u64;
        let res = *mark;
        gc::root_restore(mark);
        res
    }
}

#[inline]
unsafe fn arr_ptr(v: u64) -> *mut u8 {
    (v & PAYLOAD_MASK) as *mut u8
}

#[inline]
unsafe fn arr_kind(ptr: *const u8) -> u16 {
    hdr_sub(unsafe { *(ptr.add(ARR_HDR_OFF) as *const u64) })
}

unsafe fn ensure_cap(arr_slot: *mut u64, idx: usize) -> *mut u8 {
    let cur = unsafe { arr_ptr(*arr_slot) };
    let cap = unsafe { *(cur.add(ARR_CAP_OFF) as *const u64) } as usize;
    let old_data = unsafe { *(cur.add(ARR_DATA_OFF) as *const *const u8) };
    if !old_data.is_null() && idx <= cap {
        return cur;
    }
    let kind = unsafe { arr_kind(cur) };
    let min_cap = match kind {
        ARR_BYTE_BOOL => MIN_BYTE_ARR_CAP,
        ARR_SIZED_VAL => 2,
        _ => MIN_ARR_CAP,
    };
    let mut new_cap = cap.max(min_cap);
    while new_cap < idx {
        new_cap *= GROW_FACTOR;
    }
    let new_data = unsafe { alloc_backing_uninit(kind, new_cap) };
    let cur = unsafe { arr_ptr(*arr_slot) };
    let old_data = unsafe { *(cur.add(ARR_DATA_OFF) as *const *const u8) };
    if !old_data.is_null() {
        let old_bytes = (cap + 1) * elem_size(kind);
        unsafe {
            sys::memcpy(new_data.cast(), old_data.cast(), old_bytes);
            init_backing(kind, new_data.add(old_bytes), new_cap - cap);
        }
    } else {
        unsafe { init_backing(kind, new_data, new_cap + 1) };
    }
    unsafe {
        *(cur.add(ARR_DATA_OFF) as *mut *mut u8) = new_data;
        *(cur.add(ARR_CAP_OFF) as *mut u64) = new_cap as u64;
    }
    cur
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_arr_get_byte(arr: u64, idx: i64) -> u64 {
    let cur = unsafe { arr_ptr(arr) };
    let cap = unsafe { *(cur.add(ARR_CAP_OFF) as *const i64) };
    let data = unsafe { *(cur.add(ARR_DATA_OFF) as *const *const u8) };
    if data.is_null() || idx < 0 || idx > cap {
        return VAL_NIL;
    }
    match unsafe { *data.add(idx as usize) } {
        BYTE_FALSE => VAL_FALSE,
        BYTE_TRUE => VAL_TRUE,
        _ => VAL_NIL,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_arr_set_byte(arr: u64, idx: i64, val: u64) {
    if idx < 0 {
        return;
    }
    let mark = unsafe { gc::root_mark() };
    unsafe { gc::root_push(arr) };
    let cur = unsafe { ensure_cap(mark, idx as usize) };
    let data = unsafe { *(cur.add(ARR_DATA_OFF) as *const *mut u8) };
    let byte = if val == VAL_NIL {
        BYTE_NIL
    } else if is_truthy(val) {
        BYTE_TRUE
    } else {
        BYTE_FALSE
    };
    unsafe {
        *data.add(idx as usize) = byte;
        update_arr_len(cur, idx, byte != BYTE_NIL);
        gc::root_restore(mark);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_arr_fill_byte(arr: u64, start: i64, stop: i64, bval: u8) {
    if stop < start || start < 0 {
        return;
    }
    let mark = unsafe { gc::root_mark() };
    unsafe { gc::root_push(arr) };
    let cur = unsafe { ensure_cap(mark, stop as usize) };
    let data = unsafe { *(cur.add(ARR_DATA_OFF) as *const *mut u8) };
    let count = (stop - start + 1) as usize;
    unsafe {
        sys::memset(data.add(start as usize).cast(), bval as i32, count);
        let len = *(cur.add(ARR_LEN_OFF) as *const i64);
        if bval != BYTE_NIL && start <= len + 1 && stop > len {
            *(cur.add(ARR_LEN_OFF) as *mut i64) = stop;
        }
        gc::root_restore(mark);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_arr_get_i64(arr: u64, idx: i64) -> u64 {
    let cur = unsafe { arr_ptr(arr) };
    let cap = unsafe { *(cur.add(ARR_CAP_OFF) as *const i64) };
    let data = unsafe { *(cur.add(ARR_DATA_OFF) as *const *const i64) };
    if data.is_null() || idx < 0 || idx > cap {
        return VAL_NIL;
    }
    let val = unsafe { *data.add(idx as usize) };
    if val == INT_NIL_SENTINEL { VAL_NIL } else { crate::string::box_int_or_float(val) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_arr_set_i64(arr: u64, idx: i64, val: u64) {
    if idx < 0 {
        return;
    }
    let mark = unsafe { gc::root_mark() };
    unsafe { gc::root_push(arr) };
    let raw_i = if val == VAL_NIL { INT_NIL_SENTINEL } else { to_i64_checked(val) };
    let cur = unsafe { ensure_cap(mark, idx as usize) };
    let data = unsafe { *(cur.add(ARR_DATA_OFF) as *const *mut i64) };
    unsafe {
        *data.add(idx as usize) = raw_i;
        update_arr_len(cur, idx, raw_i != INT_NIL_SENTINEL);
        gc::root_restore(mark);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_arr_get_f64(arr: u64, idx: i64) -> u64 {
    let cur = unsafe { arr_ptr(arr) };
    let cap = unsafe { *(cur.add(ARR_CAP_OFF) as *const i64) };
    let data = unsafe { *(cur.add(ARR_DATA_OFF) as *const *const u64) };
    if data.is_null() || idx < 0 || idx > cap {
        return VAL_NIL;
    }
    unsafe { *data.add(idx as usize) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_arr_set_f64(arr: u64, idx: i64, val: u64) {
    if idx < 0 {
        return;
    }
    let mark = unsafe { gc::root_mark() };
    unsafe {
        gc::root_push(arr);
        gc::root_push(val);
    }
    let cur = unsafe { ensure_cap(mark, idx as usize) };
    let cur_val = unsafe { *mark.add(1) };
    let bits = if cur_val == VAL_NIL { VAL_NIL } else { crate::val::to_f64_checked(cur_val).to_bits() };
    let data = unsafe { *(cur.add(ARR_DATA_OFF) as *const *mut u64) };
    unsafe {
        *data.add(idx as usize) = bits;
        update_arr_len(cur, idx, cur_val != VAL_NIL);
        gc::root_restore(mark);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_arr_get_val(arr: u64, idx: i64) -> u64 {
    let cur = unsafe { arr_ptr(arr) };
    let cap = unsafe { *(cur.add(ARR_CAP_OFF) as *const i64) };
    let data = unsafe { *(cur.add(ARR_DATA_OFF) as *const *const u64) };
    if data.is_null() || idx < 0 || idx > cap {
        return VAL_NIL;
    }
    unsafe { *data.add(idx as usize) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_arr_set_val(arr: u64, idx: i64, val: u64) {
    if idx < 0 {
        return;
    }
    let mark = unsafe { gc::root_mark() };
    unsafe {
        gc::root_push(arr);
        gc::root_push(val);
    }
    let cur = unsafe { ensure_cap(mark, idx as usize) };
    let cur_val = unsafe { *mark.add(1) };
    let data = unsafe { *(cur.add(ARR_DATA_OFF) as *const *mut u64) };
    unsafe {
        *data.add(idx as usize) = cur_val;
        if arr_kind(cur) != ARR_SIZED_VAL {
            update_arr_len(cur, idx, cur_val != VAL_NIL);
        }
        gc::root_restore(mark);
    }
}

#[inline]
unsafe fn update_arr_len(cur: *mut u8, idx: i64, present: bool) {
    let len = unsafe { *(cur.add(ARR_LEN_OFF) as *const i64) };
    if present {
        if idx == len + 1 {
            unsafe { *(cur.add(ARR_LEN_OFF) as *mut i64) = idx };
        } else if idx > len + 1 {
            unsafe { *(cur.add(ARR_LEN_OFF) as *mut i64) = -1 };
        }
    } else if idx >= 1 && idx <= len {
        unsafe { *(cur.add(ARR_LEN_OFF) as *mut i64) = -1 };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_arr_len(arr: u64) -> i64 {
    let cur = unsafe { arr_ptr(arr) };
    let cap = unsafe { *(cur.add(ARR_CAP_OFF) as *const i64) };
    let data = unsafe { *(cur.add(ARR_DATA_OFF) as *const *const u8) };
    if data.is_null() {
        return 0;
    }
    if unsafe { arr_kind(cur) } == ARR_SIZED_VAL {
        let mut hi = cap;
        while hi >= 1 && unsafe { is_elem_nil(cur, hi as usize) } {
            hi -= 1;
        }
        return hi;
    }
    let stored_len = unsafe { *(cur.add(ARR_LEN_OFF) as *const i64) };
    if stored_len >= 0 {
        return stored_len;
    }
    let mut hi = cap;
    while hi >= 1 && unsafe { is_elem_nil(cur, hi as usize) } {
        hi -= 1;
    }
    unsafe { *(cur.add(ARR_LEN_OFF) as *mut i64) = hi };
    hi
}

unsafe fn is_elem_nil(cur: *const u8, idx: usize) -> bool {
    let data = unsafe { *(cur.add(ARR_DATA_OFF) as *const *const u8) };
    match unsafe { arr_kind(cur) } {
        ARR_BYTE_BOOL => unsafe { *data.add(idx) == BYTE_NIL },
        ARR_INT64 => unsafe { *(data as *const i64).add(idx) == INT_NIL_SENTINEL },
        _ => unsafe { *(data as *const u64).add(idx) == VAL_NIL },
    }
}
