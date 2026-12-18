//! Minimal Cheney semi-space copying garbage collector with shadow root stack.

use crate::abi::*;
use crate::sys;

const INITIAL_SPACE_BYTES: usize = 65536;
const REUSE_NO_MADVISE_LIMIT: usize = 128 * 1024;
const SMALL_SPACE_LIMIT: usize = 512 * 1024;
const ONE_MB: usize = 1024 * 1024;
const PAGE_BYTES: usize = 4096;
const GROW_NUM: usize = 3;
const GROW_DEN: usize = 2;
const LIVE_GROW_NUM: usize = 5;
const LIVE_GROW_DEN: usize = 8;
const LIVE_NEED_NUM: usize = 3;
const LIVE_NEED_DEN: usize = 4;
const SHRINK_THRESHOLD_DIV: usize = 4;
const ROOT_STACK_CAP: usize = 65536;
const GLOBAL_SLOTS_MAX: usize = 4096;
pub const EXTRA_RETS_CAP: usize = 16;
pub const STDLIB_MOD_COUNT: usize = 6;

static mut ROOT_STACK: [u64; ROOT_STACK_CAP] = [0; ROOT_STACK_CAP];
static mut GLOBAL_SLOTS: [u64; GLOBAL_SLOTS_MAX] = [0; GLOBAL_SLOTS_MAX];
#[unsafe(no_mangle)]
pub static mut STDLIB_MODULES: [u64; STDLIB_MOD_COUNT] = [VAL_NIL; STDLIB_MOD_COUNT];

#[unsafe(no_mangle)]
pub static mut HEAP_PTR: *mut u8 = core::ptr::null_mut();
#[unsafe(no_mangle)]
pub static mut HEAP_END: *mut u8 = core::ptr::null_mut();
#[unsafe(no_mangle)]
pub static mut ROOT_STACK_PTR: *mut u64 = core::ptr::null_mut();
#[unsafe(no_mangle)]
pub static mut GLOBAL_ROOTS_PTR: *mut u64 = core::ptr::null_mut();
#[unsafe(no_mangle)]
pub static mut GLOBAL_ROOTS_LEN: usize = 0;
#[unsafe(no_mangle)]
pub static mut LUA_ARG_TABLE: u64 = VAL_NIL;
#[unsafe(no_mangle)]
pub static mut EXTRA_RETS: [u64; EXTRA_RETS_CAP] = [VAL_NIL; EXTRA_RETS_CAP];
#[unsafe(no_mangle)]
pub static mut EXTRA_RET_COUNT: usize = 1;

static mut FROM_START: *mut u8 = core::ptr::null_mut();
static mut TO_START: *mut u8 = core::ptr::null_mut();
static mut SPACE_CAP: usize = 0;
static mut TO_CAP: usize = 0;
static mut LAST_LIVE: usize = 0;
#[unsafe(no_mangle)]
pub static mut NEXT_OBJ_ID: u64 = 1;
static mut SCAN_PTR: *mut u8 = core::ptr::null_mut();
static mut COPY_PTR: *mut u8 = core::ptr::null_mut();

pub unsafe fn init_gc() {
    unsafe {
        ROOT_STACK_PTR = (&raw mut ROOT_STACK).cast::<u64>();
        GLOBAL_ROOTS_PTR = (&raw mut GLOBAL_SLOTS).cast::<u64>();
        SPACE_CAP = INITIAL_SPACE_BYTES;
        TO_CAP = INITIAL_SPACE_BYTES;
        LAST_LIVE = 0;
        FROM_START = sys::mmap_anon(SPACE_CAP);
        TO_START = sys::mmap_anon(TO_CAP);
        HEAP_PTR = FROM_START;
        HEAP_END = FROM_START.add(SPACE_CAP);
    }
}

#[inline]
pub unsafe fn next_obj_id() -> u64 {
    unsafe {
        let id = NEXT_OBJ_ID;
        NEXT_OBJ_ID = id.wrapping_add(1);
        id
    }
}

#[inline]
pub unsafe fn root_mark() -> *mut u64 {
    unsafe { ROOT_STACK_PTR }
}

#[inline]
pub unsafe fn root_push(v: u64) {
    unsafe {
        let p = ROOT_STACK_PTR;
        *p = v;
        ROOT_STACK_PTR = p.add(1);
    }
}

#[inline]
pub unsafe fn root_restore(mark: *mut u64) {
    unsafe {
        ROOT_STACK_PTR = mark;
    }
}

#[inline]
pub unsafe fn alloc_bytes(size: usize) -> *mut u8 {
    let aligned = align_up_8(size);
    unsafe {
        let avail = (HEAP_END as usize).saturating_sub(HEAP_PTR as usize);
        if aligned <= avail {
            let p = HEAP_PTR;
            HEAP_PTR = p.add(aligned);
            return p;
        }
        alloc_slow(aligned)
    }
}

#[cold]
#[inline(never)]
unsafe fn alloc_slow(aligned: usize) -> *mut u8 {
    unsafe {
        collect(aligned);
        let p = HEAP_PTR;
        HEAP_PTR = p.add(aligned);
        p
    }
}

#[inline]
fn is_heap_tagged(v: u64) -> bool {
    let tag = tag_of(v);
    tag >= TAG_STR && v != TOMBSTONE_KEY
}

#[inline]
unsafe fn in_from_space(ptr: *const u8) -> bool {
    let base = unsafe { FROM_START } as usize;
    let addr = ptr as usize;
    addr.wrapping_sub(base) < unsafe { SPACE_CAP }
}

unsafe fn obj_byte_size(ptr: *const u8) -> usize {
    let hdr = unsafe { *(ptr as *const u64) };
    let kind = hdr_kind(hdr);
    let sub = hdr_sub(hdr);
    let meta = hdr_meta(hdr) as usize;
    match kind {
        KIND_STR if sub == STR_SUB_INLINE => {
            let len = unsafe { *(ptr.add(STR_LEN_OFF) as *const u64) } as usize;
            align_up_8(STR_INLINE_DATA_OFF + len + 1)
        }
        KIND_STR => STR_SLICE_SIZE,
        KIND_TBL => TBL_SIZE,
        KIND_ARR => ARR_SIZE,
        KIND_CLOSURE => CLOSURE_ENV_OFF + meta * PTR_ALIGN,
        KIND_UPVAL => UPVAL_SIZE,
        KIND_STRUCT => unsafe { crate::struct_rt::struct_byte_size(sub) },
        KIND_RAW_BUF => {
            let words = if sub == RAW_SUB_VALS { meta * PTR_ALIGN } else { meta };
            align_up_8(RAW_BUF_DATA_OFF + words)
        }
        _ => meta,
    }
}

unsafe fn forward_ptr(ptr: *mut u8) -> *mut u8 {
    if ptr.is_null() || !unsafe { in_from_space(ptr) } {
        return ptr;
    }
    let hdr = unsafe { *(ptr as *const u64) };
    if (hdr & HDR_FWD_BIT) != 0 {
        return (hdr & !HDR_FWD_BIT) as *mut u8;
    }
    let size = unsafe { obj_byte_size(ptr) };
    let dst = unsafe { COPY_PTR };
    unsafe {
        COPY_PTR = dst.add(size);
        sys::memcpy(dst.cast(), ptr.cast(), size);
        *(ptr as *mut u64) = (dst as u64) | HDR_FWD_BIT;
    }
    dst
}

#[inline]
unsafe fn forward_val(slot: *mut u64) {
    let v = unsafe { *slot };
    if is_heap_tagged(v) {
        let tag_bits = v & !PAYLOAD_MASK;
        let ptr = (v & PAYLOAD_MASK) as *mut u8;
        let new_ptr = unsafe { forward_ptr(ptr) };
        unsafe { *slot = tag_bits | (new_ptr as u64 & PAYLOAD_MASK) };
    }
}

unsafe fn forward_interior_buf(slot: *mut *mut u8) {
    let data = unsafe { *slot };
    if !data.is_null() {
        let raw = unsafe { data.sub(RAW_BUF_DATA_OFF) };
        let new_raw = unsafe { forward_ptr(raw) };
        unsafe { *slot = new_raw.add(RAW_BUF_DATA_OFF) };
    }
}

unsafe fn scan_object(ptr: *mut u8) -> usize {
    let hdr = unsafe { *(ptr as *const u64) };
    let kind = hdr_kind(hdr);
    let sub = hdr_sub(hdr);
    let meta = hdr_meta(hdr) as usize;
    unsafe {
        scan_object_fields(ptr, kind, sub, meta);
        obj_byte_size(ptr)
    }
}

unsafe fn scan_object_fields(ptr: *mut u8, kind: u64, sub: u16, meta: usize) {
    unsafe {
        match kind {
            KIND_STR if sub == STR_SUB_SLICE => forward_val(ptr.add(STR_SLICE_BASE_OFF) as *mut u64),
            KIND_TBL => {
                forward_interior_buf(ptr.add(TBL_ARR_DATA_OFF) as *mut *mut u8);
                forward_interior_buf(ptr.add(TBL_HASH_DATA_OFF) as *mut *mut u8);
                forward_val(ptr.add(TBL_META_OFF) as *mut u64);
            }
            KIND_ARR => forward_interior_buf(ptr.add(ARR_DATA_OFF) as *mut *mut u8),
            KIND_CLOSURE => forward_val_slice(ptr.add(CLOSURE_ENV_OFF) as *mut u64, meta),
            KIND_UPVAL => forward_val(ptr.add(UPVAL_VAL_OFF) as *mut u64),
            KIND_STRUCT => {
                forward_val(ptr.add(STRUCT_META_OFF) as *mut u64);
                let mut mask = crate::struct_rt::struct_ptr_mask(sub);
                while mask != 0 {
                    let bit = mask.trailing_zeros() as usize;
                    mask &= mask - 1;
                    forward_val(ptr.add(STRUCT_FIELDS_OFF + bit * PTR_ALIGN) as *mut u64);
                }
            }
            KIND_RAW_BUF if sub == RAW_SUB_VALS => {
                forward_val_slice(ptr.add(RAW_BUF_DATA_OFF) as *mut u64, meta);
            }
            _ => {}
        }
    }
}

#[inline]
unsafe fn forward_val_slice(mut ptr: *mut u64, count: usize) {
    let mut i = 0;
    while i < count {
        unsafe {
            forward_val(ptr);
            ptr = ptr.add(1);
        }
        i += 1;
    }
}

unsafe fn scan_roots() {
    unsafe {
        let root_base = (&raw mut ROOT_STACK).cast::<u64>();
        let root_count = (ROOT_STACK_PTR as usize - root_base as usize) / PTR_ALIGN;
        forward_val_slice(root_base, root_count);
        forward_val_slice(GLOBAL_ROOTS_PTR, GLOBAL_ROOTS_LEN);
        forward_val(&raw mut LUA_ARG_TABLE);
        forward_val_slice((&raw mut STDLIB_MODULES).cast::<u64>(), STDLIB_MOD_COUNT);
        forward_val_slice((&raw mut EXTRA_RETS).cast::<u64>(), EXTRA_RET_COUNT.min(EXTRA_RETS_CAP));
    }
}

unsafe fn align_page(n: usize) -> usize {
    let mask = PAGE_BYTES - 1;
    (n + mask) & !mask
}

fn choose_target_cap(old_cap: usize, last_live: usize, needed: usize) -> usize {
    let need_floor = unsafe { align_page(last_live + needed + INITIAL_SPACE_BYTES) };
    let should_grow = last_live > (old_cap * LIVE_GROW_NUM) / LIVE_GROW_DEN
        || last_live + needed > (old_cap * LIVE_NEED_NUM) / LIVE_NEED_DEN
        || needed > old_cap / 2;
    if should_grow {
        let grown = if old_cap >= ONE_MB {
            (old_cap * GROW_NUM) / GROW_DEN
        } else {
            old_cap * 2
        };
        return unsafe { align_page(grown) }.max(need_floor);
    }
    let should_shrink = last_live < old_cap / SHRINK_THRESHOLD_DIV
        && old_cap > INITIAL_SPACE_BYTES * 2
        && last_live + needed <= old_cap / 2;
    if should_shrink {
        return unsafe { align_page(old_cap / 2) }.max(need_floor);
    }
    unsafe { align_page(old_cap) }.max(need_floor)
}

unsafe fn ensure_to_space(min_cap: usize) {
    unsafe {
        if !TO_START.is_null() && TO_CAP >= min_cap && !(TO_CAP > min_cap * 2 && TO_CAP > SMALL_SPACE_LIMIT) {
            return;
        }
        if !TO_START.is_null() {
            sys::munmap_anon(TO_START, TO_CAP);
        }
        TO_START = sys::mmap_anon(min_cap);
        TO_CAP = min_cap;
    }
}

pub unsafe fn collect(needed: usize) {
    unsafe {
        let old_from = FROM_START;
        let old_cap = SPACE_CAP;
        let used = (HEAP_PTR as usize).saturating_sub(old_from as usize);
        let target_cap = choose_target_cap(old_cap, LAST_LIVE, needed);
        let copy_cap = target_cap.max(align_page(used));
        ensure_to_space(copy_cap);
        let live = run_cheney_pass();
        LAST_LIVE = live;
        let new_from = TO_START;
        let new_alloc_cap = TO_CAP;
        let limit_cap = target_cap.max(align_page(live + needed)).min(new_alloc_cap);
        if old_cap <= REUSE_NO_MADVISE_LIMIT && old_cap == new_alloc_cap {
            TO_START = old_from;
            TO_CAP = old_cap;
        } else if old_cap <= SMALL_SPACE_LIMIT && old_cap >= limit_cap {
            sys::madvise_dontneed(old_from, old_cap);
            TO_START = old_from;
            TO_CAP = old_cap;
        } else {
            sys::munmap_anon(old_from, old_cap);
            TO_START = core::ptr::null_mut();
            TO_CAP = 0;
        }
        FROM_START = new_from;
        SPACE_CAP = new_alloc_cap;
        HEAP_PTR = FROM_START.add(live);
        HEAP_END = FROM_START.add(limit_cap);
        if live + needed > limit_cap {
            if live + needed <= SPACE_CAP {
                let raised = align_page(live + needed + INITIAL_SPACE_BYTES).min(SPACE_CAP);
                HEAP_END = FROM_START.add(raised);
            } else {
                grow_once(live, needed);
            }
        }
    }
}

unsafe fn run_cheney_pass() -> usize {
    unsafe {
        COPY_PTR = TO_START;
        SCAN_PTR = TO_START;
        scan_roots();
        while (SCAN_PTR as usize) < (COPY_PTR as usize) {
            let size = scan_object(SCAN_PTR);
            SCAN_PTR = SCAN_PTR.add(size);
        }
        COPY_PTR as usize - TO_START as usize
    }
}

#[cold]
#[inline(never)]
unsafe fn grow_once(live: usize, needed: usize) {
    unsafe {
        let target_cap = align_page(((live + needed) * GROW_NUM) / GROW_DEN + INITIAL_SPACE_BYTES);
        ensure_to_space(target_cap);
        let old_from = FROM_START;
        let old_cap = SPACE_CAP;
        let new_live = run_cheney_pass();
        LAST_LIVE = new_live;
        sys::munmap_anon(old_from, old_cap);
        FROM_START = TO_START;
        SPACE_CAP = target_cap;
        TO_START = core::ptr::null_mut();
        TO_CAP = 0;
        HEAP_PTR = FROM_START.add(new_live);
        HEAP_END = FROM_START.add(SPACE_CAP);
    }
}
