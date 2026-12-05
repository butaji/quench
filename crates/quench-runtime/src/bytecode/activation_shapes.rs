//! Activation facts a call plan derives: dynamic scope helpers, the register layouts, and the suspension shape.

#[allow(unused_imports)]
use super::*;

/// The fixed-width form of `packed`, a wide one read through its function's `wide` table: the one
/// decoder of the packed encoding, for readers that hold the table apart from its function.
#[inline(always)]
/// Whether `function` can reach bindings by name at run time, given the instructions `scanned`
/// of its code: the one predicate behind `Function::has_dynamic_scope_access`, which the
/// validator's scan over unvalidated code shares.
pub(crate) fn dynamic_scope_access_in(
    function: &Function,
    mut scanned: impl Iterator<Item = WideInstruction>,
) -> bool {
    function.inherited_with_scope
        || !function.binding_sites.is_empty()
        || scanned.any(WideInstruction::resolves_dynamic_scope)
}

#[inline]
pub(crate) fn widen(packed: Instr, wide: &[WideInstruction]) -> WideInstruction {
    if packed.is_wide() {
        wide[packed.wide_index()]
    } else {
        packed.as_wide()
    }
}

/// The wide-table entry that the wide packed instruction `packed` names, for a writer of the entry.
#[inline]
pub(crate) fn wide_entry_mut(wide: &mut [WideInstruction], packed: Instr) -> &mut WideInstruction {
    &mut wide[packed.wide_index()]
}

/// Whether `record` has no result flags.
/// A body's register layouts, from the most general to the narrowest (`register_layout`).
#[derive(Clone, Copy)]
pub(super) struct RegisterLayout {
    /// Laid out as its registers whatever kind of function it is.
    pub(super) any_kind: bool,
    pub(super) ordinary_with_rest: bool,
    pub(super) constructs_frameless: bool,
    pub(super) ordinary: bool,
    pub(super) settles_with_registers: bool,
}

/// The static facts of a body's activation that its call plan derives from.
pub(super) struct ActivationShape {
    pub(super) layout: RegisterLayout,
    pub(super) in_loop: bool,
    pub(super) legacy_reflection: bool,
    pub(super) live_parameters: bool,
    pub(super) kept_arguments: Option<KeptArguments>,
    pub(super) forwards_arguments: bool,
    pub(super) addresses_locals: bool,
    pub(super) reaches_only_forwarded_arguments: bool,
}

/// The suspension facts of a body's call plan (`suspension_shape`).
pub(super) struct Suspension {
    pub(super) environment_activation: bool,
    pub(super) suspended_registers: bool,
    pub(super) suspended_environment: bool,
    pub(super) settles_in_loop: bool,
}
