//! Non-moving Mark-Region (Immix) garbage collector with large-object space and shadow root stack.

use crate::abi::*;
use crate::sys;

const BLOCK_SHIFT: usize = 14;
const BLOCK_SIZE: usize = 1 << BLOCK_SHIFT;
const LINE_SHIFT: usize = 7;
const LINE_SIZE: usize = 1 << LINE_SHIFT;
const LINES_PER_BLOCK: usize = BLOCK_SIZE / LINE_SIZE;
const ARENA_BYTES: usize = 512 * 1024 * 1024;
const NUM_BLOCKS: usize = ARENA_BYTES / BLOCK_SIZE;
const MARK_BITS_PER_BLOCK: usize = BLOCK_SIZE / 64;
const MARK_BITS_BYTES: usize = ARENA_BYTES / 64;
const LINE_MARKS_BYTES: usize = ARENA_BYTES / LINE_SIZE;
const MARK_STACK_CAP: usize = 512 * 1024;
const MARK_STACK_BYTES: usize = MARK_STACK_CAP * PTR_ALIGN;
const LARGE_OBJ_THRESH: usize = 8192;
const PAGE_BYTES: usize = 4096;
const INITIAL_GC_THRESHOLD: usize = 4 * 1024 * 1024;
const MAX_GC_THRESHOLD: usize = 128 * 1024 * 1024;
const REUSE_NO_MADVISE_LIMIT: usize = 32 * 1024 * 1024;
const BLK_EMPTY: u8 = 0;
const BLK_USED: u8 = 1;
const ROOT_STACK_CAP: usize = 65536;
const GLOBAL_SLOTS_MAX: usize = 4096;
pub const EXTRA_RETS_CAP: usize = 16;
pub const STDLIB_MOD_COUNT: usize = 6;
const U64_WORDS_PER_LINE_BLOCK: usize = LINES_PER_BLOCK / 8;

#[repr(C)]
struct LargeHdr {
    next: *mut LargeHdr,
    size_and_mark: usize,
}
const LARGE_HDR_SIZE: usize = core::mem::size_of::<LargeHdr>();

static mut ROOT_STACK: [u64; ROOT_STACK_CAP] = [0; ROOT_STACK_CAP];
static mut GLOBAL_SLOTS: [u64; GLOBAL_SLOTS_MAX] = [0; GLOBAL_SLOTS_MAX];
static mut BLK_STATES: [u8; NUM_BLOCKS] = [BLK_EMPTY; NUM_BLOCKS];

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
#[unsafe(no_mangle)]
pub static mut NEXT_OBJ_ID: u64 = 1;

#[unsafe(no_mangle)]
pub static mut ARENA_BASE: *mut u8 = core::ptr::null_mut();
#[unsafe(no_mangle)]
pub static mut ALLOC_BITS: *mut u8 = core::ptr::null_mut();
static mut STACK_TOP: *const u64 = core::ptr::null();
static mut MARK_BITS: *mut u8 = core::ptr::null_mut();
static mut LINE_MARKS: *mut u8 = core::ptr::null_mut();
static mut MARK_STACK: *mut *mut u8 = core::ptr::null_mut();
static mut MARK_SP: usize = 0;
static mut MARK_OVERFLOW: bool = false;
static mut HIGH_BLOCK: usize = 0;
static mut ACTIVE_BLOCKS: usize = 0;
static mut SCAN_BLOCK: usize = 0;
static mut SCAN_LINE: usize = 0;
static mut LARGE_HEAD: *mut LargeHdr = core::ptr::null_mut();
static mut LARGE_COUNT: usize = 0;
static mut LARGE_MIN: usize = usize::MAX;
static mut LARGE_MAX: usize = 0;
static mut ALLOC_SINCE_GC: usize = 0;
static mut LIVE_BYTES: usize = 0;
static mut GC_THRESHOLD: usize = INITIAL_GC_THRESHOLD;

pub unsafe fn init_gc(stack_top: *const u64) {
    unsafe {
        STACK_TOP = stack_top;
        ROOT_STACK_PTR = (&raw mut ROOT_STACK).cast::<u64>();
        GLOBAL_ROOTS_PTR = (&raw mut GLOBAL_SLOTS).cast::<u64>();
        let raw = sys::mmap_reserve(ARENA_BYTES + BLOCK_SIZE);
        let mask = BLOCK_SIZE - 1;
        ARENA_BASE = ((raw as usize + mask) & !mask) as *mut u8;
        ALLOC_BITS = sys::mmap_reserve(MARK_BITS_BYTES);
        MARK_BITS = sys::mmap_reserve(MARK_BITS_BYTES);
        LINE_MARKS = sys::mmap_reserve(LINE_MARKS_BYTES);
        MARK_STACK = sys::mmap_reserve(MARK_STACK_BYTES).cast::<*mut u8>();
        GC_THRESHOLD = INITIAL_GC_THRESHOLD;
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
    unsafe { ROOT_STACK_PTR = mark }
}

#[inline]
unsafe fn mark_alloc_bit(p: *mut u8) {
    let word_idx = (p as usize - unsafe { ARENA_BASE } as usize) >> 3;
    let byte_p = unsafe { ALLOC_BITS.add(word_idx >> 3) };
    unsafe { *byte_p |= 1_u8 << (word_idx & 7) };
}

#[inline]
unsafe fn is_alloc_bit(word_idx: usize) -> bool {
    let byte = unsafe { *ALLOC_BITS.add(word_idx >> 3) };
    (byte & (1_u8 << (word_idx & 7))) != 0
}

#[inline]
pub unsafe fn alloc_bytes(size: usize) -> *mut u8 {
    let aligned = align_up_8(size);
    unsafe {
        if aligned <= LARGE_OBJ_THRESH {
            let avail = (HEAP_END as usize).saturating_sub(HEAP_PTR as usize);
            if aligned <= avail {
                let p = HEAP_PTR;
                HEAP_PTR = p.add(aligned);
                mark_alloc_bit(p);
                return p;
            }
        }
        alloc_slow(aligned)
    }
}

#[cold]
#[inline(never)]
unsafe fn alloc_slow(aligned: usize) -> *mut u8 {
    unsafe {
        if aligned > LARGE_OBJ_THRESH {
            if ALLOC_SINCE_GC >= GC_THRESHOLD {
                collect();
            }
            return alloc_large(aligned);
        }
        if ALLOC_SINCE_GC < GC_THRESHOLD && (find_next_hole(aligned) || grab_fresh_block()) {
            return bump_current(aligned);
        }
        collect();
        if find_next_hole(aligned) || grab_fresh_block() {
            return bump_current(aligned);
        }
        sys::exit_group(1)
    }
}

#[inline]
unsafe fn bump_current(aligned: usize) -> *mut u8 {
    unsafe {
        let p = HEAP_PTR;
        HEAP_PTR = p.add(aligned);
        mark_alloc_bit(p);
        p
    }
}

#[inline]
fn align_page(n: usize) -> usize {
    let mask = PAGE_BYTES - 1;
    (n + mask) & !mask
}

unsafe fn alloc_large(aligned: usize) -> *mut u8 {
    let map_bytes = align_page(LARGE_HDR_SIZE + aligned);
    let raw = unsafe { sys::mmap_anon(map_bytes) };
    let hdr = raw.cast::<LargeHdr>();
    unsafe {
        (*hdr).next = LARGE_HEAD;
        (*hdr).size_and_mark = map_bytes;
        LARGE_HEAD = hdr;
        LARGE_COUNT += 1;
        let payload = raw.add(LARGE_HDR_SIZE);
        let addr = payload as usize;
        if addr < LARGE_MIN {
            LARGE_MIN = addr;
        }
        if addr > LARGE_MAX {
            LARGE_MAX = addr;
        }
        ALLOC_SINCE_GC += map_bytes;
        payload
    }
}

#[inline]
unsafe fn blk_state(b: usize) -> u8 {
    unsafe { *(&raw const BLK_STATES).cast::<u8>().add(b) }
}

#[inline]
unsafe fn set_blk_state(b: usize, val: u8) {
    unsafe { *(&raw mut BLK_STATES).cast::<u8>().add(b) = val };
}

unsafe fn grab_fresh_block() -> bool {
    unsafe {
        if HIGH_BLOCK >= NUM_BLOCKS {
            return false;
        }
        let b = HIGH_BLOCK;
        HIGH_BLOCK += 1;
        SCAN_BLOCK = HIGH_BLOCK;
        SCAN_LINE = 0;
        set_blk_state(b, BLK_USED);
        ACTIVE_BLOCKS += 1;
        let ptr = ARENA_BASE.add(b << BLOCK_SHIFT);
        HEAP_PTR = ptr;
        HEAP_END = ptr.add(BLOCK_SIZE);
        ALLOC_SINCE_GC += BLOCK_SIZE;
        true
    }
}

unsafe fn find_next_hole(needed: usize) -> bool {
    let need_lines = (needed + LINE_SIZE - 1) >> LINE_SHIFT;
    unsafe {
        let mut b = SCAN_BLOCK;
        let mut l = SCAN_LINE;
        while b < HIGH_BLOCK {
            let lm = LINE_MARKS.add(b * LINES_PER_BLOCK);
            while l < LINES_PER_BLOCK {
                if *lm.add(l) != 0 {
                    l += 1;
                    continue;
                }
                let start = l;
                while l < LINES_PER_BLOCK && *lm.add(l) == 0 {
                    l += 1;
                }
                if l - start >= need_lines {
                    return commit_hole(b, start, l);
                }
            }
            b += 1;
            l = 0;
        }
        SCAN_BLOCK = HIGH_BLOCK;
        SCAN_LINE = 0;
        false
    }
}

unsafe fn commit_hole(b: usize, start: usize, end: usize) -> bool {
    unsafe {
        if blk_state(b) == BLK_EMPTY {
            set_blk_state(b, BLK_USED);
            ACTIVE_BLOCKS += 1;
        }
        let base = ARENA_BASE.add((b << BLOCK_SHIFT) + (start << LINE_SHIFT));
        let bytes = (end - start) << LINE_SHIFT;
        HEAP_PTR = base;
        HEAP_END = base.add(bytes);
        SCAN_BLOCK = b;
        SCAN_LINE = end;
        ALLOC_SINCE_GC += bytes;
        true
    }
}

#[inline]
fn is_heap_tagged(v: u64) -> bool {
    tag_of(v) >= TAG_STR && v != TOMBSTONE_KEY
}

#[inline]
unsafe fn in_arena(ptr: *const u8) -> bool {
    let base = unsafe { ARENA_BASE } as usize;
    (ptr as usize).wrapping_sub(base) < ARENA_BYTES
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

#[inline]
unsafe fn push_mark(ptr: *mut u8) {
    unsafe {
        if MARK_SP < MARK_STACK_CAP {
            *MARK_STACK.add(MARK_SP) = ptr;
            MARK_SP += 1;
        } else {
            MARK_OVERFLOW = true;
        }
    }
}

unsafe fn mark_ptr(ptr: *mut u8) {
    if ptr.is_null() {
        return;
    }
    if unsafe { in_arena(ptr) } {
        let word_idx = (ptr as usize - unsafe { ARENA_BASE } as usize) >> 3;
        let byte_p = unsafe { MARK_BITS.add(word_idx >> 3) };
        let bit = 1_u8 << (word_idx & 7);
        let cur = unsafe { *byte_p };
        if (cur & bit) == 0 {
            unsafe {
                *byte_p = cur | bit;
                push_mark(ptr);
            }
        }
        return;
    }
    let addr = ptr as usize;
    unsafe {
        if LARGE_COUNT == 0 || addr < LARGE_MIN || addr > LARGE_MAX {
            return;
        }
        mark_large_if_found(ptr);
    }
}

unsafe fn mark_large_if_found(ptr: *mut u8) {
    let mut cur = unsafe { LARGE_HEAD };
    while !cur.is_null() {
        let payload = unsafe { cur.cast::<u8>().add(LARGE_HDR_SIZE) };
        if payload == ptr {
            let sm = unsafe { (*cur).size_and_mark };
            if (sm & 1) == 0 {
                unsafe {
                    (*cur).size_and_mark = sm | 1;
                    push_mark(ptr);
                }
            }
            return;
        }
        cur = unsafe { (*cur).next };
    }
}

#[inline]
unsafe fn mark_val(v: u64) {
    if is_heap_tagged(v) {
        unsafe { mark_ptr((v & PAYLOAD_MASK) as *mut u8) };
    }
}

unsafe fn mark_interior_buf(data: *mut u8) {
    if !data.is_null() {
        unsafe { mark_ptr(data.sub(RAW_BUF_DATA_OFF)) };
    }
}

unsafe fn mark_val_slice(mut ptr: *const u64, count: usize) {
    let mut i = 0;
    while i < count {
        unsafe {
            mark_val(*ptr);
            ptr = ptr.add(1);
        }
        i += 1;
    }
}

unsafe fn mark_obj_lines(ptr: *mut u8, size: usize) {
    let off = ptr as usize - unsafe { ARENA_BASE } as usize;
    let l0 = off >> LINE_SHIFT;
    let l1 = (off + size - 1) >> LINE_SHIFT;
    let mut l = l0;
    while l <= l1 {
        unsafe { *LINE_MARKS.add(l) = 1 };
        l += 1;
    }
}

unsafe fn scan_object_fields(ptr: *const u8) {
    let hdr = unsafe { *(ptr as *const u64) };
    let kind = hdr_kind(hdr);
    let sub = hdr_sub(hdr);
    let meta = hdr_meta(hdr) as usize;
    unsafe {
        match kind {
            KIND_STR if sub == STR_SUB_SLICE => mark_val(*(ptr.add(STR_SLICE_BASE_OFF) as *const u64)),
            KIND_TBL => {
                mark_interior_buf(*(ptr.add(TBL_ARR_DATA_OFF) as *const *mut u8));
                mark_interior_buf(*(ptr.add(TBL_HASH_DATA_OFF) as *const *mut u8));
                mark_val(*(ptr.add(TBL_META_OFF) as *const u64));
            }
            KIND_ARR => mark_interior_buf(*(ptr.add(ARR_DATA_OFF) as *const *mut u8)),
            KIND_CLOSURE => mark_val_slice(ptr.add(CLOSURE_ENV_OFF) as *const u64, meta),
            KIND_UPVAL => mark_val(*(ptr.add(UPVAL_VAL_OFF) as *const u64)),
            KIND_STRUCT => {
                mark_val(*(ptr.add(STRUCT_META_OFF) as *const u64));
                let mut mask = crate::struct_rt::struct_ptr_mask(sub);
                while mask != 0 {
                    let bit = mask.trailing_zeros() as usize;
                    mask &= mask - 1;
                    mark_val(*(ptr.add(STRUCT_FIELDS_OFF + bit * PTR_ALIGN) as *const u64));
                }
            }
            KIND_RAW_BUF if sub == RAW_SUB_VALS => {
                mark_val_slice(ptr.add(RAW_BUF_DATA_OFF) as *const u64, meta);
            }
            _ => {}
        }
    }
}

unsafe fn scan_native_stack(sp: *const u64) {
    let top = unsafe { STACK_TOP };
    let mut p = sp;
    while p < top {
        unsafe { conservative_mark_word(*p) };
        p = unsafe { p.add(1) };
    }
}

unsafe fn conservative_mark_word(w: u64) {
    let candidate = if is_heap_tagged(w) {
        w & PAYLOAD_MASK
    } else if (w >> 48) == 0 {
        w
    } else {
        return;
    };
    if candidate == 0 || (candidate & 7) != 0 {
        return;
    }
    let off = (candidate as usize).wrapping_sub(unsafe { ARENA_BASE } as usize);
    let limit = unsafe { HIGH_BLOCK } << BLOCK_SHIFT;
    if off < limit {
        let word_idx = off >> 3;
        if unsafe { is_alloc_bit(word_idx) } {
            unsafe { mark_ptr(candidate as *mut u8) };
            return;
        }
        if word_idx > 0 && unsafe { is_alloc_bit(word_idx - 1) } {
            let obj = unsafe { (candidate as *mut u8).sub(RAW_BUF_DATA_OFF) };
            if hdr_kind(unsafe { *(obj as *const u64) }) == KIND_RAW_BUF {
                unsafe { mark_ptr(obj) };
            }
        }
        return;
    }
    unsafe { mark_large_conservative(candidate as *mut u8) };
}

unsafe fn mark_large_conservative(ptr: *mut u8) {
    let addr = ptr as usize;
    unsafe {
        if LARGE_COUNT == 0 || addr < LARGE_MIN || addr > LARGE_MAX.saturating_add(RAW_BUF_DATA_OFF) {
            return;
        }
        let mut cur = LARGE_HEAD;
        while !cur.is_null() {
            let payload = cur.cast::<u8>().add(LARGE_HDR_SIZE);
            if payload == ptr || payload.add(RAW_BUF_DATA_OFF) == ptr {
                let sm = (*cur).size_and_mark;
                if (sm & 1) == 0 {
                    (*cur).size_and_mark = sm | 1;
                    push_mark(payload);
                }
                return;
            }
            cur = (*cur).next;
        }
    }
}

unsafe fn scan_roots(sp: *const u64) {
    unsafe {
        scan_native_stack(sp);
        let root_base = (&raw mut ROOT_STACK).cast::<u64>();
        let root_count = (ROOT_STACK_PTR as usize - root_base as usize) / PTR_ALIGN;
        mark_val_slice(root_base, root_count);
        mark_val_slice(GLOBAL_ROOTS_PTR, GLOBAL_ROOTS_LEN);
        mark_val(LUA_ARG_TABLE);
        mark_val_slice((&raw const STDLIB_MODULES).cast::<u64>(), STDLIB_MOD_COUNT);
        mark_val_slice((&raw const EXTRA_RETS).cast::<u64>(), EXTRA_RET_COUNT.min(EXTRA_RETS_CAP));
    }
}

unsafe fn trace_one(ptr: *mut u8) {
    unsafe {
        if in_arena(ptr) {
            let size = obj_byte_size(ptr);
            mark_obj_lines(ptr, size);
            LIVE_BYTES += size;
        } else {
            let hdr = ptr.sub(LARGE_HDR_SIZE).cast::<LargeHdr>();
            LIVE_BYTES += (*hdr).size_and_mark & !1;
        }
        scan_object_fields(ptr);
    }
}

unsafe fn drain_mark_stack() {
    unsafe {
        loop {
            while MARK_SP > 0 {
                MARK_SP -= 1;
                let ptr = *MARK_STACK.add(MARK_SP);
                trace_one(ptr);
            }
            if !MARK_OVERFLOW {
                return;
            }
            MARK_OVERFLOW = false;
            rescan_marked_overflow();
        }
    }
}

unsafe fn rescan_marked_overflow() {
    let mb_len = unsafe { HIGH_BLOCK } * MARK_BITS_PER_BLOCK;
    let mut bi = 0;
    while bi < mb_len {
        let mut byte = unsafe { *MARK_BITS.add(bi) };
        while byte != 0 {
            let bit = byte.trailing_zeros() as usize;
            byte &= byte - 1;
            let word_idx = (bi << 3) + bit;
            let ptr = unsafe { ARENA_BASE.add(word_idx << 3) };
            let size = unsafe { obj_byte_size(ptr) };
            unsafe {
                mark_obj_lines(ptr, size);
                scan_object_fields(ptr);
            }
        }
        bi += 1;
    }
    let mut cur = unsafe { LARGE_HEAD };
    while !cur.is_null() {
        if (unsafe { (*cur).size_and_mark } & 1) != 0 {
            unsafe { scan_object_fields(cur.cast::<u8>().add(LARGE_HDR_SIZE)) };
        }
        cur = unsafe { (*cur).next };
    }
}

unsafe fn sweep_large() {
    let mut prev: *mut *mut LargeHdr = &raw mut LARGE_HEAD;
    let mut min_a = usize::MAX;
    let mut max_a = 0_usize;
    let mut count = 0_usize;
    unsafe {
        let mut cur = *prev;
        while !cur.is_null() {
            let next = (*cur).next;
            let sm = (*cur).size_and_mark;
            if (sm & 1) == 0 {
                *prev = next;
                sys::munmap_anon(cur.cast::<u8>(), sm);
            } else {
                (*cur).size_and_mark = sm & !1;
                let addr = cur.cast::<u8>().add(LARGE_HDR_SIZE) as usize;
                if addr < min_a {
                    min_a = addr;
                }
                if addr > max_a {
                    max_a = addr;
                }
                count += 1;
                prev = &raw mut (*cur).next;
            }
            cur = next;
        }
        LARGE_COUNT = count;
        LARGE_MIN = min_a;
        LARGE_MAX = max_a;
    }
}

unsafe fn block_all_lines_free(b: usize) -> bool {
    let p = unsafe { LINE_MARKS.add(b * LINES_PER_BLOCK).cast::<u64>() };
    let mut i = 0;
    while i < U64_WORDS_PER_LINE_BLOCK {
        if unsafe { *p.add(i) } != 0 {
            return false;
        }
        i += 1;
    }
    true
}

unsafe fn sweep_blocks() {
    unsafe {
        let mut b = 0;
        while b < HIGH_BLOCK {
            if blk_state(b) == BLK_USED
                && block_all_lines_free(b)
                && ACTIVE_BLOCKS * BLOCK_SIZE > REUSE_NO_MADVISE_LIMIT
            {
                sys::madvise_dontneed(ARENA_BASE.add(b << BLOCK_SHIFT), BLOCK_SIZE);
                set_blk_state(b, BLK_EMPTY);
                ACTIVE_BLOCKS -= 1;
            }
            b += 1;
        }
        while HIGH_BLOCK > 0 && blk_state(HIGH_BLOCK - 1) == BLK_EMPTY {
            HIGH_BLOCK -= 1;
        }
    }
}

core::arch::global_asm!(
    "gc_collect_trampoline:",
    "push rbx",
    "push rbp",
    "push r12",
    "push r13",
    "push r14",
    "push r15",
    "sub rsp, 8",
    "mov rdi, rsp",
    "call {inner}",
    "add rsp, 8",
    "pop r15",
    "pop r14",
    "pop r13",
    "pop r12",
    "pop rbp",
    "pop rbx",
    "ret",
    inner = sym collect_inner,
);

unsafe extern "C" {
    fn gc_collect_trampoline();
}

pub unsafe fn collect() {
    unsafe { gc_collect_trampoline() };
}

#[inline(never)]
unsafe extern "C" fn collect_inner(sp: *const u64) {
    unsafe {
        let old_hb = HIGH_BLOCK;
        if old_hb > 0 {
            sys::memset(MARK_BITS.cast(), 0, old_hb * MARK_BITS_PER_BLOCK);
            sys::memset(LINE_MARKS.cast(), 0, old_hb * LINES_PER_BLOCK);
        }
        MARK_SP = 0;
        MARK_OVERFLOW = false;
        LIVE_BYTES = 0;
        scan_roots(sp);
        drain_mark_stack();
        sweep_large();
        sweep_blocks();
        if HIGH_BLOCK < old_hb {
            let off = HIGH_BLOCK * MARK_BITS_PER_BLOCK;
            sys::memset(ALLOC_BITS.add(off).cast(), 0, (old_hb - HIGH_BLOCK) * MARK_BITS_PER_BLOCK);
        }
        let tmp = ALLOC_BITS;
        ALLOC_BITS = MARK_BITS;
        MARK_BITS = tmp;
        ALLOC_SINCE_GC = 0;
        GC_THRESHOLD = LIVE_BYTES.saturating_mul(2).clamp(INITIAL_GC_THRESHOLD, MAX_GC_THRESHOLD);
        SCAN_BLOCK = 0;
        SCAN_LINE = 0;
        HEAP_PTR = core::ptr::null_mut();
        HEAP_END = core::ptr::null_mut();
    }
}
