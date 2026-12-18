//! Lua strings: 1-byte ASCII singles, heap allocation, slicing, equality, and concatenation.

use crate::abi::*;
use crate::gc;
use crate::sys;

const ASCII_COUNT: usize = 256;
const SLICE_MIN_LEN: usize = 32;

#[repr(C)]
pub struct StaticByteStr {
    pub hdr: u64,
    pub len: u64,
    pub hash: u64,
    pub data: [u8; PTR_ALIGN],
}

const fn build_ascii_table() -> [StaticByteStr; ASCII_COUNT] {
    let mut table = [const {
        StaticByteStr {
            hdr: make_hdr(KIND_STR, STR_SUB_INLINE, 0),
            len: 1,
            hash: 0,
            data: [0; PTR_ALIGN],
        }
    }; ASCII_COUNT];
    let mut i = 0;
    while i < ASCII_COUNT {
        let b = i as u8;
        table[i].hash = fnv1a_hash(&[b]);
        table[i].data[0] = b;
        i += 1;
    }
    table
}

#[unsafe(no_mangle)]
pub static ASCII_SINGLES: [StaticByteStr; ASCII_COUNT] = build_ascii_table();
const _: () = assert!(core::mem::size_of::<StaticByteStr>() == STATIC_BYTE_STR_SIZE);

#[inline]
pub unsafe fn str_bytes(v: u64) -> (*const u8, usize) {
    let ptr = (v & PAYLOAD_MASK) as *const u8;
    let hdr = unsafe { *(ptr.add(STR_HDR_OFF) as *const u64) };
    let len = unsafe { *(ptr.add(STR_LEN_OFF) as *const u64) } as usize;
    if hdr_sub(hdr) == STR_SUB_INLINE {
        return (unsafe { ptr.add(STR_INLINE_DATA_OFF) }, len);
    }
    let base = unsafe { *(ptr.add(STR_SLICE_BASE_OFF) as *const u64) };
    let off = unsafe { *(ptr.add(STR_SLICE_OFFSET_OFF) as *const u64) } as usize;
    let base_ptr = (base & PAYLOAD_MASK) as *const u8;
    (unsafe { base_ptr.add(STR_INLINE_DATA_OFF + off) }, len)
}

#[inline]
pub unsafe fn str_hash(v: u64) -> u64 {
    let ptr = (v & PAYLOAD_MASK) as *const u8;
    unsafe { *(ptr.add(STR_HASH_OFF) as *const u64) }
}

pub unsafe fn alloc_str_bytes(ptr: *const u8, len: usize) -> u64 {
    if len == 1 {
        let b = unsafe { *ptr } as usize;
        let single = unsafe { ASCII_SINGLES.as_ptr().add(b) };
        return (single as u64 & PAYLOAD_MASK) | TAG_STR_BASE;
    }
    let hash = compute_hash(ptr, len);
    let obj = unsafe { gc::alloc_bytes(STR_INLINE_DATA_OFF + len + 1) };
    unsafe {
        *(obj.add(STR_HDR_OFF) as *mut u64) = make_hdr(KIND_STR, STR_SUB_INLINE, 0);
        *(obj.add(STR_LEN_OFF) as *mut u64) = len as u64;
        *(obj.add(STR_HASH_OFF) as *mut u64) = hash;
        let dst = obj.add(STR_INLINE_DATA_OFF);
        sys::memcpy(dst.cast(), ptr.cast(), len);
        *dst.add(len) = 0;
    }
    (obj as u64 & PAYLOAD_MASK) | TAG_STR_BASE
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_str_new(ptr: *const u8, len: usize) -> u64 {
    unsafe { alloc_str_bytes(ptr, len) }
}

pub(crate) fn compute_hash(ptr: *const u8, len: usize) -> u64 {
    const OFFSET_BASIS: u64 = 0xCBF2_9CE4_8422_2325;
    const PRIME: u64 = 0x0100_0000_01B3;
    let mut hash = OFFSET_BASIS;
    let mut i = 0;
    while i < len {
        hash ^= unsafe { *ptr.add(i) } as u64;
        hash = hash.wrapping_mul(PRIME);
        i += 1;
    }
    hash
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_str_eq(a: u64, b: u64) -> bool {
    if a == b {
        return true;
    }
    let (pa, la) = unsafe { str_bytes(a) };
    let (pb, lb) = unsafe { str_bytes(b) };
    if la != lb || unsafe { str_hash(a) != str_hash(b) } {
        return false;
    }
    unsafe { sys::memcmp(pa.cast(), pb.cast(), la) == 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_str_cmp(a: u64, b: u64) -> i32 {
    if a == b {
        return 0;
    }
    let (pa, la) = unsafe { str_bytes(a) };
    let (pb, lb) = unsafe { str_bytes(b) };
    let min_len = if la < lb { la } else { lb };
    let cmp = unsafe { sys::memcmp(pa.cast(), pb.cast(), min_len) };
    if cmp != 0 {
        return cmp;
    }
    if la < lb { -1 } else if la > lb { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_str_concat(a: u64, b: u64) -> u64 {
    let mark = unsafe { gc::root_mark() };
    unsafe {
        gc::root_push(a);
        gc::root_push(b);
    }
    let sa = unsafe { coerce_to_str(mark.read()) };
    unsafe { gc::root_push(sa) };
    let sb = unsafe { coerce_to_str(mark.add(1).read()) };
    unsafe { gc::root_push(sb) };
    let (_, la) = unsafe { str_bytes(mark.add(2).read()) };
    let (_, lb) = unsafe { str_bytes(mark.add(3).read()) };
    let total = la + lb;
    if total == 1 {
        let (p, _) = unsafe { str_bytes(mark.add(if la == 1 { 2 } else { 3 }).read()) };
        let b = unsafe { *p };
        unsafe { gc::root_restore(mark) };
        return unsafe { alloc_str_bytes(&raw const b, 1) };
    }
    let obj = unsafe { gc::alloc_bytes(STR_INLINE_DATA_OFF + total + 1) };
    let (pa, _) = unsafe { str_bytes(mark.add(2).read()) };
    let (pb, _) = unsafe { str_bytes(mark.add(3).read()) };
    unsafe {
        let dst = obj.add(STR_INLINE_DATA_OFF);
        sys::memcpy(dst.cast(), pa.cast(), la);
        sys::memcpy(dst.add(la).cast(), pb.cast(), lb);
        *dst.add(total) = 0;
        *(obj.add(STR_HDR_OFF) as *mut u64) = make_hdr(KIND_STR, STR_SUB_INLINE, 0);
        *(obj.add(STR_LEN_OFF) as *mut u64) = total as u64;
        *(obj.add(STR_HASH_OFF) as *mut u64) = compute_hash(dst, total);
        gc::root_restore(mark);
    }
    (obj as u64 & PAYLOAD_MASK) | TAG_STR_BASE
}

unsafe fn coerce_to_str(v: u64) -> u64 {
    if tag_of(v) == TAG_STR {
        return v;
    }
    if tag_of(v) == TAG_INT || is_float(v) {
        return unsafe { crate::str_fmt::rt_tostring(v) };
    }
    unsafe { crate::stdlib::raise_msg(b"attempt to concatenate a non-string value") }
}

pub unsafe fn str_sub_impl(s: u64, i_raw: i64, j_raw: i64) -> u64 {
    let mark = unsafe { gc::root_mark() };
    unsafe { gc::root_push(s) };
    let (_, len_u) = unsafe { str_bytes(s) };
    let len = len_u as i64;
    let i_res = resolve_pos(i_raw, len).max(1);
    let j_res = resolve_pos(j_raw, len).min(len).max(0);
    if i_res > j_res {
        unsafe { gc::root_restore(mark) };
        return unsafe { alloc_str_bytes(b"".as_ptr(), 0) };
    }
    let start = (i_res - 1) as usize;
    let sub_len = (j_res - i_res + 1) as usize;
    let root_s = unsafe { *mark };
    let hdr = unsafe { *((root_s & PAYLOAD_MASK) as *const u64) };
    if sub_len >= SLICE_MIN_LEN && hdr_sub(hdr) == STR_SUB_INLINE {
        let out = unsafe { alloc_slice(mark, start, sub_len) };
        unsafe { gc::root_restore(mark) };
        return out;
    }
    let out = unsafe { alloc_sub_inline(mark, start, sub_len) };
    unsafe { gc::root_restore(mark) };
    out
}

unsafe fn alloc_sub_inline(mark: *mut u64, start: usize, sub_len: usize) -> u64 {
    if sub_len == 1 {
        let (bytes, _) = unsafe { str_bytes(*mark) };
        let b = unsafe { *bytes.add(start) } as usize;
        let single = unsafe { ASCII_SINGLES.as_ptr().add(b) };
        return (single as u64 & PAYLOAD_MASK) | TAG_STR_BASE;
    }
    let obj = unsafe { gc::alloc_bytes(STR_INLINE_DATA_OFF + sub_len + 1) };
    let (bytes, _) = unsafe { str_bytes(*mark) };
    unsafe {
        let dst = obj.add(STR_INLINE_DATA_OFF);
        sys::memcpy(dst.cast(), bytes.add(start).cast(), sub_len);
        *dst.add(sub_len) = 0;
        *(obj.add(STR_HDR_OFF) as *mut u64) = make_hdr(KIND_STR, STR_SUB_INLINE, 0);
        *(obj.add(STR_LEN_OFF) as *mut u64) = sub_len as u64;
        *(obj.add(STR_HASH_OFF) as *mut u64) = compute_hash(dst, sub_len);
    }
    (obj as u64 & PAYLOAD_MASK) | TAG_STR_BASE
}

unsafe fn alloc_slice(mark: *mut u64, start: usize, sub_len: usize) -> u64 {
    let (bytes, _) = unsafe { str_bytes(*mark) };
    let hash = compute_hash(unsafe { bytes.add(start) }, sub_len);
    let obj = unsafe { gc::alloc_bytes(STR_SLICE_SIZE) };
    let base = unsafe { *mark };
    unsafe {
        *(obj.add(STR_HDR_OFF) as *mut u64) = make_hdr(KIND_STR, STR_SUB_SLICE, 0);
        *(obj.add(STR_LEN_OFF) as *mut u64) = sub_len as u64;
        *(obj.add(STR_HASH_OFF) as *mut u64) = hash;
        *(obj.add(STR_SLICE_BASE_OFF) as *mut u64) = base;
        *(obj.add(STR_SLICE_OFFSET_OFF) as *mut u64) = start as u64;
    }
    (obj as u64 & PAYLOAD_MASK) | TAG_STR_BASE
}

#[inline]
fn resolve_pos(pos: i64, len: i64) -> i64 {
    if pos >= 0 { pos } else { len + pos + 1 }
}

pub use crate::str_fmt::{box_int_or_float, parse_lua_number};
