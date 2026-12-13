//! The named stores of a residual function's objects (`heap_emit`): a store writes its value's word at the field's place,
//! or folds where the field holds the value whole; a value held in another form (an integer, a string, a closure, an
//! absent value) is converted to the field's form first (`converted_store`).
use super::super::emit::{Emitter, Held};
use super::super::kinds::{self, Val};
use quench_layers::engine::closed::{Rep, StoreAt};
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::{Traits, WideInstruction};

/// Whether `value` is one closure, plain or bound, which a field of a closure set holds as its tagged word.
fn one_closure(value: &Val) -> bool {
    matches!(value, Val::Closure(_) | Val::Bound(_))
}

/// Whether a store of `value` into a field of `field` writes a word the field holds, as it is or in the field's form
/// (`Emitter::converted_store`).
fn field_holds(value: &Val, field: &Val) -> bool {
    if matches!(field, Val::Dynamic(..)) {
        // Boxed (`dynamic`).
        return super::super::dynamic::boxable(value);
    }
    match (value.held_rank(), field.held_rank()) {
        // An integer in a field of int32s is its checked int32.
        (Some(from), Some(to)) => {
            from <= to || matches!((value, field), (Val::Integer(_), Val::Int(_)))
        }
        (None, None) => word_holds(value, field),
        // `undefined` or `null` in an int32-or-absent field is its absent word.
        _ => super::super::emit::absent(value) && field.may_be_absent(),
    }
}

/// Whether a field of words of `field` holds a value of `value`, a word too: a pointer, `undefined` in a field that
/// holds it, one closure in a closure set, a boolean, a string as a string value.
fn word_holds(value: &Val, field: &Val) -> bool {
    (value.is_pointer() && field.is_pointer())
        || (*value == Val::Undefined && field.holds_undefined())
        || (one_closure(value) && matches!(field, Val::Closures(..)))
        || (matches!(value, Val::Boolean | Val::Bool(_)) && *field == Val::Boolean)
        || (value.string() && *field == Val::Str)
}

impl Emitter<'_, '_> {
    /// Where a named store goes: its field's place, where the value's kind is one the field holds; a
    /// store to a prototype writes a method, a Static fact the build folded (`heap::Facts::methods`).
    pub(super) fn field_store(
        &self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<StoreAt, String> {
        let target = self.written_target(state, instruction)?;
        let value = kinds::register(state, instruction.register_a())?;
        self.store_at(&target, instruction.atom_index(), &value)
    }

    /// The object a named store writes: its register's, or `this`.
    fn written_target(&self, state: &[Val], instruction: WideInstruction) -> Result<Val, String> {
        match super::super::heap::written_object(instruction) {
            Some(register) => kinds::register(state, register),
            None => Ok(self.kinds.this),
        }
    }

    /// Where a store of `value` to field `atom` of `target` goes (`field_store`): a named store's, or an indexed
    /// store's whose key names the field (`ops::keyed`).
    pub(in crate::aot::residual) fn store_at(
        &self,
        target: &Val,
        atom: u32,
        value: &Val,
    ) -> Result<StoreAt, String> {
        if let Some(at) = self.static_store(target, atom)? {
            return Ok(at);
        }
        let (offset, field) = self.field_of(target, atom)?;
        // A field every write fills with one value the build holds whole (a closure, a text) folds.
        if field.whole() {
            return Ok(StoreAt::Folded);
        }
        let place = super::super::object_emit::property_place(offset, &field, atom)?;
        let holds = field_holds(value, &field);
        if !holds {
            return Err(format!("a store of {value:?} to a field of {field:?}"));
        }
        Ok(StoreAt::Sealed(place))
    }

    /// The store a static fact decides, where it has one: a store to a prototype writes a method (`heap::Facts::methods`),
    /// a replaced prototype is a link of its class's chain (`heap::Facts::protos`), and a closure's own field is its
    /// static record's place, folded where the field holds a value whole.
    fn static_store(&self, target: &Val, atom: u32) -> Result<Option<StoreAt>, String> {
        if matches!(target, Val::Prototype(_)) {
            return Ok(Some(StoreAt::Folded));
        }
        if matches!(target, Val::Closure(_))
            && self.module.program.atoms.get(atom as usize) == Some("prototype")
        {
            return Ok(Some(StoreAt::Folded));
        }
        let Some(record) = self.module.analysis.facts.record(target) else {
            return Ok(None);
        };
        Ok(Some(match self.static_place(record, atom)? {
            Some(place) => StoreAt::Sealed(place),
            None => StoreAt::Folded,
        }))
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
        let target = self.written_target(state, instruction)?;
        self.converted_write(
            state,
            (&target, instruction.atom_index()),
            instruction.register_a(),
        )
    }

    /// The converted word of a store of register `value` to field `atom` of `target` (`converted_store`): a named
    /// store's, or an indexed store's whose key names the field (`ops::keyed`).
    pub(in crate::aot::residual) fn converted_write(
        &mut self,
        state: &[Val],
        (target, atom): (&Val, u32),
        value: quench_runtime::bytecode::Register,
    ) -> Result<Option<(usize, ir::Value, Rep)>, String> {
        let slot = usize::from(value);
        let value = kinds::register(state, value)?;
        // An int32 or an integer may go to a field that holds the other form (`heap::held_integer`).
        let integer =
            value.held_rank() == Some(kinds::RANK_INT32) || matches!(value, Val::Integer(_));
        if !super::super::emit::absent(&value)
            && !(value.string() && value != Val::Str)
            && !integer
            && !one_closure(&value)
            && !self.context().facts.run.lattice.boxes()
        {
            return Ok(None);
        }
        let Some(field) = self.converted_field(target, atom, integer)? else {
            return Ok(None);
        };
        Ok(self
            .converted_word(slot, &value, &field)?
            .map(|(word, rep)| (slot, word, rep)))
    }

    /// The word and representation the register's `value` at `slot` takes in a field of kind `field` that holds it in
    /// another form (`converted_store`); `None` where the field holds the value as the register does.
    fn converted_word(
        &mut self,
        slot: usize,
        value: &Val,
        field: &Val,
    ) -> Result<Option<(ir::Value, Rep)>, String> {
        Ok(match field {
            Val::Dynamic(..) => Some((self.boxed_slot(slot, value)?, Rep::Word)),
            Val::Optional(..) => Some((self.optional_word(slot, value), Rep::Optional)),
            Val::Int(_) if matches!(value, Val::Integer(_)) => {
                Some((self.checked_int32(slot, value)?, Rep::Int32))
            }
            _ if value.held_rank() == Some(kinds::RANK_INT32) => None,
            Val::NumberOptional(_) => {
                let held = self.read(slot, value);
                Some((self.absent_number(held, value), Rep::Float64))
            }
            Val::Str => {
                let held = self.read(slot, value);
                Some((super::super::print::string(self, held, value)?, Rep::Word))
            }
            // One closure in a field of a closure set is the set's word for it (`Emitter::conform`).
            Val::Closures(..) if one_closure(value) => {
                let held = self.read(slot, value);
                let Held::Pointer(word) = self.conform(held, value, field)? else {
                    return Err(format!("{value:?} held as no closure set word"));
                };
                Some((word, Rep::Word))
            }
            _ if *value == Val::Undefined && field.holds_undefined() => {
                let word = super::super::register_emit::UNDEFINED_WORD;
                Some((code::constant(self.b, self.module.pointer, word), Rep::Word))
            }
            _ => None,
        })
    }

    /// Field `atom` of `target` a store writes into, where the object is a class or a union that holds it. An int32
    /// with no such field is no conversion (`None`), as is a target that holds no fields.
    fn converted_field(
        &mut self,
        target: &Val,
        atom: u32,
        int32: bool,
    ) -> Result<Option<Val>, String> {
        if target.class().is_none() && !matches!(target, Val::Union(..)) {
            return Ok(None);
        }
        match self.field_of(target, atom) {
            Ok((_, field)) => Ok(Some(field)),
            Err(_) if int32 => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// The int32 a field of int32s holds the `Integer` at `slot` as (`heap::held_integer`). A value no int32 holds
    /// exactly (past int32, or `-0`, whose IEEE bits differ from `+0`'s) restarts the run as the engine's
    /// (`fallback`): the field's readers rely on its int32s.
    fn checked_int32(&mut self, slot: usize, value: &Val) -> Result<ir::Value, String> {
        let Held::Number(number, kinds::RANK_NUMBER) = self.read(slot, value) else {
            return Err(format!(
                "an integer field store of {value:?} held as no binary64"
            ));
        };
        Ok(self.int32_or_restart(number))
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
