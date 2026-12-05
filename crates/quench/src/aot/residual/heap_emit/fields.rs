//! Where a named read of an object's field is (`field_read`): its place, a value the build folds whole, or the
//! static record of a closure's own fields (`statics`).

use super::super::{heap, object_emit, ops, stdin_lines};
use super::*;

impl Emitter<'_, '_> {
    /// The byte offset and kind of field `atom` of an object of kind `object` (one class, or a union whose classes
    /// keep it at one place).
    pub(in crate::aot::residual) fn field_of(
        &self,
        object: &Val,
        atom: u32,
    ) -> Result<(usize, Val), String> {
        let classes: Vec<u32> = match object {
            Val::Union(classes, _) => classes.to_vec(),
            object => vec![object.class().ok_or("a field of no object")?],
        };
        // A decline names the field.
        self.module
            .analysis
            .field_place(&classes, atom)
            .map_err(|error| {
                format!(
                    "{error} (`{}`)",
                    self.module.program.atoms.get(atom as usize).unwrap_or("?")
                )
            })
    }

    /// Where own field `atom` of closure `function` is in the closure's static record (`statics`): its place where
    /// its kind is a word; `None` where it is a value the build holds whole (a text, a closure), whose stores and
    /// reads fold.
    pub(super) fn static_place(
        &self,
        function: u32,
        atom: u32,
    ) -> Result<Option<sealed::Place>, String> {
        let (index, kind) = self
            .module
            .analysis
            .facts
            .static_field(function, atom)
            .ok_or("a field no store wrote (a closure's, or an intrinsic of Math)")?;
        if kind.whole() {
            return Ok(None);
        }
        object_emit::place(index * heap::FIELD_BYTES, kind).map(Some)
    }

    /// The address of closure `function`'s static record, which holds its own fields (`heap::Facts::statics`) a
    /// word each, where `instruction` is a named field step whose base is that closure: the base's word for
    /// the row (`Homes::read`).
    pub(in crate::aot::residual) fn statics(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<Option<(usize, ir::Value)>, String> {
        if instruction.op().staged() != Some(Decoder::Property) {
            return Ok(None);
        }
        let Some(base) = self.field_base(instruction) else {
            return Ok(None);
        };
        let Some(function) = self
            .module
            .analysis
            .facts
            .record(state.get(base).ok_or("a base past the frame")?)
        else {
            return Ok(None);
        };
        let fields = self
            .module
            .analysis
            .facts
            .statics
            .get(function as usize)
            .map_or(0, Vec::len);
        let record = self.data.cell(
            self.b,
            function,
            fields * heap::FIELD_BYTES,
            self.module.pointer,
        );
        Ok(Some((base, record)))
    }

    /// The home of a named field step's base: a register, or a local (a fused local read) past the registers.
    fn field_base(&self, instruction: WideInstruction) -> Option<usize> {
        let registers = self.registers;
        match heap::field_lookup_if_role(instruction) {
            Some(FieldLookup::Atom { base, .. }) => base
                .register_index()
                .map(usize::from)
                .or_else(|| base.local_index().map(|slot| registers + usize::from(slot))),
            _ => instruction.field_store_register().map(usize::from),
        }
    }

    /// Where a named read of an object's field is: its place, or a method or prototype the build knows
    /// whole (no code), or a host object's value read at the edge (`process.argv.length`).
    pub(super) fn field_read(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<FieldAt, String> {
        let Some(FieldLookup::Atom { atom, base, .. }) = instruction.field_lookup() else {
            return Err("a field read by site".into());
        };
        let result = self.after(pc)?[usize::from(instruction.result_register())].clone();
        if is_code_result(&result) {
            return Ok(FieldAt::Known(None));
        }
        // A field of `this` a store made available is the stored pointer, with no load (`field_cache`).
        if base == FieldBase::THIS && self.fields.available(pc, atom) {
            let var = self.vars.get(self.b, Key::Field(atom));
            let value = self.b.use_var(var);
            return Ok(FieldAt::Known(Some((value, Rep::Word))));
        }
        let slot = stdin_lines::base_slot(instruction, self.registers);
        let kind = match slot {
            Some(slot) => state
                .get(slot)
                .cloned()
                .ok_or("a field base past the frame")?,
            None => self.kinds.this.clone(),
        };
        if let Some(at) = self.line_field(instruction, slot.unwrap_or_default(), &kind, &result)? {
            return Ok(at);
        }
        if let Some(at) = self.folded_field(atom, &kind, &result)? {
            return Ok(at);
        }
        self.object_field(atom, slot, &kind, &result)
    }

    /// A read the analysis folded to a constant or a whole value: a static text's length, an array's length, or an
    /// intrinsic of `Math` no store replaced.
    fn folded_field(
        &mut self,
        atom: u32,
        kind: &Val,
        result: &Val,
    ) -> Result<Option<FieldAt>, String> {
        if let Some(at) = self.text_length(kind, result) {
            return Ok(Some(at));
        }
        if let Some(at) = self.folded_array_length(kind, result)? {
            return Ok(Some(at));
        }
        self.math_field(atom, kind)
    }

    /// A static text's length, where the analysis folded it to one constant (`ops::field`).
    fn text_length(&mut self, kind: &Val, result: &Val) -> Option<FieldAt> {
        let (Val::Text(_), Val::Int(length)) = (kind, result) else {
            return None;
        };
        if length.min != length.max {
            return None;
        }
        let length = code::constant(self.b, ir::types::I32, length.min);
        Some(FieldAt::Known(Some((length, Rep::Int32))))
    }

    /// An array's `length`: a growing array's length word, or a fixed literal's count (`heap::literal_length`). A
    /// union of growing arrays' length is the length word of the record it holds (`heap::field`).
    fn folded_array_length(&mut self, kind: &Val, result: &Val) -> Result<Option<FieldAt>, String> {
        if let (Val::Int(_), Val::Arrays(_)) = (result, kind) {
            return Ok(Some(FieldAt::Sealed(grown_length_place())));
        }
        let (Val::Length(bound), Val::Array(..)) = (result, kind) else {
            return Ok(None);
        };
        let site = bound.site;
        if self.module.analysis.facts.grown(site).is_some() {
            return Ok(Some(FieldAt::Sealed(grown_length_place())));
        }
        let analysis = &self.module.analysis;
        let length = heap::literal_length(&analysis.bodies, &analysis.facts, site)
            .ok_or("a length of no array literal")?;
        let length = code::constant(self.b, ir::types::I32, length as i64);
        Ok(Some(FieldAt::Known(Some((length, Rep::Int32)))))
    }

    /// An intrinsic of `Math` no store replaced: a constant's Number, or a function the build holds whole (no code).
    fn math_field(&mut self, atom: u32, kind: &Val) -> Result<Option<FieldAt>, String> {
        let facts = &self.module.analysis.facts;
        let replaced = facts
            .record(kind)
            .is_some_and(|record| facts.static_field(record, atom).is_some());
        if *kind != Val::Math || replaced {
            return Ok(None);
        }
        let name = self.module.program.atoms.get(atom as usize);
        let read = match ops::MATH_CONSTANTS
            .iter()
            .find(|(constant, _)| Some(*constant) == name)
        {
            Some((_, number)) => Some((code::number(self.b, *number), Rep::Float64)),
            None if name.and_then(ops::math_intrinsic).is_some() => None,
            None => return Err(format!("the intrinsic {name:?} of Math")),
        };
        Ok(Some(FieldAt::Known(read)))
    }

    /// The read of a field of an object, a record or a bare value: a closure's static place, the argument count of
    /// a bare value, `undefined` where the class lacks the field, a union's absent read, or the int32 a plain object's
    /// field always holds (`singleton_field`).
    fn object_field(
        &mut self,
        atom: u32,
        slot: Option<usize>,
        kind: &Val,
        result: &Val,
    ) -> Result<FieldAt, String> {
        if let Some(record) = self.module.analysis.facts.record(kind) {
            return Ok(match self.static_place(record, atom)? {
                Some(place) => FieldAt::Sealed(place),
                None => FieldAt::Known(None),
            });
        }
        if let Some(at) = self.bare_read(kind, result) {
            return Ok(at);
        }
        // A field the object's class lacks reads `undefined` (`heap::load_field`): Static, no load.
        if *result == Val::Undefined
            && kind
                .class()
                .is_some_and(|class| self.module.analysis.facts.field(class, atom).is_none())
        {
            return Ok(FieldAt::Known(None));
        }
        if let Some(read) = self.absent_union_read(kind, slot, result, atom)? {
            return Ok(FieldAt::Known(Some(read)));
        }
        if let Some(value) = self.singleton_field(kind, result) {
            return Ok(FieldAt::Known(Some((value, Rep::Int32))));
        }
        let (offset, field) = self.field_of(kind, atom)?;
        // A field every write fills with one value the build holds whole folds, as its stores do.
        if field.whole() {
            return Ok(FieldAt::Known(None));
        }
        Ok(FieldAt::Sealed(object_emit::place(offset, &field)?))
    }

    /// A field of a value no class describes (neither an object nor a union): the argument count, where the read's
    /// result is an int (`Edge::ArgumentCount`).
    fn bare_read(&mut self, kind: &Val, result: &Val) -> Option<FieldAt> {
        if kind.class().is_some() || matches!(kind, Val::Union(..)) {
            return None;
        }
        Some(FieldAt::Known(match result {
            Val::Int(_) => Some((self.edge_call(Edge::ArgumentCount, &[])[0], Rep::Int32)),
            _ => None,
        }))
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
}

/// Whether a field read's result is code or a value the build holds whole (a closure, a method, a prototype, a
/// stack or a join of the build): such a read needs no place.
fn is_code_result(result: &Val) -> bool {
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

/// The place of a growing array's length word (`heap::GROWN_LENGTH`), an int32.
fn grown_length_place() -> sealed::Place {
    sealed::Place::word(heap::GROWN_LENGTH, sealed::Held::Int32)
}
