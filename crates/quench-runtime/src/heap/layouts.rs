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
//! Interning goes through a direct index of ids with collision-only overflow: a cached
//! id is checked against its own entry, so a racy or stale cache slot only misses, and a header
//! write (a shape transition, a prototype change) costs a hash, two loads and a compare in the
//! common case.

use hashbrown::HashTable;
use quench_edge::LayoutId;
use rustc_hash::FxHashSet;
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
/// Each nonzero id lives in exactly one place, its direct slot or the overflow.
struct Index {
    next: u32,
    overflow: HashTable<LayoutId>,
}

static MAP: Mutex<Index> = Mutex::new(Index {
    next: 1,
    overflow: HashTable::new(),
});

const CACHE_BITS: u32 = 12;
static CACHE: [AtomicU32; 1 << CACHE_BITS] = [const { AtomicU32::new(0) }; 1 << CACHE_BITS];

/// The base address of the table, entry `id` at `id * 8` past it.
#[cfg_attr(not(quench_unoptimized), inline(always))]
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn auxiliary(id: LayoutId) -> u32 {
    if id.index() >= LAYOUT_CAPACITY {
        return 0;
    }
    word(id) as u32
}

/// The layout id of the header `word`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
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
    let mut index = MAP.lock().unwrap_or_else(|p| p.into_inner());
    index.intern(word, slot)
}

fn overflow_hash(row: u64) -> u64 {
    // Mix both halves even for layouts varying only in their upper word.
    row.wrapping_mul(crate::fibonacci::MULTIPLIER)
        .rotate_left(32)
}

impl Index {
    fn intern(&mut self, row: u64, slot: usize) -> LayoutId {
        // Another writer may have filled the slot while we waited for the lock.
        let old = LayoutId::from_raw(CACHE[slot].load(Ordering::Relaxed));
        let id = if old.raw() == 0 {
            self.append(row)
        } else {
            if word(old) == row {
                return old;
            }
            let hit = self
                .overflow
                .find_entry(overflow_hash(row), |id| word(*id) == row)
                .ok()
                .map(|entry| entry.remove().0);
            let id = hit.unwrap_or_else(|| self.append(row));
            self.overflow
                .insert_unique(overflow_hash(word(old)), old, |id| overflow_hash(word(*id)));
            id
        };
        CACHE[slot].store(id.raw(), Ordering::Release);
        id
    }

    fn append(&mut self, row: u64) -> LayoutId {
        let id = LayoutId::from_raw(self.next);
        assert!(id.index() < LAYOUT_CAPACITY, "object layout table full");
        // SAFETY: the lock owns the next unused id. Publication follows initialization.
        unsafe { *table_base().cast_mut().add(id.index()) = row };
        self.next += 1;
        id
    }

    fn rows(&self) -> impl Iterator<Item = u64> {
        (1..self.next).map(|id| word(LayoutId::from_raw(id)))
    }

    fn contains(&self, row: u64) -> bool {
        let slot = crate::fibonacci::slot(row, CACHE_BITS);
        let id = LayoutId::from_raw(CACHE[slot].load(Ordering::Relaxed));
        word(id) == row
            || self
                .overflow
                .find(overflow_hash(row), |id| word(*id) == row)
                .is_some()
    }

    fn install(&mut self, rows: &[u64]) -> Option<()> {
        if rows.len() >= LAYOUT_CAPACITY || self.rows().zip(rows).any(|(a, &b)| a != b) {
            return None;
        }
        // A published id can never be rolled back, even when a later row is invalid.
        let suffix = rows.get(self.next as usize - 1..).unwrap_or_default();
        let mut seen = FxHashSet::default();
        for &row in suffix {
            if row == 0 || self.contains(row) || !seen.insert(row) {
                return None;
            }
        }
        for &row in suffix {
            self.intern(row, crate::fibonacci::slot(row, CACHE_BITS));
        }
        Some(())
    }
}

/// Immutable headers in id order, excluding the reserved zero header.
pub(crate) fn snapshot_rows() -> Vec<u64> {
    MAP.lock()
        .unwrap_or_else(|p| p.into_inner())
        .rows()
        .collect()
}

/// Existing ids must match the snapshot prefix. Only a validated suffix is published.
pub(crate) fn install_rows(rows: &[u64]) -> Option<()> {
    MAP.lock().unwrap_or_else(|p| p.into_inner()).install(rows)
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
    fn colliding_rows_keep_their_ids_after_promotion() {
        let bucket = |row| crate::fibonacci::slot(row, CACHE_BITS);
        let rows: Vec<_> = (1..)
            .filter(|&row| bucket(row) == bucket(1))
            .take(32)
            .collect();
        let ids: Vec<_> = rows.iter().copied().map(intern).collect();
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    for _ in 0..8 {
                        for (&row, &id) in rows.iter().zip(&ids) {
                            assert_eq!(intern(row), id);
                            assert_eq!(word(id), row);
                        }
                    }
                });
            }
        });
    }

    #[test]
    fn rejected_suffix_publishes_no_ids() {
        let mut index = MAP.lock().unwrap();
        let mut rows: Vec<_> = index.rows().collect();
        let next = index.next;
        let fresh = (1..).find(|&row| !index.contains(row)).unwrap();
        rows.extend([fresh, fresh]);
        assert_eq!(index.install(&rows), None);
        assert_eq!(index.next, next);
        assert!(!index.contains(fresh));
        *rows.last_mut().unwrap() = 0;
        assert_eq!(index.install(&rows), None);
        rows.pop();
        assert_eq!(index.install(&rows), Some(()));
        assert_eq!(index.install(&rows), Some(()));
        assert_eq!(index.next, next + 1);
        rows[0] = 0;
        assert_eq!(index.install(&rows), None);
        drop(index);
        assert_eq!(intern(fresh).raw(), next);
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
