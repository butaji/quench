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
//! the bytes it found live, at least `LEAST_BUDGET`, so the heap is at most about twice the live objects.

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
/// The largest object a size class holds; a larger one takes a span of pages.
const SMALL_MOST: usize = 2048;
/// The page kinds past the class indices: a page of the pool, a large object's first page and one of its others.
const PAGE_POOLED: u8 = 0xff;
const PAGE_LARGE: u8 = 0xfe;
const PAGE_SPANNED: u8 = 0xfd;
/// The heap's reservation: address space only, backed as it is touched. Where the system refuses that much (strict
/// overcommit, or under valgrind) half of it is asked for, down to `LEAST_HEAP_BYTES`.
const HEAP_BYTES: usize = 1 << 35;
const LEAST_HEAP_BYTES: usize = 1 << 26;
/// The least bytes of pages taken between two collections.
const LEAST_BUDGET: usize = 1 << 20;
/// Words of a mark-stack entry: an object's start and its bytes.
const ENTRY_WORDS: usize = 2;
/// Words of the mark bitmap that cover one page.
const PAGE_MARK_WORDS: usize = PAGE_BYTES / WORD_BYTES / BITMAP_WORD_BITS;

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
    free: [usize; CLASSES],
    pool: usize,
    /// Each class's cells not yet handed out of the page it carves: the next one and the end.
    cursor: [usize; CLASSES],
    end: [usize; CLASSES],
    /// Bytes handed out since the last collection (the free cells its sweep left, which allocation reuses first, then
    /// each page taken), and the bytes that start the next one.
    taken: usize,
    budget: usize,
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
    free: [0; CLASSES],
    pool: 0,
    cursor: [0; CLASSES],
    end: [0; CLASSES],
    taken: 0,
    budget: LEAST_BUDGET,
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
/// gives no more.
#[inline(always)]
pub(super) fn allocate(bytes: usize, collects: bool) -> *mut u8 {
    // SAFETY: the run's one thread owns the heap.
    unsafe {
        let heap = &mut *core::ptr::addr_of_mut!(HEAP);
        let words = (bytes + WORD_BYTES - 1) >> WORD_SHIFT;
        let Some(class) = CLASS_OF.get(words).map(|class| usize::from(*class)) else {
            return heap.large(words << WORD_SHIFT, collects);
        };
        let list = heap.free.as_mut_ptr().add(class);
        let mut cell = *list;
        if cell != 0 {
            *list = *(cell as *const usize);
        } else {
            let cursor = heap.cursor.as_mut_ptr().add(class);
            if *cursor >= *heap.end.as_ptr().add(class) {
                heap.refill(class, collects);
            }
            cell = *cursor;
            *cursor = cell + class_bytes(class);
        }
        clear(cell, class_bytes(class));
        cell as *mut u8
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

    /// Refills `class`'s cursor: with the first cell a collection frees where the budget is spent, else with a page
    /// to carve.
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
            if collects && self.taken >= self.budget {
                self.collect();
                let list = self.free.as_mut_ptr().add(class);
                if *list != 0 {
                    let cell = *list;
                    *list = *(cell as *const usize);
                    *self.cursor.as_mut_ptr().add(class) = cell;
                    *self.end.as_mut_ptr().add(class) = cell + class_bytes(class);
                    return;
                }
            }
            let page = self.take_page();
            *self.kinds.add(self.page_index(page)) = class as u8;
            let size = class_bytes(class);
            *self.cursor.as_mut_ptr().add(class) = page;
            *self.end.as_mut_ptr().add(class) = page + cells(size) * size;
        }
    }

    /// A page: from the pool, or the heap's top.
    ///
    /// # Safety
    /// The run's one thread owns the heap.
    unsafe fn take_page(&mut self) -> usize {
        unsafe {
            self.taken += PAGE_BYTES;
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
    unsafe fn large(&mut self, bytes: usize, collects: bool) -> *mut u8 {
        unsafe {
            let pages = (bytes + PAGE_BYTES - 1) >> PAGE_SHIFT;
            if self.base == 0 {
                self.reserve();
            }
            if collects && self.taken >= self.budget {
                self.collect();
            }
            self.taken += pages << PAGE_SHIFT;
            let start = self.take_span(pages);
            let first = self.page_index(start);
            *self.kinds.add(first) = PAGE_LARGE;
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
            self.taken = 0;
            self.sweep();
            self.budget = self.live.max(LEAST_BUDGET);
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
            let Some((object, bytes)) = self.object_at(word) else { return depth };
            let bit = (object - self.base) >> WORD_SHIFT;
            let slot = self.marks.add(bit / BITMAP_WORD_BITS);
            let mask = 1u64 << (bit % BITMAP_WORD_BITS);
            if *slot & mask != 0 {
                return depth;
            }
            *slot |= mask;
            self.live += bytes;
            let entry = self.stack.add(depth * ENTRY_WORDS);
            *entry = object;
            *entry.add(1) = bytes;
            depth + 1
        }
    }

    /// The start and bytes of the object holding `address`, a heap address: none in a pooled page or past a page's
    /// last cell.
    ///
    /// # Safety
    /// `address` is between the heap's base and top; the run's one thread owns the heap.
    unsafe fn object_at(&self, address: usize) -> Option<(usize, usize)> {
        unsafe {
            let page = self.page_index(address);
            let page_start = self.base + (page << PAGE_SHIFT);
            match *self.kinds.add(page) {
                PAGE_POOLED => None,
                PAGE_LARGE => Some((page_start, (*self.spans.add(page) as usize) << PAGE_SHIFT)),
                PAGE_SPANNED => {
                    let first = *self.spans.add(page) as usize;
                    Some((self.base + (first << PAGE_SHIFT), (*self.spans.add(first) as usize) << PAGE_SHIFT))
                }
                class => {
                    let size = *CLASS_BYTES.get(usize::from(class))?;
                    let cell = (address - page_start).checked_div(size)?;
                    (cell < cells(size)).then_some((page_start + cell * size, size))
                }
            }
        }
    }

    /// Rebuilds the free lists and the pool from the marks, and clears the marks.
    ///
    /// # Safety
    /// The run's one thread owns the heap.
    unsafe fn sweep(&mut self) {
        unsafe {
            self.free = [0; CLASSES];
            self.cursor = [0; CLASSES];
            self.end = [0; CLASSES];
            self.pool = 0;
            let pages = self.page_index(self.top);
            let mut page = 0;
            while page < pages {
                page += match *self.kinds.add(page) {
                    PAGE_POOLED => self.pool_pages(page, 1),
                    PAGE_LARGE => self.sweep_large(page),
                    class => self.sweep_page(page, usize::from(class)),
                };
            }
        }
    }

    /// Whether the object at `object` is marked; clears its mark.
    ///
    /// # Safety
    /// `object` is a heap address; the run's one thread owns the heap.
    unsafe fn take_mark(&mut self, object: usize) -> bool {
        unsafe {
            let bit = (object - self.base) >> WORD_SHIFT;
            let slot = self.marks.add(bit / BITMAP_WORD_BITS);
            let mask = 1u64 << (bit % BITMAP_WORD_BITS);
            let marked = *slot & mask != 0;
            *slot &= !mask;
            marked
        }
    }

    /// Sweeps the large object at page `first`: kept where marked, else its pages pooled. Its span in pages.
    ///
    /// # Safety
    /// `first` is a large object's first page; the run's one thread owns the heap.
    unsafe fn sweep_large(&mut self, first: usize) -> usize {
        unsafe {
            let pages = *self.spans.add(first) as usize;
            let start = self.base + (first << PAGE_SHIFT);
            if self.take_mark(start) {
                return pages;
            }
            self.pool_pages(first, pages)
        }
    }

    /// Puts `pages` pages from `first` in the pool: their count.
    ///
    /// # Safety
    /// The pages are heap pages no live object holds; the run's one thread owns the heap.
    unsafe fn pool_pages(&mut self, first: usize, pages: usize) -> usize {
        unsafe {
            for page in first..first + pages {
                let start = self.base + (page << PAGE_SHIFT);
                *self.kinds.add(page) = PAGE_POOLED;
                *(start as *mut usize) = self.pool;
                self.pool = start;
            }
            pages
        }
    }

    /// Sweeps a page of `class`: each dead cell onto the free list, or the whole page pooled where none lives (its
    /// marks all clear). One page.
    ///
    /// # Safety
    /// `page` is a page of `class`; the run's one thread owns the heap.
    unsafe fn sweep_page(&mut self, page: usize, class: usize) -> usize {
        unsafe {
            let size = class_bytes(class);
            let start = self.base + (page << PAGE_SHIFT);
            let marks = self.marks.add(page * PAGE_MARK_WORDS);
            if core::slice::from_raw_parts(marks, PAGE_MARK_WORDS).iter().all(|word| *word == 0) {
                return self.pool_pages(page, 1);
            }
            let list = self.free.as_mut_ptr().add(class);
            let mut free = *list;
            let mut at = cells(size) * size;
            while at >= size {
                at -= size;
                let cell = start + at;
                if !self.take_mark(cell) {
                    *(cell as *mut usize) = free;
                    free = cell;
                    self.taken += size;
                }
            }
            *list = free;
            1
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

/// The cell bytes of class `class`, a class index.
fn class_bytes(class: usize) -> usize {
    CLASS_BYTES.get(class).copied().unwrap_or(SMALL_MOST)
}

/// The cells of `size` bytes a page holds.
fn cells(size: usize) -> usize {
    PAGE_BYTES.checked_div(size).unwrap_or(0)
}
