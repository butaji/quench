//! Diagnostics of the compiled tiers: perf maps, peak memory, and JIT dumps.

use super::*;

pub use quench_runtime::trace::Diagnostics;

/// With `QUENCH_TRACE=perf-map`, names each function's code (`kind-index`) in `/tmp/perf-PID.map`
/// and writes the code to `/tmp/quench-jit-PID-BASE.bin` for disassembly at `BASE` (diagnostics).
pub(super) fn write_perf_map(
    kind: &str,
    base: usize,
    bytes: &[u8],
    spans: &[(usize, usize, usize)],
) {
    if !quench_runtime::trace::Channel::PerfMap.on() {
        return;
    }
    use std::io::Write;
    let pid = std::process::id();
    if let Ok(mut map) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(format!("/tmp/perf-{pid}.map"))
    {
        for &(offset, len, index) in spans {
            let _ = writeln!(map, "{:x} {len:x} {kind}-{index}", base + offset);
        }
    }
    let _ = std::fs::write(format!("/tmp/quench-jit-{pid}-{base:x}.bin"), bytes);
}
/// The directory the `jit-dump` trace channel names: each loop region and body
/// compiled writes its machine code and its CLIF there (`dump_native_code`), for attaching
/// instruction-level profiles to native code.
#[quench_macros::test_visible]
pub(super) fn native_dump_directory() -> Option<&'static std::path::Path> {
    quench_runtime::trace::Channel::JitDump
        .value()
        .map(std::path::Path::new)
}

/// What a dumped piece of native code was compiled for: a loop region, named by its header's
/// bytecode position, or a function's body, named by its function and, where it has one, the
/// byte offset of its scalar entry (the per-call path the C-parity gate measures).
#[derive(Clone, Copy)]
pub enum DumpSite {
    Loop {
        header: u32,
    },
    Body {
        function: u32,
        scalar: Option<usize>,
    },
}

impl std::fmt::Display for DumpSite {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {
            Self::Loop { header } => write!(out, "loop header={header}"),
            Self::Body {
                function,
                scalar: None,
            } => write!(out, "body function={function}"),
            Self::Body {
                function,
                scalar: Some(at),
            } => write!(out, "body function={function} scalar={at}"),
        }
    }
}

/// Writes compiled code's executable mapping as `code-<n>.bin` and its CLIF as `code-<n>.clif`
/// into `directory`, numbered in compilation order, and reports what it was compiled for and
/// where the mapping lives on stderr. A failed write leaves the run as it is.
#[quench_macros::test_visible]
pub(super) fn dump_native_code(
    directory: &std::path::Path,
    site: DumpSite,
    code: &CodeMemory,
    clif: &str,
    rows: &str,
) {
    // SAFETY: the mapping is `code.length` readable bytes while `code` lives.
    let bytes = unsafe { std::slice::from_raw_parts(code.pointer(), code.length()) };
    dump_native_bytes(directory, site, bytes, Some(code.pointer()), clif, rows);
}

/// Publication is diagnostic data, not a reason to allocate executable memory.
pub(super) fn dump_native_bytes(
    directory: &std::path::Path,
    site: DumpSite,
    bytes: &[u8],
    address: Option<*mut u8>,
    clif: &str,
    rows: &str,
) {
    static COMPILED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let number = COMPILED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let _ = std::fs::write(directory.join(format!("code-{number:03}.bin")), bytes);
    let _ = std::fs::write(directory.join(format!("code-{number:03}.clif")), clif);
    // The row table (`link::row_map`), with the same number: a body's rows name their code's offsets.
    if !rows.is_empty() {
        let _ = std::fs::write(directory.join(format!("code-{number:03}.rows")), rows);
    }
    match address {
        Some(address) => eprintln!(
            "QUENCH_JS_JIT_DUMP code-{number:03} {site} address={address:p} bytes={}",
            bytes.len()
        ),
        None => eprintln!(
            "QUENCH_JS_JIT_DUMP code-{number:03} {site} unpublished bytes={}",
            bytes.len()
        ),
    }
}
