//! Representation decisions shared by registers, fields and captured cells.
use super::{Builder, Rep, closed_code as code, ir, text_word};
use quench_runtime::staged::closed_numbers::NumberHeld;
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
    if closure(stage, slot).is_some()
        || stage.host_value(slot).is_some()
        || stage.realm_held(slot)
        || methods_alone(stage, slot)
    {
        return Ok(Some(Rep::Static));
    }
    if let Some(rep) = scalar(slot) {
        return Ok(Some(rep));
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

/// Whether `slot` is a function's prototype object whose every field holds a value the build holds whole (its
/// methods, constants): no word keeps it, its reads fold by fact and its stores fold. A field holding the object
/// itself, or any other word, keeps it a record.
fn methods_alone(stage: &Abstract, slot: Slot) -> bool {
    let sites = stage.sites(slot.value);
    stage.prototype_object(slot)
        && sites.iter().all(|&site| {
            stage.cells_of(site).all(|(_, value)| {
                let own = stage.sites(value.value).iter().any(|named| sites.contains(named));
                !own && matches!(rep_of(stage, value), Ok(None | Some(Rep::Static)))
            })
        })
}

/// A dynamic Number or `undefined`: an int32-or-absent word where its Number side is proved an int32
/// (`Rep::Optional`), else a Number-or-undefined binary64 (`Rep::MaybeNumber`).
pub fn optional() -> Type {
    Type::NUMBER.join(Type::language(ValueType::Undefined))
}

fn scalar(slot: Slot) -> Option<Rep> {
    if let Some(held) = slot.number_held() {
        return Some(held.into());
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
/// contributes no runtime storage constraint. A Number joined with `undefined` is an int32-or-absent word where
/// both sides are int32s, else a Number-or-undefined binary64.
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
        (
            Some(Rep::Int32 | Rep::Float64 | Rep::Optional | Rep::MaybeNumber),
            Some(Rep::Int32 | Rep::Float64 | Rep::Optional | Rep::MaybeNumber),
        ) => Some(Rep::MaybeNumber),
        (Some(a), Some(b)) => return Err(format!("a register holds both {a:?} and {b:?}")),
    })
}

/// Whether the solve proves the value it holds in `slot` an int32, the proof `rep_of` takes.
pub fn int32_slot(slot: Slot) -> bool {
    slot.number_held() == Some(NumberHeld::Int32)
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

impl From<NumberHeld> for Rep {
    fn from(held: NumberHeld) -> Self {
        match held {
            NumberHeld::Int32 => Self::Int32,
            NumberHeld::Float64 => Self::Float64,
            NumberHeld::Optional => Self::Optional,
            NumberHeld::MaybeNumber => Self::MaybeNumber,
        }
    }
}

/// `value` of representation `rep` as a home of representation `home` keeps it: an int32 widened, a binary64
/// narrowed, either as the int32-or-`undefined` word, that word as a Number, `undefined`'s or `null`'s word as its
/// absent int32; any of them as the Number-or-undefined binary64, which a binary64 is unchanged (a binary64 value is
/// never `ValueLayout::UNDEFINED_NUMBER`: every read of a Number-or-undefined as a Number turns it into NaN), and
/// that binary64 as its Number. A narrowed value is read only where the solve proves it an int32, so the truncation
/// is exact. `Err` names a home a value of another class reaches.
pub fn convert(builder: &mut Builder<'_>, value: ir::Value, rep: Rep, home: Rep) -> Result<ir::Value, Rep> {
    Ok(match (rep, home) {
        (rep, home) if rep == home => value,
        (Rep::Int32, Rep::Float64) => code::widen(builder, value),
        (Rep::Float64, Rep::Int32) => code::narrow(builder, value),
        (Rep::Int32, Rep::Optional) => code::optional_of_int32(builder, value),
        (Rep::Float64, Rep::Optional) => code::optional_of_number(builder, value),
        (Rep::Optional, Rep::Float64) => code::optional_number(builder, value),
        (Rep::Optional, Rep::Int32) => {
            let number = code::optional_number(builder, value);
            code::narrow(builder, number)
        }
        (Rep::Word, Rep::Optional) => code::optional_of_absent(builder, value),
        (Rep::Int32, Rep::MaybeNumber) => code::widen(builder, value),
        (Rep::Float64, Rep::MaybeNumber) => value,
        (Rep::Optional, Rep::MaybeNumber) => code::maybe_of_optional(builder, value),
        (Rep::Word, Rep::MaybeNumber) => code::maybe_of_absent(builder, value),
        // A Number side the solve proves an int32 holds no NaN, so every NaN is an absent value.
        (Rep::MaybeNumber, Rep::Optional) => code::optional_of_number(builder, value),
        (Rep::MaybeNumber, Rep::Float64) => code::maybe_number(builder, value),
        (Rep::MaybeNumber, Rep::Int32) => {
            let number = code::maybe_number(builder, value);
            code::narrow(builder, number)
        }
        (_, home) => return Err(home),
    })
}
