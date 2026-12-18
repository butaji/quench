//! Lua tables: hybrid 1-based dense array and open-addressing hash map with `__index` metamethods.

use crate::abi::*;
use crate::gc;
use crate::packed;
use crate::sys;

pub(crate) const HASH_PAIR_WORDS: usize = 2;
const INITIAL_HASH_CAP: usize = 4;
const INITIAL_ARR_GROW: usize = 4;
const MAX_ARR_GROW_INIT: usize = 256;
const ARR_GROW_FACTOR: usize = 2;
const LOAD_NUM: u64 = 3;
const LOAD_DEN: u64 = 4;
const HASH_MIX_C: u64 = 0x9E37_79B9_7F4A_7C15;
const MAX_META_DEPTH: usize = 16;
const PAIR_ARG_COUNT: usize = 2;
const INDEX_METHOD_BYTES: &[u8] = b"__index";

#[inline]
unsafe fn alloc_val_buf(slots: usize) -> *mut u8 {
    let bytes = RAW_BUF_DATA_OFF + slots * PTR_ALIGN;
    let raw = unsafe { gc::alloc_bytes(bytes) };
    unsafe {
        *(raw.add(RAW_BUF_HDR_OFF) as *mut u64) = make_hdr(KIND_RAW_BUF, RAW_SUB_VALS, slots as u64);
        let data = raw.add(RAW_BUF_DATA_OFF) as *mut u64;
        let mut i = 0;
        while i < slots {
            *data.add(i) = VAL_NIL;
            i += 1;
        }
        data as *mut u8
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_tbl_new(arr_cap: usize, hash_cap: usize) -> u64 {
    let id = unsafe { gc::next_obj_id() };
    let ptr = unsafe { gc::alloc_bytes(TBL_SIZE) };
    unsafe {
        *(ptr.add(TBL_HDR_OFF) as *mut u64) = make_hdr(KIND_TBL, 0, id);
        *(ptr.add(TBL_ARR_DATA_OFF) as *mut u64) = 0;
        *(ptr.add(TBL_ARR_CAP_OFF) as *mut u64) = 0;
        *(ptr.add(TBL_HASH_DATA_OFF) as *mut u64) = 0;
        *(ptr.add(TBL_HASH_MASK_OFF) as *mut u64) = 0;
        *(ptr.add(TBL_HASH_USED_OFF) as *mut u64) = 0;
        *(ptr.add(TBL_META_OFF) as *mut u64) = VAL_NIL;
    }
    let mark = unsafe { gc::root_mark() };
    let tagged = (ptr as u64 & PAYLOAD_MASK) | TAG_TBL_BASE;
    unsafe { gc::root_push(tagged) };
    if arr_cap > 0 {
        let data = unsafe { alloc_val_buf(arr_cap + 1) };
        unsafe {
            let cur = ((*mark) & PAYLOAD_MASK) as *mut u8;
            *(cur.add(TBL_ARR_DATA_OFF) as *mut *mut u8) = data;
            *(cur.add(TBL_ARR_CAP_OFF) as *mut u64) = arr_cap as u64;
        }
    }
    if hash_cap > 0 {
        let cap = hash_cap.next_power_of_two().max(INITIAL_HASH_CAP);
        let data = unsafe { alloc_val_buf(cap * HASH_PAIR_WORDS) };
        unsafe {
            let cur = ((*mark) & PAYLOAD_MASK) as *mut u8;
            *(cur.add(TBL_HASH_DATA_OFF) as *mut *mut u8) = data;
            *(cur.add(TBL_HASH_MASK_OFF) as *mut u64) = (cap - 1) as u64;
        }
    }
    let res = unsafe { *mark };
    unsafe { gc::root_restore(mark) };
    res
}

#[inline]
pub(crate) fn normalize_key(key: u64) -> u64 {
    if is_float(key) {
        let f = f64::from_bits(key);
        let i = f as i64;
        if (i as f64) == f && fits_i48(i) {
            return box_i48(i);
        }
        if f == 0.0 {
            return box_i48(0);
        }
    }
    key
}

#[inline]
pub(crate) unsafe fn hash_val(key: u64) -> u64 {
    match tag_of(key) {
        TAG_STR => unsafe { crate::string::str_hash(key) },
        TAG_TBL | TAG_ARR | TAG_OBJ => {
            hdr_meta(unsafe { *((key & PAYLOAD_MASK) as *const u64) }).wrapping_mul(HASH_MIX_C)
        }
        TAG_FN => key,
        _ => key.wrapping_mul(HASH_MIX_C) ^ (key >> META_SHIFT),
    }
}

#[inline]
pub(crate) unsafe fn keys_equal(a: u64, b: u64) -> bool {
    if a == b {
        return true;
    }
    tag_of(a) == TAG_STR && tag_of(b) == TAG_STR && unsafe { crate::string::rt_str_eq(a, b) }
}

unsafe fn raw_hash_get(tbl: *const u8, key: u64) -> u64 {
    let data = unsafe { *(tbl.add(TBL_HASH_DATA_OFF) as *const *const u64) };
    if data.is_null() {
        return VAL_NIL;
    }
    let mask = unsafe { *(tbl.add(TBL_HASH_MASK_OFF) as *const u64) };
    let mut slot = (unsafe { hash_val(key) } & mask) as usize;
    loop {
        let k = unsafe { *data.add(slot * HASH_PAIR_WORDS) };
        if k == VAL_NIL {
            return VAL_NIL;
        }
        if k != TOMBSTONE_KEY && unsafe { keys_equal(k, key) } {
            return unsafe { *data.add(slot * HASH_PAIR_WORDS + 1) };
        }
        slot = (slot + 1) & (mask as usize);
    }
}

pub unsafe fn raw_get_str_bytes(tbl: *const u8, bytes: &[u8]) -> u64 {
    let data = unsafe { *(tbl.add(TBL_HASH_DATA_OFF) as *const *const u64) };
    if data.is_null() {
        return VAL_NIL;
    }
    let mask = unsafe { *(tbl.add(TBL_HASH_MASK_OFF) as *const u64) };
    let want_hash = fnv1a_hash(bytes);
    let mut slot = (want_hash & mask) as usize;
    loop {
        let k = unsafe { *data.add(slot * HASH_PAIR_WORDS) };
        if k == VAL_NIL {
            return VAL_NIL;
        }
        if tag_of(k) == TAG_STR && unsafe { crate::string::str_hash(k) } == want_hash {
            let (kp, kl) = unsafe { crate::string::str_bytes(k) };
            if kl == bytes.len() && unsafe { sys::memcmp(kp.cast(), bytes.as_ptr().cast(), kl) } == 0 {
                return unsafe { *data.add(slot * HASH_PAIR_WORDS + 1) };
            }
        }
        slot = (slot + 1) & (mask as usize);
    }
}

pub unsafe fn raw_get(tbl_val: u64, raw_key: u64) -> u64 {
    let key = normalize_key(raw_key);
    let tbl = (tbl_val & PAYLOAD_MASK) as *const u8;
    if tag_of(key) == TAG_INT {
        let idx = unbox_i48(key);
        let arr_data = unsafe { *(tbl.add(TBL_ARR_DATA_OFF) as *const *const u64) };
        let arr_cap = unsafe { *(tbl.add(TBL_ARR_CAP_OFF) as *const i64) };
        if !arr_data.is_null() && idx >= 0 && idx <= arr_cap {
            return unsafe { *arr_data.add(idx as usize) };
        }
    }
    unsafe { raw_hash_get(tbl, key) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_tbl_get(tbl_val: u64, key: u64) -> u64 {
    match tag_of(tbl_val) {
        TAG_ARR => return unsafe { crate::table_iter::arr_generic_get(tbl_val, key) },
        TAG_STR => return unsafe { crate::stdlib_mods::str_method_lookup(key) },
        TAG_TBL | TAG_OBJ => {}
        _ => unsafe { crate::stdlib::raise_msg(b"attempt to index a non-table value") },
    }
    let mark = unsafe { gc::root_mark() };
    unsafe {
        gc::root_push(tbl_val);
        gc::root_push(key);
    }
    let res = unsafe { lookup_with_meta(mark, MAX_META_DEPTH) };
    unsafe { gc::root_restore(mark) };
    res
}

unsafe fn lookup_with_meta(mark: *mut u64, depth_left: usize) -> u64 {
    let mut cur = unsafe { *mark };
    let key = unsafe { *mark.add(1) };
    let mut steps = 0;
    while steps < depth_left && (tag_of(cur) == TAG_TBL || tag_of(cur) == TAG_OBJ) {
        let is_obj = tag_of(cur) == TAG_OBJ;
        let v = if is_obj {
            unsafe { crate::struct_rt::struct_raw_get(cur, key) }
        } else {
            unsafe { raw_get(cur, key) }
        };
        if v != VAL_NIL {
            return v;
        }
        let tbl_ptr = (cur & PAYLOAD_MASK) as *const u8;
        let meta_off = if is_obj { STRUCT_META_OFF } else { TBL_META_OFF };
        let meta = unsafe { *(tbl_ptr.add(meta_off) as *const u64) };
        if tag_of(meta) != TAG_TBL {
            return VAL_NIL;
        }
        let hook = unsafe { raw_get_str_bytes((meta & PAYLOAD_MASK) as *const u8, INDEX_METHOD_BYTES) };
        if tag_of(hook) == TAG_FN {
            let args = [unsafe { *mark }, unsafe { *mark.add(1) }];
            return unsafe { crate::closure::rt_call(hook, PAIR_ARG_COUNT, args.as_ptr()) };
        }
        cur = hook;
        steps += 1;
    }
    VAL_NIL
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_tbl_get_int(tbl_val: u64, idx: i64) -> u64 {
    if tag_of(tbl_val) == TAG_TBL {
        let tbl = (tbl_val & PAYLOAD_MASK) as *const u8;
        let arr_data = unsafe { *(tbl.add(TBL_ARR_DATA_OFF) as *const *const u64) };
        let arr_cap = unsafe { *(tbl.add(TBL_ARR_CAP_OFF) as *const i64) };
        if !arr_data.is_null() && idx >= 0 && idx <= arr_cap {
            let v = unsafe { *arr_data.add(idx as usize) };
            if v != VAL_NIL {
                return v;
            }
        }
    }
    unsafe { rt_tbl_get(tbl_val, crate::string::box_int_or_float(idx)) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_tbl_set(tbl_val: u64, raw_key: u64, val: u64) {
    if tag_of(tbl_val) == TAG_ARR {
        unsafe { crate::table_iter::arr_generic_set(tbl_val, raw_key, val) };
        return;
    }
    if tag_of(tbl_val) == TAG_OBJ {
        unsafe { crate::struct_rt::struct_set(tbl_val, raw_key, val) };
        return;
    }
    if tag_of(tbl_val) != TAG_TBL {
        unsafe { crate::stdlib::raise_msg(b"attempt to index a non-table value") };
    }
    let key = normalize_key(raw_key);
    if key == VAL_NIL {
        unsafe { crate::stdlib::raise_msg(b"table index is nil") };
    }
    let mark = unsafe { gc::root_mark() };
    unsafe {
        gc::root_push(tbl_val);
        gc::root_push(key);
        gc::root_push(val);
    }
    unsafe { tbl_set_rooted(mark) };
    unsafe { gc::root_restore(mark) };
}

unsafe fn tbl_set_rooted(mark: *mut u64) {
    let cur = unsafe { *mark };
    let key = unsafe { *mark.add(1) };
    let val = unsafe { *mark.add(2) };
    if tag_of(key) == TAG_INT {
        let idx = unbox_i48(key);
        if idx >= 0 && unsafe { try_set_array_part(mark, idx as usize, val) } {
            return;
        }
    }
    let _ = cur;
    unsafe { hash_insert_rooted(mark) };
}

unsafe fn try_set_array_part(mark: *mut u64, idx: usize, val: u64) -> bool {
    let tbl = unsafe { (*mark) & PAYLOAD_MASK } as *mut u8;
    let arr_data = unsafe { *(tbl.add(TBL_ARR_DATA_OFF) as *const *mut u64) };
    let arr_cap = unsafe { *(tbl.add(TBL_ARR_CAP_OFF) as *const usize) };
    if !arr_data.is_null() && idx <= arr_cap {
        unsafe { *arr_data.add(idx) = val };
        return true;
    }
    let can_grow = if arr_data.is_null() {
        idx <= MAX_ARR_GROW_INIT
    } else {
        idx <= arr_cap * ARR_GROW_FACTOR + INITIAL_ARR_GROW
    };
    if !can_grow {
        return false;
    }
    let new_cap = idx.max(arr_cap * ARR_GROW_FACTOR).max(INITIAL_ARR_GROW);
    let new_data = unsafe { alloc_val_buf(new_cap + 1) } as *mut u64;
    let tbl = unsafe { (*mark) & PAYLOAD_MASK } as *mut u8;
    let old_data = unsafe { *(tbl.add(TBL_ARR_DATA_OFF) as *const *const u64) };
    if !old_data.is_null() {
        unsafe { sys::memcpy(new_data.cast(), old_data.cast(), (arr_cap + 1) * PTR_ALIGN) };
    }
    let hash_data = unsafe { *(tbl.add(TBL_HASH_DATA_OFF) as *const *mut u64) };
    let hash_mask = unsafe { *(tbl.add(TBL_HASH_MASK_OFF) as *const u64) };
    if !hash_data.is_null() {
        unsafe { migrate_hash_ints_to_arr(hash_data, hash_mask, new_data, new_cap) };
    }
    unsafe {
        *new_data.add(idx) = *mark.add(2);
        *(tbl.add(TBL_ARR_DATA_OFF) as *mut *mut u64) = new_data;
        *(tbl.add(TBL_ARR_CAP_OFF) as *mut usize) = new_cap;
    }
    true
}

unsafe fn migrate_hash_ints_to_arr(hash_data: *mut u64, hash_mask: u64, new_data: *mut u64, new_cap: usize) {
    let mut slot = 0;
    let cap = hash_mask as usize + 1;
    while slot < cap {
        let k = unsafe { *hash_data.add(slot * HASH_PAIR_WORDS) };
        if tag_of(k) == TAG_INT {
            let ki = unbox_i48(k);
            if ki >= 0 && (ki as usize) <= new_cap {
                unsafe {
                    *new_data.add(ki as usize) = *hash_data.add(slot * HASH_PAIR_WORDS + 1);
                    *hash_data.add(slot * HASH_PAIR_WORDS) = TOMBSTONE_KEY;
                    *hash_data.add(slot * HASH_PAIR_WORDS + 1) = VAL_NIL;
                }
            }
        }
        slot += 1;
    }
}

unsafe fn hash_insert_rooted(mark: *mut u64) {
    let tbl = unsafe { (*mark) & PAYLOAD_MASK } as *mut u8;
    let hash_data = unsafe { *(tbl.add(TBL_HASH_DATA_OFF) as *const *const u64) };
    let mask = unsafe { *(tbl.add(TBL_HASH_MASK_OFF) as *const u64) };
    let used = unsafe { *(tbl.add(TBL_HASH_USED_OFF) as *const u64) };
    let cap = if hash_data.is_null() { 0 } else { mask + 1 };
    if hash_data.is_null() || (used + 1) * LOAD_DEN >= cap * LOAD_NUM {
        unsafe { rehash_table(mark, (cap as usize * ARR_GROW_FACTOR).max(INITIAL_HASH_CAP)) };
    }
    let tbl = unsafe { (*mark) & PAYLOAD_MASK } as *mut u8;
    let data = unsafe { *(tbl.add(TBL_HASH_DATA_OFF) as *const *mut u64) };
    let mask = unsafe { *(tbl.add(TBL_HASH_MASK_OFF) as *const u64) };
    let key = unsafe { *mark.add(1) };
    let val = unsafe { *mark.add(2) };
    unsafe { insert_into_slots(tbl, data, mask, key, val) };
}

unsafe fn insert_into_slots(tbl: *mut u8, data: *mut u64, mask: u64, key: u64, val: u64) {
    let mut slot = (unsafe { hash_val(key) } & mask) as usize;
    let mut first_tomb: Option<usize> = None;
    loop {
        let k = unsafe { *data.add(slot * HASH_PAIR_WORDS) };
        if k == VAL_NIL {
            let dst = first_tomb.unwrap_or(slot);
            if val != VAL_NIL {
                unsafe {
                    *data.add(dst * HASH_PAIR_WORDS) = key;
                    *data.add(dst * HASH_PAIR_WORDS + 1) = val;
                    if first_tomb.is_none() {
                        *(tbl.add(TBL_HASH_USED_OFF) as *mut u64) += 1;
                    }
                }
            }
            return;
        }
        if k == TOMBSTONE_KEY {
            if first_tomb.is_none() {
                first_tomb = Some(slot);
            }
        } else if unsafe { keys_equal(k, key) } {
            unsafe { update_hash_slot(data, slot, val) };
            return;
        }
        slot = (slot + 1) & (mask as usize);
    }
}

#[inline]
unsafe fn update_hash_slot(data: *mut u64, slot: usize, val: u64) {
    unsafe { *data.add(slot * HASH_PAIR_WORDS + 1) = val };
    if val == VAL_NIL {
        unsafe { *data.add(slot * HASH_PAIR_WORDS) = TOMBSTONE_KEY };
    }
}

unsafe fn rehash_table(mark: *mut u64, new_cap: usize) {
    let new_data = unsafe { alloc_val_buf(new_cap * HASH_PAIR_WORDS) } as *mut u64;
    let tbl = unsafe { (*mark) & PAYLOAD_MASK } as *mut u8;
    let old_data = unsafe { *(tbl.add(TBL_HASH_DATA_OFF) as *const *const u64) };
    let old_cap = if old_data.is_null() {
        0
    } else {
        unsafe { *(tbl.add(TBL_HASH_MASK_OFF) as *const u64) as usize + 1 }
    };
    let new_mask = (new_cap - 1) as u64;
    unsafe {
        *(tbl.add(TBL_HASH_DATA_OFF) as *mut *mut u64) = new_data;
        *(tbl.add(TBL_HASH_MASK_OFF) as *mut u64) = new_mask;
        *(tbl.add(TBL_HASH_USED_OFF) as *mut u64) = 0;
    }
    let mut i = 0;
    while i < old_cap {
        let k = unsafe { *old_data.add(i * HASH_PAIR_WORDS) };
        let v = unsafe { *old_data.add(i * HASH_PAIR_WORDS + 1) };
        if k != VAL_NIL && k != TOMBSTONE_KEY && v != VAL_NIL {
            unsafe { insert_into_slots(tbl, new_data, new_mask, k, v) };
        }
        i += 1;
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_tbl_set_int(tbl_val: u64, idx: i64, val: u64) {
    unsafe { rt_tbl_set(tbl_val, crate::string::box_int_or_float(idx), val) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_tbl_len(tbl_val: u64) -> i64 {
    if tag_of(tbl_val) == TAG_ARR {
        return unsafe { packed::rt_arr_len(tbl_val) };
    }
    if tag_of(tbl_val) == TAG_OBJ {
        return 0;
    }
    let tbl = (tbl_val & PAYLOAD_MASK) as *const u8;
    let arr_data = unsafe { *(tbl.add(TBL_ARR_DATA_OFF) as *const *const u64) };
    let arr_cap = unsafe { *(tbl.add(TBL_ARR_CAP_OFF) as *const i64) };
    if !arr_data.is_null() {
        let mut i: i64 = 1;
        while i <= arr_cap && unsafe { *arr_data.add(i as usize) } != VAL_NIL {
            i += 1;
        }
        if i <= arr_cap {
            return i - 1;
        }
    }
    let mut j = if arr_data.is_null() { 0 } else { arr_cap };
    while unsafe { raw_get(tbl_val, crate::string::box_int_or_float(j + 1)) } != VAL_NIL {
        j += 1;
    }
    j
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_setmetatable(tbl_val: u64, meta: u64) -> u64 {
    let t = tag_of(tbl_val);
    if t != TAG_TBL && t != TAG_OBJ {
        unsafe { crate::stdlib::raise_msg(b"bad argument #1 to 'setmetatable' (table expected)") };
    }
    let ptr = (tbl_val & PAYLOAD_MASK) as *mut u8;
    let off = if t == TAG_OBJ { STRUCT_META_OFF } else { TBL_META_OFF };
    unsafe { *(ptr.add(off) as *mut u64) = meta };
    tbl_val
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_getmetatable(tbl_val: u64) -> u64 {
    let t = tag_of(tbl_val);
    if t != TAG_TBL && t != TAG_OBJ {
        return VAL_NIL;
    }
    let ptr = (tbl_val & PAYLOAD_MASK) as *const u8;
    let off = if t == TAG_OBJ { STRUCT_META_OFF } else { TBL_META_OFF };
    unsafe { *(ptr.add(off) as *const u64) }
}
