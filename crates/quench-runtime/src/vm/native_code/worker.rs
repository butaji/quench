//! The code generator's own thread: compiles run there, in its own arena and on its own
//! stack, from the point the program starts them to the program's next poll, which waits for
//! the code (`Pending::poll`). The program runs on in the lane between the two. Waiting at the
//! first poll keeps tier decisions a function of the input; with today's compile costs it lost
//! nothing on V8-v7 (richards, deltablue, crypto, raytrace, navier-stokes scores within run
//! noise, x86_64, 2026-11-29), where in Nov 7's richards a lane body took 300 ms to compile.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::task::Poll;

type Work = Box<dyn FnOnce() + Send>;

/// A count one thread raises and another waits past. A wait is one futex call whether or not
/// the count has already moved (the kernel returns at once where it has), so the waiting
/// thread runs the same instructions however the two threads' timing falls: a channel's own
/// wait spins first, a count of turns that varied with that timing and moved b-jit's richards
/// Ir by 300 to 2,200 between identical runs (x86_64, 2026-11-29).
#[derive(Default)]
struct Signal(AtomicU32);

impl Signal {
    fn raise(&self) {
        self.0.fetch_add(1, Ordering::Release);
        futex::wake(&self.0);
    }

    /// Waits until the count is past `seen`.
    fn wait_past(&self, seen: u32) {
        loop {
            futex::wait(&self.0, seen);
            if self.0.load(Ordering::Acquire) != seen {
                return;
            }
        }
    }
}

/// Raises its signal when dropped: when work ends, or unwinds.
struct RaiseOnDrop(Arc<Signal>);

impl Drop for RaiseOnDrop {
    fn drop(&mut self) {
        self.0.raise();
    }
}

#[cfg(target_os = "linux")]
mod futex {
    use std::sync::atomic::AtomicU32;

    /// Sleeps while `word` holds `expected`; returns at once where it does not.
    pub(super) fn wait(word: &AtomicU32, expected: u32) {
        // SAFETY: a private futex wait on a live word, with no timeout.
        unsafe {
            libc::syscall(
                libc::SYS_futex,
                word.as_ptr(),
                libc::FUTEX_WAIT | libc::FUTEX_PRIVATE_FLAG,
                expected,
                std::ptr::null::<libc::timespec>(),
            )
        };
    }

    /// Wakes the thread waiting on `word`.
    pub(super) fn wake(word: &AtomicU32) {
        // SAFETY: a private futex wake on a live word.
        unsafe {
            libc::syscall(
                libc::SYS_futex,
                word.as_ptr(),
                libc::FUTEX_WAKE | libc::FUTEX_PRIVATE_FLAG,
                1,
            )
        };
    }
}

#[cfg(not(target_os = "linux"))]
mod futex {
    use std::sync::atomic::{AtomicU32, Ordering};

    pub(super) fn wait(word: &AtomicU32, expected: u32) {
        while word.load(Ordering::Acquire) == expected {
            std::thread::yield_now();
        }
    }

    pub(super) fn wake(_: &AtomicU32) {}
}

/// Work handed to the code generator's thread, whose result arrives later.
pub struct Pending<T> {
    result: Receiver<T>,
    ended: Arc<Signal>,
}

impl<T> Pending<T> {
    /// The result at the program's first poll, which waits for the work; `Ready(None)` if the
    /// work unwound. The code installs at the same point of the program on every run, so what
    /// a run does, and its peak, is a function of its input, not of the two threads' timing; and
    /// that point is the first, so a hot loop does not run on in slower code for a poll interval
    /// (P1 int_loop's cold default run spent 6 ms of 29 there, x86_64, 2026-11-29).
    pub fn poll(&self) -> Poll<Option<T>> {
        self.ended.wait_past(0);
        Poll::Ready(self.result.try_recv().ok())
    }
}

/// Signals that work handed to the code generator's thread is done, so what it borrowed may go
/// (`Done::wait`): the program keeps the data a job reads by pointer until then.
pub(in crate::vm) struct Done(Arc<Signal>);

impl Done {
    /// Waits for the work to finish; at once where it has.
    pub(in crate::vm) fn wait(&self) {
        self.0.wait_past(0);
    }
}

impl Drop for Done {
    fn drop(&mut self) {
        self.wait();
    }
}

/// Runs `work` on the code generator's thread as `run_in_background` does, with a `Done` whose
/// drop waits for it: for work that reads data the program owns by pointer.
pub(in crate::vm) fn run_in_background_guarded<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> (Pending<T>, Done) {
    let done = Arc::new(Signal::default());
    let finished = RaiseOnDrop(Arc::clone(&done));
    let pending = run_in_background(move || {
        let _finished = finished;
        work()
    });
    (pending, Done(done))
}

/// A value moved to the code generator's thread and back, which is `Send` though its type is
/// not (a lowering's job and result): it shares no reference count with a value the program's
/// thread keeps (a job's program is a detached copy, `ResidualProgram::detached`; the direct
/// callees it names it reads by pointer and never clones), and one thread at a time uses it.
pub(in crate::vm) struct AssertSend<T>(pub(in crate::vm) T);

// SAFETY: as the type's comment says: no part of it is counted by a value of another thread, and
// the pointers it holds name data the program's thread keeps alive and leaves unchanged until
// the work is done (`OffThread`'s guard).
unsafe impl<T> Send for AssertSend<T> {}

/// The one shape every compile driver takes (a lane body, a loop region, an image): its work,
/// lowering and code generation, runs on the code generator's thread from owned inputs, and the
/// program polls for the result between runs. Where the work reads data the program owns by
/// pointer (a plan's direct callees), dropping the driver waits for it (`guarded`).
pub struct OffThread<T> {
    /// The work's end, which a drop waits for. First, so it drops before what the work reads.
    done: Option<Done>,
    result: Pending<AssertSend<T>>,
}

impl<T: 'static> OffThread<T> {
    /// `work` on the code generator's thread, reading nothing the program owns.
    pub fn start<W: 'static>(work: W, run: fn(W) -> T) -> Self {
        let work = AssertSend(work);
        Self {
            done: None,
            result: run_in_background(move || {
                let held = work;
                let AssertSend(work) = held;
                AssertSend(run(work))
            }),
        }
    }

    /// `work` on the code generator's thread, which reads data the program keeps alive until
    /// it ends: dropping the driver waits for it.
    pub fn guarded<W: 'static>(work: W, run: fn(W) -> T) -> Self {
        let work = AssertSend(work);
        let (result, done) = run_in_background_guarded(move || {
            let held = work;
            let AssertSend(work) = held;
            AssertSend(run(work))
        });
        Self {
            done: Some(done),
            result,
        }
    }

    /// A result already in hand (a tier that builds its code at once), polled as any other.
    pub fn ready(result: T) -> Self {
        Self::start(result, std::convert::identity)
    }

    /// The result once the work has run; `Ready(None)` if its thread is gone. Once ready,
    /// what the work read may go.
    pub fn poll(&mut self) -> Poll<Option<T>> {
        let result = self.result.poll();
        if result.is_ready() {
            self.done = None;
        }
        result.map(|result| result.map(|AssertSend(result)| result))
    }
}

/// The stack the code generator's thread holds. The lane lowering's Cranelift pipeline used more
/// than a spawned thread's default 2 MiB on this host (the lane tests overflowed there), and the
/// generator's own scratch lives in its arena (`quench_alloc::adopt_scratch_thread`), so this is
/// the lowering's frames, not its data.
const CODEGEN_STACK_BYTES: usize = 8 * 1024 * 1024;

/// Runs `work` on the code generator's thread, started on the first call.
pub fn run_in_background<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Pending<T> {
    let (deliver, result) = std::sync::mpsc::sync_channel(1);
    let ended = Arc::new(Signal::default());
    let raise = RaiseOnDrop(Arc::clone(&ended));
    let job: Work = Box::new(move || {
        let _raise = raise;
        // The program may have dropped its pending work; nothing waits for the result then.
        let _ = deliver.send(work());
    });
    let pending = Pending { result, ended };
    // Tests (and the engine's, through `test-support`) read what a compile published right after the entry that
    // started it, and a
    // fixed-work measurement (`--compile=inline`) sees the code a run installs.
    if cfg!(any(test, feature = "test-support"))
        || crate::experiments::get().compile == crate::experiments::CompileSchedule::Inline
    {
        job();
        return pending;
    }
    // Without its thread, the work runs now: the caller polls a result that is ready.
    match code_generator_queue() {
        Some((queue, queued)) => match queue.send(job) {
            Ok(()) => queued.raise(),
            Err(std::sync::mpsc::SendError(job)) => job(),
        },
        None => job(),
    }
    pending
}

/// The code generator's job queue and its wake signal, its thread started on the first call; `None` where
/// the thread could not start.
fn code_generator_queue() -> &'static Option<(Sender<Work>, Arc<Signal>)> {
    static QUEUE: std::sync::OnceLock<Option<(Sender<Work>, Arc<Signal>)>> =
        std::sync::OnceLock::new();
    QUEUE.get_or_init(|| {
        let (queue, jobs) = std::sync::mpsc::channel::<Work>();
        let queued = Arc::new(Signal::default());
        let served = Arc::clone(&queued);
        std::thread::Builder::new()
            .name("quench-codegen".into())
            .stack_size(CODEGEN_STACK_BYTES)
            .spawn(move || serve(&jobs, &served))
            .ok()
            .map(|_| (queue, queued))
    })
}

/// The code generator's loop. Its large scratch lives in its own arena (`quench_alloc::adopt_scratch_thread`),
/// not glibc's, and goes back once per idle period, when the queue has drained: a release after each compile
/// made ~2,300 `madvise` calls (and `malloc_trim` more) in V8-v7 earley-boyer, each a TLB shootdown that
/// interrupted the program's thread (x86_64, 2026-11-12).
/// One job per raise of `queued`, each sent before its raise, so a receive finds it whole and
/// never spins (`Signal`).
fn serve(jobs: &Receiver<Work>, queued: &Signal) {
    quench_alloc::adopt_scratch_thread();
    let mut taken = 0u32;
    loop {
        queued.wait_past(taken);
        taken = taken.wrapping_add(1);
        match jobs.try_recv() {
            Ok(job) => {
                crate::compile::compile_phase_boundary(
                    crate::compile::CompilePhase::NativeCodeBegin,
                );
                job();
                release_compile_scratch();
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => return,
        }
    }
}

/// Returns the code generator's idle pages to the system (its held compile context first, the arena's largest
/// tenant), and the code zone's batched writer-view retirements.
fn release_compile_scratch() {
    crate::compile::compile_phase_boundary(crate::compile::CompilePhase::NativeCodeDone);
    crate::vm::engine_calls::release_compile_context();
    quench_alloc::release_empty_pages();
    // Every free block of a page or more, not only those of 64 KiB: the small classes a kept code vector pins held
    // ~38 MB between compiles on the data-structure suite (TOD-2292); this runs once per idle period.
    quench_alloc::release_scratch_phase();
    crate::vm::engine_calls::flush_retired_writers();
}
