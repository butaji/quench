//! The object arena of a residual image (`aot::residual`): objects are bumped off the program
//! break, and a function whose objects cannot outlive it (`residual::kinds::Analysis::regions`)
//! marks the arena at entry and releases back to the mark at each return, so allocation is a
//! bump and freeing a store, and the peak is the live objects', as in C that frees each one.

/// The bytes the break grows by at least, so a run of small objects grows it once per chunk.
const CHUNK_BYTES: usize = 1 << 16;
/// The alignment of every object: its fields are 8-byte words.
const ALIGNMENT: usize = 8;

/// The exit status of a run the system gives no more memory: Node's on a failed allocation,
/// which aborts (128 + SIGABRT).
const OUT_OF_MEMORY: i32 = 134;

/// The next free byte and the end of the arena's memory.
static mut TOP: usize = 0;
static mut END: usize = 0;

/// `bytes` of arena memory, aligned; the process ends where the system gives no more.
#[unsafe(no_mangle)]
pub extern "C" fn quench_arena_allocate(bytes: usize) -> *mut u8 {
    let size = (bytes + ALIGNMENT - 1) & !(ALIGNMENT - 1);
    // SAFETY: the run's one thread owns the arena.
    unsafe {
        if TOP + size > END {
            refill(size);
        }
        let object = TOP;
        TOP += size;
        object as *mut u8
    }
}

/// Grows the arena by at least `size` bytes past its top.
///
/// # Safety
/// The run's one thread owns the arena.
unsafe fn refill(size: usize) {
    unsafe {
        if !super::system::CONTIGUOUS {
            TOP = super::system::grow(0);
            END = TOP;
        }
        start();
        let want = TOP + size.max(CHUNK_BYTES);
        END = super::system::grow(want);
        if END < want {
            super::system::exit(OUT_OF_MEMORY);
        }
    }
}

/// Starts the arena at the program break, once.
///
/// # Safety
/// The run's one thread owns the arena.
unsafe fn start() {
    unsafe {
        if END == 0 {
            TOP = super::system::grow(0);
            END = TOP;
        }
    }
}

/// The arena's top, which `quench_arena_release` returns to.
#[unsafe(no_mangle)]
pub extern "C" fn quench_arena_mark() -> usize {
    // SAFETY: the run's one thread owns the arena.
    unsafe {
        start();
        TOP
    }
}

/// Frees every object allocated since `mark` was taken.
#[unsafe(no_mangle)]
pub extern "C" fn quench_arena_release(mark: usize) {
    // SAFETY: the run's one thread owns the arena; memory past a mark in one region stays mapped.
    unsafe {
        if super::system::CONTIGUOUS {
            TOP = mark;
        }
    }
}
