//! Why a tier builds no code for a unit, as one value (concept 9: exits as data).
//!
//! Every builder of the b-jit path (`base_region`, `base_body`) answers `Result<_, Refusal>`; a
//! refusal names its cause and, where one instruction caused it, that instruction's opcode, so the
//! site that asked for the code records it (`LoopTier::refuse`) and the reports count refusals by
//! cause and opcode instead of dropping a message. A refusal is `Copy` and allocates nothing.

use super::lane_interface::{Miss, miss};
use super::osr_loop::RegionRejection;
use quench_emit::jit_backend::NativeCompileRejection;
use quench_runtime::bytecode::Op;
use quench_runtime::vm::Vm;

/// The cause of a refused build, or of a refused compile admission: one sum, so every refusal is named,
/// counted and displayed the same way.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// A row on the loop would run the interpreter's general step (a helper without packed words,
    /// or a call-out): the region would cost more than the interpreter (tier order), so none is built.
    Interprets(Option<Op>),
    /// An instruction no row lowers.
    Unlowered(Option<Op>),
    /// An operand form the rows do not take (a constant that is no Number, a register the row
    /// cannot read).
    Operand(Option<Op>),
    /// A typed row's operands are not of its type (a comparison that is no Number relation).
    Type(Option<Op>),
    /// The planner found no plan, site or arm the row needs (an add, name, holder or switch site).
    NoPlan(Option<Op>),
    /// Control the unit cannot end: a row falls off the function, the first instruction leaves,
    /// a catch has no handler.
    Control,
    /// A helper the row calls has no address in the helper table.
    NoHelper,
    /// Linking: a symbolic hole or branch the layout cannot place.
    Link,
    /// The code outgrows a table's reach (offsets, instruction widths).
    Layout,
    /// No function, body or span to build from.
    NoUnit,
    /// The JIT routes are not installed in this binary.
    NoJit,
    /// The unit asks for a tier that builds no code of its kind: a u-jit or inlining loop region,
    /// which only BaseJIT builds.
    NoTier,
    /// The native compile failed to produce code: its Cranelift lowering, its relocations, its
    /// size or its publication (`NativeCompileRejection`).
    Rejected(NativeCompileRejection),
    /// The compile does not repay its entries (`PlanNotAmortized`).
    NotAmortized,
    /// The callee may not run inline (`admission::admit_callee`).
    CalleeNotEligible,
    /// The loop region is excluded before code generation (`RegionRejection`), held whole.
    Region(RegionRejection),
}

impl From<RegionRejection> for Refusal {
    fn from(reason: RegionRejection) -> Self {
        Self::Region(reason)
    }
}

impl Refusal {
    /// The name reports give the cause.
    pub fn name(self) -> &'static str {
        match self {
            Self::Interprets(_) => "interprets",
            Self::Unlowered(_) => "unlowered",
            Self::Operand(_) => "operand",
            Self::Type(_) => "type",
            Self::NoPlan(_) => "no-plan",
            Self::Rejected(why) => why.reason(),
            _ => self.unit_name(),
        }
    }

    fn unit_name(self) -> &'static str {
        match self {
            Self::Region(reason) => region_name(reason),
            _ => self.stage_unit_name(),
        }
    }

    /// The unit name of a refusal that is not a region's, by the stage that refused it.
    fn stage_unit_name(self) -> &'static str {
        match self {
            Self::Control => "control",
            Self::NoHelper => "no-helper",
            Self::Link => "link",
            Self::Layout => "layout",
            Self::NoUnit => "no-unit",
            Self::NoJit => "no-jit",
            Self::NoTier => "no-tier",
            Self::NotAmortized => "not-amortized",
            Self::CalleeNotEligible => "callee-not-eligible",
            _ => unreachable!(),
        }
    }

    /// The plan-stage miss the lane diagnostics count this refusal as, if it has one.
    pub fn miss(self) -> Option<Miss> {
        match self {
            Self::NotAmortized => Some(Miss::PlanNotAmortized),
            _ => None,
        }
    }

    /// The opcode that caused it, where one instruction did.
    pub const fn op(self) -> Option<Op> {
        match self {
            Self::Interprets(op)
            | Self::Unlowered(op)
            | Self::Operand(op)
            | Self::Type(op)
            | Self::NoPlan(op) => op,
            _ => None,
        }
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = self.name();
        match *self {
            Self::Region(RegionRejection::UnsupportedInstruction(raw)) => match Op::from_index(usize::from(raw)) {
                Some(op) => write!(f, "{name} {op:?}"),
                None => write!(f, "{name} {raw}"),
            },
            _ => match self.op() {
                Some(op) => write!(f, "{name} {op:?}"),
                None => f.write_str(name),
            },
        }
    }
}

/// The report name of an OSR region's reason.
fn region_name(reason: RegionRejection) -> &'static str {
    use RegionRejection as R;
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
pub fn refuse(vm: &Vm, refusal: Refusal) {
    if let Some(reason) = refusal.miss() {
        miss(vm, reason);
    }
}
