//! A thread whose stack sits at one fixed address in every run of one binary (`run_fixed`).
//! The C library places a thread's control block and static thread-local storage at the top of
//! a stack the caller supplies, so every thread-local the runtime keeps on that thread has the
//! same address in each run: a state saved from one run that names those addresses (`dump`)
//! stays valid in the next.

/// The stack's address: below the dump arena (`dump::DUMP_BASE`), above a no-PIE executable.
pub const STACK_BASE: usize = 0x0e00_0000_0000;
/// The guard below the stack, never mapped readable, so an overflow faults.
const GUARD_BYTES: usize = 64 << 10;

#[cfg(target_os = "linux")]
const MAP_FIXED_NOREPLACE: libc::c_int = 0x100000;

/// The stack stays mapped once its thread ends, for the next call: unmapping 34 MiB of mostly
/// untouched reservation cost 0.1-0.18 ms at the end of every run that exits after its entry (P0,
/// 2026-11-29), where the exit's own teardown of the whole address space takes it for free.
#[cfg(target_os = "linux")]
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
/// `STACK`: no stack mapped and no thread running.
#[cfg(target_os = "linux")]
const FREE: u8 = 0;
/// `STACK`: a thread runs on the stack.
#[cfg(target_os = "linux")]
const BUSY: u8 = 1;
/// `STACK`: the stack of an ended thread is mapped, `KEPT_LENGTH` long.
#[cfg(target_os = "linux")]
const MAPPED: u8 = 2;
/// Which of `FREE`, `BUSY` and `MAPPED` holds.
#[cfg(target_os = "linux")]
static STACK: AtomicU8 = AtomicU8::new(FREE);
/// The length of the mapping a `MAPPED` stack keeps, guard included, or 0.
#[cfg(target_os = "linux")]
static KEPT_LENGTH: AtomicUsize = AtomicUsize::new(0);

/// Runs `body` on a new thread named `name` whose `stack_bytes` stack lies at the fixed
/// address, and waits for it; `body` comes back unrun where that range cannot be had or the
/// thread cannot start, so the caller can run it on a thread of its own. Only one such
/// thread runs at a time; a second concurrent call gets `body` back. `Ok(false)`: `body`
/// panicked (its hook reported it).
pub fn run_fixed(
    name: &std::ffi::CStr,
    stack_bytes: usize,
    body: Box<dyn FnOnce() + Send>,
) -> Result<bool, Box<dyn FnOnce() + Send>> {
    #[cfg(target_os = "linux")]
    {
        let length = GUARD_BYTES + stack_bytes.next_multiple_of(super::PAGE_BYTES);
        // One thread at a time: a second concurrent call gets `body` back.
        let kept = match STACK.swap(BUSY, Ordering::Acquire) {
            BUSY => return Err(body),
            MAPPED => KEPT_LENGTH.load(Ordering::Relaxed),
            _ => 0,
        };
        if kept != length && !map_stack(kept, length) {
            return Err(body);
        }
        let stack = (STACK_BASE + GUARD_BYTES) as *mut libc::c_void;
        spawn_on_stack(name, stack, length, body)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (name, stack_bytes);
        Err(body)
    }
}

/// Maps the stack of `length` bytes, guard included, at the fixed address in place of the
/// `kept` mapping an earlier call left (0 for none), and makes it writable above its guard.
/// False, with the stack released, where that range cannot be had.
#[cfg(target_os = "linux")]
fn map_stack(kept: usize, length: usize) -> bool {
    if kept != 0 {
        // SAFETY: the stack an earlier call kept, of another length; its thread has ended.
        unsafe { libc::munmap(STACK_BASE as *mut libc::c_void, kept) };
    }
    // SAFETY: `MAP_FIXED_NOREPLACE` maps only where nothing is mapped.
    let mapped = unsafe {
        libc::mmap(
            STACK_BASE as *mut libc::c_void,
            length,
            libc::PROT_NONE,
            libc::MAP_PRIVATE
                | libc::MAP_ANONYMOUS
                | libc::MAP_NORESERVE
                | libc::MAP_STACK
                | MAP_FIXED_NOREPLACE,
            -1,
            0,
        )
    };
    if mapped as usize != STACK_BASE {
        if mapped != libc::MAP_FAILED {
            // SAFETY: the mapping just made, which nothing names yet.
            unsafe { libc::munmap(mapped, length) };
        }
        KEPT_LENGTH.store(0, Ordering::Relaxed);
        STACK.store(FREE, Ordering::Release);
        return false;
    }
    if !make_stack_writable(length) {
        return false;
    }
    KEPT_LENGTH.store(length, Ordering::Relaxed);
    true
}

/// Makes the stack of `length` bytes read-write above its guard; on failure unmaps it and
/// marks the fixed stack free.
#[cfg(target_os = "linux")]
fn make_stack_writable(length: usize) -> bool {
    let stack = (STACK_BASE + GUARD_BYTES) as *mut libc::c_void;
    // SAFETY: the range is this mapping's, above its guard.
    if unsafe {
        libc::mprotect(
            stack,
            length - GUARD_BYTES,
            libc::PROT_READ | libc::PROT_WRITE,
        )
    } != 0
    {
        KEPT_LENGTH.store(0, Ordering::Relaxed);
        unmap_stack(length);
        return false;
    }
    true
}

/// Unmaps the stack of `length` bytes and marks the fixed stack free.
#[cfg(target_os = "linux")]
fn unmap_stack(length: usize) {
    // SAFETY: the stack mapping made above; its thread never started.
    unsafe { libc::munmap(STACK_BASE as *mut libc::c_void, length) };
    STACK.store(FREE, Ordering::Release);
}

/// Creates a thread named `name` running `body` on `stack`, whose `length - GUARD_BYTES` bytes
/// are the usable stack, and joins it. `Ok(false)`: `body` panicked. `Err(body)`: the thread
/// cannot start, and the stack is released.
/// The entry point of a fixed thread: runs the leaked `body` and returns whether it finished.
#[cfg(target_os = "linux")]
extern "C" fn thread_start(argument: *mut libc::c_void) -> *mut libc::c_void {
    // SAFETY: `spawn_on_stack` passes a leaked `Box<Box<dyn FnOnce() + Send>>` and keeps
    // nothing of it.
    let body = unsafe { Box::from_raw(argument.cast::<Box<dyn FnOnce() + Send>>()) };
    local_start::release();
    // A panic must not unwind into the C library's frames.
    let finished = std::panic::catch_unwind(std::panic::AssertUnwindSafe(*body)).is_ok();
    finished as usize as *mut libc::c_void
}

#[cfg(target_os = "linux")]
fn spawn_on_stack(
    name: &std::ffi::CStr,
    stack: *mut libc::c_void,
    length: usize,
    body: Box<dyn FnOnce() + Send>,
) -> Result<bool, Box<dyn FnOnce() + Send>> {
    let argument = Box::into_raw(Box::new(body)).cast::<libc::c_void>();
    // SAFETY: the attribute lives across the create; the stack outlives the thread, which
    // is joined before the stack is unmapped.
    unsafe {
        let mut attributes: libc::pthread_attr_t = std::mem::zeroed();
        libc::pthread_attr_init(&mut attributes);
        libc::pthread_attr_setstack(&mut attributes, stack, length - GUARD_BYTES);
        let mut thread: libc::pthread_t = 0;
        let local = local_start::hold();
        let created = libc::pthread_create(&mut thread, &attributes, thread_start, argument);
        local_start::restore(local);
        libc::pthread_attr_destroy(&mut attributes);
        if created != 0 {
            let body = Box::from_raw(argument.cast::<Box<dyn FnOnce() + Send>>());
            KEPT_LENGTH.store(0, Ordering::Relaxed);
            unmap_stack(length);
            return Err(*body);
        }
        libc::pthread_setname_np(thread, name.as_ptr());
        let mut finished: *mut libc::c_void = std::ptr::null_mut();
        libc::pthread_join(thread, &mut finished);
        STACK.store(MAPPED, Ordering::Release);
        Ok(!finished.is_null())
    }
}

/// The fixed thread starts on its creator's CPU: the creator only waits for it, so a thread placed on another,
/// idle CPU costs a cross-CPU wake (an inter-processor interrupt out of the idle state) at its start, where
/// starting beside its waiting creator costs none. The creator holds itself to its current CPU across the
/// create (`hold`), so the new thread inherits that one CPU and is queued there, then takes the creator's
/// own CPU set back (`restore`); the new thread takes the same set back first thing (`release`), so neither
/// it nor any thread it starts stays held to one CPU.
#[cfg(target_os = "linux")]
mod local_start {
    use std::sync::Mutex;

    /// The creator's CPU set while a fixed thread starts.
    static ALLOWED: Mutex<Option<libc::cpu_set_t>> = Mutex::new(None);

    /// Holds the calling thread to the CPU it runs on; its previous set, where one was taken.
    pub(super) fn hold() -> Option<libc::cpu_set_t> {
        // SAFETY: plain calls on the calling thread with buffers of the sizes passed.
        unsafe {
            let mut allowed: libc::cpu_set_t = std::mem::zeroed();
            let size = std::mem::size_of::<libc::cpu_set_t>();
            let cpu = libc::sched_getcpu();
            if cpu < 0 || libc::sched_getaffinity(0, size, &mut allowed) != 0 {
                return None;
            }
            let mut one: libc::cpu_set_t = std::mem::zeroed();
            libc::CPU_SET(cpu as usize, &mut one);
            if libc::sched_setaffinity(0, size, &one) != 0 {
                return None;
            }
            *ALLOWED.lock().unwrap_or_else(|poison| poison.into_inner()) = Some(allowed);
            Some(allowed)
        }
    }

    /// Gives the creator its CPU set back.
    pub(super) fn restore(allowed: Option<libc::cpu_set_t>) {
        if let Some(allowed) = allowed {
            // SAFETY: a set `hold` read for this thread.
            unsafe { libc::sched_setaffinity(0, std::mem::size_of::<libc::cpu_set_t>(), &allowed) };
        }
    }

    /// Gives the started thread its creator's CPU set.
    pub(super) fn release() {
        let allowed = ALLOWED
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .take();
        restore(allowed);
    }
}
