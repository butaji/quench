//! The `quench` CLI.
// The C runtime calls `main` below, not the Rust runtime's start (`std::rt::lang_start`).
#![no_main]
#![feature(exitcode_exit_method)]

/// glibc's per-thread cache keeps freed small chunks out of its bins, where they neither merge
/// with free neighbours nor serve other sizes, so the heap grows past them; it is turned off
/// (V8-v7 max RSS, static x86_64, 2026-10-18: RegExp 7344 -> 6868-7056 KiB, Crypto 3372 ->
/// 3104-3152 KiB with `top_pad` below; two entries per class kept 7024 and 3368). glibc
/// grows and trims its heap with `top_pad` bytes of slack beyond each request; none is kept.
/// glibc reads its tunables once, at the C runtime's first allocation, which precedes any
/// code of ours, so the setting has to be in the environment a run starts with.
#[cfg(all(target_os = "linux", target_env = "gnu", target_feature = "crt-static"))]
const THREAD_CACHE_SETTING: &std::ffi::CStr =
    c"GLIBC_TUNABLES=glibc.malloc.tcache_count=0:glibc.malloc.top_pad=0";

/// Marks the environment of a run re-executed with `THREAD_CACHE_SETTING`.
#[cfg(all(target_os = "linux", target_env = "gnu", target_feature = "crt-static"))]
const THREAD_CACHE_MARKER: &std::ffi::CStr = c"QUENCH_THREAD_CACHE_LIMITED=1";

/// The environment variable whose presence leaves glibc's tunables to the user.
#[cfg(all(target_os = "linux", target_env = "gnu", target_feature = "crt-static"))]
const TUNABLES_PREFIX: &[u8] = b"GLIBC_TUNABLES=";

#[cfg(all(target_os = "linux", target_env = "gnu", target_feature = "crt-static"))]
/// The C string an environment entry holds.
fn entry_text<'a>(entry: *mut libc::c_char) -> &'a std::ffi::CStr {
    // SAFETY: the environment's entries are NUL-terminated strings (`limit_thread_cache`).
    unsafe { std::ffi::CStr::from_ptr(entry) }
}

/// Removes, in place, the entries a run's first run added: the setting and its marker.
#[cfg(all(target_os = "linux", target_env = "gnu", target_feature = "crt-static"))]
fn strip_added_entries(entries: &mut [*mut libc::c_char]) {
    let mut kept = 0;
    for index in 0..entries.len() {
        let entry = entries[index];
        let added = !entry.is_null()
            && (entry_text(entry) == THREAD_CACHE_MARKER
                || entry_text(entry) == THREAD_CACHE_SETTING);
        if !added {
            entries[kept] = entry;
            kept += 1;
        }
    }
}

/// Re-executes this program with `THREAD_CACHE_SETTING` and its marker added to `environment`;
/// returns only when the re-execution fails.
#[cfg(all(target_os = "linux", target_env = "gnu", target_feature = "crt-static"))]
fn relaunch_with_thread_cache(argv: *const *const libc::c_char, environment: &[*mut libc::c_char]) {
    let mut environment: Vec<*const libc::c_char> =
        environment.iter().map(|entry| entry.cast_const()).collect();
    environment.extend([THREAD_CACHE_SETTING.as_ptr(), THREAD_CACHE_MARKER.as_ptr()]);
    environment.push(std::ptr::null());
    // SAFETY: argv and the new environment are null-terminated arrays of C strings; on
    // success the process image is replaced, on failure this run continues as it was.
    unsafe { libc::execve(c"/proc/self/exe".as_ptr(), argv, environment.as_ptr()) };
}

/// Runs from `.preinit_array`, before the Rust runtime and `main`. A run whose environment
/// sets no glibc tunables re-executes itself once with `THREAD_CACHE_SETTING` added; the
/// re-executed run removes the setting and its marker again, so the guest and the processes
/// it starts see the environment the user gave. A failed re-execution continues unchanged.
#[cfg(all(target_os = "linux", target_env = "gnu", target_feature = "crt-static"))]
extern "C" fn limit_thread_cache(
    _argc: libc::c_int,
    argv: *const *const libc::c_char,
    envp: *mut *mut libc::c_char,
) {
    if envp.is_null() {
        return;
    }
    // SAFETY: the C runtime passes the process environment: NUL-terminated strings up to a
    // null pointer, which nothing else uses before `main`.
    let entries = unsafe {
        let mut count = 0;
        while !(*envp.add(count)).is_null() {
            count += 1;
        }
        std::slice::from_raw_parts_mut(envp, count + 1)
    };
    let count = entries.len() - 1;
    if entries[..count]
        .iter()
        .any(|entry| entry_text(*entry) == THREAD_CACHE_MARKER)
    {
        // The re-executed run: remove what the first run added, in place.
        strip_added_entries(entries);
        return;
    }
    if entries[..count]
        .iter()
        .any(|entry| entry_text(*entry).to_bytes().starts_with(TUNABLES_PREFIX))
    {
        return;
    }
    relaunch_with_thread_cache(argv, &entries[..count]);
}

#[cfg(all(target_os = "linux", target_env = "gnu", target_feature = "crt-static"))]
#[used]
#[unsafe(link_section = ".preinit_array")]
static LIMIT_THREAD_CACHE: extern "C" fn(
    libc::c_int,
    *const *const libc::c_char,
    *mut *mut libc::c_char,
) = limit_thread_cache;

quench::install_process_start!();

/// The status of a run whose result file could not be written.
const RESULT_WRITE_FAILURE_STATUS: u8 = 2;

/// The C runtime's entry, in place of the Rust runtime's start, which reads `/proc/self/maps`
/// for the main thread's stack guard (115K instructions and ten system calls of a P0 start's
/// 1.7M, 2026-11-29). The rest of that start the CLI does itself: the standard descriptors
/// (`process_start::begin_main`), `SIGPIPE` (`reset_cli_dispositions`) and, here, the flush of
/// the standard output at exit. The arguments come from `std::env::args` as before.
#[unsafe(no_mangle)]
extern "C" fn main(_: libc::c_int, _: *const *const libc::c_char) -> libc::c_int {
    #[cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
    crypto_capabilities::MAIN.store(true, std::sync::atomic::Ordering::Release);
    let status = run();
    let _ = std::io::Write::flush(&mut std::io::stdout());
    status.exit_process()
}

fn run() -> std::process::ExitCode {
    if let Err(error) = quench::host::process_start::begin_main() {
        eprintln!("{error}");
        return std::process::ExitCode::FAILURE;
    }
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    let status = match dispatch(arguments) {
        Ok(status) => status,
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::FAILURE
        }
    };
    record_test_case_result(status)
}

/// Runs the command the arguments name: a `.lua` script, the AOT compile command, or the CLI.
fn dispatch(arguments: Vec<String>) -> Result<std::process::ExitCode, String> {
    if let Some(result) = route_lua(&arguments) {
        return result;
    }
    quench::host::process_start::map_start(javascript_start(&arguments));
    if arguments
        .first()
        .is_some_and(|argument| argument == "compile" || argument == "--build-aot")
    {
        return quench::aot::cli::run(arguments.into_iter().skip(1).collect());
    }
    quench::shared_run::run_shared_cli(arguments)
}

/// The JavaScript start's span the options ahead of the entry choose: the interpreter's alone
/// under `--no-jit`. A flag past the entry is the program's, and at worst maps other start code.
fn javascript_start(arguments: &[String]) -> quench::host::process_start::StartSpan {
    use quench::host::process_start::StartSpan;
    let interpreter = arguments
        .iter()
        .take_while(|argument| argument.starts_with('-'))
        .any(|argument| {
            matches!(
                quench_runtime::JitMode::from_flag(argument),
                Some(quench_runtime::JitMode::Interp)
            )
        });
    if interpreter {
        StartSpan::JavaScriptInterpreter
    } else {
        StartSpan::JavaScript
    }
}

/// Routes `.lua` invocations (with optional leading JIT mode flags) to `quench-lua`.
fn route_lua(arguments: &[String]) -> Option<Result<std::process::ExitCode, String>> {
    let first = arguments
        .iter()
        .find(|arg| !quench_runtime::JitMode::is_flag(arg))?;
    let extension = std::path::Path::new(first).extension();
    let lua = extension == Some(quench_lua::SOURCE_EXTENSION.as_ref());
    lua.then(|| {
        quench::host::process_start::map_start(quench::host::process_start::StartSpan::Lua);
        quench_lua::run_cli(arguments)
    })
}
/// Records a run's outcome in the private result file a harness names, when it names one.
fn record_test_case_result(status: std::process::ExitCode) -> std::process::ExitCode {
    // A parallel fixture may replace itself with process.execve(process.execPath).
    // Preserve the harness's private result channel across that replacement.
    if let Some(result_path) = std::env::var_os("QUENCH_NODE_TEST_CASE_RESULT") {
        let result = if status == std::process::ExitCode::SUCCESS {
            r#"{"outcome":"pass"}"#
        } else {
            r#"{"outcome":"fail","reason":"replacement process exited unsuccessfully"}"#
        };
        if let Err(error) = std::fs::write(result_path, result) {
            eprintln!("write replaced Node worker result: {error}");
            return std::process::ExitCode::from(RESULT_WRITE_FAILURE_STATUS);
        }
    }
    status
}

/// OpenSSL's x86-64 archive probes the processor's capabilities from `.init`, before `main`, with
/// eight `cpuid` instructions, and a virtual machine traps each one to its hypervisor (10 us apiece
/// on the measuring VM: 0.08 ms of a 2.5 ms start, P0, 2026-11-29) whether the run uses crypto or
/// not. The link sends every call of the probe here (`build.rs`, `defer_crypto_capabilities`): the
/// one from `.init` returns at once, and the one OpenSSL's own initialization makes before any
/// crypto runs (`ossl_init_base`) probes. Until then the capability vector stays zero, which
/// OpenSSL reads as a processor without extensions.
#[cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
mod crypto_capabilities {
    /// Whether `main` has begun: calls before it come from `.init`.
    pub(super) static MAIN: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);

    unsafe extern "C" {
        /// OpenSSL's probe, under the name the link's `--wrap` gives it.
        fn __real_OPENSSL_cpuid_setup();
    }

    #[unsafe(no_mangle)]
    extern "C" fn __wrap_OPENSSL_cpuid_setup() {
        if MAIN.load(std::sync::atomic::Ordering::Acquire) {
            // SAFETY: OpenSSL's own probe, idempotent and without arguments.
            unsafe { __real_OPENSSL_cpuid_setup() }
        }
    }
}

/// The C math library's functions the binary calls (`Math`, SQLite's functions, big-number and
/// compression crates), defined here so the link needs no `libm.so.6`: loading it cost 0.047 ms
/// of every start (an empty C program with and without it, 2026-11-29), and a run that computes
/// none of them, P0's among them, never loads it. The first call of any opens the library and
/// each function finds its body there once, so every value is the C library's as before.
#[cfg(all(
    target_os = "linux",
    target_env = "gnu",
    not(target_feature = "crt-static")
))]
mod math_library {
    use std::ffi::{CStr, c_void};
    use std::sync::atomic::{AtomicPtr, Ordering};

    /// The math library, opened at the first call of one of its functions.
    static LIBRARY: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

    /// The body of `name` in the math library, stored in `slot` for later calls; the `libm`
    /// crate's `fallback` where the library cannot be opened.
    #[cold]
    fn resolve(slot: &AtomicPtr<c_void>, name: &CStr, fallback: *mut c_void) -> *mut c_void {
        let mut library = LIBRARY.load(Ordering::Acquire);
        if library.is_null() {
            // SAFETY: opens a system library by its soname; a second opening returns the same handle.
            library =
                unsafe { libc::dlopen(c"libm.so.6".as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
            LIBRARY.store(library, Ordering::Release);
        }
        // SAFETY: looks a function up in the handle's own scope, which this executable is not in.
        let found = if library.is_null() {
            std::ptr::null_mut()
        } else {
            unsafe { libc::dlsym(library, name.as_ptr()) }
        };
        let body = if found.is_null() { fallback } else { found };
        slot.store(body, Ordering::Release);
        body
    }

    macro_rules! math_symbols {
        ($($name:ident($($argument:ident: $type:ty),+) -> $result:ty;)+) => {$(
            #[unsafe(no_mangle)]
            extern "C" fn $name($($argument: $type),+) -> $result {
                type Body = extern "C" fn($($type),+) -> $result;
                extern "C" fn fallback($($argument: $type),+) -> $result {
                    libm::$name($($argument),+)
                }
                static SLOT: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
                let mut body = SLOT.load(Ordering::Acquire);
                if body.is_null() {
                    let name = CStr::from_bytes_with_nul(concat!(stringify!($name), "\0").as_bytes());
                    body = resolve(&SLOT, name.unwrap_or_default(), fallback as Body as *mut c_void);
                }
                // SAFETY: `body` is the math library's function of this name and signature, or `fallback`.
                let body: Body = unsafe { std::mem::transmute::<*mut c_void, Body>(body) };
                body($($argument),+)
            }
        )+};
    }
    math_symbols! {
        acos(x: f64) -> f64; acosh(x: f64) -> f64; asin(x: f64) -> f64; asinh(x: f64) -> f64;
        atan(x: f64) -> f64; atan2(y: f64, x: f64) -> f64; cos(x: f64) -> f64; cosh(x: f64) -> f64;
        exp(x: f64) -> f64; exp2(x: f64) -> f64; expm1(x: f64) -> f64; log(x: f64) -> f64;
        log10(x: f64) -> f64; log1p(x: f64) -> f64; log2(x: f64) -> f64; log2f(x: f32) -> f32;
        pow(x: f64, y: f64) -> f64; sin(x: f64) -> f64; sinh(x: f64) -> f64; tan(x: f64) -> f64;
        tanh(x: f64) -> f64;
    }
}
