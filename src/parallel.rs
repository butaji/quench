//! Independent work spread over the cores, results in input order. The threads are one pool per
//! process, started at the first parallel task and kept for the process's life, so a thread-local
//! cache (a worker's VM, a pooled realm) lives across tasks.

use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};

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

/// A job for a pool thread: one share of a task, run to its end.
type Job = Box<dyn FnOnce() + Send>;

thread_local! {
    /// Whether this thread is a pool thread: a task started inside a share runs inline, since
    /// every pool thread may be waiting on it.
    static IN_POOL: Cell<bool> = const { Cell::new(false) };
}

/// Whether this thread is one of the pool's.
pub fn in_pool() -> bool {
    IN_POOL.get()
}

/// The pool's job queue, its threads started at the first call.
fn jobs() -> &'static Sender<Job> {
    static JOBS: OnceLock<Sender<Job>> = OnceLock::new();
    JOBS.get_or_init(|| {
        let (send, receive) = channel::<Job>();
        let receive = Arc::new(Mutex::new(receive));
        for _ in 0..workers() {
            let receive = Arc::clone(&receive);
            crate::big_stack().spawn(move || serve(&receive)).expect("spawn pool thread");
        }
        send
    })
}

/// A pool thread: its jobs, one at a time, until the process ends.
fn serve(jobs: &Mutex<Receiver<Job>>) {
    IN_POOL.set(true);
    loop {
        let job = jobs.lock().map(|r| r.recv());
        let Ok(Ok(job)) = job else { return };
        job();
    }
}

/// `share` run once on each of `n` pool threads at once, and waited for: the results in the order
/// the shares finished. A share that panics re-raises its panic here, after the others finished.
/// A share on a pool thread runs once, inline: the pool threads may all be waiting on it.
pub fn on_pool<R: Send>(n: usize, share: impl Fn() -> R + Sync) -> Vec<R> {
    if in_pool() {
        return vec![share()];
    }
    let (answer, answers) = channel::<std::thread::Result<R>>();
    let share = &share;
    for _ in 0..n.max(1) {
        let answer = answer.clone();
        let job: Box<dyn FnOnce() + Send + '_> = Box::new(move || _ = answer.send(catch_unwind(AssertUnwindSafe(share))));
        // SAFETY: the call below waits until every job has answered or been dropped, and a job
        // reads `share` only while it runs, so no job outlives the borrow of `share`.
        let job: Job = unsafe { std::mem::transmute::<Box<dyn FnOnce() + Send + '_>, Job>(job) };
        jobs().send(job).expect("the pool serves while the process runs");
    }
    drop(answer);
    // Every share ends before the borrow of `share` does, a panicking one included.
    let mut out = Vec::new();
    let mut panic = None;
    for done in answers {
        match done {
            Ok(r) => out.push(r),
            Err(e) => _ = panic.get_or_insert(e),
        }
    }
    match panic {
        Some(e) => resume_unwind(e),
        None => out,
    }
}

/// `f` applied to every item, on as many threads as the host has cores.
pub fn map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let queue = Queue::new(items.len());
    let n = workers().min(items.len().max(1));
    let mut done: Vec<(usize, R)> = on_pool(n, || {
        let mut out = Vec::new();
        while let Some(i) = queue.take() {
            out.push((i, f(&items[i])));
        }
        out
    })
    .into_iter()
    .flatten()
    .collect();
    done.sort_by_key(|&(i, _)| i);
    done.into_iter().map(|(_, r)| r).collect()
}
