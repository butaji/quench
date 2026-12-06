//! The named field reads and stores of a residual function: each field's place in its object, or the value the build
//! holds for it, and the conversions a store makes to the form its field holds.
use super::*;

impl Emitter<'_, '_> {
    /// Where a named read of an object's field is: its place, or a method or prototype the build knows
    /// whole (no code), or a host object's value read at the edge (`process.argv.length`).
    pub(in crate::aot::residual) fn field_read(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<FieldAt, String> {
        let Some(FieldLookup::Atom { atom, base, .. }) = instruction.field_lookup() else {
            return Err("a field read by site".into());
        };
        let result = self.after(pc)?[usize::from(instruction.result_register())].clone();
        if whole_result(&result) {
            return Ok(FieldAt::Known(None));
        }
        if base == FieldBase::THIS {
            if let Some(at) = self.available_this_field(pc, atom) {
                return Ok(at);
            }
        }
        let slot = super::stdin_lines::base_slot(instruction, self.registers);
        let kind = self.base_kind(state, slot)?;
        if let Some(at) = self.line_field(instruction, slot.unwrap_or_default(), &kind, &result)? {
            return Ok(at);
        }
        if let Some(at) = self.known_field_read(atom, &kind, &result)? {
            return Ok(at);
        }
        if let Some(read) = self.absent_union_read(&kind, slot, &result, atom)? {
            return Ok(FieldAt::Known(Some(read)));
        }
        if let Some(value) = self.singleton_field(&kind, &result) {
            return Ok(FieldAt::Known(Some((value, Rep::Int32))));
        }
        self.placed_field(&kind, atom)
    }

    /// A field of `this` a store made available: the stored pointer, with no load (`field_cache`).
    fn available_this_field(&mut self, pc: usize, atom: u32) -> Option<FieldAt> {
        if !self.fields.available(pc, atom) {
            return None;
        }
        let var = self.vars.get(self.b, Key::Field(atom));
        let value = self.b.use_var(var);
        Some(FieldAt::Known(Some((value, Rep::Word))))
    }

    /// The kind of the object a named read's base holds: the local or register `slot` (a fused local read), else `this`.
    fn base_kind(&self, state: &[Val], slot: Option<usize>) -> Result<Val, String> {
        match slot {
            Some(slot) => state
                .get(slot)
                .cloned()
                .ok_or_else(|| "a field base past the frame".into()),
            None => Ok(self.kinds.this.clone()),
        }
    }

    /// The place of field `atom` of an object of `kind`, where the field is one a store writes: a field every write fills
    /// with one value the build holds whole folds, as its stores do.
    fn placed_field(&mut self, kind: &Val, atom: u32) -> Result<FieldAt, String> {
        let (offset, field) = self.field_of(kind, atom)?;
        if field.whole() {
            return Ok(FieldAt::Known(None));
        }
        Ok(FieldAt::Sealed(super::object_emit::place(offset, &field)?))
    }

    /// A read the kinds decide whole, given the read's `result`: a length, `Math`'s constants, the own field of a closure
    /// or an intrinsic, or an absent field; `None` where the read takes a place (`field_read`).
    fn known_field_read(
        &mut self,
        atom: u32,
        kind: &Val,
        result: &Val,
    ) -> Result<Option<FieldAt>, String> {
        if let Some(at) = self.length_read(kind, result)? {
            return Ok(Some(at));
        }
        if let Some(at) = self.math_read(atom, kind)? {
            return Ok(Some(at));
        }
        if let Some(at) = self.static_read(atom, kind)? {
            return Ok(Some(at));
        }
        Ok(self.unclassed_or_absent_read(atom, kind, result))
    }

    /// The length an array or text read gives, where the kinds fix it: a text's folded length, a union of growing arrays'
    /// or a growing array's record's length word, or a literal's count of words.
    fn length_read(&mut self, kind: &Val, result: &Val) -> Result<Option<FieldAt>, String> {
        Ok(match (kind, result) {
            (Val::Text(_), Val::Int(length)) if length.min == length.max => {
                let length = code::constant(self.b, ir::types::I32, length.min);
                Some(FieldAt::Known(Some((length, Rep::Int32))))
            }
            (Val::Arrays(_), Val::Int(_)) => Some(FieldAt::Sealed(sealed::Place::word(
                super::heap::GROWN_LENGTH,
                sealed::Held::Int32,
            ))),
            (Val::Array(..), Val::Length(bound)) => Some(self.array_literal_length(bound.site)?),
            _ => None,
        })
    }

    /// The length of the array literal at `site`: a growing array's record holds it, a fixed literal's is its count
    /// of words (`heap::literal_length`), a constant.
    fn array_literal_length(&mut self, site: (u32, u32)) -> Result<FieldAt, String> {
        if self.module.analysis.facts.grown(site).is_some() {
            return Ok(FieldAt::Sealed(sealed::Place::word(
                super::heap::GROWN_LENGTH,
                sealed::Held::Int32,
            )));
        }
        let analysis = &self.module.analysis;
        let length = super::heap::literal_length(&analysis.bodies, &analysis.facts, site)
            .ok_or("a length of no array literal")?;
        let length = code::constant(self.b, ir::types::I32, length as i64);
        Ok(FieldAt::Known(Some((length, Rep::Int32))))
    }

    /// `Math`'s own field `atom`, where no store replaced it: a constant's Number, or a function the build holds whole.
    fn math_read(&mut self, atom: u32, kind: &Val) -> Result<Option<FieldAt>, String> {
        let replaced = |record| {
            self.module
                .analysis
                .facts
                .static_field(record, atom)
                .is_some()
        };
        if *kind != Val::Math
            || self
                .module
                .analysis
                .facts
                .record(kind)
                .is_some_and(replaced)
        {
            return Ok(None);
        }
        let name = self.module.program.atoms.get(atom as usize);
        let read = match super::ops::MATH_CONSTANTS
            .iter()
            .find(|(constant, _)| Some(*constant) == name)
        {
            Some((_, number)) => Some((code::number(self.b, *number), Rep::Float64)),
            None if name.and_then(super::ops::math_intrinsic).is_some() => None,
            None => return Err(format!("the intrinsic {name:?} of Math")),
        };
        Ok(Some(FieldAt::Known(read)))
    }

    /// The own field `atom` of a closure, `Math` or an intrinsic constructor, read from its static record (`Facts::statics`).
    fn static_read(&mut self, atom: u32, kind: &Val) -> Result<Option<FieldAt>, String> {
        let Some(record) = self.module.analysis.facts.record(kind) else {
            return Ok(None);
        };
        Ok(Some(match self.static_place(record, atom)? {
            Some(place) => FieldAt::Sealed(place),
            None => FieldAt::Known(None),
        }))
    }

    /// A read of a value with no class: the argument count where the result is an int32, else no code. A field the
    /// object's class lacks reads `undefined` (`heap::load_field`), so it takes no load.
    fn unclassed_or_absent_read(&mut self, atom: u32, kind: &Val, result: &Val) -> Option<FieldAt> {
        if kind.class().is_none() && !matches!(kind, Val::Union(..)) {
            return Some(FieldAt::Known(match result {
                Val::Int(_) => Some((self.edge_call(Edge::ArgumentCount, &[])[0], Rep::Int32)),
                _ => None,
            }));
        }
        if *result == Val::Undefined
            && kind
                .class()
                .is_some_and(|class| self.module.analysis.facts.field(class, atom).is_none())
        {
            return Some(FieldAt::Known(None));
        }
        None
    }

    /// The integer a read of a field of a plain object gives where the read's `result` is one integer: the field's kind
    /// joins every store of its class (`Facts::classes`), so each store writes that integer, and an object (not `null`)
    /// cannot throw the read, so the read needs no load.
    fn singleton_field(&mut self, kind: &Val, result: &Val) -> Option<ir::Value> {
        let (Val::Object(_), Val::Int(range)) = (kind, result) else {
            return None;
        };
        if range.min != range.max {
            return None;
        }
        let value = i32::try_from(range.min).ok()?;
        Some(code::constant(self.b, ir::types::I32, i64::from(value)))
    }

    /// Where a named store goes: its field's place, where the value's kind is one the field holds; a
    /// store to a prototype writes a method, a Static fact the build folded (`heap::Facts::methods`).
    pub(super) fn field_store(
        &self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<StoreAt, String> {
        let target = match super::heap::written_object(instruction) {
            Some(register) => kinds::register(state, register)?,
            None => self.kinds.this.clone(),
        };
        if let Some(at) = self.folded_or_static_store(&target, instruction)? {
            return Ok(at);
        }
        let (offset, field) = self.field_of(&target, instruction.atom_index())?;
        // A field every write fills with one value the build holds whole (a closure, a text) folds.
        if field.whole() {
            return Ok(StoreAt::Folded);
        }
        let place = super::object_emit::place(offset, &field)?;
        let value = kinds::register(state, instruction.register_a())?;
        if !store_fits(&value, &field) {
            return Err(format!("a store of {value:?} to a field of {field:?}"));
        }
        Ok(StoreAt::Sealed(place))
    }

    /// The store of a target the build holds as a fact rather than a place: a prototype's or a replaced prototype's (a
    /// closure's `prototype`) folds into the chain (`heap::Facts::methods`, `heap::Facts::protos`); the own field of a
    /// closure, `Math` or an intrinsic is its static record's place (`heap::Facts::statics`), else no place (`None`).
    fn folded_or_static_store(
        &self,
        target: &Val,
        instruction: WideInstruction,
    ) -> Result<Option<StoreAt>, String> {
        let replaced_prototype = matches!(target, Val::Closure(_))
            && self
                .module
                .program
                .atoms
                .get(instruction.atom_index() as usize)
                == Some("prototype");
        if matches!(target, Val::Prototype(_)) || replaced_prototype {
            return Ok(Some(StoreAt::Folded));
        }
        let Some(record) = self.module.analysis.facts.record(target) else {
            return Ok(None);
        };
        Ok(Some(
            match self.static_place(record, instruction.atom_index())? {
                Some(place) => StoreAt::Sealed(place),
                None => StoreAt::Folded,
            },
        ))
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
        if !super::emit::absent(&value)
            && !(value.string() && value != Val::Str)
            && !int32
            && !one_closure(&value)
        {
            return Ok(None);
        }
        let Some(field) = self.converted_field(state, instruction, int32)? else {
            return Ok(None);
        };
        let slot = usize::from(instruction.register_a());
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
            Val::Optional(..) => Some((self.optional_word(slot, value), Rep::Optional)),
            _ if value.held_rank() == Some(kinds::RANK_INT32) => None,
            Val::NumberOptional(_) => {
                let held = self.read(slot, value);
                Some((self.absent_number(held, value), Rep::Float64))
            }
            Val::Str => {
                let held = self.read(slot, value);
                Some((super::print::string(self, held, value)?, Rep::Word))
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
                let word = super::register_emit::UNDEFINED_WORD;
                Some((code::constant(self.b, self.module.pointer, word), Rep::Word))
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
        let target = match super::heap::written_object(instruction) {
            Some(register) => kinds::register(state, register)?,
            None => self.kinds.this.clone(),
        };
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

/// Whether a read's `result` is a value the build holds whole (a closure, a method, or an array's push, pop or join): its
/// read takes no code.
fn whole_result(result: &Val) -> bool {
    matches!(
        result,
        Val::Closure(_)
            | Val::Invoke(_)
            | Val::Apply(_)
            | Val::Prototype(_)
            | Val::Method(_)
            | Val::Push(_)
            | Val::Pop(_)
            | Val::Join(_)
    )
}

/// Whether a store of `value` fits a field of kind `field`: a word held as a rank fits a field of a rank at least as wide,
/// a value held as no rank fits a field that holds it as a pointer, `undefined`, a closure set, a boolean or a text, and
/// `undefined` or `null` fit an int32-or-absent field as its absent word (`converted_store`).
fn store_fits(value: &Val, field: &Val) -> bool {
    match (value.held_rank(), field.held_rank()) {
        (Some(from), Some(to)) => from <= to,
        (None, None) => unranked_fits(value, field),
        _ => super::emit::absent(value) && field.may_be_absent(),
    }
}

/// Whether a value held as no rank fits a field of kind `field` (`store_fits`).
fn unranked_fits(value: &Val, field: &Val) -> bool {
    (value.is_pointer() && field.is_pointer())
        || (*value == Val::Undefined && field.holds_undefined())
        || (one_closure(value) && matches!(field, Val::Closures(..)))
        || (matches!(value, Val::Boolean | Val::Bool(_)) && *field == Val::Boolean)
        || (value.string() && *field == Val::Str)
}

/// Whether `value` is one closure, plain or bound, which a field of a closure set holds as its tagged word.
fn one_closure(value: &Val) -> bool {
    matches!(value, Val::Closure(_) | Val::Bound(_))
}
