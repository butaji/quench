//! The support object's edge rows in this process (`memory`): the same source a residual image
//! links (`replay_support/edges.rs`, `arena.rs`, `number_text.rs`), over this process's system
//! calls, its arguments the guest's, and its arena one reserved region.
#[path = "../replay_support/arena.rs"]
mod arena;
#[path = "../replay_support/edges.rs"]
mod edges;
#[path = "../replay_support/number_text.rs"]
mod number_text;

use std::sync::OnceLock;

/// The guest's arguments after its entry (`process.argv.slice(2)`).
static ARGUMENTS: OnceLock<Vec<Vec<u8>>> = OnceLock::new();

/// Sets the arguments the edge rows read; once, before the program runs.
pub(super) fn set_arguments(arguments: &[String]) {
    let _ = ARGUMENTS.set(arguments.iter().map(|argument| argument.as_bytes().to_vec()).collect());
}

/// The address of the edge row `name` (`lower::EDGES`).
pub(super) fn edge(name: &str) -> Option<usize> {
    let rows: [(&str, usize); 12] = [
        ("quench_ignore_sigpipe", quench_ignore_sigpipe as *const () as usize),
        ("quench_argument_count", edges::quench_argument_count as *const () as usize),
        ("quench_argument", edges::quench_argument as *const () as usize),
        ("quench_string_number", edges::quench_string_number as *const () as usize),
        ("quench_to_int32", edges::quench_to_int32 as *const () as usize),
        ("quench_line_text", edges::quench_line_text as *const () as usize),
        ("quench_line_integer", edges::quench_line_integer as *const () as usize),
        ("quench_line_space", edges::quench_line_space as *const () as usize),
        ("quench_line_end", edges::quench_line_end as *const () as usize),
        ("quench_arena_allocate", arena::quench_arena_allocate as *const () as usize),
        ("quench_arena_mark", arena::quench_arena_mark as *const () as usize),
        ("quench_arena_release", arena::quench_arena_release as *const () as usize),
    ];
    rows.iter().find(|(row, _)| *row == name).map(|(_, address)| *address)
}

/// Ignores `SIGPIPE`, as Node does.
extern "C" fn quench_ignore_sigpipe() {
    // SAFETY: setting a signal's disposition to ignore.
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_IGN) };
}

/// Writes all of `bytes` to `fd`, as the support object's `quench_put` does.
///
/// # Safety
/// `bytes` must address `length` readable bytes.
unsafe fn quench_put(fd: i32, bytes: *const u8, length: usize) {
    let mut at = 0;
    while at < length {
        // SAFETY: `at < length`, inside the caller's bytes.
        let written = unsafe { libc::write(fd, bytes.add(at).cast(), length - at) };
        if written <= 0 {
            return;
        }
        at += written as usize;
    }
}

/// The calls the edge rows make of the system (`replay_support/bare.rs` in an image).
mod system {
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// The arena's reservation: address space only, which the kernel backs as it is touched.
    /// Where the system refuses that much (strict overcommit, or under valgrind), half of it is
    /// asked for, down to `LEAST_RESERVED_BYTES`.
    const RESERVED_BYTES: usize = 1 << 36;
    const LEAST_RESERVED_BYTES: usize = 1 << 24;
    static BASE: AtomicUsize = AtomicUsize::new(0);
    static RESERVED: AtomicUsize = AtomicUsize::new(0);

    /// The image's argument count: its own path, then the guest's arguments.
    pub(super) fn argument_count() -> usize {
        1 + super::ARGUMENTS.get().map_or(0, Vec::len)
    }

    /// Argument `index`; 0 is the image's own path, which the edge rows read elsewhere.
    pub(super) fn argument(index: usize) -> Option<&'static [u8]> {
        super::ARGUMENTS.get()?.get(index.checked_sub(1)?).map(Vec::as_slice)
    }

    /// Writes this executable's path into `buffer`: its length.
    pub(super) fn executable_path(buffer: &mut [u8]) -> usize {
        let path = std::env::current_exe().map(|path| path.into_os_string().into_encoded_bytes()).unwrap_or_default();
        let length = path.len().min(buffer.len());
        buffer[..length].copy_from_slice(&path[..length]);
        length
    }

    /// The arena grows within one reservation, so memory past a mark stays next to it.
    pub(super) const CONTIGUOUS: bool = true;

    pub(super) fn exit(status: i32) -> ! {
        std::process::exit(status)
    }

    /// Moves the arena's end to `end` inside its reservation, `0` asking where it starts: the
    /// end then, which falls short of `end` past the reservation.
    pub(super) fn grow(end: usize) -> usize {
        let base = match BASE.load(Ordering::Relaxed) {
            0 => reserve(),
            base => base,
        };
        match (base, end) {
            (0, _) => 0,
            (_, 0) => base,
            _ => end.min(base + RESERVED.load(Ordering::Relaxed)),
        }
    }

    /// Reserves the arena's region: its base, `0` where the system gives none.
    fn reserve() -> usize {
        let mut size = RESERVED_BYTES;
        while size >= LEAST_RESERVED_BYTES {
            // SAFETY: a fresh private anonymous mapping, which nothing else addresses.
            let base = unsafe {
                libc::mmap(std::ptr::null_mut(), size, libc::PROT_READ | libc::PROT_WRITE,
                    libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE, -1, 0)
            };
            if base != libc::MAP_FAILED {
                RESERVED.store(size, Ordering::Relaxed);
                BASE.store(base as usize, Ordering::Relaxed);
                return base as usize;
            }
            size /= 2;
        }
        0
    }
}
