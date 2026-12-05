//! Where a named store goes (`field_store`): its field's place where the value's kind is one the field holds, or the
//! form a store converts its value to (`converted_store`).

use super::super::{emit, heap, object_emit, print};
use super::*;

impl Emitter<'_, '_> {
    /// Where a named store goes: its field's place, where the value's kind is one the field holds; a
    /// store to a prototype writes a method, a Static fact the build folded (`heap::Facts::methods`).
    pub(super) fn field_store(
        &self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<StoreAt, String> {
        let target = self.store_target(state, instruction)?;
        if matches!(target, Val::Prototype(_)) {
            return Ok(StoreAt::Folded);
        }
        // A replaced prototype is a link of its class's chain, a Static fact (`heap::Facts::protos`).
        if matches!(target, Val::Closure(_))
            && self
                .module
                .program
                .atoms
                .get(instruction.atom_index() as usize)
                == Some("prototype")
        {
            return Ok(StoreAt::Folded);
        }
        if let Some(record) = self.module.analysis.facts.record(&target) {
            return Ok(match self.static_place(record, instruction.atom_index())? {
                Some(place) => StoreAt::Sealed(place),
                None => StoreAt::Folded,
            });
        }
        self.stored_place(state, instruction, &target)
    }

    /// The object a named store writes into: the value of the register `written_object` names, else `this`.
    fn store_target(&self, state: &[Val], instruction: WideInstruction) -> Result<Val, String> {
        match heap::written_object(instruction) {
            Some(register) => kinds::register(state, register),
            None => Ok(self.kinds.this.clone()),
        }
    }

    /// The place a named store writes its value into, in the field `instruction` names on `target`: where the value's
    /// kind is one the field holds (`stores_into`).
    fn stored_place(
        &self,
        state: &[Val],
        instruction: WideInstruction,
        target: &Val,
    ) -> Result<StoreAt, String> {
        let (offset, field) = self.field_of(target, instruction.atom_index())?;
        // A field every write fills with one value the build holds whole (a closure, a text) folds.
        if field.whole() {
            return Ok(StoreAt::Folded);
        }
        let place = object_emit::place(offset, &field)?;
        let value = kinds::register(state, instruction.register_a())?;
        if !stores_into(&value, &field) {
            return Err(format!("a store of {value:?} to a field of {field:?}"));
        }
        Ok(StoreAt::Sealed(place))
    }

    /// The register a named store writes from into a field that holds its value in another form, and that form's
    /// word and representation: an int32, `undefined` or `null` in an int32-or-absent field (`Val::Optional`) is its
    /// word (`closed_code::ABSENT_INT32` where absent), `undefined` or `null` in a `NumberOptional` field NaN, a string
    /// in a field of strings (`Val::Str`) its string value. The store's row reads that word for the register
    /// (`Homes::read`).
    pub(in crate::aot::residual) fn converted_store(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<Option<(usize, ir::Value, Rep)>, String> {
        if !instruction.op().traits().has(Traits::OWN_FIELD_WRITE) {
            return Ok(None);
        }
        let value = kinds::register(state, instruction.register_a())?;
        let int32 = value.held_rank() == Some(kinds::RANK_INT32);
        if !emit::absent(&value) && !(value.string() && value != Val::Str) && !int32 {
            return Ok(None);
        }
        let Some(field) = self.converted_field(state, instruction, int32)? else {
            return Ok(None);
        };
        let register = instruction.register_a();
        let slot = usize::from(register);
        Ok(match field {
            Val::Optional(..) => Some((slot, self.optional_word(slot, &value), Rep::Optional)),
            _ if int32 => None,
            Val::NumberOptional(_) => {
                let held = self.read(slot, &value);
                Some((slot, self.absent_number(held, &value), Rep::Float64))
            }
            Val::Str => {
                let held = self.read(slot, &value);
                let string = print::string(self, held, &value)?;
                Some((slot, string, Rep::Word))
            }
            _ => None,
        })
    }

    /// The field a store of `instruction` writes into, where its object is a class or a union that holds it. An
    /// int32 with no such field is no conversion (`None`), as is a target that holds no fields.
    fn converted_field(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
        int32: bool,
    ) -> Result<Option<Val>, String> {
        let target = self.store_target(state, instruction)?;
        if target.class().is_none() && !matches!(target, Val::Union(..)) {
            return Ok(None);
        }
        match self.field_of(&target, instruction.atom_index()) {
            Ok((_, field)) => Ok(Some(field)),
            Err(_) if int32 => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// The word an int32-or-absent field holds for the register's value at `slot`: an int32 sign-extended,
    /// `undefined` and `null` as the absent word (`closed_code::ABSENT_INT32`).
    fn optional_word(&mut self, slot: usize, value: &Val) -> ir::Value {
        match self.read(slot, value) {
            Held::Number(int32, kinds::RANK_INT32) => code::sign_extended(self.b, int32),
            held => self.absent_optional(held, value),
        }
    }
}

/// Whether a store of `value` into a field of kind `field` holds: the value's rank fits the field's rank, or its kind
/// is the field's, or it is `undefined` or `null` where the field may be absent (`converted_store`).
fn stores_into(value: &Val, field: &Val) -> bool {
    match (value.held_rank(), field.held_rank()) {
        (Some(from), Some(to)) => from <= to,
        (None, None) => {
            (value.is_pointer() && field.is_pointer())
                || (matches!(value, Val::Boolean | Val::Bool(_)) && *field == Val::Boolean)
                || (value.string() && *field == Val::Str)
        }
        // `undefined` or `null` in an int32-or-absent field is its absent word (`converted_store`).
        _ => emit::absent(value) && field.may_be_absent(),
    }
}
