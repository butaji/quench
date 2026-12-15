use super::*;
use std::cell::Cell;

/// Serves threads whose own heap is already abandoned.
pub(crate) static ORPHAN: LockedHeap = LockedHeap {
    locked: AtomicBool::new(false),
    heap: UnsafeCell::new(Heap::empty()),
};

/// Heaps of exited threads, linked through `next_abandoned`; the lock flag and the head.
pub(crate) static ABANDONED_LOCK: AtomicBool = AtomicBool::new(false);
pub(crate) static ABANDONED: AtomicPtr<Heap> = AtomicPtr::new(ptr::null_mut());

thread_local! {
    /// This thread's heap; null before its first allocation and after it exits.
    pub(crate) static HEAP: Cell<*mut Heap> = const { Cell::new(ptr::null_mut()) };
    /// Abandons the thread's heap when the thread exits.
    pub(crate) static EXIT: ThreadExit = const { ThreadExit };
}

pub(crate) struct ThreadExit;

impl Drop for ThreadExit {
    fn drop(&mut self) {
        let heap = HEAP
            .try_with(|h| h.replace(ptr::null_mut()))
            .unwrap_or(ptr::null_mut());
        if !heap.is_null() {
            with_abandoned(|head| {
                // SAFETY: the exiting thread no longer uses its heap.
                unsafe { (*heap).next_abandoned = *head };
                *head = heap;
            });
        }
    }
}

pub(crate) fn with_abandoned<R>(f: impl FnOnce(&mut *mut Heap) -> R) -> R {
    while ABANDONED_LOCK
        .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        std::hint::spin_loop();
    }
    let mut head = ABANDONED.load(Ordering::Relaxed);
    let result = f(&mut head);
    ABANDONED.store(head, Ordering::Relaxed);
    ABANDONED_LOCK.store(false, Ordering::Release);
    result
}

/// This thread's heap, adopting an abandoned one or making one on first use; null once the
/// thread's exit has abandoned it.
#[inline(always)]
pub(crate) fn thread_heap() -> *mut Heap {
    let heap = HEAP.get();
    if !heap.is_null() {
        return heap;
    }
    thread_heap_slow()
}

#[cold]
pub(crate) fn thread_heap_slow() -> *mut Heap {
    // A thread past its exit guard keeps no heap of its own: one made now would never be
    // abandoned.
    if EXIT.try_with(|_| ()).is_err() {
        return ptr::null_mut();
    }
    let adopted = with_abandoned(|head| {
        let heap = *head;
        if !heap.is_null() {
            // SAFETY: abandoned heaps are linked through `next_abandoned`.
            *head = unsafe { (*heap).next_abandoned };
        }
        heap
    });
    let heap = if adopted.is_null() {
        // SAFETY: an anonymous private mapping sized for one heap, owned from now on.
        let mapped = unsafe {
            libc::mmap(
                ptr::null_mut(),
                std::mem::size_of::<Heap>(),
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            )
        };
        if mapped == libc::MAP_FAILED {
            return ptr::null_mut();
        }
        let heap = mapped.cast::<Heap>();
        // SAFETY: fresh writable memory sized and aligned (page-aligned) for a heap.
        unsafe { heap.write(Heap::empty()) };
        heap
    } else {
        adopted
    };
    HEAP.set(heap);
    heap
}
