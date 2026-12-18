//! Packed-array generic fallbacks, table iteration (`next`), and method PIC caching.

use crate::abi::*;
use crate::gc;
use crate::packed;
use crate::table::{hash_val, keys_equal, normalize_key, raw_get, raw_get_str_bytes, rt_tbl_get, HASH_PAIR_WORDS};

pub(crate) unsafe fn arr_generic_get(arr_val: u64, key: u64) -> u64 {
    let idx = crate::val::to_i64_checked(key);
    let ptr = (arr_val & PAYLOAD_MASK) as *const u8;
    match hdr_sub(unsafe { *ptr.cast::<u64>() }) {
        ARR_BYTE_BOOL => unsafe { packed::rt_arr_get_byte(arr_val, idx) },
        ARR_INT64 => unsafe { packed::rt_arr_get_i64(arr_val, idx) },
        ARR_FLOAT64 => unsafe { packed::rt_arr_get_f64(arr_val, idx) },
        ARR_VAL | ARR_SIZED_VAL => unsafe { packed::rt_arr_get_val(arr_val, idx) },
        _ => VAL_NIL,
    }
}

pub(crate) unsafe fn arr_generic_set(arr_val: u64, key: u64, val: u64) {
    let idx = crate::val::to_i64_checked(key);
    let ptr = (arr_val & PAYLOAD_MASK) as *const u8;
    match hdr_sub(unsafe { *ptr.cast::<u64>() }) {
        ARR_BYTE_BOOL => unsafe { packed::rt_arr_set_byte(arr_val, idx, val) },
        ARR_INT64 => unsafe { packed::rt_arr_set_i64(arr_val, idx, val) },
        ARR_FLOAT64 => unsafe { packed::rt_arr_set_f64(arr_val, idx, val) },
        ARR_VAL | ARR_SIZED_VAL => unsafe { packed::rt_arr_set_val(arr_val, idx, val) },
        _ => {}
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_pic_method(recv: u64, key: u64, pic_slot: *mut u64) -> u64 {
    let mark = unsafe { gc::root_mark() };
    unsafe {
        gc::root_push(recv);
        gc::root_push(key);
    }
    let res = unsafe { rt_tbl_get(recv, key) };
    let cur_recv = unsafe { *mark };
    let cur_key = unsafe { *mark.add(1) };
    let rt = tag_of(cur_recv);
    if !pic_slot.is_null() && (rt == TAG_TBL || rt == TAG_OBJ) && tag_of(res) == TAG_FN {
        unsafe { maybe_record_pic(cur_recv, cur_key, res, pic_slot) };
    }
    unsafe { gc::root_restore(mark) };
    res
}

unsafe fn maybe_record_pic(recv: u64, key: u64, res: u64, pic_slot: *mut u64) {
    let is_obj = tag_of(recv) == TAG_OBJ;
    let own = if is_obj {
        unsafe { crate::struct_rt::struct_raw_get(recv, key) }
    } else {
        unsafe { raw_get(recv, key) }
    };
    if own != VAL_NIL {
        unsafe {
            *pic_slot = VAL_NIL;
            *pic_slot.add(1) = res;
            *pic_slot.add(2) = recv;
        }
        return;
    }
    let ptr = (recv & PAYLOAD_MASK) as *const u8;
    let meta_off = if is_obj { STRUCT_META_OFF } else { TBL_META_OFF };
    let meta = unsafe { *(ptr.add(meta_off) as *const u64) };
    if tag_of(meta) != TAG_TBL {
        return;
    }
    let meta_ptr = (meta & PAYLOAD_MASK) as *const u8;
    let index_tbl = unsafe { raw_get_str_bytes(meta_ptr, b"__index") };
    if tag_of(index_tbl) == TAG_TBL {
        unsafe {
            *pic_slot = meta;
            *pic_slot.add(1) = res;
            *pic_slot.add(2) = VAL_NIL;
        }
    }
}

#[repr(C)]
struct StaticIndexStr {
    hdr: u64,
    len: u64,
    hash: u64,
    data: [u8; PTR_ALIGN],
}

const INDEX_KEY_BYTES: &[u8] = b"__index";
static INDEX_STR: StaticIndexStr = StaticIndexStr {
    hdr: make_hdr(KIND_STR, STR_SUB_INLINE, 0),
    len: INDEX_KEY_BYTES.len() as u64,
    hash: fnv1a_hash(INDEX_KEY_BYTES),
    data: *b"__index\0",
};

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_intern_meta(target: u64, slot: *mut u64) -> u64 {
    let mark = unsafe { gc::root_mark() };
    unsafe { gc::root_push(target) };
    let meta = unsafe { crate::table::rt_tbl_new(0, 1) };
    unsafe { gc::root_push(meta) };
    let idx_k = ((&raw const INDEX_STR as u64) & PAYLOAD_MASK) | TAG_STR_BASE;
    unsafe { crate::table::rt_tbl_set(*mark.add(1), idx_k, *mark) };
    let cur_tgt = unsafe { *mark };
    let cur_meta = unsafe { *mark.add(1) };
    if !slot.is_null() && cur_tgt != VAL_NIL {
        unsafe {
            *slot = cur_tgt;
            *slot.add(1) = cur_meta;
        }
    }
    unsafe { gc::root_restore(mark) };
    cur_meta
}

pub unsafe fn next_entry(tbl_val: u64, raw_key: u64) -> (u64, u64) {
    let tbl = (tbl_val & PAYLOAD_MASK) as *const u8;
    let key = normalize_key(raw_key);
    let start_arr = if key == VAL_NIL { Some(1) } else { find_next_arr_start(tbl, key) };
    if let Some(pos) = start_arr
        && let Some(found) = unsafe { scan_arr_non_nil(tbl, pos) }
    {
        return found;
    }
    let start_hash = if key == VAL_NIL || start_arr.is_some() {
        0
    } else {
        unsafe { find_hash_slot(tbl, key) + 1 }
    };
    unsafe { scan_hash_non_nil(tbl, start_hash) }
}

fn find_next_arr_start(tbl: *const u8, key: u64) -> Option<usize> {
    if tag_of(key) != TAG_INT {
        return None;
    }
    let idx = unbox_i48(key);
    let cap = unsafe { *(tbl.add(TBL_ARR_CAP_OFF) as *const i64) };
    (idx >= 1 && idx <= cap).then_some(idx as usize + 1)
}

unsafe fn scan_arr_non_nil(tbl: *const u8, mut idx: usize) -> Option<(u64, u64)> {
    let data = unsafe { *(tbl.add(TBL_ARR_DATA_OFF) as *const *const u64) };
    if data.is_null() {
        return None;
    }
    let cap = unsafe { *(tbl.add(TBL_ARR_CAP_OFF) as *const usize) };
    while idx <= cap {
        let v = unsafe { *data.add(idx) };
        if v != VAL_NIL {
            return Some((box_i48(idx as i64), v));
        }
        idx += 1;
    }
    None
}

unsafe fn find_hash_slot(tbl: *const u8, key: u64) -> usize {
    let data = unsafe { *(tbl.add(TBL_HASH_DATA_OFF) as *const *const u64) };
    if data.is_null() {
        return 0;
    }
    let mask = unsafe { *(tbl.add(TBL_HASH_MASK_OFF) as *const u64) };
    let mut slot = (unsafe { hash_val(key) } & mask) as usize;
    loop {
        let k = unsafe { *data.add(slot * HASH_PAIR_WORDS) };
        if k == VAL_NIL {
            return mask as usize + 1;
        }
        if k != TOMBSTONE_KEY && unsafe { keys_equal(k, key) } {
            return slot;
        }
        slot = (slot + 1) & (mask as usize);
    }
}

unsafe fn scan_hash_non_nil(tbl: *const u8, mut idx: usize) -> (u64, u64) {
    let data = unsafe { *(tbl.add(TBL_HASH_DATA_OFF) as *const *const u64) };
    if data.is_null() {
        return (VAL_NIL, VAL_NIL);
    }
    let cap = unsafe { *(tbl.add(TBL_HASH_MASK_OFF) as *const u64) } as usize + 1;
    while idx < cap {
        let k = unsafe { *data.add(idx * HASH_PAIR_WORDS) };
        let v = unsafe { *data.add(idx * HASH_PAIR_WORDS + 1) };
        if k != VAL_NIL && k != TOMBSTONE_KEY && v != VAL_NIL {
            return (k, v);
        }
        idx += 1;
    }
    (VAL_NIL, VAL_NIL)
}
