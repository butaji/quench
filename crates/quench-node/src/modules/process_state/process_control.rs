//! Process-wide scalar state: exit requests, event-loop timing, performance origins and the umask.

use super::*;

/// Process-wide scalar state for `SharedNodeState`. The exposed JavaScript
/// process object remains adapter-owned.
#[derive(Clone, Debug)]
pub(crate) struct ProcessControl(Rc<ProcessControlCells>);

#[derive(Debug)]
struct ProcessControlCells {
    started: std::time::Instant,
    performance_origins: Option<(f64, f64)>,
    loop_start_ns: Cell<Option<f64>>,
    loop_idle_ns: Cell<f64>,
    loop_count: Cell<u64>,
    exit_code: Cell<Option<i32>>,
    requested_exit: Cell<Option<RequestedExit>>,
    umask: Cell<u32>,
}

#[derive(Clone, Copy, Debug)]
enum RequestedExit {
    Immediate(i32),
    FatalExceptionHandler(i32),
    FatalUncaught(i32),
}

impl ProcessControl {
    pub(crate) fn new() -> Self {
        Self::with_performance_origins(sample_performance_origins())
    }

    /// Create a worker's process control using the owning process's performance
    /// origin. Node workers share one process time origin even though each
    /// worker owns its own runtime and uptime counter.
    pub(crate) fn with_performance_origins(performance_origins: Option<(f64, f64)>) -> Self {
        #[cfg(unix)]
        let umask = unsafe {
            let current = libc::umask(0);
            libc::umask(current);
            current as u32
        };
        #[cfg(not(unix))]
        let umask = INITIAL_UMASK;
        Self(Rc::new(ProcessControlCells {
            started: quench_runtime::clock::instant_now(),
            performance_origins,
            loop_start_ns: Cell::new(None),
            loop_idle_ns: Cell::new(0.0),
            loop_count: Cell::new(0),
            exit_code: Cell::new(None),
            requested_exit: Cell::new(None),
            umask: Cell::new(umask),
        }))
    }

    pub(crate) fn performance_origins(&self) -> Option<(f64, f64)> {
        self.0.performance_origins
    }

    /// Return the process-wide monotonic clock coordinate used by Node's
    /// `process.hrtime()` and performance milestones. Unlike `uptime()`, this
    /// remains aligned for workers that inherit the parent process origin.
    pub(crate) fn monotonic_now_ns(&self) -> Option<f64> {
        quench_runtime::clock::monotonic_ns()
    }

    pub(crate) fn performance_elapsed_ms(&self) -> f64 {
        self.0
            .performance_origins
            .and_then(|(origin_ns, _)| {
                quench_runtime::clock::monotonic_ns().map(|now_ns| {
                    (now_ns - origin_ns) / quench_runtime::units::NANOSECONDS_PER_MILLISECOND as f64
                })
            })
            .unwrap_or_else(|| self.uptime() * quench_runtime::units::MILLISECONDS_PER_SECOND)
    }

    pub(crate) fn start_event_loop(&self) {
        if self.0.loop_start_ns.get().is_none() {
            // Workers inherit the process time origin, but their uptime starts
            // when the worker host is created. Combining those values shifts
            // a worker's loop start back to before that worker existed.
            let start = self
                .0
                .performance_origins
                .and_then(|_| quench_runtime::clock::monotonic_ns());
            self.0.loop_start_ns.set(start);
        }
    }

    pub(crate) fn loop_start_ns(&self) -> Option<f64> {
        self.0.loop_start_ns.get()
    }

    pub(crate) fn record_event_loop_iteration(&self) {
        self.0
            .loop_count
            .set(self.0.loop_count.get().saturating_add(1));
    }

    pub(crate) fn event_loop_iterations(&self) -> u64 {
        self.0.loop_count.get()
    }

    pub(crate) fn record_event_loop_idle(&self, duration: std::time::Duration) {
        self.0.loop_idle_ns.set(
            self.0.loop_idle_ns.get()
                + duration.as_secs_f64() * quench_runtime::units::NANOSECONDS_PER_SECOND as f64,
        );
    }

    pub(crate) fn event_loop_idle_ms(&self) -> f64 {
        self.0.loop_idle_ns.get() / quench_runtime::units::NANOSECONDS_PER_MILLISECOND as f64
    }

    pub(crate) fn uptime(&self) -> f64 {
        quench_runtime::clock::instant_now()
            .saturating_duration_since(self.0.started)
            .as_secs_f64()
    }

    pub(crate) fn exit_code(&self) -> Option<i32> {
        self.0.exit_code.get()
    }

    pub(crate) fn set_exit_code(&self, code: Option<i32>) {
        self.0.exit_code.set(code);
    }

    pub(crate) fn request_really_exit(&self, code: i32) {
        self.0.exit_code.set(Some(code));
        self.0
            .requested_exit
            .set(Some(RequestedExit::Immediate(code)));
    }

    pub(crate) fn request_fatal_uncaught(&self, code: i32) {
        self.0.exit_code.set(Some(code));
        self.0
            .requested_exit
            .set(Some(RequestedExit::FatalUncaught(code)));
    }
    pub(crate) fn fatal_uncaught_requested(&self) -> bool {
        matches!(
            self.0.requested_exit.get(),
            Some(RequestedExit::FatalUncaught(_))
        )
    }

    pub(crate) fn fail_fatal_exception_handler(&self) {
        let code =
            crate::modules::node_protocol_constants::ExitCode::ExceptionInFatalExceptionHandler
                as i32;
        self.0.exit_code.set(Some(code));
        self.0
            .requested_exit
            .set(Some(RequestedExit::FatalExceptionHandler(code)));
    }

    pub(crate) fn fatal_exception_handler_failed(&self) -> bool {
        matches!(
            self.0.requested_exit.get(),
            Some(RequestedExit::FatalExceptionHandler(_))
        )
    }

    pub(crate) fn requested_exit_code(&self) -> Option<i32> {
        self.0.requested_exit.get().map(|request| match request {
            RequestedExit::Immediate(code)
            | RequestedExit::FatalExceptionHandler(code)
            | RequestedExit::FatalUncaught(code) => code,
        })
    }

    pub(crate) fn exit_without_event(&self) -> bool {
        matches!(
            self.0.requested_exit.get(),
            Some(
                RequestedExit::Immediate(_)
                    | RequestedExit::FatalExceptionHandler(_)
                    | RequestedExit::FatalUncaught(_)
            )
        )
    }

    pub(crate) fn umask(&self) -> u32 {
        self.0.umask.get()
    }

    pub(crate) fn update_umask(&self, mask: u32) -> u32 {
        let mask = mask & UMASK_BITS;
        #[cfg(unix)]
        unsafe {
            libc::umask(mask as libc::mode_t);
        }
        self.0.umask.replace(mask)
    }
}

#[cfg(not(unix))]
const INITIAL_UMASK: u32 = 0o022;
const UMASK_BITS: u32 = 0o777;
