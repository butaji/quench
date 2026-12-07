//! The heap of a residual image's escaped objects (`aot::residual`): what a function that owns its objects
//! allocates goes to the region arena (`arena`), released at its return; everything else lives here and is
//! reclaimed when nothing reaches it, so the peak follows the live objects, as C's `free` keeps it.
//!
//! Objects carry no header. Memory is pages of one size class each (a cell's start follows from its address and the
//! page's class) and spans of whole pages for large objects. A collection marks from the roots in a bitmap beside the
//! heap, one bit per word, and sweeps every page: a dead cell goes on its class's free list, a page
//! with no live cell goes back to the page pool. The roots are the live words of the residual frames, as each call
//! site's stack map names them (`frames`), the image's writable records (its
//! static storage, which the image's root table lists: `heap_start`), the region arena's live part and the
//! message a row builds (`edges::TEXT`). A word that holds an address inside a cell keeps the cell: a residual
//! value points at an object or into it (a string's bytes), and no word of a residual object hides an address, so the
//! marking finds every live object.
//!
//! Allocation pops its class's free list. A page comes from the pool or the heap's top when the list is empty, and a
//! collection runs first once the bytes handed out since the last one (its free cells, then pages) reach its budget:
//! a multiple of the bytes it found live (`LIVE_BUDGET`), at least `LEAST_BUDGET`, and at least what keeps the run's
//! time a multiple of the collector's (`MUTATOR_PER_COLLECTION`), up to `YOUNG_MOST`.

/// A page's bytes, as a shift: the unit of a size class's cells and of a large object's span.
const PAGE_SHIFT: u32 = 16;
const PAGE_BYTES: usize = 1 << PAGE_SHIFT;
/// A word's bytes, as a shift: the unit of the mark bitmap and of every object's size.
const WORD_SHIFT: u32 = 3;
const WORD_BYTES: usize = 1 << WORD_SHIFT;
/// Bits of a bitmap word.
const BITMAP_WORD_BITS: usize = 64;
/// The cell sizes of the size classes, in bytes: every object of at most `SMALL_MOST` bytes takes the least that holds
/// it, so a cell wastes at most a fifth of itself past the smallest ones.
const CLASS_BYTES: [usize; CLASSES] = [
    16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384, 448, 512, 640, 768,
    1024, 1280, 1536, 2048, 2560, 3072, 4096, 5120, 6144, 8192, 10240, 12288, 16384,
];
const CLASSES: usize = 34;
/// The size classes twice over: those past `CLASSES` hold objects with no pointer in them (a string's bytes), whose
/// words the marking does not read.
const KINDS: usize = 2 * CLASSES;
/// The largest object a size class holds, four to a page; a larger one takes a span of pages. A string of a few
/// thousand bytes (a `replace` of a long text) shares its page: alone, it held a whole page.
const SMALL_MOST: usize = CLASS_BYTES[CLASSES - 1];
/// The page kinds past the class indices: a page of the pool, a large object's first page and one of its others.
const PAGE_POOLED: u8 = 0xff;
const PAGE_LARGE: u8 = 0xfe;
const PAGE_SPANNED: u8 = 0xfd;
/// A large object's first page, where the object holds no pointer.
const PAGE_LARGE_BYTES: u8 = 0xfc;
/// The heap's reservation: address space only, backed as it is touched. Where the system refuses that much (strict
/// overcommit, or under valgrind) half of it is asked for, down to `LEAST_HEAP_BYTES`.
const HEAP_BYTES: usize = 1 << 35;
const LEAST_HEAP_BYTES: usize = 1 << 26;
/// The least bytes of pages taken between two collections, a young generation that stays in a core's cache: crypto's
/// numbers churn through it at 57.9K, through 16 MB at 55.4K.
const LEAST_BUDGET: usize = 1 << 20;
/// The most a collection's cost grows the budget past `LEAST_BUDGET` (`Heap::next_budget`): V8's largest semispace.
const YOUNG_MOST: usize = 1 << 24;
/// The run's time per unit of collection time that the budget keeps: V8's heap controller's target mutator
/// utilization, 0.97. A small live set allocated through fast pays each collection's fixed work, the roots, the
/// marking and the sweep's pages, far more often than its bytes ask for (earley-boyer: 70 KB live, 10.7K
/// collections at 1 MB, a quarter of its run collecting, 87K; 105-109K at 16 MB).
const MUTATOR_PER_COLLECTION: f64 = 32.0;
/// The budget past `LEAST_BUDGET`, as a multiple of the bytes the last collection found live: the heap peaks this many
/// live sets past the live objects. Marking reads every live word once per collection, so each halving of the budget
/// doubles its share of the run. The bound is resident memory below the least peak of a generational engine, at a
/// score past both (splay: Bun 183 MB at 24.6K, Node 441 MB at 10.3K): splay's image runs 5.2K in 29 MB at an eighth,
/// 17-18K in 55 MB at one live set, 25-26.5K in 107 MB at three, 27-30K in 133 MB at four.
const LIVE_BUDGET: usize = 4;
/// Words of a mark-stack entry: an object's start and its bytes.
const ENTRY_WORDS: usize = 2;
/// Words of the mark bitmap that cover one page.
const PAGE_MARK_WORDS: usize = PAGE_BYTES / WORD_BYTES / BITMAP_WORD_BITS;

/// The cells of a page: how many, and which one holds an address.
mod cells;
/// The sweep: free runs and the pool rebuilt from the marks.
mod sweep;
/// Large objects: spans of whole pages.
mod spans;
pub(super) use cells::class_bytes;
use cells::{cells, CUTS, RECIPROCAL_SHIFT};

/// The collector's state: the reservation and its tables, the free lists and the roots. One thread owns it.
struct Heap {
    /// The first page's address, the first byte past the reservation and the first page never taken.
    base: usize,
    limit: usize,
    top: usize,
    /// Per page: its kind (a class index or a `PAGE_*`), and for a large object its span in pages (at its first page)
    /// or its first page (at the others).
    kinds: *mut u8,
    spans: *mut u32,
    /// One bit per heap word: set where a marked object starts.
    marks: *mut u64,
    /// The mark stack: at most one entry per heap object, as each is pushed once.
    stack: *mut usize,
    /// Each class's free cells, linked through their first word, and the pool's pages, linked the same way.
    free: [usize; KINDS],
    pool: usize,
    /// Bytes handed out since the last collection (each run of free cells its sweep left as allocation takes it, then
    /// each page taken) less the budget's bytes past `LEAST_BUDGET`, as a signed count: the next collection starts
    /// where it reaches `LEAST_BUDGET`, one compare with a constant on each run or page taken (`budget_spent`). A
    /// free cell counts when taken, not when swept: counted up front, a fragmented heap's free cells alone spend the
    /// budget, and every collection is followed by the next as soon as one class's list runs dry (splay: one per
    /// run, 85 runs a second against 708 before its heap fragmented). 0 at the start, so the heap's record is all
    /// zero and costs the image no bytes.
    spent: isize,
    /// The bytes the marking found live.
    live: usize,
    /// The last collection's budget in bytes, 0 before the first (`LEAST_BUDGET`), and the monotonic time it ended.
    budget: usize,
    mutator_from: u64,
    /// The frame of the residual entry, the last frame the marking reads; the image's root table.
    stack_base: usize,
    roots: *const usize,
}

static mut HEAP: Heap = Heap {
    base: 0,
    limit: 0,
    top: 0,
    kinds: core::ptr::null_mut(),
    spans: core::ptr::null_mut(),
    marks: core::ptr::null_mut(),
    stack: core::ptr::null_mut(),
    free: [0; KINDS],
    pool: 0,
    spent: 0,
    live: 0,
    budget: 0,
    mutator_from: 0,
    stack_base: 0,
    roots: core::ptr::null(),
};

/// What a site of static size reads to take a cell in line, without the bump row's call (`bump`): the regions open
/// (`arena`), and each class's cells not yet handed out of the run or page it carves, the next one and the end. A site
/// takes the next cell where no region is open and the cursor is below the end, else calls the bump row. One record at
/// one symbol (`BUMP_SYMBOL`), so a site addresses each word as a constant offset from it.
#[repr(C)]
pub(super) struct Bump {
    pub(super) open: usize,
    cursor: [usize; KINDS],
    end: [usize; KINDS],
}

/// The symbol of the bump record, as the residual imports it.
pub(super) const BUMP_SYMBOL: &str = "quench_bump";
/// The offsets in the bump record of the open regions, and of the first class's cursor and end: a class's word is
/// its index's word past them.
pub(super) const BUMP_OPEN: usize = core::mem::offset_of!(Bump, open);
pub(super) const BUMP_CURSOR: usize = core::mem::offset_of!(Bump, cursor);
pub(super) const BUMP_END: usize = core::mem::offset_of!(Bump, end);

#[unsafe(no_mangle)]
#[allow(non_upper_case_globals)]
pub(super) static mut quench_bump: Bump = Bump {
    open: 0,
    cursor: [0; KINDS],
    end: [0; KINDS],
};

/// Each class's cursor and end in the bump record.
///
/// # Safety
/// The run's one thread owns the heap.
unsafe fn carve(class: usize) -> (*mut usize, *mut usize) {
    unsafe {
        let bump = &mut *core::ptr::addr_of_mut!(quench_bump);
        (
            bump.cursor.as_mut_ptr().add(class),
            bump.end.as_mut_ptr().add(class),
        )
    }
}

/// Empties every class's run in the bump record, as the sweep rebuilds the free lists the runs come from.
///
/// # Safety
/// The run's one thread owns the heap.
unsafe fn empty_runs() {
    unsafe {
        let bump = &mut *core::ptr::addr_of_mut!(quench_bump);
        (bump.cursor, bump.end) = ([0; KINDS], [0; KINDS]);
    }
}

/// Records the residual entry's frame, the last frame the marking reads, and the image's root table: a count,
/// then each writable record's start and end. The entry calls it first (`frames::quench_sites`).
pub(super) fn heap_start(roots: *const usize, frame: usize) {
    // SAFETY: the run's one thread owns the heap.
    unsafe {
        let heap = &mut *core::ptr::addr_of_mut!(HEAP);
        heap.stack_base = frame;
        heap.roots = roots;
    }
}

/// Each object size in words, its class.
static CLASS_OF: [u8; SMALL_MOST / WORD_BYTES + 1] = class_of();

/// The class of each object size in words: the least class whose cells hold it.
const fn class_of() -> [u8; SMALL_MOST / WORD_BYTES + 1] {
    let mut table = [0u8; SMALL_MOST / WORD_BYTES + 1];
    let (mut words, mut class) = (0, 0);
    while words < table.len() {
        while CLASS_BYTES[class] < words << WORD_SHIFT {
            class += 1;
        }
        table[words] = class as u8;
        words += 1;
    }
    table
}

/// `bytes` of heap memory, collecting first where `collects` and the budget is spent: its class's first free cell,
/// else the next cell of the page it carves. Word-aligned and zeroed (`clear`); the process ends where the system
/// gives no more. Where `scanned` is false the object never holds a pointer, so its class is one the marking does not
/// read past its mark.
#[inline(always)]
pub(super) fn allocate(bytes: usize, collects: bool, scanned: bool) -> *mut u8 {
    let (cell, unwritten) = allocate_unzeroed(bytes, collects, scanned);
    // SAFETY: the cell's `unwritten` bytes are the caller's.
    unsafe { clear(cell as usize, unwritten) };
    cell
}

/// `allocate`'s memory, not zeroed: the cell and the bytes of it the caller must write before the marking reads it
/// (a small class's whole cell; a large object's span starts zeroed, so none).
#[inline(always)]
pub(super) fn allocate_unzeroed(bytes: usize, collects: bool, scanned: bool) -> (*mut u8, usize) {
    // SAFETY: the run's one thread owns the heap.
    unsafe {
        let heap = &mut *core::ptr::addr_of_mut!(HEAP);
        let Some(class) = small_class(bytes, scanned) else {
            let large = heap.large(
                ((bytes + WORD_BYTES - 1) >> WORD_SHIFT) << WORD_SHIFT,
                collects,
                scanned,
            );
            return (large, 0);
        };
        let (cursor, end) = carve(class);
        if *cursor >= *end && heap.take_run(class) == 0 {
            heap.refill(class, collects);
        }
        let (cell, size) = (*cursor, class_bytes(class));
        *cursor = cell + size;
        (cell as *mut u8, size)
    }
}

/// The class index (either half of `KINDS`) an object of `bytes` takes, where it is small: what `allocate` reads at
/// run time, which a site whose size is static knows when it is compiled (`quench_bump`).
#[inline(always)]
pub(super) fn small_class(bytes: usize, scanned: bool) -> Option<usize> {
    let words = (bytes + WORD_BYTES - 1) >> WORD_SHIFT;
    let class = usize::from(*CLASS_OF.get(words)?);
    Some(if scanned { class } else { class + CLASSES })
}

impl Heap {
    /// Reserves the heap and its tables.
    ///
    /// # Safety
    /// The run's one thread owns the heap.
    unsafe fn reserve(&mut self) {
        let mut size = HEAP_BYTES;
        while size >= LEAST_HEAP_BYTES {
            let pages = size >> PAGE_SHIFT;
            let base = super::system::reserve(size + PAGE_BYTES) as usize;
            let kinds = super::system::reserve(pages) as usize;
            let spans = super::system::reserve(pages * core::mem::size_of::<u32>()) as usize;
            let marks = super::system::reserve(size / BITMAP_WORD_BITS) as usize;
            let stack =
                super::system::reserve(size / CLASS_BYTES[0] * ENTRY_WORDS * WORD_BYTES) as usize;
            if base != 0 && kinds != 0 && spans != 0 && marks != 0 && stack != 0 {
                self.base = (base + PAGE_BYTES - 1) & !(PAGE_BYTES - 1);
                self.limit = self.base + size;
                self.top = self.base;
                self.kinds = kinds as *mut u8;
                self.spans = spans as *mut u32;
                self.marks = marks as *mut u64;
                self.stack = stack as *mut usize;
                break;
            }
            size >>= 1;
        }
        if self.base == 0 {
            super::system::exit(super::arena::OUT_OF_MEMORY);
        }
    }

    /// Refills `class`'s cursor: with its next run of free cells, else with the first a collection frees where the
    /// budget is spent, else with a page to carve.
    ///
    /// # Safety
    /// The run's one thread owns the heap.
    #[cold]
    #[inline(never)]
    unsafe fn refill(&mut self, class: usize, collects: bool) {
        unsafe {
            if self.base == 0 {
                self.reserve();
            }
            if self.take_run(class) != 0 {
                return;
            }
            if self.budget_spent() && self.collect_where(collects) && self.take_run(class) != 0 {
                return;
            }
            let page = self.take_page();
            *self.kinds.add(self.page_index(page)) = class as u8;
            let size = class_bytes(class);
            let (cursor, end) = carve(class);
            (*cursor, *end) = (page, page + cells(size) * size);
        }
    }

    /// The first cell of `class`'s next run of free cells, taken off its list, which its cursor now carves; 0 where
    /// the list is empty.
    ///
    /// # Safety
    /// The run's one thread owns the heap.
    unsafe fn take_run(&mut self, class: usize) -> usize {
        unsafe {
            let list = self.free.as_mut_ptr().add(class);
            let run = *list;
            if run == 0 {
                return 0;
            }
            *list = *(run as *const usize);
            let end = *(run as *const usize).add(1);
            let (cursor, limit) = carve(class);
            (*cursor, *limit) = (run, end);
            self.spent += (end - run) as isize;
            run
        }
    }

    /// Whether the pages taken since the last collection reach its budget (`spent`).
    fn budget_spent(&self) -> bool {
        self.spent >= LEAST_BUDGET as isize
    }

    /// Collects where `collects`, once the budget is spent (`budget_spent`), and says whether it did. Out of line and
    /// cold, so the allocation's test is the one compare of `spent` with a constant: folded into the caller, the
    /// compiler joins it with `collects` into a flag computed on every refill.
    ///
    /// # Safety
    /// As `collect`.
    #[cold]
    #[inline(never)]
    unsafe fn collect_where(&mut self, collects: bool) -> bool {
        if collects {
            unsafe { self.collect() };
        }
        collects
    }

    /// A page: from the pool, or the heap's top.
    ///
    /// # Safety
    /// The run's one thread owns the heap.
    unsafe fn take_page(&mut self) -> usize {
        unsafe {
            self.spent += PAGE_BYTES as isize;
            if self.pool != 0 {
                let page = self.pool;
                self.pool = *(page as *const usize);
                *(page as *mut usize) = 0;
                return page;
            }
            self.take_span(1)
        }
    }

    fn page_index(&self, address: usize) -> usize {
        (address - self.base) >> PAGE_SHIFT
    }

    /// Marks every object the roots reach, then sweeps; the next collection waits for its budget (`next_budget`).
    ///
    /// # Safety
    /// The run's one thread owns the heap; a collecting row's stub recorded the residual call (`frames`).
    #[inline(never)]
    unsafe fn collect(&mut self) {
        unsafe {
            let start = super::system::monotonic_nanos();
            self.live = 0;
            super::frames::each_root(self.stack_base, |slot| {
                self.mark_range(slot, slot + WORD_BYTES)
            });
            let text = core::ptr::addr_of!(super::edges::TEXT.0) as usize;
            self.mark_range(text, text + WORD_BYTES);
            if !self.roots.is_null() {
                let count = *self.roots;
                for at in 0..count {
                    let pair = self.roots.add(1 + at * ENTRY_WORDS);
                    self.mark_range(*pair, *pair.add(1));
                }
            }
            let (region, region_top) = super::arena::live_range();
            self.mark_range(region, region_top);
            self.sweep();
            let end = super::system::monotonic_nanos();
            // What lies past `LEAST_BUDGET` starts the count negative, and a free run counts as allocation takes it.
            self.budget = self.next_budget(end - start, start - self.mutator_from);
            self.spent = -((self.budget - LEAST_BUDGET) as isize);
            self.mutator_from = end;
        }
    }

    /// The bytes the next collection waits for: a multiple of the bytes the marking found live (`LIVE_BUDGET`), and
    /// at least what keeps the run's time `MUTATOR_PER_COLLECTION` times the collection's, as the last budget's bytes
    /// were allocated in `mutator` nanoseconds and this collection took `collection`, between `LEAST_BUDGET` and
    /// `YOUNG_MOST`.
    fn next_budget(&self, collection: u64, mutator: u64) -> usize {
        // In binary64: the product passes 64 bits, and a strict image links no 128-bit division.
        let allocated = self.budget.max(LEAST_BUDGET) as f64;
        let young = allocated * collection as f64 * MUTATOR_PER_COLLECTION / mutator.max(1) as f64;
        let young = (young.min(YOUNG_MOST as f64) as usize).max(LEAST_BUDGET);
        (self.live * LIVE_BUDGET).max(young)
    }

    /// Marks the objects the words in `start..end` name, and every object they reach.
    ///
    /// # Safety
    /// `start..end` is readable memory; the run's one thread owns the heap.
    unsafe fn mark_range(&mut self, start: usize, end: usize) {
        unsafe {
            let mut trace = Trace {
                depth: 0,
                live: self.live,
            };
            let mut at = (start + WORD_BYTES - 1) & !(WORD_BYTES - 1);
            while at + WORD_BYTES <= end {
                trace = self.mark_word(*(at as *const usize), trace);
                at += WORD_BYTES;
            }
            while trace.depth > 0 {
                trace.depth -= 1;
                let entry = self.stack.add(trace.depth * ENTRY_WORDS);
                let (object, bytes) = (*entry, *entry.add(1));
                let mut word = object;
                while word < object + bytes {
                    trace = self.mark_word(*(word as *const usize), trace);
                    word += WORD_BYTES;
                }
            }
            self.live = trace.live;
        }
    }

    /// Marks the object `word` points at or into, if it is a heap object not yet marked: a cell of the class its page
    /// holds, below the page's last cell, here; a large object's on its cold way (`mark_spanned`).
    ///
    /// # Safety
    /// The run's one thread owns the heap.
    #[inline(always)]
    unsafe fn mark_word(&self, word: usize, trace: Trace) -> Trace {
        if word.wrapping_sub(self.base) >= self.top - self.base {
            return trace;
        }
        let page = self.page_index(word);
        // SAFETY: the kind table covers the heap.
        let kind = usize::from(unsafe { *self.kinds.add(page) });
        let Some(cut) = CUTS.get(kind) else {
            // SAFETY: the caller's contract.
            return unsafe { self.mark_spanned(page, trace) };
        };
        let page_start = self.base + (page << PAGE_SHIFT);
        let cell =
            ((word - page_start) as u64 * u64::from(cut.reciprocal) >> RECIPROCAL_SHIFT) as usize;
        if cell >= usize::from(cut.cells) {
            return trace;
        }
        let size = usize::from(cut.bytes);
        // SAFETY: the cell lies in the heap; the caller's contract.
        unsafe { self.mark_object((page_start + cell * size, size), kind < CLASSES, trace) }
    }

    /// `mark_word` on a page no class holds: the large object it starts or continues, or nothing in the pool's.
    ///
    /// # Safety
    /// `page` is a page of the heap; the run's one thread owns the heap.
    #[cold]
    #[inline(never)]
    unsafe fn mark_spanned(&self, mut page: usize, trace: Trace) -> Trace {
        unsafe {
            let mut kind = *self.kinds.add(page);
            if kind == PAGE_SPANNED {
                page = *self.spans.add(page) as usize;
                kind = *self.kinds.add(page);
            }
            if !matches!(kind, PAGE_LARGE | PAGE_LARGE_BYTES) {
                return trace;
            }
            let start = self.base + (page << PAGE_SHIFT);
            self.mark_object(
                (start, (*self.spans.add(page) as usize) << PAGE_SHIFT),
                kind == PAGE_LARGE,
                trace,
            )
        }
    }

    /// Marks the object of `bytes` at `object`, if not yet marked, and pushes it to be read where it may hold pointers.
    ///
    /// # Safety
    /// `object` is the start of a heap object; the run's one thread owns the heap.
    #[inline(always)]
    unsafe fn mark_object(
        &self,
        (object, bytes): (usize, usize),
        scanned: bool,
        trace: Trace,
    ) -> Trace {
        unsafe {
            let bit = (object - self.base) >> WORD_SHIFT;
            let slot = self.marks.add(bit / BITMAP_WORD_BITS);
            let mask = 1u64 << (bit % BITMAP_WORD_BITS);
            if *slot & mask != 0 {
                return trace;
            }
            *slot |= mask;
            let live = trace.live + bytes;
            if !scanned {
                return Trace { live, ..trace };
            }
            let entry = self.stack.add(trace.depth * ENTRY_WORDS);
            *entry = object;
            *entry.add(1) = bytes;
            Trace {
                depth: trace.depth + 1,
                live,
            }
        }
    }
}

/// A marking's running state, which stays in registers across the words it reads: the mark stack's depth and the
/// bytes found live.
#[derive(Clone, Copy)]
struct Trace {
    depth: usize,
    live: usize,
}

/// Zeroes the `size` bytes of a cell: the marking reads every word of it, and a word an earlier object left there
/// (a field its new object's construction does not write, or the slack past the object) would keep what it
/// addresses alive, and that object's own stale words what they address, run after run.
#[inline(always)]
pub(super) unsafe fn clear(cell: usize, size: usize) {
    let mut at = cell;
    while at < cell + size {
        // SAFETY: the words lie in the cell, which the caller owns.
        unsafe { *(at as *mut usize) = 0 };
        at += WORD_BYTES;
    }
}
