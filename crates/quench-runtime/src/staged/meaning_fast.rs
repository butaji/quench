//! Opcode meanings the dispatch tiers ask of a record, where no one decoded variant covers the
//! tier's test exactly. Each classification reads the record's decoded operation (`Operation::decode`,
//! the shared staged semantics) or a catalog trait, never the opcode's name.

use super::protocol_literals::LiteralStep;
use super::protocol_owned::OwnedVarStep;
use super::protocol_values::ValueStep;
use super::{Comparison, DecodeContext, NumberOperation, Operation, Protocol};
use crate::bytecode::{Atom, FieldBase, FieldLookup, Operand, Register, Traits, WideInstruction};

/// The staged operation of `instruction`, with no constants or sites resolved (`Operation::decode`).
#[inline(always)]
fn decoded(instruction: WideInstruction) -> Option<Operation<(), ()>> {
    Operation::decode(instruction, DecodeContext::EMPTY)
}

/// The index of the function a closure record makes (`MakeClosure`).
#[inline(always)]
pub(crate) fn closure_function(instruction: WideInstruction) -> Option<u32> {
    // A closure record decodes under its allocation's proof (`Decoder::Literal`), not as an operation.
    match super::Allocation::decode(instruction, &[])? {
        (_, super::Allocation::Closure { function }) => Some(function),
        _ => None,
    }
}

/// Whether `instruction` copies the running frame's environment (`CloneEnv`).
#[inline(always)]
pub(crate) fn clone_env(instruction: WideInstruction) -> bool {
    matches!(
        decoded(instruction),
        Some(Operation::Protocol {
            step: Protocol::Value(ValueStep::CloneEnv { .. }),
            ..
        })
    )
}

/// The activation-variable slot of a local load, a local store or a TDZ reset (`LoadLocal`,
/// `StoreLocal`, `InitializeTdz`).
#[inline(always)]
pub(crate) fn owned_local_slot(instruction: WideInstruction) -> Option<usize> {
    match decoded(instruction)? {
        Operation::Protocol {
            step:
                Protocol::Owned(
                    OwnedVarStep::LoadLocal { slot }
                    | OwnedVarStep::StoreLocal { slot, .. }
                    | OwnedVarStep::InitializeTdz { slot },
                ),
            ..
        } => Some(slot),
        _ => None,
    }
}

/// The slot of a store to a `var` binding (`StoreVarBinding`).
#[inline(always)]
pub(crate) fn var_binding_store_slot(instruction: WideInstruction) -> Option<usize> {
    match decoded(instruction)? {
        Operation::Protocol {
            step: Protocol::Owned(OwnedVarStep::StoreVarBinding { slot }),
            ..
        } => Some(slot),
        _ => None,
    }
}

/// Whether `instruction` resets a local to its TDZ (`InitializeTdz`).
#[inline(always)]
pub(crate) fn initialize_tdz(instruction: WideInstruction) -> bool {
    matches!(
        decoded(instruction),
        Some(Operation::Protocol {
            step: Protocol::Owned(OwnedVarStep::InitializeTdz { .. }),
            ..
        })
    )
}

/// Whether `instruction` reads an element of the `arguments` binding (`ArgumentGet`).
#[inline(always)]
pub(crate) fn argument_get(instruction: WideInstruction) -> bool {
    matches!(
        decoded(instruction),
        Some(Operation::Protocol {
            step: Protocol::Owned(OwnedVarStep::ArgumentGet { .. }),
            ..
        })
    )
}

/// Whether `instruction` reads a local binding whole (`LoadLocal`) or an element of `arguments`
/// (`ArgumentGet`): the two owned reads a tier forwards from an arguments slot.
#[inline(always)]
pub(crate) fn local_load_or_argument_get(instruction: WideInstruction) -> bool {
    matches!(
        decoded(instruction),
        Some(Operation::Protocol {
            step: Protocol::Owned(
                OwnedVarStep::LoadLocal { .. } | OwnedVarStep::ArgumentGet { .. }
            ),
            ..
        })
    )
}

/// The register an iterator result check reads (`RequireIteratorResult`, its second operand).
#[inline(always)]
pub fn require_iterator_result_operand(instruction: WideInstruction) -> Option<Register> {
    match decoded(instruction)? {
        // The record decodes to its own row; its protocol form names the register as its second operand.
        Operation::RequireIteratorResult { register } => Some(register),
        Operation::Protocol {
            step: Protocol::Value(ValueStep::RequireIteratorResult),
            operands,
            ..
        } => operands[1],
        _ => None,
    }
}

/// Whether `instruction` selects among a run of string constants (`StringCaseIndex`) or builds an
/// array of constants (`MakeConstArray`): the two records whose immediate names a constant run.
#[inline(always)]
pub(crate) fn case_or_constant_array(instruction: WideInstruction) -> bool {
    matches!(
        decoded(instruction),
        Some(Operation::Protocol {
            step: Protocol::Value(ValueStep::StringCaseIndex { .. })
                | Protocol::Literal(LiteralStep::ConstArray { .. }),
            ..
        })
    )
}

/// Whether `instruction` is a literal that returns its object from the frame, by the catalog's
/// returning traits (`RETURNING_OBJECT`, `RETURNING_OBJECT_LITERAL`, `RETURNING_LITERAL`).
#[inline(always)]
pub(crate) fn returning_literal(instruction: WideInstruction) -> bool {
    let traits = instruction.op().traits();
    traits.has(Traits::RETURNING_OBJECT)
        || traits.has(Traits::RETURNING_OBJECT_LITERAL)
        || traits.has(Traits::RETURNING_LITERAL)
}

/// The feedback a site must hold before the direct run of an operation is admitted (`direct_feedback`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DirectFeedback {
    /// Admitted whatever the site has seen: a pure unary query decides from its operands.
    Unconditional,
    /// The site's operands are of a kind it has seen (not an unseen kind).
    OperandKinds,
    /// The element site has met a dense or typed element.
    Element,
    /// The field cache site (`u16`) is filled.
    FieldSite(u16),
}

/// The feedback the direct run of `operation` waits for at `instruction`, where the operation has a direct arm
/// (`Operation::direct_helper`); `None` for any other operation, and for a field read with no atom lookup.
pub fn direct_feedback<W, P>(
    operation: &Operation<W, P>,
    instruction: WideInstruction,
) -> Option<DirectFeedback> {
    match operation {
        Operation::Binary { .. } => Some(DirectFeedback::OperandKinds),
        Operation::ElementRead { .. } | Operation::ElementWrite { .. } => {
            Some(DirectFeedback::Element)
        }
        Operation::GetField {
            lookup: FieldLookup::Atom { cache_site, .. },
            ..
        } => Some(DirectFeedback::FieldSite(*cache_site)),
        Operation::SetField { .. } => {
            Some(DirectFeedback::FieldSite(instruction.cache_site_index()))
        }
        Operation::LogicalNot { .. } | Operation::TypeofIndex { .. } => {
            Some(DirectFeedback::Unconditional)
        }
        _ => None,
    }
}

/// The frame arms of a direct run (`run_direct`): each completes its operation in the running frame, or declines
/// (`false`) before any effect, where the general step decides. A tier implements the arms its frame can run.
pub trait DirectArms {
    /// The binary `operator` over `left` and `right`, written to the instruction's result or numeric local target.
    fn binary(&mut self, left: Operand, right: Operand, operator: u32) -> bool;
    /// The element `base[key]` read, written to the instruction's result.
    fn element_read(&mut self, base: Register, key: Operand) -> bool;
    /// The element store `base[key] = value`.
    fn element_write(&mut self, value: Register, base: Register, key: Register) -> bool;
    /// The named read `base.atom` through cache `cache_site`, written to the instruction's result.
    fn get_field(&mut self, atom: Atom, base: FieldBase, cache_site: u16) -> bool;
    /// The logical negation of `source`'s truthiness, written to `destination`.
    fn logical_not(&mut self, destination: Register, source: Register) -> bool;
    /// The `typeof` name index of `source`'s value, written to `destination`.
    fn typeof_index(&mut self, destination: Register, source: Register) -> bool;
}

/// Runs the frame arm of `operation` on `arms`: `true` where the arm completed it, `false` where it declines or
/// the operation has no direct arm.
pub fn run_direct<W, P>(operation: &Operation<W, P>, arms: &mut impl DirectArms) -> bool {
    match operation {
        Operation::Binary {
            left,
            right,
            operator,
            ..
        } => arms.binary(*left, *right, *operator),
        Operation::ElementRead { base, key, .. } => arms.element_read(*base, *key),
        Operation::ElementWrite {
            value, base, key, ..
        } => arms.element_write(*value, *base, *key),
        Operation::GetField {
            lookup:
                FieldLookup::Atom {
                    atom,
                    base,
                    cache_site,
                },
            ..
        } => arms.get_field(*atom, *base, *cache_site),
        Operation::LogicalNot {
            destination,
            source,
        } => arms.logical_not(*destination, *source),
        Operation::TypeofIndex {
            destination,
            source,
        } => arms.typeof_index(*destination, *source),
        _ => false,
    }
}

/// The value register, receiver (`None` for `this`), atom, cache site and strictness of a decoded `SetField`, where
/// `operation` is one.
pub fn set_field_store<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, Option<Register>, u32, u16, bool)> {
    match operation {
        Some(Operation::SetField {
            value,
            base,
            atom,
            site,
            strict,
        }) => Some((*value, *base, *atom, *site, *strict)),
        _ => None,
    }
}

/// The `Delete` row of the lane record's registers: `destination` takes `delete base[key]`, strict where `strict`.
pub fn delete_row<W, P>(
    destination: Register,
    base: Register,
    key: Register,
    strict: bool,
) -> Operation<W, P> {
    Operation::Delete {
        destination,
        base,
        key,
        strict,
    }
}

/// The `LoadCapture` row of `destination` from the capture `(depth, slot)`, the root's projected binding where `root`.
pub fn load_capture_row<W, P>(
    destination: Register,
    (depth, slot): (u16, u16),
    root: bool,
) -> Operation<W, P> {
    Operation::LoadCapture {
        destination,
        depth,
        slot,
        root,
    }
}

impl<W, P> From<NumberOperation> for Operation<W, P> {
    /// The Number row of `operation`, as a lane's Number step runs it (`step_number`).
    fn from(operation: NumberOperation) -> Self {
        Self::Number(operation)
    }
}

/// Whether the decoded `operation` is a comparison jump whose comparison is the one `operator` names (`Comparison::of_operator`).
pub fn is_compare_jump_of<W, P>(operation: Option<&Operation<W, P>>, operator: u32) -> bool {
    matches!(
        operation,
        Some(Operation::CompareJump { comparison, .. }) if *comparison == Comparison::of_operator(operator)
    )
}

/// `operation` with the comparison and operands of a comparison jump rewritten by `rewrite`; any other operation,
/// and no operation, passes unchanged.
pub fn compare_jump_with<W, P>(
    operation: Option<Operation<W, P>>,
    rewrite: impl FnOnce(Comparison, Operand, Operand) -> (Comparison, Operand, Operand),
) -> Option<Operation<W, P>> {
    match operation {
        Some(Operation::CompareJump {
            comparison,
            left,
            right,
            negate,
        }) => {
            let (comparison, left, right) = rewrite(comparison, left, right);
            Some(Operation::CompareJump {
                comparison,
                left,
                right,
                negate,
            })
        }
        other => other,
    }
}

/// The element access a decoded operation makes: a read of `base[key]` into `destination`, or a store of `value`.
pub enum ElementAccess {
    /// `destination` takes `base[key]`.
    Read {
        base: Register,
        key: Operand,
        destination: Register,
    },
    /// `base[key]` takes `value`, strictly where `strict`.
    Write {
        value: Register,
        base: Register,
        key: Register,
        strict: bool,
    },
}

/// The element access `operation` makes, where it is an element read or write (`ElementRead`, `ElementWrite`).
pub fn element_access<W, P>(operation: Operation<W, P>) -> Option<ElementAccess> {
    match operation {
        Operation::ElementRead {
            base,
            key,
            destination,
        } => Some(ElementAccess::Read {
            base,
            key,
            destination,
        }),
        Operation::ElementWrite {
            value,
            base,
            key,
            strict,
        } => Some(ElementAccess::Write {
            value,
            base,
            key,
            strict,
        }),
        _ => None,
    }
}
