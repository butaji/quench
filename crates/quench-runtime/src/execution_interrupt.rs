//! Owned execution cancellation. Neither the handle nor native wakeups carry a Vm.
use std::sync::{
    Arc, Mutex, Weak,
    atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering},
};

/// The lane floor (`ExecutionInterrupt::floor_in_lane`) that sends a run's next safepoint jump
/// through its slow path: no stack address lies at or above it.
pub const LANE_FLOOR_RAISED: usize = usize::MAX;
type NativeWaker = dyn Fn() + Send + Sync;

/// The process-wide attention byte compiled code polls first: nonzero while any state's attention
/// flag is raised. It may read nonzero when no run needs attention (the poll then reads the run's
/// own flag), but never zero while a run's flag is raised.
// Exported by name: an AOT executable's base bodies poll it (`aot_image::Symbol::Attention`).
#[unsafe(export_name = "quench_kernelution_attention")]
static ATTENTION: AtomicU8 = AtomicU8::new(0);
/// How many states have their attention flag raised; `ATTENTION` is zero only when it is zero.
static ATTENTION_STATES: AtomicUsize = AtomicUsize::new(0);

/// The address of the process-wide attention byte, which a b-jit poll reads before its run's flag.
/// The symbol an object names the attention byte by (`attention_address`).
pub const ATTENTION_SYMBOL: &str = "quench_kernelution_attention";

pub fn attention_address() -> u64 {
    std::ptr::addr_of!(ATTENTION) as usize as u64
}

/// Raises `flag`, counting it among the raised states and setting the process-wide byte.
fn raise(flag: &AtomicBool) {
    if !flag.swap(true, Ordering::SeqCst) {
        ATTENTION_STATES.fetch_add(1, Ordering::SeqCst);
    }
    ATTENTION.store(1, Ordering::SeqCst);
}

/// Lowers `flag`; the process-wide byte falls when no state is raised. A state raised after the
/// count fell to zero stores the byte again after its own count, so the byte is never lost.
fn lower(flag: &AtomicBool) {
    if flag.swap(false, Ordering::SeqCst) && ATTENTION_STATES.fetch_sub(1, Ordering::SeqCst) == 1 {
        ATTENTION.store(0, Ordering::SeqCst);
        if ATTENTION_STATES.load(Ordering::SeqCst) != 0 {
            ATTENTION.store(1, Ordering::SeqCst);
        }
    }
}

impl Drop for State {
    fn drop(&mut self) {
        lower(&self.attention);
    }
}
#[derive(Default)]
struct State {
    requested: AtomicBool,
    /// Raised when a loop's tier-up body publishes (`request_tier_up`): the running regions
    /// leave at their next backward jump, and the loop's header dispatch clears it.
    tier_up: AtomicBool,
    /// The byte compiled code polls: set while `requested` or `tier_up` is, so one read
    /// serves both (`settle_attention`).
    attention: AtomicBool,
    wakers: Mutex<Vec<Weak<NativeWaker>>>,
    /// The page compiled code reads at its interrupt checks, once code asks for it.
    poll: std::sync::OnceLock<Option<PollPage>>,
    /// The stack floor of the owner's running lane (`dispatch_fast`): a taken safepoint jump
    /// with the stack pointer below it leaves through the slow path. A request raises it, so
    /// the lane's safepoints test only the floor.
    lane_floor: AtomicUsize,
}

/// A readable page that a termination request makes unreadable: compiled code reads it at
/// each interrupt check, and the read faults once termination is requested (the fault resumes
/// as the termination). Linux x86-64 keeps it below 2 GiB for compact addressing.
struct PollPage {
    address: usize,
    bytes: usize,
}

impl PollPage {
    /// Where the page is asked to start; the kernel may place it elsewhere.
    #[cfg(all(target_arch = "x86_64", target_os = "linux"))]
    const HINT: usize = 1 << 29;

    /// Where the host is asked to place the page, and the mapping flags for it. Code addresses
    /// the page by a 32-bit displacement: every VM's must lie low, also once the hint is taken
    /// (`MAP_32BIT`).
    #[cfg(all(target_arch = "x86_64", target_os = "linux"))]
    fn placement() -> (*mut libc::c_void, libc::c_int) {
        (Self::HINT as *mut libc::c_void, libc::MAP_32BIT)
    }

    /// Elsewhere the kernel places the page, with no flag.
    #[cfg(any(
        all(target_arch = "aarch64", target_os = "linux"),
        all(target_arch = "aarch64", target_os = "macos")
    ))]
    fn placement() -> (*mut libc::c_void, libc::c_int) {
        (std::ptr::null_mut(), 0)
    }

    #[cfg(any(
        all(target_arch = "x86_64", target_os = "linux"),
        all(target_arch = "aarch64", target_os = "linux"),
        all(target_arch = "aarch64", target_os = "macos")
    ))]
    fn new() -> Option<Self> {
        // The protection granule is a host property (16 KiB on Apple Silicon).
        let bytes = usize::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).ok()?;
        if bytes == 0 {
            return None;
        }
        let (hint, low) = Self::placement();
        // SAFETY: an anonymous private read-only page; the result is checked.
        let pointer = unsafe {
            libc::mmap(
                hint,
                bytes,
                libc::PROT_READ,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | low,
                -1,
                0,
            )
        };
        if pointer == libc::MAP_FAILED {
            return None;
        }
        let page = Self {
            address: pointer as usize,
            bytes,
        };
        #[cfg(all(target_arch = "x86_64", target_os = "linux"))]
        if page.address + page.bytes > i32::MAX as usize {
            return None;
        }
        Some(page)
    }

    #[cfg(not(any(
        all(target_arch = "x86_64", target_os = "linux"),
        all(target_arch = "aarch64", target_os = "linux"),
        all(target_arch = "aarch64", target_os = "macos")
    )))]
    fn new() -> Option<Self> {
        None
    }

    /// Makes every later read fault; idempotent.
    fn close(&self) {
        #[cfg(any(
            all(target_arch = "x86_64", target_os = "linux"),
            all(target_arch = "aarch64", target_os = "linux"),
            all(target_arch = "aarch64", target_os = "macos")
        ))]
        // SAFETY: the page this value maps.
        unsafe {
            let changed = libc::mprotect(
                self.address as *mut libc::c_void,
                self.bytes,
                libc::PROT_NONE,
            );
            // Fault-only code must never continue on a readable page after a
            // failed revocation. The mapping is owned and covers one full granule;
            // a host failure here cannot be recovered by the executing thread.
            if changed != 0 {
                std::process::abort();
            }
        }
    }
}

impl Drop for PollPage {
    fn drop(&mut self) {
        #[cfg(any(
            all(target_arch = "x86_64", target_os = "linux"),
            all(target_arch = "aarch64", target_os = "linux"),
            all(target_arch = "aarch64", target_os = "macos")
        ))]
        // SAFETY: the page this value maps; no compiled code of its VM runs any more.
        unsafe {
            libc::munmap(self.address as *mut libc::c_void, self.bytes);
        }
    }
}
#[derive(Clone, Default)]
pub struct ExecutionInterrupt {
    state: Arc<State>,
}
impl ExecutionInterrupt {
    /// With one owner, a non-reentrant region cannot gain an external requester.
    /// The caller must end this proof before any host/guest callback can export a handle.
    pub fn exclusive_and_clear(&self) -> bool {
        Arc::strong_count(&self.state) == 1 && !self.is_termination_requested()
    }
    /// Irreversibly terminate this execution owner. No guest error is thrown.
    pub fn request_termination(&self) {
        if self.state.requested.swap(true, Ordering::AcqRel) {
            return;
        }
        // Either this request sees the poll page or the page's creation sees the request.
        std::sync::atomic::fence(Ordering::SeqCst);
        raise(&self.state.attention);
        // Either the running lane sees the raised floor or its entry sees the request
        // (`dispatch_fast`'s `run_fast_lane`).
        self.state
            .lane_floor
            .store(LANE_FLOOR_RAISED, Ordering::SeqCst);
        if let Some(Some(page)) = self.state.poll.get() {
            page.close();
        }
        let wakers = {
            let mut registered = self.state.wakers.lock().unwrap();
            let live = registered
                .iter()
                .filter_map(Weak::upgrade)
                .collect::<Vec<_>>();
            registered.clear();
            live
        };
        // Native waiters own their wait mutex; never call them with our lock held.
        for wake in wakers {
            wake();
        }
    }
    /// Asks the running regions to leave at their next backward jump, so the loop headers
    /// dispatch to the body that has published.
    pub fn request_tier_up(&self) {
        self.state.tier_up.store(true, Ordering::SeqCst);
        raise(&self.state.attention);
    }

    /// Whether a tier-up request is raised and not yet cleared by a header dispatch.
    pub fn tier_up_requested(&self) -> bool {
        self.state.tier_up.load(Ordering::Acquire)
    }

    /// Clears a raised tier-up request at a loop header's dispatch. The common case, no request
    /// raised, is one plain load, not a locked read-modify-write per backward jump.
    pub fn clear_tier_up(&self) {
        if self.state.tier_up.load(Ordering::Acquire)
            && self.state.tier_up.swap(false, Ordering::SeqCst)
        {
            self.settle_attention();
        }
    }

    /// Lowers the polled byte unless a request still holds it: a request that lands between the
    /// store and the re-read sees the lowered byte and raises it again.
    fn settle_attention(&self) {
        lower(&self.state.attention);
        if self.state.requested.load(Ordering::SeqCst) || self.state.tier_up.load(Ordering::SeqCst)
        {
            raise(&self.state.attention);
        }
    }

    #[inline]
    pub fn is_termination_requested(&self) -> bool {
        self.state.requested.load(Ordering::Acquire)
    }
    /// The owner's lane floor, which lives as long as this handle's state.
    pub fn floor_in_lane(&self) -> &AtomicUsize {
        &self.state.lane_floor
    }
    /// Register a native, idempotent cancellation wakeup for a blocked operation.
    /// The caller holds the strong callback only while its native wait is active.
    /// The wakeup must set cancellation under its wait mutex before notifying.
    pub(crate) fn register_termination_waker(&self, wake: &Arc<NativeWaker>) {
        {
            let mut registered = self.state.wakers.lock().unwrap();
            registered.retain(|old| old.strong_count() != 0);
            registered.push(Arc::downgrade(wake));
        }
        // A request racing registration cannot be lost. Wakeups are idempotent.
        if self.is_termination_requested() {
            wake();
        }
    }
    /// The byte compiled code polls at its backward jumps: nonzero for a termination or a
    /// tier-up request, which the slow path tells apart.
    pub fn attention_flag(&self) -> &AtomicBool {
        &self.state.attention
    }

    /// The termination byte, for readers that decline only on termination.
    #[inline]
    pub fn atomic_flag(&self) -> &AtomicBool {
        &self.state.requested
    }

    /// The address of the poll page compiled code reads at its interrupt checks, and how many
    /// bytes it spans; `None` where the host cannot provide one. The page is unreadable once
    /// termination is requested.
    pub fn poll_page(&self) -> Option<(usize, usize)> {
        // Once the page exists, a request closes it itself (`request_termination`); only its
        // creation races a request, which the fence below orders.
        if let Some(page) = self.state.poll.get() {
            return page.as_ref().map(|page| (page.address, page.bytes));
        }
        let page = self.state.poll.get_or_init(PollPage::new).as_ref()?;
        std::sync::atomic::fence(Ordering::SeqCst);
        if self.state.requested.load(Ordering::Relaxed) {
            page.close();
        }
        Some((page.address, page.bytes))
    }
}

#[cfg(test)]
#[path = "execution_interrupt_tests.rs"]
mod tests;
