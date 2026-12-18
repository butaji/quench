//! The code generator thread's scratch arena: large blocks that never touch glibc's arenas.
//!
//! A compile allocates megabytes of Cranelift scratch in blocks above `MAX_SMALL_BYTES`, which
//! the system allocator serves from the thread's malloc arena. Those blocks fragment it, and
//! `malloc_trim` (or glibc's own trimming) then advises every free run with its own
//! `madvise(MADV_DONTNEED)`: each one a cross-CPU TLB shootdown that interrupts the program's
//! thread (V8-v7 earley-boyer, JIT, x86_64: ~7,500 calls against ~385 without the generator,
//! about 2,300 of them from the generator's per-compile release).
//!
//! The thread adopts one reserved region (`adopt`) and takes power-of-two blocks from it:
//! a freed block joins its class's list and the next request of the class pops it, so a
//! recurring compile reuses the same pages with no system call. When nothing is live the
//! region resets and the used span returns with one call (`release`), which the thread makes
//! once per idle period rather than once per compile. A bump arena reset per compile was
//! rejected: results the program keeps (a code vector moved to it) would pin a compile's
//! whole arena; per-block size classes let them pin only themselves, and `release` then
//! returns the free blocks of the largest classes one by one.
//!
//! Any thread may free a block (`owns`); only adopting threads allocate.

use std::alloc::Layout;
use std::cell::Cell;
use std::ptr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use super::span::{self, Span};
use super::{MAX_SMALL_BYTES, PAGE_BYTES};

/// log2 of the smallest scratch class: the first power of two above `MAX_SMALL_BYTES`.
const MIN_SHIFT: u32 = MAX_SMALL_BYTES.trailing_zeros() + 1;
/// log2 of the largest scratch class, 1 MiB: where the system allocator maps blocks itself
/// and `large` takes over.
const MAX_SHIFT: u32 = 20;
const CLASSES: usize = (MAX_SHIFT - MIN_SHIFT + 1) as usize;
/// The largest request served: its alignment is the smallest class's, which every block has.
const MAX_ALIGN: usize = 1 << MIN_SHIFT;
/// Address space reserved for the arena, faulted by first touch: a compile's scratch peaked
/// near 100 MB on the largest bodies; past this the system allocator serves the rest.
const ARENA_BYTES: usize = 1 << 30;
/// Bytes of one requested-size slot: a `u32`.
const SLOT_BYTES: usize = 4;
/// One slot per smallest class: the arena's blocks of that class start at most one per slot.
const SLOTS: usize = ARENA_BYTES >> MIN_SHIFT;
/// The arena's mapping: the arena, then the slot table that `requested_slot` indexes.
const MAPPED_BYTES: usize = ARENA_BYTES + SLOTS * SLOT_BYTES;
/// log2 of the system page: `release_phase` returns the free blocks of a page or more.
const PAGE_SHIFT: u32 = 12;
/// Bits in one word of the free bitmaps.
const WORD_BITS: usize = 64;

const _: () =
    assert!(MAX_SMALL_BYTES.is_power_of_two() && MIN_SHIFT > MAX_SMALL_BYTES.trailing_zeros());
// A block of a page or more starts on a page: every block starts at a multiple of its size.
const _: () = assert!(PAGE_BYTES == 2 << MIN_SHIFT);
const _: () = assert!(ARENA_BYTES.is_multiple_of(1 << MAX_SHIFT));

/// The arena's state, behind one lock: the adopting thread allocates and any thread frees.
/// Blocks are buddies: a block of class `c` starts at an offset that is a multiple of its size,
/// so its buddy is the offset with that size's bit flipped. A freed block whose buddy is free
/// joins it into the next class, and a request with no free block of its class splits a larger
/// one: a compile's growing vectors reuse the pages of their earlier, smaller blocks, so the
/// resident span follows the compile's live bytes, not every size it ever asked for. Which
/// blocks are free lives beside the arena (`free_bits`), never in the blocks: a free block's
/// pages stay untouched until a request takes it.
struct Arena {
    /// Start of the used span's unused remainder, as an offset from `BASE`.
    used: usize,
    /// Which blocks of each class are free, by offset over the class size (`free_word`).
    free_bits: [u64; FREE_WORDS],
    /// Blocks handed out and not freed back.
    live: usize,
}

/// The words of class `class`'s free bits start at `bits_base(class)`.
const fn bits_base(class: usize) -> usize {
    let mut base = 0;
    let mut below = 0;
    while below < class {
        base += (ARENA_BYTES >> (below as u32 + MIN_SHIFT)).div_ceil(WORD_BITS);
        below += 1;
    }
    base
}
const FREE_WORDS: usize = bits_base(CLASSES);

/// The word and bit of the block at `offset` of class `class` in `free_bits`.
fn free_word(class: usize, offset: usize) -> (usize, u64) {
    let index = offset >> (class as u32 + MIN_SHIFT);
    (
        bits_base(class) + index / WORD_BITS,
        1 << (index % WORD_BITS),
    )
}

const fn class_bytes(class: usize) -> usize {
    1 << (class as u32 + MIN_SHIFT)
}

impl Arena {
    /// The words of class `class`'s free bits that cover the used span.
    fn class_words(&self, class: usize) -> std::ops::Range<usize> {
        bits_base(class)
            ..bits_base(class) + (self.used >> (class as u32 + MIN_SHIFT)).div_ceil(WORD_BITS)
    }

    fn is_free(&self, class: usize, offset: usize) -> bool {
        let (word, bit) = free_word(class, offset);
        self.free_bits[word] & bit != 0
    }

    fn set_free(&mut self, class: usize, offset: usize, free: bool) {
        let (word, bit) = free_word(class, offset);
        if free {
            self.free_bits[word] |= bit
        } else {
            self.free_bits[word] &= !bit
        }
    }

    /// The offset of a free block of class `class`, taken: the lowest, so blocks pack low.
    fn take(&mut self, class: usize) -> Option<usize> {
        let words = self.class_words(class);
        let first = words.start;
        let (word, bits) = words
            .map(|word| (word, self.free_bits[word]))
            .find(|(_, bits)| *bits != 0)?;
        let offset = ((word - first) * WORD_BITS + bits.trailing_zeros() as usize)
            << (class as u32 + MIN_SHIFT);
        self.set_free(class, offset, false);
        Some(offset)
    }

    /// Frees the block at `offset` of class `class`, joined with its free buddies.
    fn release_block(&mut self, mut class: usize, mut offset: usize) {
        while class + 1 < CLASSES {
            let buddy = offset ^ class_bytes(class);
            if buddy >= self.used || !self.is_free(class, buddy) {
                break;
            }
            self.set_free(class, buddy, false);
            offset = offset.min(buddy);
            class += 1;
        }
        self.set_free(class, offset, true);
    }

    /// Every free block of class `class`, as offsets.
    fn free_blocks(&self, class: usize) -> impl Iterator<Item = usize> + '_ {
        let first = self.class_words(class).start;
        self.class_words(class).flat_map(move |word| {
            let bits = self.free_bits[word];
            (0..WORD_BITS)
                .filter(move |bit| bits & (1 << bit) != 0)
                .map(move |bit| ((word - first) * WORD_BITS + bit) << (class as u32 + MIN_SHIFT))
        })
    }
}

static ARENA: Mutex<Arena> = Mutex::new(Arena {
    used: 0,
    free_bits: [0; FREE_WORDS],
    live: 0,
});
static BASE: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static ADOPTED: Cell<bool> = const { Cell::new(false) };
}

/// The power-of-two scratch class of `size` bytes: the index of the smallest power of two that
/// holds it, counted from `MIN_SHIFT`. A request below the smallest class takes class zero.
fn pow2_class_of(size: usize) -> usize {
    (size.next_power_of_two().trailing_zeros().max(MIN_SHIFT) - MIN_SHIFT) as usize
}

fn lock() -> std::sync::MutexGuard<'static, Arena> {
    ARENA.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The requested-size slot of the block at `offset` from `base`: the size its `alloc` was asked
/// for while a live block starts there, zero otherwise.
///
/// # Safety
/// `base` is the arena's mapping, whose slot table follows the arena, and `offset` is below
/// `ARENA_BYTES`.
unsafe fn requested_slot(base: usize, offset: usize) -> *mut u32 {
    ((base + ARENA_BYTES) as *mut u32).add(offset >> MIN_SHIFT)
}

/// Makes the calling thread's large blocks come from the arena, reserving it on first use.
pub fn adopt() {
    if BASE.load(Ordering::Relaxed) == 0 {
        // SAFETY: a fresh anonymous mapping, faulted on first touch; the result is checked.
        let base = unsafe {
            span::anon(
                MAPPED_BYTES,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_NORESERVE,
            )
        };
        if base != libc::MAP_FAILED {
            let _ = BASE.compare_exchange(0, base as usize, Ordering::AcqRel, Ordering::Relaxed);
            if BASE.load(Ordering::Relaxed) != base as usize {
                // SAFETY: lost the race; the mapping is unused.
                unsafe { libc::munmap(base, MAPPED_BYTES) };
            }
        }
    }
    let _ = ADOPTED.try_with(|adopted| adopted.set(true));
}

/// Ends the calling thread's adoption: its later large blocks come from the system allocator
/// again, and blocks it took stay the arena's until freed.
pub fn leave() {
    let _ = ADOPTED.try_with(|adopted| adopted.set(false));
}

/// Whether the calling thread's large blocks come from the arena.
pub fn adopted() -> bool {
    ADOPTED.try_with(Cell::get).unwrap_or(false)
}

/// Whether `layout` is served from the arena on this thread.
pub(crate) fn applies(layout: Layout) -> bool {
    layout.size() > MAX_SMALL_BYTES
        && layout.size() <= 1 << MAX_SHIFT
        && layout.align() <= MAX_ALIGN
        && BASE.load(Ordering::Relaxed) != 0
        && ADOPTED.try_with(Cell::get).unwrap_or(false)
}

/// Whether `block` lies in the arena.
pub(crate) fn owns(block: *const u8) -> bool {
    let base = BASE.load(Ordering::Relaxed);
    base != 0 && Span::new(base, ARENA_BYTES).contains(block)
}

/// A block for `layout` when this thread's requests of it come from the arena, else null.
pub(crate) fn alloc_for(layout: Layout) -> *mut u8 {
    if applies(layout) {
        alloc(layout)
    } else {
        ptr::null_mut()
    }
}

/// A block for `layout` (one `applies` accepted), or null when the arena is full.
fn alloc(layout: Layout) -> *mut u8 {
    let class = pow2_class_of(layout.size());
    let base = BASE.load(Ordering::Relaxed);
    let mut arena = lock();
    let split =
        (class..CLASSES).find_map(|larger| arena.take(larger).map(|offset| (larger, offset)));
    let offset = match split {
        Some((mut larger, offset)) => {
            // The halves above the request stay free, one per class.
            while larger > class {
                larger -= 1;
                arena.set_free(larger, offset + class_bytes(larger), true);
            }
            offset
        }
        None => {
            let bytes = class_bytes(class);
            // The block starts at a multiple of its size; the gap below goes to the free blocks.
            while !arena.used.is_multiple_of(bytes) {
                let gap = (arena.used.trailing_zeros() - MIN_SHIFT) as usize;
                let used = arena.used;
                arena.used += class_bytes(gap);
                arena.release_block(gap, used);
            }
            if arena.used + bytes > ARENA_BYTES {
                return ptr::null_mut();
            }
            arena.used += bytes;
            arena.used - bytes
        }
    };
    // SAFETY: `offset` is the start of the block just taken, so its slot is in the table.
    unsafe { *requested_slot(base, offset) = layout.size() as u32 };
    arena.live += 1;
    (base + offset) as *mut u8
}

/// Returns `block` (the arena's, per `owns`) to its class, joined with its free buddies. The
/// size is the request's, which rounds to the class the block came from.
pub(crate) fn free(block: *mut u8, layout: Layout) {
    let class = pow2_class_of(layout.size());
    let base = BASE.load(Ordering::Relaxed);
    let mut arena = lock();
    let offset = block as usize - base;
    // SAFETY: `block` is the arena's, so `offset` is below `ARENA_BYTES`; its slot is in the table.
    unsafe { *requested_slot(base, offset) = 0 };
    arena.release_block(class, offset);
    arena.live -= 1;
}

/// Returns the arena's pages to the system. With no live block the arena resets and its used
/// span goes in one call; otherwise every free block of a page or more goes, and so does the
/// unused tail of each live block (`release_live_tails`), while blocks stay live: a phase that
/// ends (`leave`) with a few of its blocks kept returns the rest of its pages.
pub fn release_phase() {
    release_from(PAGE_SHIFT);
}

fn release_from(partial_release_shift: u32) {
    let mut arena = lock();
    let base = BASE.load(Ordering::Relaxed);
    if base == 0 || arena.used == 0 {
        return;
    }
    if arena.live == 0 {
        // SAFETY: no block is live, so the span holds nothing in use; it reads zero after.
        unsafe { libc::madvise(base as *mut libc::c_void, arena.used, libc::MADV_DONTNEED) };
        for class in 0..CLASSES {
            let words = arena.class_words(class);
            arena.free_bits[words].fill(0);
        }
        arena.used = 0;
        return;
    }
    for class in (partial_release_shift.max(MIN_SHIFT) - MIN_SHIFT) as usize..CLASSES {
        let bytes = class_bytes(class);
        if bytes < PAGE_BYTES {
            continue;
        }
        for offset in arena.free_blocks(class) {
            // SAFETY: a free block of whole pages holds nothing in use.
            unsafe {
                libc::madvise(
                    (base + offset) as *mut libc::c_void,
                    bytes,
                    libc::MADV_DONTNEED,
                )
            };
        }
    }
    release_live_tails(base, arena.used);
}

/// Returns the page-aligned unused tail of each live block: the class bytes past its request,
/// which hold whatever an earlier, larger use of those pages left. The caller holds the lock.
fn release_live_tails(base: usize, used: usize) {
    for slot in 0..used >> MIN_SHIFT {
        let offset = slot << MIN_SHIFT;
        // SAFETY: `offset` is below `used`, so its slot is in the table.
        let requested = unsafe { *requested_slot(base, offset) } as usize;
        if requested == 0 {
            continue;
        }
        let class_end = offset + class_bytes(pow2_class_of(requested));
        let start = (offset + requested).next_multiple_of(PAGE_BYTES);
        let end = class_end & !(PAGE_BYTES - 1);
        if end > start {
            // SAFETY: the tail lies within the live block's class region, past its request.
            unsafe {
                libc::madvise(
                    (base + start) as *mut libc::c_void,
                    end - start,
                    libc::MADV_DONTNEED,
                )
            };
        }
    }
}

#[cfg(test)]
mod tests;
