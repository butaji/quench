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
//! a fraction of the bytes it found live (`LIVE_BUDGET_SHIFT`), at least `LEAST_BUDGET`, so the heap peaks at about
//! a quarter past the live objects.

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
    16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384, 448, 512, 640, 768, 1024, 1280,
    1536, 2048,
];
const CLASSES: usize = 25;
/// The size classes twice over: those past `CLASSES` hold objects with no pointer in them (a string's bytes), whose
/// words the marking does not read.
const KINDS: usize = 2 * CLASSES;
/// The cell bytes of each class of `KINDS`: `CLASS_BYTES` twice over.
static KIND_BYTES: [usize; KINDS] = kind_bytes();

/// `CLASS_BYTES` twice over.
const fn kind_bytes() -> [usize; KINDS] {
    let mut table = [0; KINDS];
    let mut kind = 0;
    while kind < KINDS {
        table[kind] = CLASS_BYTES[kind % CLASSES];
        kind += 1;
    }
    table
}
/// The largest object a size class holds; a larger one takes a span of pages.
const SMALL_MOST: usize = 2048;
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
/// The least bytes of pages taken between two collections.
const LEAST_BUDGET: usize = 1 << 20;
/// The marking's cost per live byte, in milli-Ir: splay's image spends 32.2M Ir per collection over its ~26 MB of
/// live objects (674d178, callgrind), every word of each read once.
const MARK_MILLI_IR_PER_BYTE: u64 = 1_240;
/// The price of one byte kept resident past the live objects, in milli-Ir, over the allocation of one live set's
/// worth of bytes. A resident byte past C's peak fails the RSS target outright, while marking only spends score a
/// program has headroom on (splay's image is 5.7x C's), so a resident byte is priced at sixteen markings of it.
const RESIDENT_MILLI_IR_PER_BYTE: u64 = 16 * MARK_MILLI_IR_PER_BYTE;
/// The budget past `LEAST_BUDGET` is the bytes the last collection found live shifted right by this: pick = argmin
/// cost over the shifts 0..=3. Allocating one live set's worth of bytes with a budget of `live >> shift` collects
/// `1 << shift` times, each marking the live bytes, and keeps `live >> shift` bytes resident past them; both scale
/// with `live`, so the pick is one shift for every program. At the prices above it is 2, a quarter: the heap peaks
/// at 1.25 times the live objects, as C that frees each one peaks at about once them plus its allocator's slack.
const LIVE_BUDGET_SHIFT: u32 = budget_shift();

/// `LIVE_BUDGET_SHIFT`: the shift of least cost per live byte, marking plus residency.
const fn budget_shift() -> u32 {
    let (mut best, mut best_cost, mut shift) = (0, u64::MAX, 0);
    while shift <= 3 {
        let cost = (MARK_MILLI_IR_PER_BYTE << shift) + (RESIDENT_MILLI_IR_PER_BYTE >> shift);
        if cost < best_cost {
            (best, best_cost) = (shift, cost);
        }
        shift += 1;
    }
    best
}
/// Words of a mark-stack entry: an object's start and its bytes.
const ENTRY_WORDS: usize = 2;
/// Words of the mark bitmap that cover one page.
const PAGE_MARK_WORDS: usize = PAGE_BYTES / WORD_BYTES / BITMAP_WORD_BITS;

/// The sweep: free runs and the pool rebuilt from the marks.
mod sweep;
/// The cells of a page: how many, and which one holds an address.
mod cells;
use cells::{KIND_CELLS, KIND_RECIPROCALS, RECIPROCAL_SHIFT, cells};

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
    /// Each class's cells not yet handed out of the page it carves: the next one and the end.
    cursor: [usize; KINDS],
    end: [usize; KINDS],
    /// Bytes handed out since the last collection (the free cells its sweep left, which allocation reuses first, then
    /// each page taken) less the budget's bytes past `LEAST_BUDGET`, as a signed count: the next collection starts
    /// where it reaches `LEAST_BUDGET`, one compare with a constant on each page taken (`budget_spent`). 0 at the
    /// start, so the heap's record is all zero and costs the image no bytes.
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
    cursor: [0; KINDS],
    end: [0; KINDS],
    spent: 0,
    live: 0,
    stack_base: 0,
    roots: core::ptr::null(),
};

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
            let large = heap.large(((bytes + WORD_BYTES - 1) >> WORD_SHIFT) << WORD_SHIFT, collects, scanned);
            return (large, 0);
        };
        let cursor = heap.cursor.as_mut_ptr().add(class);
        if *cursor >= *heap.end.as_ptr().add(class) && heap.take_run(class) == 0 {
            heap.refill(class, collects);
        }
        let cell = *cursor;
        *cursor = cell + class_bytes(class);
        (cell as *mut u8, class_bytes(class))
    }
}

/// The class index (either half of `KINDS`) an object of `bytes` takes, where it is small: what `allocate` reads at
/// run time, which a site whose size is static knows when it is compiled (`arena::quench_arena_bump`).
#[inline(always)]
pub(super) fn small_class(bytes: usize, scanned: bool) -> Option<usize> {
    let words = (bytes + WORD_BYTES - 1) >> WORD_SHIFT;
    let class = usize::from(*CLASS_OF.get(words)?);
    Some(if scanned { class } else { class + CLASSES })
}

/// The next cell of `class` where its cursor has one, else the first of its next run of free cells, else null:
/// `allocate`'s fast path, which never collects. A swept heap's runs are short where live objects lie between dead
/// ones (splay's tree after each collection), so taking the next run here keeps the site off the collecting row,
/// whose entry costs tens of instructions more than this pop. The cell is not zeroed: its site writes every word of
/// it, as its compile knows the class's bytes (`class_bytes`).
#[inline(always)]
pub(super) fn bump(class: usize) -> *mut u8 {
    // SAFETY: the run's one thread owns the heap; `class` is a class index.
    unsafe {
        let heap = &mut *core::ptr::addr_of_mut!(HEAP);
        let cursor = heap.cursor.as_mut_ptr().add(class);
        let size = class_bytes(class);
        let cell = *cursor;
        if cell < *heap.end.as_ptr().add(class) {
            *cursor = cell + size;
            return cell as *mut u8;
        }
        let run = heap.take_run(class);
        if run != 0 {
            *cursor = run + size;
        }
        run as *mut u8
    }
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
            let stack = super::system::reserve(size / CLASS_BYTES[0] * ENTRY_WORDS * WORD_BYTES) as usize;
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
            *self.cursor.as_mut_ptr().add(class) = page;
            *self.end.as_mut_ptr().add(class) = page + cells(size) * size;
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
            *self.cursor.as_mut_ptr().add(class) = run;
            *self.end.as_mut_ptr().add(class) = *(run as *const usize).add(1);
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

    /// `pages` fresh pages at the heap's top.
    ///
    /// # Safety
    /// The run's one thread owns the heap.
    unsafe fn take_span(&mut self, pages: usize) -> usize {
        let start = self.top;
        if self.limit - start < pages << PAGE_SHIFT {
            super::system::exit(super::arena::OUT_OF_MEMORY);
        }
        self.top = start + (pages << PAGE_SHIFT);
        start
    }

    /// A large object of `bytes`: a span of whole pages at the heap's top.
    ///
    /// # Safety
    /// The run's one thread owns the heap.
    #[cold]
    #[inline(never)]
    unsafe fn large(&mut self, bytes: usize, collects: bool, scanned: bool) -> *mut u8 {
        unsafe {
            let pages = (bytes + PAGE_BYTES - 1) >> PAGE_SHIFT;
            if self.base == 0 {
                self.reserve();
            }
            if self.budget_spent() {
                self.collect_where(collects);
            }
            self.spent += (pages << PAGE_SHIFT) as isize;
            let start = self.take_span(pages);
            let first = self.page_index(start);
            *self.kinds.add(first) = if scanned { PAGE_LARGE } else { PAGE_LARGE_BYTES };
            *self.spans.add(first) = pages as u32;
            for page in first + 1..first + pages {
                *self.kinds.add(page) = PAGE_SPANNED;
                *self.spans.add(page) = first as u32;
            }
            start as *mut u8
        }
    }

    fn page_index(&self, address: usize) -> usize {
        (address - self.base) >> PAGE_SHIFT
    }

    /// Marks every object the roots reach, then sweeps; the next collection waits for the bytes found live.
    ///
    /// # Safety
    /// The run's one thread owns the heap; a collecting row's stub recorded the residual call (`frames`).
    #[inline(never)]
    unsafe fn collect(&mut self) {
        unsafe {
            self.live = 0;
            super::frames::each_root(self.stack_base, |slot| self.mark_range(slot, slot + WORD_BYTES));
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
            // The next budget is a share of the bytes the marking found live (`LIVE_BUDGET_SHIFT`), at least
            // `LEAST_BUDGET`: what lies past it starts the count negative, and the sweep's free cells count as handed out.
            self.spent = -((self.live >> LIVE_BUDGET_SHIFT).saturating_sub(LEAST_BUDGET) as isize);
            self.sweep();
        }
    }

    /// Marks the objects the words in `start..end` name, and every object they reach.
    ///
    /// # Safety
    /// `start..end` is readable memory; the run's one thread owns the heap.
    unsafe fn mark_range(&mut self, start: usize, end: usize) {
        unsafe {
            let mut depth = 0;
            let mut at = (start + WORD_BYTES - 1) & !(WORD_BYTES - 1);
            while at + WORD_BYTES <= end {
                depth = self.mark_word(*(at as *const usize), depth);
                at += WORD_BYTES;
            }
            while depth > 0 {
                depth -= 1;
                let entry = self.stack.add(depth * ENTRY_WORDS);
                let (object, bytes) = (*entry, *entry.add(1));
                let mut word = object;
                while word < object + bytes {
                    depth = self.mark_word(*(word as *const usize), depth);
                    word += WORD_BYTES;
                }
            }
        }
    }

    /// Marks the object `word` points at or into, if it is a heap object not yet marked, and pushes it to be read:
    /// the stack's new depth.
    ///
    /// # Safety
    /// The run's one thread owns the heap.
    unsafe fn mark_word(&mut self, word: usize, depth: usize) -> usize {
        unsafe {
            if word < self.base || word >= self.top {
                return depth;
            }
            let Some((object, bytes, scanned)) = self.object_at(word) else { return depth };
            let bit = (object - self.base) >> WORD_SHIFT;
            let slot = self.marks.add(bit / BITMAP_WORD_BITS);
            let mask = 1u64 << (bit % BITMAP_WORD_BITS);
            if *slot & mask != 0 {
                return depth;
            }
            *slot |= mask;
            self.live += bytes;
            if !scanned {
                return depth;
            }
            let entry = self.stack.add(depth * ENTRY_WORDS);
            *entry = object;
            *entry.add(1) = bytes;
            depth + 1
        }
    }

    /// The start and bytes of the object holding `address`, a heap address, and whether it may hold pointers: none in
    /// a pooled page or past a page's last cell.
    ///
    /// # Safety
    /// `address` is between the heap's base and top; the run's one thread owns the heap.
    unsafe fn object_at(&self, address: usize) -> Option<(usize, usize, bool)> {
        unsafe {
            let mut page = self.page_index(address);
            let mut kind = *self.kinds.add(page);
            if kind == PAGE_SPANNED {
                page = *self.spans.add(page) as usize;
                kind = *self.kinds.add(page);
            }
            let page_start = self.base + (page << PAGE_SHIFT);
            match kind {
                PAGE_POOLED => None,
                PAGE_LARGE | PAGE_LARGE_BYTES => {
                    Some((page_start, (*self.spans.add(page) as usize) << PAGE_SHIFT, kind == PAGE_LARGE))
                }
                class => {
                    let kind = usize::from(class);
                    let offset = (address - page_start) as u64;
                    let cell = (offset * KIND_RECIPROCALS.get(kind)? >> RECIPROCAL_SHIFT) as usize;
                    let size = class_bytes(kind);
                    (cell < *KIND_CELLS.get(kind)?).then_some((page_start + cell * size, size, kind < CLASSES))
                }
            }
        }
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

/// The cell bytes of class `class`, a class index (either half of `KINDS`).
pub(super) fn class_bytes(class: usize) -> usize {
    KIND_BYTES.get(class).copied().unwrap_or(SMALL_MOST)
}
