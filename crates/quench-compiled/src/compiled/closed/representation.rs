//! Representation decisions shared by registers, fields and captured cells.
use super::{Rep, text_word};
use quench_runtime::ValueType;
use quench_runtime::staged::abstract_frame::Slot;
use quench_runtime::staged::abstract_stage::Abstract;
use quench_runtime::typed_ir::Type;

/// Select the representation proved by a slot. Unreachable definitions
/// contribute nothing. A reachable value needs a proof or a machine home.
pub fn rep_of(stage: &Abstract, slot: Slot) -> Result<Option<Rep>, String> {
    if slot == Slot::UNSET {
        return Ok(None);
    }
    if closure(stage, slot).is_some() || stage.host_value(slot).is_some() || stage.realm_held(slot)
    {
        return Ok(Some(Rep::Static));
    }
    if let Some(rep) = scalar(slot) {
        return Ok(Some(rep));
    }
    if slot.ty == optional() && slot.value.reals().int32().is_some() {
        return Ok(Some(Rep::Optional));
    }
    let objects = Type::language(ValueType::Object).join(Type::NULLISH);
    if slot.ty.is_subtype(objects) && !stage.sites(slot.value).is_empty() {
        // A host reference is held by its proof alone. A join that loses
        // that proof cannot read a residual address from another path.
        if stage
            .sites(slot.value)
            .iter()
            .any(|&site| stage.host(site).is_some())
        {
            return Err("a host reference joined with another value".into());
        }
        return Ok(Some(Rep::Word));
    }
    if text_word(slot.ty) {
        return Ok(Some(Rep::Word));
    }
    Err(format!("a value of type {:?} no one word holds", slot.ty))
}

/// A dynamic number or absence. Its number side must separately fit i32.
pub fn optional() -> Type {
    Type::NUMBER.join(Type::language(ValueType::Undefined))
}

fn scalar(slot: Slot) -> Option<Rep> {
    if int32_slot(slot) {
        return Some(Rep::Int32);
    }
    if slot.ty.is_subtype(Type::NUMBER) {
        return Some(Rep::Float64);
    }
    if slot.ty.is_subtype(Type::language(ValueType::Boolean)) {
        return Some(Rep::Byte);
    }
    if slot.value.word.as_constant().is_some() || slot.ty.body_index().is_some() {
        return Some(Rep::Static);
    }
    None
}

pub use quench_runtime::staged::abstract_program::closure;

/// An int32 widens to binary64. A value known at specialization time
/// contributes no runtime storage constraint.
pub fn join(a: Option<Rep>, b: Option<Rep>) -> Result<Option<Rep>, String> {
    Ok(match (a, b) {
        (None, other) | (other, None) => other,
        (Some(a), Some(b)) if a == b => Some(a),
        // A value the build holds whole is never written (`Homes::write` skips it) and every read of it folds by
        // its fact where it is read (`Registers::held`), so a register that also holds words elsewhere keeps their
        // home.
        (Some(Rep::Static), other) | (other, Some(Rep::Static)) => other,
        (Some(Rep::Int32 | Rep::Optional), Some(Rep::Int32 | Rep::Optional)) => Some(Rep::Optional),
        (Some(Rep::Int32 | Rep::Float64), Some(Rep::Int32 | Rep::Float64)) => Some(Rep::Float64),
        (Some(a), Some(b)) => return Err(format!("a register holds both {a:?} and {b:?}")),
    })
}

/// Whether the solve proves the value it holds in `slot` an int32, the proof `rep_of` takes.
pub fn int32_slot(slot: Slot) -> bool {
    let number = slot.ty != Type::NEVER && slot.ty.is_subtype(Type::NUMBER);
    number && (slot.ty.int_range().is_some() || slot.value.reals().int32().is_some())
}

/// Only residual parameters need a machine argument. An environment
/// parameter may disappear when every read can recover its entire value
/// from the joined binding, including writes through nested closures.
pub fn parameter_homes(
    stage: &Abstract,
    function: &quench_runtime::bytecode::Function,
    source: u32,
) -> Result<Vec<(u16, quench_runtime::bytecode::Register)>, String> {
    // A materialized rest array belongs to the activation. A positional
    // machine argument at the same index would supply its first element.
    if function.rest && !function.rest_view() {
        return Err("a rest array requiring an activation".into());
    }
    let homes = quench_runtime::bytecode::unfold::parameter_homes(function);
    if homes.len() != usize::from(function.params) {
        for parameter in 0..function.params {
            if homes
                .binary_search_by_key(&parameter, |&(position, _)| position)
                .is_ok()
            {
                continue;
            }
            let value = stage
                .captured_parameter(source, parameter)
                .ok_or_else(|| format!("an unproven environment parameter {parameter}"))?;
            if rep_of(stage, value)? != Some(Rep::Static) {
                return Err(format!("a dynamic environment parameter {parameter}"));
            }
        }
    }
    Ok(homes)
}
