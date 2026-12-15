//! `AdmissionRefusal` naming for compile admission: each refusal's report name.

use super::*;

impl AdmissionRefusal {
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

    /// The refusal's report name, with the operation an unsupported instruction names.
    pub fn describe(self) -> String {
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

/// Counts `refusal` and, where the lane diagnostics name it as a plan miss, counts that too
/// (`lane_body_stats::miss`, which also names the decline reason).
pub fn refuse(vm: &Vm, refusal: AdmissionRefusal) {
    if let Some(reason) = refusal.miss() {
        miss(vm, reason);
    }
}
