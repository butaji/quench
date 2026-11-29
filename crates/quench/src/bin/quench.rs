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
    use std::ffi::CStr;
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
    let text = |entry: *mut libc::c_char| unsafe { CStr::from_ptr(entry) };
    let count = entries.len() - 1;
    if entries[..count]
        .iter()
        .any(|entry| text(*entry) == THREAD_CACHE_MARKER)
    {
        // The re-executed run: remove what the first run added, in place.
        let mut kept = 0;
        for index in 0..entries.len() {
            let entry = entries[index];
            let added = !entry.is_null()
                && (text(entry) == THREAD_CACHE_MARKER || text(entry) == THREAD_CACHE_SETTING);
            if !added {
                entries[kept] = entry;
                kept += 1;
            }
        }
        return;
    }
    if entries[..count]
        .iter()
        .any(|entry| text(*entry).to_bytes().starts_with(TUNABLES_PREFIX))
    {
        return;
    }
    let mut environment: Vec<*const libc::c_char> = entries[..count]
        .iter()
        .map(|entry| entry.cast_const())
        .collect();
    environment.extend([THREAD_CACHE_SETTING.as_ptr(), THREAD_CACHE_MARKER.as_ptr()]);
    environment.push(std::ptr::null());
    // SAFETY: argv and the new environment are null-terminated arrays of C strings; on
    // success the process image is replaced, on failure this run continues as it was.
    unsafe { libc::execve(c"/proc/self/exe".as_ptr(), argv, environment.as_ptr()) };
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
    // A run that dumps the startup image allocates from the dump arena from its first allocation.
    quench::host::startup_image::begin();
    if let Err(error) = quench::host::process_start::begin_main() {
        eprintln!("{error}");
        return std::process::ExitCode::FAILURE;
    }
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    // `compile` is the AOT compile command; `--build-aot` is an alias of it.
    let result = if let Some(result) = quench::qimg::route(&arguments) {
        result
    } else if arguments.first().is_some_and(|argument| argument == "compile" || argument == "--build-aot") {
        // `-o <x>.qimg` records the images into a file the VM loads (`qimg`); any other output is an
        // executable the object linker builds (`aot::cli`). Both lower through the one image driver (`aot_image::lower`).
        let qimg = arguments.windows(2).any(|pair| pair[0] == "-o" && pair[1].ends_with(quench::qimg::EXTENSION));
        if qimg { quench::qimg::compile(arguments.into_iter().skip(1).collect()) } else { quench::aot::cli::run(arguments.into_iter().skip(1).collect()) }
    } else {
        quench::shared_run::run_shared_cli(arguments)
    };
    let status = match result {
        Ok(status) => status,
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::FAILURE
        }
    };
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
            return std::process::ExitCode::from(2);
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
    pub(super) static MAIN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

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
