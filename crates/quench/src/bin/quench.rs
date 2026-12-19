//! The `quench` CLI.
// The C runtime calls `main` below, not the Rust runtime's start (`std::rt::lang_start`).
#![no_main]
#![feature(exitcode_exit_method)]

#[path = "../../../cli_entry.rs"]
mod cli_entry;

quench::install_process_start!();

/// The status of a run whose result file could not be written.
const RESULT_WRITE_FAILURE_STATUS: u8 = 2;

/// The C runtime's entry, in place of the Rust runtime's start, which reads `/proc/self/maps`
/// for the main thread's stack guard (115K instructions and ten system calls of a P0 start's
/// 1.7M, 2026-11-29). The rest of that start the CLI does itself: the standard descriptors
/// (`process_start::begin_main`), `SIGPIPE` (`reset_cli_dispositions`) and, here, the flush of
/// the standard output at exit. The arguments come from `std::env::args` as before.
#[cfg(quench_static_process)]
mod c_library_table {
    include!(concat!(env!("OUT_DIR"), "/c_library_table.rs"));

    /// The table, read only when an addon binds (`register_c_library`).
    #[cold]
    #[inline(never)]
    pub(super) fn table() -> &'static [quench_node::modules::napi::CSymbol] {
        C_LIBRARY
    }
}

#[unsafe(no_mangle)]
extern "C" fn main(_: libc::c_int, _: *const *const libc::c_char) -> libc::c_int {
    #[cfg(quench_static_process)]
    quench_node::modules::napi::register_c_library(c_library_table::table);
    #[cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
    crypto_capabilities::MAIN.store(true, std::sync::atomic::Ordering::Release);
    cli_entry::exit(run())
}

fn run() -> std::process::ExitCode {
    if let Err(error) = quench::host::process_start::begin_main() {
        eprintln!("{error}");
        return std::process::ExitCode::FAILURE;
    }
    #[cfg(all(
        target_os = "linux",
        target_arch = "x86_64",
        target_env = "gnu",
        quench_static_process
    ))]
    libc_cold_guard::arm_demand_paging();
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

#[cfg(feature = "wasm")]
mod wasm_command;

#[cfg(all(feature = "jit", target_os = "linux", target_arch = "x86_64"))]
#[cold]
#[inline(never)]
fn try_run_lua_native(arguments: &[String]) -> Option<Result<std::process::ExitCode, String>> {
    if std::env::var_os("QUENCH_NODE_TEST_CASE_RESULT").is_some() {
        return None;
    }
    let path = arguments.first()?;
    if path.starts_with('-') || !path.ends_with(".lua") {
        return None;
    }
    quench_lua_native::try_exec_file(path, &arguments[1..])
}

/// Select an entry language before the Node command parses its own options.
fn dispatch(arguments: Vec<String>) -> Result<std::process::ExitCode, String> {
    #[cfg(feature = "wasm")]
    if let Some(result) = wasm_command::dispatch(&arguments) {
        return result;
    }
    #[cfg(all(feature = "jit", target_os = "linux", target_arch = "x86_64"))]
    if let Some(result) = try_run_lua_native(&arguments) {
        return result;
    }
    if let Some(result) = quench_lua::run_if_script_with(&arguments, |policy| {
        quench::shared_run::select_memory_policy_for(policy);
    }) {
        return result;
    }
    #[cfg(feature = "native-execution")]
    if arguments
        .first()
        .is_some_and(|argument| argument == "compile" || argument == "--build-aot")
    {
        return quench::aot::cli::run(arguments.into_iter().skip(1).collect());
    }
    quench::shared_run::run_shared_cli(arguments)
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
    not(quench_static_process)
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

// Link-only dependencies belong to this binary's dep-info (`build.rs`).
include!(concat!(env!("OUT_DIR"), "/cli_link_inputs.rs"));

/// Exempts `.quench.libc_cold` from `PROT_NONE` before glibc enters `pthread_create`,
/// `posix_spawn`, or `fork` (which execute child paths with `SIGSEGV` masked).
#[cfg(all(
    target_os = "linux",
    target_arch = "x86_64",
    target_env = "gnu",
    quench_static_process
))]
mod libc_cold_guard {
    use std::sync::atomic::{AtomicBool, Ordering};

    std::arch::global_asm!(
        ".weak __quench_libc_cold_start",
        ".weak __quench_libc_cold_end",
        ".weak __quench_stencils_ro_start",
        ".weak __quench_stencils_ro_end",
    );

    unsafe extern "C" {
        static __quench_libc_cold_start: u8;
        static __quench_libc_cold_end: u8;
        static __quench_stencils_ro_start: u8;
        static __quench_stencils_ro_end: u8;
        fn __real_pthread_create(
            thread: *mut libc::pthread_t,
            attr: *const libc::pthread_attr_t,
            start_routine: extern "C" fn(*mut libc::c_void) -> *mut libc::c_void,
            arg: *mut libc::c_void,
        ) -> libc::c_int;
        fn __real_posix_spawn(
            pid: *mut libc::pid_t,
            path: *const libc::c_char,
            file_actions: *const libc::posix_spawn_file_actions_t,
            attrp: *const libc::posix_spawnattr_t,
            argv: *const *mut libc::c_char,
            envp: *const *mut libc::c_char,
        ) -> libc::c_int;
        fn __real_fork() -> libc::pid_t;
    }

    pub(super) fn arm_demand_paging() {
        let start = (&raw const __quench_stencils_ro_start) as usize;
        let end = (&raw const __quench_stencils_ro_end) as usize;
        quench_runtime::host::image::arm_at_begin_main(start, end);
    }

    static UNPROTECTED: AtomicBool = AtomicBool::new(false);

    #[unsafe(link_section = ".text.quench_demand_pf")]
    #[inline(never)]
    fn unprotect_libc_cold() {
        if UNPROTECTED.swap(true, Ordering::AcqRel) {
            return;
        }
        let start = (&raw const __quench_libc_cold_start) as usize;
        let end = (&raw const __quench_libc_cold_end) as usize;
        if start != 0 && end > start {
            quench_runtime::host::image::exempt_text_tail(start, end);
        }
    }

    #[unsafe(link_section = ".text.quench_demand_pf")]
    #[unsafe(no_mangle)]
    unsafe extern "C" fn __wrap_pthread_create(
        thread: *mut libc::pthread_t,
        attr: *const libc::pthread_attr_t,
        start_routine: extern "C" fn(*mut libc::c_void) -> *mut libc::c_void,
        arg: *mut libc::c_void,
    ) -> libc::c_int {
        unprotect_libc_cold();
        // SAFETY: forwards exact libc ABI arguments to wrapped `pthread_create`.
        unsafe { __real_pthread_create(thread, attr, start_routine, arg) }
    }

    #[unsafe(link_section = ".text.quench_demand_pf")]
    #[unsafe(no_mangle)]
    unsafe extern "C" fn __wrap_posix_spawn(
        pid: *mut libc::pid_t,
        path: *const libc::c_char,
        file_actions: *const libc::posix_spawn_file_actions_t,
        attrp: *const libc::posix_spawnattr_t,
        argv: *const *mut libc::c_char,
        envp: *const *mut libc::c_char,
    ) -> libc::c_int {
        unprotect_libc_cold();
        // SAFETY: forwards exact libc ABI arguments to wrapped `posix_spawn`.
        unsafe { __real_posix_spawn(pid, path, file_actions, attrp, argv, envp) }
    }

    #[unsafe(link_section = ".text.quench_demand_pf")]
    #[unsafe(no_mangle)]
    unsafe extern "C" fn __wrap_fork() -> libc::pid_t {
        unprotect_libc_cold();
        // SAFETY: forwards directly to wrapped `fork`.
        unsafe { __real_fork() }
    }
}
