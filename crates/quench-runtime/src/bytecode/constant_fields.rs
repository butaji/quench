//! Constant fields, local registers, source offsets, and the register roots of a function.

use super::*;

/// One of a base class constructor's leading constant fields (`Function::constant_fields`,
/// `compile::class::emit_instance_fields`): a public field with a plain string key, neither
/// `__proto__` nor numeric, whose initializer is absent or a primitive constant. The leading
/// run of them is defined first thing by the constructor, before any code can observe the
/// receiver, so its receiver may be allocated already holding them (`vm::preshaped_receiver`);
/// the `DefineField`s then find each in place, and the compiler skips the run where the receiver
/// holds it (`Op::ConstantFieldsHeld`).
#[quench_macros::test_visible]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ConstantField {
    pub(crate) atom: Atom,
    pub(crate) value: FieldConstant,
}

/// The most leading constant fields a receiver is allocated holding (`vm::preshaped_receiver`):
/// a longer run gives its first ones, and the compiler's skip over the run covers as many
/// (`compile::class::emit_instance_fields`).
#[quench_macros::test_visible]
pub(crate) const PRESHAPED_FIELDS: usize = 16;

/// The primitive a constant field holds; a string is named by its atom, whose string the VM
/// keeps.
#[quench_macros::test_visible]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum FieldConstant {
    Undefined,
    Null,
    Boolean(bool),
    Number(f64),
    String(Atom),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalRegister {
    pub local: u16,
    pub register: Register,
}

/// The source of a promoted register at activation entry, shared by the VM and the solver.
pub(crate) enum PromotedSource {
    Argument(usize),
    Rest,
    Undefined,
}

impl LocalRegister {
    #[inline]
    pub(crate) fn source(self, function: &Function) -> PromotedSource {
        if self.local >= function.params {
            PromotedSource::Undefined
        } else if function.rest && self.local + 1 == function.params {
            PromotedSource::Rest
        } else {
            PromotedSource::Argument(usize::from(self.local))
        }
    }
}

/// A source position table entry: the instruction at `pc` came from byte `offset` of the
/// compiled source text (`ProgramSource::position` maps it to a line and column).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SourceOffset {
    pub(crate) pc: u32,
    pub(crate) offset: u32,
}

/// A 1-based line and 1-based UTF-16 column of a source text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SourcePosition {
    pub(crate) line: u32,
    pub(crate) column: u32,
}

/// The name of a parameter slot whose argument a list's patterns or defaults bind apart
/// (`FunctionCompiler::parameter_name`): an argument's own slot, which no source name reaches.
pub(crate) const HIDDEN_PARAMETER_PREFIX: &str = "\0quench:param:";

/// Whether register liveness covers a function's register forms, so a frame may leave its
/// dead registers stale; the bound on the registers live at entry (`entry_fill`), derived on
/// first activation; and the per-pc live register masks the collector scans, derived when a
/// collection first finds the function on the stack. Most of a program's functions never run
/// during a collection, so their masks are never built. The loop tier's regions share them
/// (`osr_loop::LoopRegion::live`) rather than copying a function's masks for each loop.
/// Nothing here is serialized: a decoded program derives each on its first use.
#[derive(Clone, Debug)]
pub struct RegisterRoots {
    pub(super) covered: bool,
    /// The registers below which every register live at entry lies (`entry_fill`), or
    /// `ALL_LIVE_AT_ENTRY` where liveness proves no bound. Filled where the lowering had the live
    /// sets, else on the first `ResidualProgram::entry_fill`.
    pub(super) entry_live: std::cell::OnceCell<u16>,
    /// The masks the derivation of `entry_live` solved, kept for the first mask ask
    /// (`ResidualProgram::shared_register_root_masks`) so that ask does not solve the function
    /// again. They are the masks `RegisterMasks::of` would derive, since they come from the same
    /// solved sets at the same width. Kept only where a collection would keep them
    /// (`RegisterMasks::too_large_to_keep` is false), so a large function's table is not held
    /// before anything asks for it. Taken by that ask, so they are held once at most.
    pub(super) solved: std::cell::RefCell<Option<crate::compile::liveness::RegisterMasks>>,
}

/// Uncovered, which bounds no register live at entry.
impl Default for RegisterRoots {
    fn default() -> Self {
        Self::new(false)
    }
}

impl RegisterRoots {
    #[quench_macros::test_visible]
    /// A function of uncovered registers bounds none live at entry; a covered one's bound is
    /// derived on its first ask.
    pub(crate) fn new(covered: bool) -> Self {
        let entry_live = if covered {
            std::cell::OnceCell::new()
        } else {
            std::cell::OnceCell::from(Self::ALL_LIVE_AT_ENTRY)
        };
        Self {
            covered,
            entry_live,
            solved: std::cell::RefCell::new(None),
        }
    }

    /// Covered, every register live at entry below `entry_live`, with the masks `solved` that
    /// derived it kept for the first mask ask (see `solved`).
    pub(crate) fn with_solved(
        entry_live: u16,
        solved: Option<crate::compile::liveness::RegisterMasks>,
    ) -> Self {
        Self {
            covered: true,
            entry_live: std::cell::OnceCell::from(entry_live),
            solved: std::cell::RefCell::new(solved),
        }
    }

    /// Keeps `masks`, which a derivation of `entry_live` solved, for the first mask ask.
    #[inline]
    pub(crate) fn keep_solved(&self, masks: crate::compile::liveness::RegisterMasks) {
        *self.solved.borrow_mut() = Some(masks);
    }

    /// The masks kept by `keep_solved` or `with_solved`, taken: a later call finds none.
    #[inline]
    pub(crate) fn take_solved(&self) -> Option<crate::compile::liveness::RegisterMasks> {
        self.solved.take()
    }

    /// An `entry_live` that bounds nothing.
    pub(crate) const ALL_LIVE_AT_ENTRY: u16 = u16::MAX;

    /// `entry_live`, derived by `derive` on its first ask.
    #[inline]
    pub(crate) fn entry_live_with(&self, derive: impl FnOnce() -> u16) -> u16 {
        *self.entry_live.get_or_init(derive)
    }

    #[inline]
    pub(crate) fn covered(&self) -> bool {
        self.covered
    }

    /// `entry_live` where it is derived already (by the lowering or a first ask), else `None`.
    #[inline]
    pub fn entry_live_known(&self) -> Option<u16> {
        self.entry_live.get().copied()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlainLocalContextIneligibility {
    RootFunction,
    LegacyCaptureLayout,
    DynamicNameResolution,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlainLocalSlotIneligibility {
    MissingAtom,
    MappedArgument,
    SelfBinding,
    Captured,
}
