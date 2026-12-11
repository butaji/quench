//! The object arena of a residual image (`aot::residual`). A function whose objects cannot outlive it
//! (`residual::regions::mark_regions`) marks the region arena at entry and releases back to the mark at each return:
//! what it and its callees allocate meanwhile is bumped off one reservation of address space, and freeing it is a store. Every other
//! object lives in the collected heap (`collector`), which frees it once nothing reaches it, so the peak is the live
//! objects', as in C that frees each one.

/// The region arena's reservation: address space only, which the kernel backs as it is touched. Where the system
/// refuses that much (strict overcommit, a data limit, valgrind), half of it is asked for, down to `LEAST_REGION_BYTES`.
const REGION_BYTES: usize = 1 << 36;
const LEAST_REGION_BYTES: usize = 1 << 24;
/// The alignment of every object, which is a word: its fields are words.
const ALIGNMENT: usize = size_of::<u64>();
/// The word of a growing array's record that holds the address of its values (its length is word 0).
const ARRAY_VALUES_WORD: usize = 1;
/// The word of a growing array's record that holds its capacity.
const ARRAY_CAPACITY_WORD: usize = 2;
/// How much a full growing array's capacity doubles by.
const ARRAY_GROWTH: usize = 2;

/// The exit status of a run the system gives no more memory: Node's on a failed allocation,
/// which aborts (128 + SIGABRT).
pub(super) const OUT_OF_MEMORY: i32 = 134;

/// The region arena's start, its next free byte and the end of its memory.
static mut BASE: usize = 0;
static mut END: usize = 0;
/// The regions open: how many marks no release has closed (`set_open`, which a site reads in line as
/// `collector::Bump::open`). A
/// throw past a region's return leaves one open until a release back to the arena's start, which no open region can
/// have taken a mark above; meanwhile what is allocated stays in the region arena, which the collector reads as roots,
/// and an outer release frees it only where it was allocated within that region.
///
/// # Safety
/// The run's one thread owns the arena.
static mut OPEN: usize = 0;

/// The region arena's top, kept in the bump record (`collector::Bump::region_top`).
///
/// # Safety
/// The run's one thread owns the arena.
unsafe fn top() -> usize {
    unsafe { (*core::ptr::addr_of!(super::collector::quench_bump)).region_top }
}

/// Moves the region arena's top to `at`.
///
/// # Safety
/// The run's one thread owns the arena.
unsafe fn set_top(at: usize) {
    unsafe { (*core::ptr::addr_of_mut!(super::collector::quench_bump)).region_top = at }
}

/// The regions open (`OPEN`).
///
/// # Safety
/// The run's one thread owns the arena.
unsafe fn open() -> usize {
    unsafe { OPEN }
}

/// Sets the regions open to `count`, and the bump record's mask to match (`collector::Bump::open`).
///
/// # Safety
/// The run's one thread owns the arena.
unsafe fn set_open(count: usize) {
    unsafe {
        OPEN = count;
        (*core::ptr::addr_of_mut!(super::collector::quench_bump)).open = match count {
            0 => 0,
            _ => usize::MAX,
        };
    }
}

/// `bytes` of memory for a new object, aligned: the region arena's inside an open region (where the break moves
/// contiguously), else the collected heap's, which may collect first; the process ends where the system gives no
/// more.
#[unsafe(export_name = "quench_arena_allocate")]
pub(super) extern "C" fn arena_allocate(bytes: usize) -> *mut u8 {
    allocate_in(bytes, true)
}

/// `bytes` of memory for bytes that are no pointer (a string's), as `arena_allocate`'s: the collector marks them
/// without reading them.
pub(super) fn bytes_allocate(bytes: usize) -> *mut u8 {
    allocate_in(bytes, false)
}

/// `bytes` of memory to grow a buffer into, never collecting and not zeroed, read by the marking where `scanned`: the
/// memory and the bytes of it the caller writes before anything reads it (the region arena's `bytes`, rounded; a
/// heap cell's own, `collector::allocate_unzeroed`). A buffer of bytes (`scanned` false) is read only up to the
/// length its caller wrote, and the marking never reads it, so it needs no zeroing at all.
pub(super) fn grow_unzeroed(bytes: usize, scanned: bool) -> (*mut u8, usize) {
    let size = (bytes + ALIGNMENT - 1) & !(ALIGNMENT - 1);
    // SAFETY: the run's one thread owns the arena.
    unsafe {
        if open() == 0 {
            return super::collector::allocate_unzeroed(size, false, scanned);
        }
        if top() + size > END {
            refill(size);
        }
        let object = top();
        set_top(object + size);
        (object as *mut u8, size)
    }
}

/// `bytes` of memory, aligned, the collected heap's collecting first where its budget is spent.
#[inline(always)]
fn allocate_in(bytes: usize, scanned: bool) -> *mut u8 {
    let size = (bytes + ALIGNMENT - 1) & !(ALIGNMENT - 1);
    // SAFETY: the run's one thread owns the arena.
    unsafe {
        if open() == 0 {
            // Bytes the marking never reads are read only up to the length their caller writes: no zeroing.
            return match scanned {
                true => super::collector::allocate(size, true, scanned),
                false => super::collector::allocate_unzeroed(size, true, scanned).0,
            };
        }
        if top() + size > END {
            refill(size);
        }
        let object = top();
        set_top(object + size);
        object as *mut u8
    }
}

/// `size` bytes (a multiple of the alignment: the site's compile rounded its static size) for a new object of a
/// function whose objects die when it returns (`residual::regions`). That function opened its region at entry, so
/// they are the region arena's next bytes, which never collects. Never null, and no safepoint.
#[unsafe(no_mangle)]
pub extern "C" fn quench_region_allocate(size: usize) -> *mut u8 {
    // SAFETY: the run's one thread owns the arena.
    unsafe {
        if top() + size > END {
            refill(size);
        }
        let object = top();
        set_top(object + size);
        object as *mut u8
    }
}

/// Reserves the region arena on its first object, and ends the run where `size` more bytes leave its reservation.
///
/// # Safety
/// The run's one thread owns the arena.
#[cold]
#[inline(never)]
unsafe fn refill(size: usize) {
    unsafe {
        start();
        if top() + size > END {
            super::system::exit(OUT_OF_MEMORY);
        }
    }
}

/// Reserves the region arena, once: `REGION_BYTES` of address space, or the most the system gives of its halves.
///
/// # Safety
/// The run's one thread owns the arena.
unsafe fn start() {
    unsafe {
        let mut size = REGION_BYTES;
        while END == 0 && size >= LEAST_REGION_BYTES {
            BASE = super::system::reserve(size) as usize;
            set_top(BASE);
            END = if BASE == 0 { 0 } else { BASE + size };
            size >>= 1;
        }
    }
}

/// The sweeps the collected heap has run: a cell a sweep frees may hold another object after it, so a fact kept by an
/// object's address holds until the next sweep (`collector::sweep`).
static mut SWEEPS: u64 = 0;

/// Counts a sweep of the collected heap.
pub(super) fn swept() {
    // SAFETY: the run's one thread owns the heap.
    unsafe { SWEEPS += 1 }
}

/// The sweeps the collected heap has run. Only this process's matchers read it (an image links none).
#[allow(dead_code)]
pub(super) fn sweeps() -> u64 {
    // SAFETY: the run's one thread owns the heap.
    unsafe { SWEEPS }
}

/// Whether `address` lies in the region arena, whose objects a release frees with no sweep (read as `sweeps` is).
#[allow(dead_code)]
pub(super) fn holds(address: usize) -> bool {
    // SAFETY: the run's one thread owns the arena.
    unsafe { (BASE..END).contains(&address) }
}

/// The region arena's live bytes, which the collector reads as roots: an object there may hold a heap object.
pub(super) fn live_range() -> (usize, usize) {
    // SAFETY: the run's one thread owns the arena.
    unsafe { (BASE, top()) }
}

/// The capacity, in values, of a growing array's first values: a run of small pushes grows it a few times.
const FIRST_CAPACITY: usize = 4;

/// Moves the values of the growing array `array` to a fresh arena block of `room` words, where its length (its
/// values' count) is kept; answers the block. The old values stay until nothing reaches them (`collector`).
///
/// # Safety
/// `array` is a growing array's record of three words, and its values hold `length` words of `capacity`; the run's
/// one thread owns the arena.
unsafe fn move_values(array: *mut usize, room: usize) -> *mut u64 {
    unsafe {
        let (length, values) = (*array, *array.add(ARRAY_VALUES_WORD) as *mut u64);
        let (moved, unwritten) = grow_unzeroed(room * ALIGNMENT, true);
        let moved = moved as *mut u64;
        // Word by word: the support object links no `memcpy`.
        for at in 0..length {
            *moved.add(at) = *values.add(at);
        }
        // The words past the values, to the end of the memory: the marking reads them, so none may keep an earlier
        // object's address. Memory that starts zeroed (a large span) leaves none unwritten past the values.
        for at in length..unwritten / ALIGNMENT {
            *moved.add(at) = 0;
        }
        *array.add(ARRAY_VALUES_WORD) = moved as usize;
        *array.add(ARRAY_CAPACITY_WORD) = room;
        moved
    }
}

/// Appends the value word `value` to the growing array whose record is at `array` (its length, the address of its
/// values, their capacity: `residual::heap::GROWN_*`), moving its values to twice the room where they are full, and
/// answers its new length. The values live in the arena: no function that owns its objects pushes
/// (`residual::regions::mark_regions`), so no release frees them while the array lives.
#[unsafe(no_mangle)]
pub extern "C" fn quench_array_push(array: *mut usize, value: u64) -> u32 {
    // SAFETY: as `move_values`'s; the run's one thread owns the arena.
    unsafe {
        let (length, capacity) = (*array, *array.add(ARRAY_CAPACITY_WORD));
        let values = if length == capacity {
            move_values(array, (capacity * ARRAY_GROWTH).max(FIRST_CAPACITY))
        } else {
            *array.add(ARRAY_VALUES_WORD) as *mut u64
        };
        *values.add(length) = value;
        *array = length + 1;
        (length + 1) as u32
    }
}

/// Stores `word` at `key` of the growing array `array`, making room first: a key past its length grows it to
/// `key + 1` values, those between `absent` (the word its kind holds `undefined` as, a hole's value). The store is
/// the edge's, so the stored word is the call's argument and nothing the caller holds lives across the call (a word
/// each element, its int32 sign-extended or its binary64's bits). The room is the key's exactly where it is past the
/// array's capacity, or twice the capacity where that is more: `new Array(n)` takes its `n` holes in one block, and a
/// run of stores past the end doubles.
#[unsafe(no_mangle)]
pub extern "C" fn quench_array_reserve(array: *mut usize, key: u64, absent: u64, word: u64) {
    // A growing array's length is an int32 word: a key past it (an `Integer` key's 64 bits) needs more room than the
    // image's arrays hold, as an allocation past the arena does.
    if key >= i32::MAX as u64 {
        super::system::exit(OUT_OF_MEMORY);
    }
    let key = key as usize;
    // SAFETY: as `move_values`'s; the run's one thread owns the arena.
    unsafe {
        let (length, capacity) = (*array, *array.add(ARRAY_CAPACITY_WORD));
        let values = if key < length {
            *array.add(ARRAY_VALUES_WORD) as *mut u64
        } else {
            let values = if key >= capacity {
                move_values(
                    array,
                    (key + 1).max(capacity * ARRAY_GROWTH).max(FIRST_CAPACITY),
                )
            } else {
                *array.add(ARRAY_VALUES_WORD) as *mut u64
            };
            for at in length..key {
                *values.add(at) = absent;
            }
            *array = key + 1;
            values
        };
        *values.add(key) = word;
    }
}

/// `quench_array_push` of the binary64 `value`, as its bits.
#[unsafe(no_mangle)]
pub extern "C" fn quench_array_push_number(array: *mut usize, value: f64) -> u32 {
    quench_array_push(array, value.to_bits())
}

/// Opens a region: the region arena's top, which `quench_arena_release` returns to.
#[unsafe(no_mangle)]
pub extern "C" fn quench_arena_mark() -> usize {
    // SAFETY: the run's one thread owns the arena.
    unsafe {
        start();
        set_open(open() + 1);
        top()
    }
}

/// Closes a region: frees every object allocated in the region arena since `mark` was taken.
#[unsafe(no_mangle)]
pub extern "C" fn quench_arena_release(mark: usize) {
    // SAFETY: the run's one thread owns the arena; memory past a mark in one region stays mapped.
    unsafe {
        set_top(mark);
        set_open(match mark == BASE {
            true => 0,
            false => open().saturating_sub(1),
        });
    }
}
