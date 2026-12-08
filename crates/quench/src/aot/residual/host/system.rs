//! The calls the edge rows make of the system (`replay_support/bare.rs` in an image).

use std::sync::atomic::{AtomicUsize, Ordering};

/// The shortest digits of a Number: the VM's own (Ryu), which match the strict image's exact ones.
pub(super) use quench_runtime::number_to_string::shortest_digits;

/// The arena's reservation: address space only, which the kernel backs as it is touched.
/// Where the system refuses that much (strict overcommit, or under valgrind), half of it is
/// asked for, down to `LEAST_RESERVED_BYTES`.
const RESERVED_BYTES: usize = 1 << 36;
const LEAST_RESERVED_BYTES: usize = 1 << 24;
/// Each refused reservation asks for `1 / REFUSED_DIVISOR` of the last: half.
const REFUSED_DIVISOR: usize = 2;
static BASE: AtomicUsize = AtomicUsize::new(0);
static RESERVED: AtomicUsize = AtomicUsize::new(0);

/// Reads up to `length` bytes from `fd` into `bytes` with one `read(2)`: the count, 0 at end of input.
///
/// # Safety
/// `bytes` must address `length` writable bytes.
pub(super) unsafe fn read(fd: i32, bytes: *mut u8, length: usize) -> isize {
    // SAFETY: the caller's contract.
    unsafe { libc::read(fd, bytes.cast(), length) }
}

/// The image's argument count: its own path, then the guest's arguments.
pub(super) fn argument_count() -> usize {
    1 + super::ARGUMENTS.get().map_or(0, Vec::len)
}

/// Argument `index`; 0 is the image's own path, which the edge rows read elsewhere.
pub(super) fn argument(index: usize) -> Option<&'static [u8]> {
    super::ARGUMENTS
        .get()?
        .get(index.checked_sub(1)?)
        .map(Vec::as_slice)
}

/// Writes this executable's path into `buffer`: its length.
pub(super) fn executable_path(buffer: &mut [u8]) -> usize {
    let path = std::env::current_exe()
        .map(|path| path.into_os_string().into_encoded_bytes())
        .unwrap_or_default();
    let length = path.len().min(buffer.len());
    buffer[..length].copy_from_slice(&path[..length]);
    length
}

/// The time now, in whole milliseconds since the epoch, as `Date.now()` reads it.
pub(super) fn time_value() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |since| since.as_millis() as f64)
}

/// The monotonic clock, in nanoseconds: what the collector times its work and the run's between collections by.
pub(super) fn monotonic_nanos() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_nanos() as u64
}

/// The arena grows within one reservation, so memory past a mark stays next to it.
pub(super) const CONTIGUOUS: bool = true;

pub(super) fn exit(status: i32) -> ! {
    super::super::fallback::release();
    std::process::exit(status)
}

/// Moves the arena's end to `end` inside its reservation, `0` asking where it starts: the
/// end then, which falls short of `end` past the reservation.
pub(super) fn grow(end: usize) -> usize {
    let base = match BASE.load(Ordering::Relaxed) {
        0 => reserve_arena(),
        base => base,
    };
    match (base, end) {
        (0, _) => 0,
        (_, 0) => base,
        _ => end.min(base + RESERVED.load(Ordering::Relaxed)),
    }
}

/// Reserves the arena's region: its base, `0` where the system gives none.
fn reserve_arena() -> usize {
    let mut size = RESERVED_BYTES;
    while size >= LEAST_RESERVED_BYTES {
        let base = reserve(size) as usize;
        if base != 0 {
            RESERVED.store(size, Ordering::Relaxed);
            BASE.store(base, Ordering::Relaxed);
            return base;
        }
        size /= REFUSED_DIVISOR;
    }
    0
}

/// Reserves `bytes` of private memory the kernel backs as it is touched: its address, null where
/// the system refuses.
pub(super) fn reserve(bytes: usize) -> *mut u8 {
    // SAFETY: a fresh private anonymous mapping, which nothing else addresses.
    let base = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            bytes,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE,
            -1,
            0,
        )
    };
    match base == libc::MAP_FAILED {
        true => std::ptr::null_mut(),
        false => base.cast(),
    }
}
