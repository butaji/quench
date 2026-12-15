//! Why a tier builds no code for a unit, as one value (concept 9: exits as data).
//!
//! Every builder of the b-jit path (`base_region`, `base_body`) answers `Result<_, Refusal>`; a
//! refusal names its cause and, where one instruction caused it, that instruction's opcode, so the
//! site that asked for the code records it (`LoopTier::refused`) and the reports count refusals by
//! cause and opcode instead of dropping a message. A refusal is `Copy` and allocates nothing.

use quench_emit::jit_backend::NativeCompileRejection;
use quench_runtime::bytecode::Op;

/// The cause of a refused build.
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
}

impl Refusal {
    /// The name reports give the cause.
    pub const fn name(self) -> &'static str {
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

    const fn unit_name(self) -> &'static str {
        match self {
            Self::Control => "control",
            Self::NoHelper => "no-helper",
            Self::Link => "link",
            Self::Layout => "layout",
            Self::NoUnit => "no-unit",
            Self::NoJit => "no-jit",
            Self::NoTier => "no-tier",
            _ => unreachable!(),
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
        match self.op() {
            Some(op) => write!(f, "{} {op:?}", self.name()),
            None => f.write_str(self.name()),
        }
    }
}
