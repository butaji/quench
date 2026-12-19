//! The worker threads: `parallel::workers()` of them, started at the first parallel task, each
//! keeping its `Worker` for the process's life. A task sends one share per worker it wants; each
//! share takes items off the task's queue and answers once.

use std::cell::Cell;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};

use crate::parallel::workers;

use super::worker::Worker;

/// Work for one worker thread, done with its `Worker`.
type Job = Box<dyn FnOnce(&mut Worker) + Send>;

thread_local! {
    /// Whether this thread is a worker: a map inside an item runs inline, since every worker
    /// may be waiting on it.
    static IN_WORKER: Cell<bool> = const { Cell::new(false) };
}

pub fn in_worker() -> bool {
    IN_WORKER.get()
}

/// `share` run on `n` workers at once: their answers, in the order they finished.
pub fn on_workers<R: Send + 'static>(n: usize, share: Arc<dyn Fn(&mut Worker) -> R + Send + Sync>) -> Vec<R> {
    let (answer, answers) = channel();
    for _ in 0..n {
        let (share, answer) = (Arc::clone(&share), answer.clone());
        jobs().send(Box::new(move |w| _ = answer.send(share(w)))).expect("the pool serves while the process runs");
    }
    drop(answer);
    answers.iter().collect()
}

/// The pool's job queue.
fn jobs() -> &'static Sender<Job> {
    static JOBS: OnceLock<Sender<Job>> = OnceLock::new();
    JOBS.get_or_init(|| {
        let (send, receive) = channel();
        let receive = Arc::new(Mutex::new(receive));
        for _ in 0..workers() {
            let receive = Arc::clone(&receive);
            std::thread::spawn(move || serve(&receive));
        }
        send
    })
}

/// A worker thread: its jobs, one at a time, until the process ends.
fn serve(jobs: &Mutex<Receiver<Job>>) {
    IN_WORKER.set(true);
    let mut worker = Worker::default();
    loop {
        let job = jobs.lock().map(|r| r.recv());
        let Ok(Ok(job)) = job else { return };
        job(&mut worker);
    }
}
