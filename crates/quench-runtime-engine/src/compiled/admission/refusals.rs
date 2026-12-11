//! Refusal naming for compile admission: each refusal's report name, by its slot in `NAMES`.

use super::*;

impl Refusal {
    /// The report's names, in `slot` order.
    pub(super) const NAMES: [&'static str; 11] = [
        "not-amortized",
        "callee-not-eligible",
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
