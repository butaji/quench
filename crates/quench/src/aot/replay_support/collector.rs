//! The heap of a residual image's escaped objects (`aot::residual`): what a function that owns its objects
//! allocates goes to the region arena (`arena`), released at its return; everything else lives here and is
//! reclaimed when nothing reaches it, so the peak follows the live objects, as C's `free` keeps it.
//!
//! Objects carry no header. Memory is runs of contiguous pages of one size class each (a cell's start follows from its
//! address, its run's first page and the class) and spans of whole pages for large objects. A collection marks from
//! the roots in a bitmap beside the heap, one bit per word, and sweeps every run: a dead cell goes on its class's free
//! list, a run with no live cell goes back to the page pool. The roots are the live words of the residual frames, as each call
//! site's stack map names them (`frames`), the image's writable records (its
//! static storage, which the image's root table lists: `heap_start`), the region arena's live part and the
//! message a row builds (`edges::TEXT`). A word that holds an address inside a cell keeps the cell: a residual
//! value points at an object or into it (a string's bytes), and no word of a residual object hides an address, so the
//! marking finds every live object.
//!
//! Allocation pops its class's free list. A run comes from the pool or the heap's top when the list is empty, and a
//! collection runs first once the bytes handed out since the last one (its free cells, then pages) reach its budget:
//! a multiple of the bytes it found live (`LIVE_BUDGET`), at least `LEAST_BUDGET`.

/// A page's bytes, as a shift: the unit of a class's runs (`RUN_GROWTH_MOST`), of the pool and of a large object's
/// span. Half an OS page, so the first runs of two classes share one resident page: a small image touches each class
/// it uses, and at 64 KB pages richards' ten classes held 40 KB resident for a few KB of objects (peak 108 KB, 92 KB
/// here, against C's 1.8 MB; 2026-12-12).
const PAGE_SHIFT: u32 = 11;
const PAGE_BYTES: usize = 1 << PAGE_SHIFT;
/// A word's bytes, as a shift: the unit of the mark bitmap and of every object's size.
const WORD_SHIFT: u32 = 3;
const WORD_BYTES: usize = 1 << WORD_SHIFT;
/// Bits of a bitmap word.
const BITMAP_WORD_BITS: usize = 64;
/// The cell sizes of the size classes, in bytes: every object of at most `SMALL_MOST` bytes takes the least that holds
/// it, so a cell wastes at most a fifth of itself past the smallest ones.
const CLASS_BYTES: [usize; CLASSES] = [
    16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384, 448, 512,
];
const CLASSES: usize = 19;
/// The size classes twice over: those past `CLASSES` hold objects with no pointer in them (a string's bytes), whose
/// words the marking does not read.
const KINDS: usize = 2 * CLASSES;
/// The largest object a size class holds, four to a page; a larger one takes a span of pages.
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
/// Pages reserved past the heap's: one aligns its base, the other lets the marking read a cell that starts in a run's
/// last page and reaches past its end (`mark::mark_word`).
const HEAP_SLACK_PAGES: usize = 2;
/// The least bytes of pages taken between two collections: a young generation that stays in a core's cache and keeps
/// the peak near C's, which frees each object as it dies. A larger one bought no score where the live set is small
/// (deltablue, raytrace at 16 MB: the same score in ten times the memory) and cost splay a fifth at a twelfth of the
/// memory; earley-boyer measured a fifth more at 16 MB (87K, 105-109K) when it last built. A smaller one buys memory
/// at a collection per budget: 64 KB held deltablue at 648 KB and raytrace at 180 KB (against 1264 KB and 1152 KB) for
/// a fifth of each score (deltablue 116K against 147K, raytrace 220K against 274K).
const LEAST_BUDGET: usize = 1 << 20;
/// The budget past `LEAST_BUDGET`, as a multiple of the bytes the last collection found live: the heap peaks this many
/// live sets past the live objects. Marking reads every live word once per collection, so each halving of the budget
/// doubles its share of the run. The bound is resident memory below the least peak of a generational engine, at a
/// score past both (splay: Bun 183 MB at 24.6K, Node 441 MB at 10.3K): splay's image runs 5.2K in 29 MB at an eighth,
/// 17-18K in 55 MB at one live set, 25-26.5K in 107 MB at three, 27-30K in 133 MB at four.
const LIVE_BUDGET: usize = 4;
/// Words of a mark-stack entry: an object's start and its bytes.
const ENTRY_WORDS: usize = 2;
/// The most pages a class's run takes, as a shift: each refill from fresh pages takes twice its last run, up to this,
/// so a class that takes many pages refills once per 16 KB while one that takes few holds 2 KB of them. 64 KB runs
/// held a tenth more resident (deltablue 1388 KB, splay 1676 KB against 1268 KB and 1540 KB) for no score; every
/// offset in a run is at most 2^16, which the cell's reciprocal needs (`cells::Cut`).
const RUN_GROWTH_MOST: u8 = 3;
/// Words of the mark bitmap that cover one page.
const PAGE_MARK_WORDS: usize = PAGE_BYTES / WORD_BYTES / BITMAP_WORD_BITS;

/// The cells of a run: where they end, and which one holds an address.
mod cells;
/// The marking of a collection: the words of the roots and of each marked object.
mod mark;
/// Class runs and the pool's runs of pages.
mod runs;
/// Large objects: spans of whole pages.
mod spans;
/// The sweep: free runs and the pool rebuilt from the marks.
mod sweep;
use cells::cells_end;
pub(super) use cells::class_bytes;

/// The collector's state: the reservation and its tables, the free lists and the roots. One thread owns it.
struct Heap {
    /// The first page's address, the first byte past the reservation and the first page never taken.
    base: usize,
    limit: usize,
    top: usize,
    /// Per page: its kind (a class index or a `PAGE_*`); for a class's run its first page, at each of its pages; for a
    /// large object its span in pages (at its first page) or its first page (at the others).
    kinds: *mut u8,
    spans: *mut u32,
    /// One bit per heap word: set where a marked object starts.
    marks: *mut u64,
    /// The mark stack: at most one entry per heap object, as each is pushed once.
    stack: *mut usize,
    /// Each class's free cells, linked through their first word, and the pool's runs of pages, linked the same way
    /// with their pages in the second word.
    free: [usize; KINDS],
    pool: usize,
    /// Each class's next run from fresh pages, as a shift of its pages (`RUN_GROWTH_MOST`).
    growth: [u8; KINDS],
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
    growth: [0; KINDS],
    spent: 0,
    live: 0,
    stack_base: 0,
    roots: core::ptr::null(),
};

/// What a site of static size reads to take a cell in line, without the bump row's call (`bump`): whether a region is
/// open (`arena`), and each class's cells not yet handed out of the run or page it carves, the next one and the end. A
/// site takes the next cell where the cursor, masked by `open`, is below the end, else calls the bump row. One record
/// at one symbol (`BUMP_SYMBOL`), so a site addresses each word as a constant offset from it.
#[repr(C)]
pub(super) struct Bump {
    /// All ones while a region is open, else zero (`arena::set_open`): a cursor masked by it is below no end while a
    /// region is open, so one comparison tells a site both. Zero at the start, so the record takes no image bytes.
    pub(super) open: usize,
    /// The region arena's top (`arena`): where its next object starts. A loop whose iterations own their objects reads
    /// it on entering and writes it back at each back edge, in line (`iteration_regions`).
    pub(super) region_top: usize,
    cursor: [usize; KINDS],
    end: [usize; KINDS],
}

/// The symbol of the bump record, as the residual imports it.
pub(super) const BUMP_SYMBOL: &str = "quench_bump";
/// The offsets in the bump record of the open mask, the region arena's top, and of the first class's cursor and end: a class's word is its
/// index's word past them.
pub(super) const BUMP_OPEN: usize = core::mem::offset_of!(Bump, open);
pub(super) const BUMP_REGION_TOP: usize = core::mem::offset_of!(Bump, region_top);
pub(super) const BUMP_CURSOR: usize = core::mem::offset_of!(Bump, cursor);
pub(super) const BUMP_END: usize = core::mem::offset_of!(Bump, end);

#[unsafe(no_mangle)]
#[allow(non_upper_case_globals)]
pub(super) static mut quench_bump: Bump = Bump {
    open: 0,
    region_top: 0,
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
    let class = cells::class_of(bytes)?;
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
            let base = super::system::reserve(size + HEAP_SLACK_PAGES * PAGE_BYTES) as usize;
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
    /// budget is spent, else with a run of pages to carve.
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
            let growth = self.growth.as_mut_ptr().add(class);
            let (page, pages) = self.take_pages(1 << *growth);
            *growth = (*growth + 1).min(RUN_GROWTH_MOST);
            self.claim_run(page, pages, class);
            let (cursor, end) = carve(class);
            (*cursor, *end) = (page, cells_end(page, pages, class_bytes(class)));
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
            self.live = 0;
            self.mark_stack();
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
            // What lies past `LEAST_BUDGET` starts the count negative, and a free run counts as allocation takes it.
            self.spent = -((self.next_budget() - LEAST_BUDGET) as isize);
        }
    }

    /// The bytes the next collection waits for: a multiple of the bytes the marking found live (`LIVE_BUDGET`), at
    /// least `LEAST_BUDGET`.
    fn next_budget(&self) -> usize {
        (self.live * LIVE_BUDGET).max(LEAST_BUDGET)
    }

    /// Marks the objects every word of the stack names, from this frame to the residual entry's, with the registers a
    /// callee keeps: conservative roots (Boehm and Weiser 1988; Shahriyar, Blackburn and McKinley 2014). The residual
    /// frames, the stubs' saves and the support's own frames are all words of it, so a pointer stays in whatever
    /// register or slot the code generator chose, with no stack map and no spill around a call that may collect. A
    /// word that only looks like an address keeps its cell until it changes: the heap never moves.
    ///
    /// # Safety
    /// The run's one thread owns the heap, and the residual entry's frame (`stack_base`) is above this one.
    #[inline(never)]
    unsafe fn mark_stack(&mut self) {
        let registers = super::frames::callee_saved();
        let here = core::ptr::addr_of!(registers) as usize;
        unsafe { self.mark_range(here, self.stack_base) };
        core::hint::black_box(&registers);
    }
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
