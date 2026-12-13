//! Refusal naming for compile admission: each refusal's report name.

use super::*;

impl Refusal {
    /// The refusal's report name.
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::NotAmortized => "not-amortized",
            Self::CalleeNotEligible => "callee-not-eligible",
            Self::Region(reason) => region_name(reason),
        }
    }

    /// The plan-stage miss the lane diagnostics count this refusal as, if it has one.
    pub(super) fn miss(self) -> Option<Miss> {
        Some(match self {
            Self::NotAmortized => Miss::PlanNotAmortized,
            _ => return None,
        })
    }

    /// Whether the refusal is an expensive fallback (`quench_runtime::fallback`): a unit that wanted
    /// to compile and could not. The tier model's pricing and the compile bound decide that a
    /// compile does not pay, which is policy, not a fallback.
    pub(super) fn is_fallback(self) -> bool {
        !matches!(self, Self::NotAmortized)
    }

    /// The refusal's report name, with the operation an unsupported instruction names.
    pub(crate) fn describe(self) -> String {
        let name = self.name();
        match self {
            Self::Region(super::super::osr_loop::RegionRejection::UnsupportedInstruction(op)) => {
                match quench_runtime::bytecode::Op::from_index(usize::from(op)) {
                    Some(op) => format!("{name} {op:?}"),
                    None => format!("{name} {op}"),
                }
            }
            _ => name.to_owned(),
        }
    }
}

/// The report name of an OSR region's reason.
fn region_name(reason: super::super::osr_loop::RegionRejection) -> &'static str {
    use super::super::osr_loop::RegionRejection as R;
    match reason {
        R::RegionTooLarge => "region-too-large",
        R::UnsupportedInstruction(_) => "unsupported-instruction",
        R::RegisterLimit => "register-limit",
        R::CaptureLimit => "capture-limit",
        R::ArrayLimit => "array-limit",
        R::FieldLimit => "field-limit",
        R::FieldStoreLimit => "field-store-limit",
        R::FieldMutation => "field-mutation",
        R::ArrayRedefined => "array-redefined",
    }
}

/// Notes `refusal` as an expensive fallback when the fallback report is on.
pub(crate) fn record(refusal: Refusal) {
    if quench_runtime::fallback::on() && refusal.is_fallback() {
        quench_runtime::fallback::note_in_focus(
            quench_runtime::fallback::Fallback::JitReject,
            format_args!("{}", refusal.describe()),
        );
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
