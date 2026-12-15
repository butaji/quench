//! Object layouts: every fact an object record shares with the other objects of its kind,
//! interned once. An ordinary object's header used to be two words of its own, `meta`
//! (prototype link and flags) and `auxiliary` (shape and storage form), eight bytes per object
//! for facts that thousands of objects repeat. A record now holds one 32-bit layout id, and the
//! pair lives once in this table: the header word `meta | auxiliary << 32` at the id's entry.
//!
//! The table is process-wide and append-only. An entry is written before its id is handed out
//! and never changes after, so a reader on any thread (a marker, compiled code) reads it with a
//! plain load that the compiler may merge and hoist like any read of immutable memory, and a
//! specializer may treat it as read-only (`staged::Table::Layouts`).
//! Ids name bit patterns, not heap objects: two heaps share an entry when their headers are
//! equal, and an entry outlives the objects that used it. Entry 0 is the all-zero header.
//!
//! Interning goes through a global direct-mapped cache of ids before the global map: a cached
//! id is checked against its own entry, so a racy or stale cache slot only misses, and a header
//! write (a shape transition, a prototype change) costs a hash, two loads and a compare in the
//! common case.

use quench_edge::LayoutId;
use rustc_hash::FxHashMap;
#[cfg(not(any(
    all(target_arch = "x86_64", target_os = "linux"),
    all(target_arch = "aarch64", target_vendor = "apple")
)))]
use std::cell::UnsafeCell;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

pub use crate::staged::layout_offsets::LAYOUT_CAPACITY;

/// On x86-64 Linux the table sits at a fixed low address, mapped before `main`
/// (`map_fixed_table`), so a read of an entry is one instruction with the address as its
/// displacement: no base to load from the GOT, no register to hold it. The address sits above
/// the range the kernel randomizes a non-PIE program's break into (up to 1 GiB past the image)
/// and below 2 GiB, the reach of a sign-extended 32-bit displacement; a break that grows into
/// it only sends `malloc` to `mmap`.
#[cfg(any(
    all(target_arch = "x86_64", target_os = "linux"),
    all(target_arch = "aarch64", target_vendor = "apple")
))]
const FIXED_TABLE: usize = crate::staged::layout_offsets::LAYOUT_TABLE_BASE as usize;

/// The table's fixed address is what compiled code reads (`staged::Table::Layouts`), so it is
/// mapped before `main` on every target: on Apple AArch64 the 32 MiB table sits at 4 TiB
/// (`LAYOUT_TABLE_BASE`) to stay clear of the dyld shared cache slide across reboots.
#[cfg(all(target_arch = "aarch64", target_vendor = "apple"))]
extern "C" fn map_fixed_table() {
    // SAFETY: an anonymous private mapping at the address compiled code reads; the kernel
    // replaces whatever the hint found, and the check below aborts on any other address.
    let mapped = unsafe {
        libc::mmap(
            FIXED_TABLE as *mut libc::c_void,
            LAYOUT_CAPACITY * size_of::<u64>(),
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE | libc::MAP_ANON | libc::MAP_FIXED,
            -1,
            0,
        )
    };
    if mapped as usize != FIXED_TABLE {
        eprintln!("quench: cannot map the object layout table at {FIXED_TABLE:#x}");
        std::process::abort();
    }
}

#[cfg(all(target_arch = "aarch64", target_vendor = "apple"))]
#[used]
#[unsafe(link_section = "__DATA,__mod_init_func")]
static MAP_FIXED_TABLE: extern "C" fn() = map_fixed_table;

/// The layout table's range where it sits at its fixed address, mapped before `main`: a dump of
/// the process carries its written pages.
pub fn fixed_table_range() -> Option<(usize, usize)> {
    #[cfg(all(target_arch = "x86_64", target_os = "linux"))]
    return Some((FIXED_TABLE, LAYOUT_CAPACITY * size_of::<u64>()));
    #[cfg(not(all(target_arch = "x86_64", target_os = "linux")))]
    None
}

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
extern "C" fn map_fixed_table() {
    // SAFETY: an anonymous private mapping at an address nothing else may hold (NOREPLACE).
    let mapped = unsafe {
        libc::mmap(
            FIXED_TABLE as *mut libc::c_void,
            LAYOUT_CAPACITY * size_of::<u64>(),
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE
                | libc::MAP_ANONYMOUS
                | libc::MAP_NORESERVE
                | libc::MAP_FIXED_NOREPLACE,
            -1,
            0,
        )
    };
    if mapped as usize != FIXED_TABLE {
        eprintln!("quench: cannot map the object layout table at {FIXED_TABLE:#x}");
        std::process::abort();
    }
}

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
#[used]
#[unsafe(link_section = ".init_array")]
static MAP_FIXED_TABLE: extern "C" fn() = map_fixed_table;

#[cfg(not(any(
    all(target_arch = "x86_64", target_os = "linux"),
    all(target_arch = "aarch64", target_vendor = "apple")
)))]
#[repr(C, align(4096))]
struct Table(UnsafeCell<[u64; LAYOUT_CAPACITY]>);
// SAFETY: an entry is written once, under `MAP`'s lock, before its id exists anywhere; every
// read of it follows the id's publication, and no entry is written twice.
#[cfg(not(any(
    all(target_arch = "x86_64", target_os = "linux"),
    all(target_arch = "aarch64", target_vendor = "apple")
)))]
unsafe impl Sync for Table {}

// SAFETY: all-zero bits are a valid table; the zeroed static lands in .bss.
#[cfg(not(any(
    all(target_arch = "x86_64", target_os = "linux"),
    all(target_arch = "aarch64", target_vendor = "apple")
)))]
static TABLE: Table = unsafe { std::mem::zeroed() };
static NEXT: AtomicU32 = AtomicU32::new(1);
static MAP: Mutex<Option<FxHashMap<u64, u32>>> = Mutex::new(None);

const CACHE_BITS: u32 = 12;
static CACHE: [AtomicU32; 1 << CACHE_BITS] = [const { AtomicU32::new(0) }; 1 << CACHE_BITS];

/// The base address of the table, entry `id` at `id * 8` past it.
#[inline(always)]
pub fn table_base() -> *const u64 {
    #[cfg(any(
        all(target_arch = "x86_64", target_os = "linux"),
        all(target_arch = "aarch64", target_vendor = "apple")
    ))]
    return FIXED_TABLE as *const u64;
    #[cfg(not(any(
        all(target_arch = "x86_64", target_os = "linux"),
        all(target_arch = "aarch64", target_vendor = "apple")
    )))]
    return TABLE.0.get().cast();
}

/// The header word of layout `id`.
#[inline(always)]
pub(crate) fn word(id: LayoutId) -> u64 {
    debug_assert!(id.index() < LAYOUT_CAPACITY);
    // SAFETY: every id came from `intern`, below the capacity, and its entry was written
    // before the id was handed out and never changes (`Table`).
    unsafe { *table_base().add(id.index()) }
}

/// The auxiliary word (shape and storage form) of layout `id`: the low half of its header word
/// (`NATIVE_OBJECT_AUXILIARY_OFFSET`). A specializer reads it at compile time from an id it
/// guards, so the residual tests none of its bits. A word past the table (a cleared hint's
/// sentinel) names no layout: its auxiliary word is 0.
#[inline(always)]
pub fn auxiliary(id: LayoutId) -> u32 {
    if id.index() >= LAYOUT_CAPACITY {
        return 0;
    }
    word(id) as u32
}

/// The layout id of the header `word`.
#[inline(always)]
pub(crate) fn intern(word: u64) -> LayoutId {
    if word == 0 {
        return LayoutId::from_raw(0);
    }
    let slot = crate::fibonacci::slot(word, CACHE_BITS);
    // Acquire pairs with `intern_slow`'s Release store to `CACHE[slot]`, establishing happens-before
    // for the non-atomic table read in `self::word(id)`.
    let id = LayoutId::from_raw(CACHE[slot].load(Ordering::Acquire));
    if self::word(id) == word {
        return id;
    }
    intern_slow(word, slot)
}

#[cold]
#[inline(never)]
fn intern_slow(word: u64, slot: usize) -> LayoutId {
    let mut map = MAP.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let map = map.get_or_insert_with(FxHashMap::default);
    let raw = *map.entry(word).or_insert_with(|| {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        assert!((id as usize) < LAYOUT_CAPACITY, "object layout table full");
        // SAFETY: a fresh id below the capacity: no reader can name it yet (`Table`).
        unsafe { *table_base().cast_mut().add(id as usize) = word };
        std::sync::atomic::fence(Ordering::Release);
        id
    });
    // Release publishes the written table entry at `id` to readers loading `CACHE[slot]` with Acquire.
    CACHE[slot].store(raw, Ordering::Release);
    LayoutId::from_raw(raw)
}

/// The rows a snapshot keeps: the header word of every id from 1 up to the next unused one, in id
/// order. A row holds no address: its halves are the prototype index, the flags, the shape and the
/// storage form, all integers. Taken under `MAP`, so no id is handed out meanwhile.
pub(crate) fn snapshot_rows() -> Vec<u64> {
    let _map = MAP.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let next = NEXT.load(Ordering::Acquire) as usize;
    (1..next).map(|id| word(LayoutId::from_raw(id as u32))).collect()
}

/// Installs a snapshot's rows (`snapshot_rows`), so id `index + 1` names `rows[index]`: the ids are
/// the snapshot's, and nothing is re-interned. An id this process already handed out must hold the
/// same row, and a row interned under another id refuses the install (`None`), since equal ids must
/// mean equal headers. Runs before any record is read.
pub(crate) fn install_rows(rows: &[u64]) -> Option<()> {
    if rows.len() + 1 > LAYOUT_CAPACITY {
        return None;
    }
    let mut map = MAP.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let map = map.get_or_insert_with(FxHashMap::default);
    let next = NEXT.load(Ordering::Acquire) as usize;
    for (index, &row) in rows.iter().enumerate() {
        install_row(map, next, (index + 1) as u32, row)?;
    }
    NEXT.store(next.max(rows.len() + 1) as u32, Ordering::Release);
    Some(())
}

/// Writes `row` at `id`, unless the process holds it under `id` already. An unused id is written
/// under `MAP`'s lock before any reader can name it; a used id holding another row refuses.
fn install_row(map: &mut FxHashMap<u64, u32>, next: usize, id: u32, row: u64) -> Option<()> {
    match map.get(&row) {
        Some(&held) => (held == id).then_some(()),
        None if (id as usize) < next => None,
        None => {
            // SAFETY: `id` is a fresh id below the capacity, and no reader can name it yet (`Table`).
            unsafe { *table_base().cast_mut().add(id as usize) = row };
            std::sync::atomic::fence(Ordering::Release);
            map.insert(row, id);
            Some(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interning_is_stable_and_reads_back() {
        assert_eq!(intern(0), LayoutId::from_raw(0));
        assert_eq!(word(LayoutId::from_raw(0)), 0);
        let a = intern(0x1234_5678_9abc_def0);
        let b = intern(0x0fed_cba9_8765_4321);
        assert_ne!(a, b);
        assert_eq!(intern(0x1234_5678_9abc_def0), a);
        assert_eq!(word(a), 0x1234_5678_9abc_def0);
        assert_eq!(word(b), 0x0fed_cba9_8765_4321);
        let other = std::thread::spawn(|| intern(0x1234_5678_9abc_def0))
            .join()
            .unwrap();
        assert_eq!(other, a);
    }

    #[test]
    fn concurrent_intern_and_read_back() {
        const THREADS: u64 = 4;
        const WORDS_PER_THREAD: u64 = 256;
        const SHARED_WORD_BASE: u64 = 0x517c_c1b7_2722_0a00;
        const UNIQUE_THREAD_SHIFT: u32 = 32;
        const UNIQUE_WORD_BIAS: u64 = 1;

        let barrier = std::sync::Arc::new(std::sync::Barrier::new(THREADS as usize));
        let handles: Vec<_> = (0..THREADS)
            .map(|tid| {
                let barrier = std::sync::Arc::clone(&barrier);
                std::thread::spawn(move || {
                    barrier.wait();
                    for step in 0..WORDS_PER_THREAD {
                        let shared = SHARED_WORD_BASE | step;
                        let unique = ((tid + UNIQUE_WORD_BIAS) << UNIQUE_THREAD_SHIFT) | step;
                        assert_eq!(word(intern(shared)), shared);
                        assert_eq!(word(intern(unique)), unique);
                    }
                })
            })
            .collect();
        for handle in handles {
            handle.join().unwrap();
        }
    }
}
