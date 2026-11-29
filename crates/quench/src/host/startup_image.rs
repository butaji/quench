//! The CLI's startup image: the runtime a bootstrap snapshot restores (`startup_snapshot`),
//! at rest in process memory, mapped back from a dump of it (`aot::image_dump`) instead of
//! booted or decoded.
//!
//! A file entry that loads no module boots in full, as decoding a snapshot costs about what
//! booting does (`startup_snapshot::restores`); mapping costs neither. The first eligible run
//! schedules a builder (`startup_snapshot::schedule`), which runs this executable twice as a
//! dumping run (`dump`), keeps of the two dumps what `image_dump::finish` keeps and writes the
//! image beside the snapshots. Every later eligible run maps it (`adopt`), binds the host to
//! its own process (`NodeHost::adopt_process`) and makes its entry the main program
//! (`Runtime::adopt_main`). A run that cannot map it boots as before.

use crate::aot::image_dump;
use crate::shared_run::{EntryRuntime, Teardown};
use std::path::Path;

/// The image's extension, beside the snapshots' (`startup_snapshot::image_path`).
pub(crate) const EXTENSION: &str = "qsi";
/// Set in the environment of the process that builds an image, to the file it writes.
pub(crate) const BUILD_ENV: &str = "QUENCH_BUILD_STARTUP_IMAGE";
/// The builtins the image holds loaded besides the bootstrap: what every file entry loads
/// before its own code runs (`commonjs::finish_initialize` runs it through `module`'s
/// `runMain`). A mapped page costs only once touched, so what every start loads costs
/// nothing to keep, unlike a decoded snapshot's (`startup_snapshot::PRELOADED_BUILTINS`).
const BUILTINS: &[&str] = &["module"];
/// The dump's one root: its index among the dumps the image holds.
const ROOT: usize = 0;

/// Starts the dump a dumping run (`dump`) makes: from here every allocation is the dump
/// arena's. Call first in `main`.
pub fn begin() {
    image_dump::begin();
}

/// Whether this process is a dumping run, which `dump` ends.
pub(crate) fn dumping() -> bool {
    image_dump::requested_wait().is_some()
}

/// The runtime at `path`'s image, mapped; when there is none, schedules its builder. Only on
/// the runtime's fixed worker (`image_dump::adopt_from`), for a run that exits after its entry.
pub(crate) fn adopt(path: &Path, teardown: Teardown) -> Option<Box<EntryRuntime>> {
    if !matches!(teardown, Teardown::ProcessExit) {
        return None;
    }
    if !path.exists() {
        crate::host::startup_snapshot::schedule(path, BUILD_ENV);
        return None;
    }
    let root = image_dump::adopt_from(path, ROOT)?;
    crate::host::resident_pages::hold_read_only_pages(crate::host::resident_pages::ADOPTED_HOLD_WORK);
    // SAFETY: the image's root is the `EntryRuntime` its dumping run leaked (`dump`), mapped
    // back at its address by the binary that made it. Kept in place: moving it out of its box
    // would copy the runtime whole.
    Some(unsafe { Box::from_raw(root.cast::<EntryRuntime>()) })
}

/// The dumping run: restores a bootstrap snapshot it builds into a fresh runtime, as an
/// eligible run would, and writes that runtime at rest (`image_dump::write`). Does not return.
pub(crate) fn dump() -> Result<std::process::ExitCode, String> {
    crate::host::resident_pages::hold_read_only_pages(u64::MAX);
    crate::shared_run::run_node_worker(|| -> Result<std::process::ExitCode, String> {
        scrub_stack();
        #[cfg(feature = "source")]
        crate::host::enable_dynamic_source();
        #[cfg(feature = "source")]
        crate::host::enable_wasm();
        // Interpreted: a compile on the code generator's thread would land at a point that
        // differs between the two dumping runs. The run that maps the image sets its own mode.
        let mode = Some(quench_runtime::ExecutionMode::Interpreted);
        let bytes = crate::host::startup_snapshot::bootstrap_bytes(crate::host::startup_snapshot::SnapshotKind::Bootstrap, mode, BUILTINS)?;
        let executable = std::env::current_exe().map_err(|error| error.to_string())?;
        scrub_stack();
        let host = crate::host::NodeHost::new(vec![executable.to_string_lossy().into_owned()]);
        let mut runtime = quench_runtime::Runtime::new(host);
        runtime.set_execution_mode(quench_runtime::ExecutionMode::Interpreted);
        let program = crate::host::startup_snapshot::empty_entry(&mut runtime)?;
        runtime.restore_snapshot(std::rc::Rc::new(bytes) as quench_runtime::KeptBytes, &program, |host, reader| host.read_snapshot(reader))?;
        scrub_stack();
        let root = Box::into_raw(Box::new(EntryRuntime::new(runtime, Teardown::ProcessExit)));
        image_dump::write(ROOT, root.cast())
    })
}

/// Builds the image at `path` as a scheduled builder: two dumping runs of this executable,
/// finished against its own symbol table (`aot::image::finish_dumps`).
pub(crate) fn build(path: &Path) -> Result<(), String> {
    crate::host::startup_snapshot::publish(path, |temporary| {
        let executable = std::env::current_exe().map_err(|error| error.to_string())?;
        let raw = |name: &str| -> Result<Vec<u8>, String> {
            let raw_path = temporary.with_extension(name);
            let mut run = std::process::Command::new(&executable);
            crate::host::startup_snapshot::neutralize_native_bootstrap_environment(&mut run);
            // No compile cache: a dumping run that found a program another process cached
            // meanwhile would decode it where the other compiled it, a different layout.
            for name in ["QUENCH_DEV", "QUENCH_TRACE", "NODE_OPTIONS", "XDG_CACHE_HOME", "HOME", BUILD_ENV] {
                run.env_remove(name);
            }
            run.env(image_dump::DUMP_VARIABLE, format!("{ROOT}:{}", raw_path.display()))
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null());
            let status = run.status().map_err(|error| error.to_string())?;
            let bytes = std::fs::read(&raw_path).map_err(|error| error.to_string());
            let _ = std::fs::remove_file(&raw_path);
            if !status.success() {
                return Err(format!("dumping run failed: {status}"));
            }
            bytes
        };
        // Twice: a word that differs between the runs is an address of the run's own. The two
        // paths have one length: the variable naming one is in the dumping run's environment,
        // which its heap copies, and a longer one would move what follows.
        let pair = (raw("dump-1")?, raw("dump-2")?);
        let dumps = crate::aot::image::finish_dumps(&executable, &[pair])?;
        std::fs::File::create(temporary).map_err(|error| error.to_string())?;
        image_dump::append(temporary, &dumps)
    })
}

/// The dead stack this many bytes below the caller's frame that `scrub_stack` clears.
const SCRUBBED_BYTES: usize = 1 << 20;
/// The bytes just below the stack pointer `scrub_stack` leaves alone: its own red zone.
const RED_ZONE_BYTES: usize = 256;

/// Clears the dead stack below the caller: the C library and the loader leave their own
/// addresses in the frames they return from, and a value assembled there later copies such
/// bytes (its padding, a buffer's unused tail) into the heap a dump writes, where they would
/// differ between two dumping runs as addresses of the process's own (`image_dump::finish`).
#[inline(never)]
fn scrub_stack() {
    #[cfg(target_arch = "x86_64")]
    // SAFETY: writes zeros only below the stack pointer, past this leaf's red zone, into the
    // worker's stack, which is far larger than `SCRUBBED_BYTES` (`WORKER_STACK_SIZE`).
    unsafe {
        std::arch::asm!(
            "mov {end}, rsp",
            "sub {end}, {red}",
            "mov rdi, {end}",
            "sub rdi, rcx",
            "xor eax, eax",
            "rep stosb",
            end = out(reg) _,
            red = const RED_ZONE_BYTES,
            inout("rcx") SCRUBBED_BYTES => _,
            out("rdi") _,
            out("eax") _,
        );
    }
}
