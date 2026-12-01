//! Refusal accounting for compile admission: each refusal is counted by its slot, and the report of the counts prints once at process exit.

use super::*;

impl Refusal {
    /// The report's names, in `slot` order.
    pub(super) const NAMES: [&'static str; 18] = [
        "not-amortized",
        "callee-not-eligible",
        "no-unit",
        "invalid-bindings",
        "frame-not-admitted",
        "no-entry",
        "compile-bound",
        "nothing-native",
        "dependencies",
        "region-too-large",
        "unsupported-instruction",
        "register-limit",
        "capture-limit",
        "array-limit",
        "field-limit",
        "field-store-limit",
        "field-mutation",
        "array-redefined",
    ];

    /// The counter this refusal counts in (`NAMES`).
    pub(super) fn slot(self) -> usize {
        match self {
            Self::NotAmortized => SLOT_NOT_AMORTIZED,
            Self::CalleeNotEligible => SLOT_CALLEE_NOT_ELIGIBLE,
            Self::NoUnit => SLOT_NO_UNIT,
            Self::InvalidBindings => SLOT_INVALID_BINDINGS,
            Self::FrameNotAdmitted => SLOT_FRAME_NOT_ADMITTED,
            Self::NoEntry => SLOT_NO_ENTRY,
            Self::CompileBound => SLOT_COMPILE_BOUND,
            Self::NothingNative => SLOT_NOTHING_NATIVE,
            Self::Dependencies => SLOT_DEPENDENCIES,
            _ => self.later_slot(),
        }
    }

    /// The counter of a refusal from the region-size group on (`NAMES`).
    pub(super) fn later_slot(self) -> usize {
        match self {
            Self::RegionTooLarge => SLOT_REGION_TOO_LARGE,
            Self::UnsupportedInstruction(_) => SLOT_UNSUPPORTED_INSTRUCTION,
            Self::RegisterLimit => SLOT_REGISTER_LIMIT,
            Self::CaptureLimit => SLOT_CAPTURE_LIMIT,
            Self::ArrayLimit => SLOT_ARRAY_LIMIT,
            Self::FieldLimit => SLOT_FIELD_LIMIT,
            Self::FieldStoreLimit => SLOT_FIELD_STORE_LIMIT,
            Self::FieldMutation => SLOT_FIELD_MUTATION,
            Self::ArrayRedefined => SLOT_ARRAY_REDEFINED,
            _ => unreachable!("a refusal before the region-size group has an early slot"),
        }
    }

    /// The plan-stage miss the lane diagnostics count this refusal as, if it has one.
    pub(super) fn miss(self) -> Option<Miss> {
        Some(match self {
            Self::NotAmortized => Miss::PlanNotAmortized,
            Self::NoUnit => Miss::PlanNoUnit,
            Self::InvalidBindings => Miss::PlanInvalidBindings,
            Self::FrameNotAdmitted => Miss::PlanFrameNotAdmitted,
            Self::NoEntry => Miss::PlanNoEntry,
            Self::CompileBound => Miss::PlanCompileBound,
            Self::NothingNative => Miss::PlanNothingNative,
            Self::Dependencies => Miss::PlanDependencies,
            _ => return None,
        })
    }

    /// Whether the refusal is an expensive fallback (`quench_runtime::fallback`): a unit that wanted
    /// to compile and could not. The tier model's pricing and the compile bound decide that a
    /// compile does not pay, which is policy, not a fallback.
    pub(super) fn is_fallback(self) -> bool {
        !matches!(self, Self::NotAmortized | Self::CompileBound)
    }

    /// The refusal's report name, with the operation an unsupported instruction names.
    pub(crate) fn describe(self) -> String {
        let name = Self::NAMES[self.slot()];
        match self {
            Self::UnsupportedInstruction(op) => {
                match quench_runtime::bytecode::Op::from_index(usize::from(op)) {
                    Some(op) => format!("{name} {op:?}"),
                    None => format!("{name} {op}"),
                }
            }
            _ => name.to_owned(),
        }
    }
}

/// Refusals counted since the process started, one per `Refusal::slot`. Atomics rather than
/// thread-local cells, so the exit report sees the compiles of every thread.
pub(super) static COUNTS: [std::sync::atomic::AtomicU64; Refusal::NAMES.len()] =
    [const { std::sync::atomic::AtomicU64::new(0) }; Refusal::NAMES.len()];
pub(super) static REPORT: std::sync::Once = std::sync::Once::new();

/// Whether refusals print at exit (`QUENCH_REFUSALS=1`).
pub(super) fn reporting() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("QUENCH_REFUSALS").is_ok_and(|value| value == "1"))
}

/// Counts `refusal`, and registers the exit report on the first count when reporting is on.
pub(crate) fn record(refusal: Refusal) {
    COUNTS[refusal.slot()].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if quench_runtime::fallback::on() && refusal.is_fallback() {
        quench_runtime::fallback::note_in_focus(
            quench_runtime::fallback::Fallback::JitReject,
            format_args!("{}", refusal.describe()),
        );
    }
    if reporting() {
        REPORT.call_once(|| {
            // SAFETY: `report` is a plain function that outlives the process.
            unsafe { libc::atexit(report) };
        });
    }
}

/// Counts `refusal` and, where the lane diagnostics name it as a plan miss, counts that too
/// (`lane_body_stats::miss`, which also names the decline reason).
pub(crate) fn refuse(vm: &Vm, refusal: Refusal) {
    record(refusal);
    if let Some(reason) = refusal.miss() {
        miss(vm, reason);
    }
}

/// The refusals counted so far, `QUENCH_REFUSALS {...}`, most frequent first; only the nonzero ones.
pub fn refusal_report() -> String {
    let mut counts: Vec<(&str, u64)> = Refusal::NAMES
        .iter()
        .zip(COUNTS.iter())
        .map(|(name, count)| (*name, count.load(std::sync::atomic::Ordering::Relaxed)))
        .filter(|(_, count)| *count != 0)
        .collect();
    counts.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    let fields = counts
        .iter()
        .map(|(name, count)| format!("\"{name}\":{count}"))
        .collect::<Vec<_>>()
        .join(",");
    format!("QUENCH_REFUSALS {{{fields}}}")
}

/// Prints `refusal_report` at process exit.
pub(super) extern "C" fn report() {
    eprintln!("{}", refusal_report());
}
