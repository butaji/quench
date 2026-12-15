//! The hot-path checks certificate (`QUENCH_TRACE=jones`), purity's second count beside the row
//! share: each compiled body or region reports the run-time checks its code keeps, the places a
//! failed check leaves it. Its target is zero, every fact proved once at the edge and trusted in the
//! core; `tools/ir-gate.sh` sums the reports over the fixtures and the V8 v7 benches as "checks
//! total", which only shrinks.

use quench_rows::residual::{Certificate, Either, Exact, ExitClass, Exiting, Residual, ResidualExit};
use quench_runtime::vm::engine_types::ExitTable;

/// A stitched body or loop region: its function, its kind and the PC of its first row. A recompile
/// of the same code reports the same key, so the census keeps the code that stays installed.
pub struct CompiledCode {
    pub function: u32,
    pub region: bool,
    pub head: u32,
}

/// The Jones census of a Cranelift body's leaves (`ExitTable`): each leave is a guard that leaves the code, so each is
/// an exit the classified residual keeps (`Residual::classify`).
pub fn leaves_certificate(exits: &ExitTable) -> Certificate {
    let planned = exits.sites.iter().map(|_| ResidualExit::new(ExitClass::Guard)).collect();
    Residual::classify((), planned).certificate()
}

/// The b-jit's row exits (`QUENCH_BJIT_EXITS`), a census of its own beside the checks: each exit edge of a
/// stitched body's or loop region's `rows` compiled rows, the branches a failed guard takes out of the
/// code (`base_region::link`). `planned` are the exits the code was planned with: they classify the residual
/// by type (`residual::Residual`), so the line's `class` and `typed` come from the type, and `exits` counts the
/// edges actually stitched. `tools/ir-gate.sh` keeps the last report of each code's key, sums the edges as
/// "bjit-exits total" and divides by the rows as "bjit-exits per-kilo-row"; both only shrink.
///
/// The classified residual is returned with its code: the install path records its certificate.
pub fn b_jit_exits(
    code: CompiledCode,
    planned: Vec<ResidualExit>,
    exits: usize,
    rows: usize,
) -> Either<Residual<Exact, CompiledCode>, Residual<Exiting, CompiledCode>> {
    let kind = if code.region { "region" } else { "body" };
    let (function, head) = (code.function, code.head);
    let classified = Residual::classify(code, planned);
    if quench_runtime::trace::Channel::Jones.on() {
        let (class, typed) = match &classified {
            Either::Left(residual) => ("exact", residual.certificate().exits),
            Either::Right(residual) => ("exiting", residual.certificate().exits),
        };
        eprintln!(
            "QUENCH_BJIT_EXITS function={function} kind={kind} head={head} exits={exits} rows={rows} class={class} typed={typed}"
        );
        report_jones_at_exit();
    }
    classified
}

static JONES_AT_EXIT: std::sync::Once = std::sync::Once::new();

/// Registers the one total line of the Jones census at process exit (`report_jones`), once.
fn report_jones_at_exit() {
    JONES_AT_EXIT.call_once(|| {
        // SAFETY: `report_jones` is an `extern "C" fn()` that touches no state but the thread's census.
        unsafe { libc::atexit(report_jones) };
    });
}

/// `QUENCH_TRACE=jones`: the Jones census of this thread's installed residuals, the exit edges they keep.
extern "C" fn report_jones() {
    eprintln!("QUENCH_JONES typed={}", quench_runtime::code_dependencies::jones_count());
}

/// The b-jit's row exits of `function`'s code by row kind (`QUENCH_BJIT_EXIT_KINDS`): which rows keep
/// the exit edges `b_jit_exits` counts, as guards that leave, helper statuses and fast-arm misses, so
/// each kind's facts can be proved at its edge.
pub fn b_jit_exit_kinds(function: u32, kinds: &std::collections::BTreeMap<&str, [usize; 3]>) {
    if !quench_runtime::trace::Channel::Jones.on() {
        return;
    }
    for (kind, [guards, statuses, misses]) in kinds.iter().filter(|(_, counts)| counts.iter().any(|n| *n > 0)) {
        eprintln!(
            "QUENCH_BJIT_EXIT_KINDS function={function} row={kind} guards={guards} statuses={statuses} misses={misses}"
        );
    }
}
