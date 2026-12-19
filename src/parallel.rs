//! Independent work spread over the cores, results in input order.

use std::sync::atomic::{AtomicUsize, Ordering};

/// How many threads independent work runs on: the host's available parallelism.
pub fn workers() -> usize {
    std::thread::available_parallelism().map_or(1, usize::from)
}

/// The items of a parallel map, claimed one at a time in input order. A failed item ends the
/// claims past it: the first failure in input order is the one reported, so no later item matters.
pub struct Queue {
    next: AtomicUsize,
    failed: AtomicUsize,
    len: usize,
}

impl Queue {
    pub fn new(len: usize) -> Queue {
        Queue { next: AtomicUsize::new(0), failed: AtomicUsize::new(usize::MAX), len }
    }

    /// The next unclaimed item before the first failure, if any.
    pub fn take(&self) -> Option<usize> {
        let i = self.next.fetch_add(1, Ordering::Relaxed);
        (i < self.len && i < self.failed.load(Ordering::Relaxed)).then_some(i)
    }

    /// Item `i` failed.
    pub fn fail(&self, i: usize) {
        self.failed.fetch_min(i, Ordering::Relaxed);
    }
}

/// `f` applied to every item, on as many threads as the host has cores.
pub fn map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let queue = Queue::new(items.len());
    let n = workers().min(items.len().max(1));
    let mut done: Vec<(usize, R)> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..n)
            .map(|_| {
                crate::big_stack()
                    .spawn_scoped(s, || {
                        let mut out = Vec::new();
                        while let Some(i) = queue.take() {
                            out.push((i, f(&items[i])));
                        }
                        out
                    })
                    .expect("spawn worker")
            })
            .collect();
        handles.into_iter().flat_map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
    });
    done.sort_by_key(|&(i, _)| i);
    done.into_iter().map(|(_, r)| r).collect()
}
