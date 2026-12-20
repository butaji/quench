//! The worker threads of the parallel map: the process's pool (`parallel::on_pool`), each thread
//! keeping its `Worker` for the process's life. A task sends one share per worker it wants; each
//! share takes items off the task's queue and answers once.

use std::cell::RefCell;

use crate::parallel;

use super::worker::Worker;

thread_local! {
    static WORKER: RefCell<Worker> = RefCell::new(Worker::default());
}

pub fn in_worker() -> bool {
    parallel::in_pool()
}

/// `share` run on `n` workers at once: their answers, in the order they finished.
pub fn on_workers<R: Send>(n: usize, share: impl Fn(&mut Worker) -> R + Sync) -> Vec<R> {
    parallel::on_pool(n, || WORKER.with_borrow_mut(|w| share(w)))
}
