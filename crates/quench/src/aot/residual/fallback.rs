//! The exact fallback of a residual image this process runs (`kinds::Host::Engine`). An image whose analysis assumed a
//! fact that it checks where the fact is made (`heap::held_integer`) withholds what it writes from its first
//! instruction. It writes the output when it ends. Where a check fails, the process starts again as the engine's run of
//! the same program. Nothing the image did is observable then: it reads no standard input in this process
//! (`stdin_lines`), and its writes were withheld.

use std::os::unix::process::CommandExt;
use std::sync::Mutex;

/// The output withheld so far, in order, by descriptor, and its bytes; `None` while the image withholds nothing.
static WITHHELD: Mutex<Option<Withheld>> = Mutex::new(None);

/// The most bytes an image withholds. Past it, the run starts again as the engine's, which writes as it goes, so a
/// run's output is never held whole.
const MOST_WITHHELD_BYTES: usize = 1 << 22;

/// The site of a restart no check made: the withheld output passed `MOST_WITHHELD_BYTES`.
const WITHHELD_FULL: i64 = -1;

/// The variable the engine's run starts with, which `memory::run` removes before the program can read it: the
/// residual image does not run the program a second time.
pub(super) const RESTARTED: &str = "QUENCH_RESIDUAL_RESTARTED";

#[derive(Default)]
struct Withheld {
    writes: Vec<(i32, Vec<u8>)>,
    bytes: usize,
}

/// Starts withholding the image's output: its entry's first call where it checks an assumed fact.
#[unsafe(no_mangle)]
pub(super) extern "C" fn quench_withhold() {
    *lock() = Some(Withheld::default());
}

/// Withholds `bytes` written to `fd` where the image withholds its output: whether it did.
pub(super) fn withheld(fd: i32, bytes: &[u8]) -> bool {
    let mut guard = lock();
    let Some(withheld) = guard.as_mut() else {
        return false;
    };
    match withheld.writes.last_mut() {
        Some((last, held)) if *last == fd => held.extend_from_slice(bytes),
        _ => withheld.writes.push((fd, bytes.to_vec())),
    }
    withheld.bytes += bytes.len();
    if withheld.bytes > MOST_WITHHELD_BYTES {
        drop(guard);
        quench_restart(WITHHELD_FULL);
    }
    true
}

/// Writes what the image withheld, in order: its run ends here (its entry returned, it exited, or it threw).
pub(super) fn release() {
    let Some(withheld) = lock().take() else {
        return;
    };
    for (fd, bytes) in withheld.writes {
        // SAFETY: `bytes` is a whole buffer.
        unsafe { super::host::write_all(fd, bytes.as_ptr(), bytes.len()) };
    }
}

/// Starts the process again as the engine's run of the same command (a check failed): nothing withheld is written.
#[unsafe(no_mangle)]
pub(super) extern "C" fn quench_restart(site: i64) -> ! {
    if quench_runtime::trace::Channel::AotRestart.on() {
        let (function, pc) = (site >> u32::BITS, site & i64::from(u32::MAX));
        match site {
            WITHHELD_FULL => eprintln!("QUENCH_TRACE aot-restart: the withheld output is full"),
            _ => eprintln!("QUENCH_TRACE aot-restart: function {function} pc {pc}"),
        }
    }
    let failed = std::env::current_exe().map_or_else(
        |error| error,
        |executable| {
            std::process::Command::new(executable)
                .args(std::env::args_os().skip(1))
                .env(RESTARTED, "1")
                .exec()
        },
    );
    eprintln!("quench: the engine's run could not start: {failed}");
    std::process::abort()
}

fn lock() -> std::sync::MutexGuard<'static, Option<Withheld>> {
    WITHHELD
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Whether this process is the engine's run after a failed check (`fallback::quench_restart`), which runs the program
/// itself; the variable that says so is removed before the program can read it.
pub(super) fn restarted() -> bool {
    let restarted = !cfg!(target_arch = "x86_64") || std::env::var_os(RESTARTED).is_some();
    std::env::remove_var(RESTARTED);
    restarted
}

/// Runs the linked entry `main` with `arguments`, unless this process restarted after a failed check.
pub(super) fn run_entry(main: usize, arguments: &[String]) -> Option<i32> {
    (!restarted()).then(|| call(main, arguments))
}

/// Calls the linked entry `main` with `arguments`: its exit status, once the output it withheld is written.
pub(super) fn call(main: usize, arguments: &[String]) -> i32 {
    super::host::set_arguments(arguments);
    // SAFETY: `main` is a linked entry, `() -> i32` on this ISA's calling convention.
    let status = unsafe { std::mem::transmute::<usize, unsafe extern "C" fn() -> i32>(main)() };
    release();
    status
}
