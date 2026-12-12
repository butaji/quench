//! The named reads of a residual function's objects (`heap_emit`): a field read is the place its base's kind gives,
//! or the value the build holds whole for it, and each rule of `field_read` is one way the read's facts decide it.
use super::super::emit::{Emitter, Held};
use super::super::kinds::Val;
use super::super::lower::{Edge, Key};
use quench_layers::engine::closed::{FieldAt, Rep};
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::{Decoder, FieldBase, FieldLookup, WideInstruction};
use quench_runtime::staged::{residual_word as word, sealed};

/// A named read once its base's kind is known: the atom it reads, the value the read gives (`result`), the base's slot
/// in the frame (`None` for `this`) and the base's kind.
pub(super) struct NamedRead {
    atom: u32,
    result: Val,
    slot: Option<usize>,
    kind: Val,
}

/// Whether a read that gives `result` needs no code: a closure, a method, or another value the build holds whole.
fn known_whole(result: &Val) -> bool {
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
            | Val::FromCharCode
            | Val::Matcher(_)
            | Val::Builtin(_)
    )
}

/// The place of a grown array's length word (`heap::GROWN_LENGTH`), an int32.
fn grown_length() -> FieldAt {
    FieldAt::Sealed(sealed::Place::word(
        super::super::heap::GROWN_LENGTH,
        sealed::Held::Int32,
    ))
}

impl Emitter<'_, '_> {
    /// The byte offset and kind of field `atom` of an object of kind `object` (one class, or a union whose classes
    /// keep it at one place).
    pub(in crate::aot::residual) fn field_of(
        &self,
        object: &Val,
        atom: u32,
    ) -> Result<(usize, Val), String> {
        let classes: Vec<u32> = match object {
            Val::Union(classes, _) => classes.get().to_vec(),
            object => vec![
                object
                    .class()
                    .ok_or_else(|| format!("a field of {object:?}, no object"))?,
            ],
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
        super::super::object_emit::place(index * super::super::heap::FIELD_BYTES, kind).map(Some)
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
        let Some(base) = self.base_register(instruction) else {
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
            fields * super::super::heap::FIELD_BYTES,
            self.module.pointer,
        );
        Ok(Some((base, record)))
    }

    /// The base register of a named step: its register, or a local (a fused local read) past the registers.
    fn base_register(&self, instruction: WideInstruction) -> Option<usize> {
        match super::super::heap::field_lookup_if_role(instruction) {
            Some(FieldLookup::Atom { base, .. }) => {
                base.register_index().map(usize::from).or_else(|| {
                    base.local_index()
                        .map(|slot| self.registers + usize::from(slot))
                })
            }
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
        let result = self.after(pc)?[usize::from(instruction.result_register())];
        if known_whole(&result) {
            return Ok(FieldAt::Known(None));
        }
        // A field of `this` a store made available is the stored pointer, with no load (`field_cache`).
        if base == FieldBase::THIS && self.fields.available(pc, atom) {
            let var = self.vars.get(self.b, Key::Field(atom));
            let value = self.b.use_var(var);
            return Ok(FieldAt::Known(Some((value, Rep::Word))));
        }
        let read = self.named_read(state, instruction, atom, result)?;
        if let Some(at) = self.probed_read(&read)? {
            return Ok(at);
        }
        if let Some(at) = self.value_read(instruction, &read)? {
            return Ok(at);
        }
        if let Some(at) = self.shape_read(&read)? {
            return Ok(at);
        }
        self.object_read(&read)
    }

    /// Where an indexed read whose key names field `atom` (`ops::keyed`) is: the object read of that field, as a named
    /// read of the base register's object finds it (`object_read`).
    pub(super) fn keyed_read(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
        atom: u32,
    ) -> Result<FieldAt, String> {
        let result = self.after(pc)?[usize::from(instruction.result_register())];
        if known_whole(&result) {
            return Ok(FieldAt::Known(None));
        }
        let base = instruction.operand_b().register_index();
        let slot = usize::from(base.ok_or("a table read of no base register")?);
        let kind = *state.get(slot).ok_or("a table base past the frame")?;
        self.object_read(&NamedRead {
            atom,
            result,
            slot: Some(slot),
            kind,
        })
    }

    /// The read's base: its slot in the frame (a register or a local, `stdin_lines::base_slot`) and its kind, which is
    /// `this`'s kind where the base is `this`.
    fn named_read(
        &self,
        state: &[Val],
        instruction: WideInstruction,
        atom: u32,
        result: Val,
    ) -> Result<NamedRead, String> {
        let slot = super::super::stdin_lines::base_slot(instruction, self.registers);
        let kind = match slot {
            Some(slot) => state
                .get(slot)
                .cloned()
                .ok_or("a field base past the frame")?,
            None => self.kinds.this,
        };
        Ok(NamedRead {
            atom,
            result,
            slot,
            kind,
        })
    }

    /// A read of a dynamic word that its tag or nullishness decides: whether it holds a string (`Val::StringProbe`),
    /// or `undefined` where a primitive's absent field is read (`ops::absent_from_primitive`), each once the word
    /// holds no nullish.
    fn probed_read(&mut self, read: &NamedRead) -> Result<Option<FieldAt>, String> {
        let (Val::Dynamic(..), Some(slot)) = (&read.kind, read.slot) else {
            return Ok(None);
        };
        match &read.result {
            Val::StringProbe(_) => {
                self.non_nullish(slot, &read.kind)?;
                let Held::Pointer(boxed) = self.read(slot, &read.kind) else {
                    return Err("a dynamic word held as no word".into());
                };
                let string = word::is_tagged(code::scalar_machine(self.b), boxed, word::STRING_TAG);
                Ok(Some(FieldAt::Known(Some((string, Rep::Byte)))))
            }
            Val::Undefined => {
                self.non_nullish(slot, &read.kind)?;
                Ok(Some(FieldAt::Known(None)))
            }
            _ => Ok(None),
        }
    }

    /// A read the stdin line or a string's value decides: a line's field (`stdin_lines::line_field`), a run-time
    /// string's length and methods (`ops::string_field`), a byte row's length, or a Static text's folded length.
    fn value_read(
        &mut self,
        instruction: WideInstruction,
        read: &NamedRead,
    ) -> Result<Option<FieldAt>, String> {
        if let Some(at) = self.line_field(
            instruction,
            read.slot.unwrap_or_default(),
            &read.kind,
            &read.result,
        )? {
            return Ok(Some(at));
        }
        // A run-time string's length, and its methods, which the build holds whole (`ops::string_field`).
        if read.kind.string_value() {
            let length = match read.result {
                Val::Int(_) => Some((
                    self.string_length(read.slot.ok_or("a length of this")?, &read.kind)?,
                    Rep::Int32,
                )),
                _ => None,
            };
            return Ok(Some(FieldAt::Known(length)));
        }
        self.length_read(read)
    }

    /// The length of a byte row's string (the count the row holds) or of a Static text (the constant the analysis folded).
    fn length_read(&mut self, read: &NamedRead) -> Result<Option<FieldAt>, String> {
        if let (Val::Bytes, Val::Int(_), Some(slot)) = (&read.kind, &read.result, read.slot) {
            let Held::Bytes(_, count) = self.read(slot, &read.kind) else {
                return Err("a length of no edge row's string".into());
            };
            return Ok(Some(FieldAt::Known(Some((
                code::count(self.b, count),
                Rep::Int32,
            )))));
        }
        // A Static text's length is the constant the analysis folded (`ops::field`).
        if let (Val::Text(_), Val::Int(length)) = (&read.kind, &read.result) {
            if length.min == length.max {
                let length = code::constant(self.b, ir::types::I32, length.min);
                return Ok(Some(FieldAt::Known(Some((length, Rep::Int32)))));
            }
        }
        Ok(None)
    }

    /// The length of an array: a growing array's record holds it (`grown_length`); a fixed literal's is its
    /// count, Static. A union of growing arrays' length is the length word of the record it holds (`heap::field`).
    fn shape_read(&mut self, read: &NamedRead) -> Result<Option<FieldAt>, String> {
        if let (Val::Int(_), Val::Arrays(_)) = (&read.result, &read.kind) {
            return Ok(Some(grown_length()));
        }
        let (Val::Length(bound), Val::Array(..)) = (&read.result, &read.kind) else {
            return Ok(None);
        };
        let site = bound.site;
        if self.module.analysis.facts.grown(site).is_some() {
            return Ok(Some(grown_length()));
        }
        let analysis = &self.module.analysis;
        let length = super::super::heap::literal_length(&analysis.bodies, &analysis.facts, site)
            .ok_or("a length of no array literal")?;
        let length = code::constant(self.b, ir::types::I32, length as i64);
        Ok(Some(FieldAt::Known(Some((length, Rep::Int32)))))
    }

    /// The reads of an object, a class's or a closure's: what a read of `Math` gives, what a closure's record holds,
    /// what a field a class lacks reads, or the field's place (`place_read`).
    fn object_read(&mut self, read: &NamedRead) -> Result<FieldAt, String> {
        if let Some(at) = self.intrinsic_read(read)? {
            return Ok(at);
        }
        if let Some(at) = self.record_read(read)? {
            return Ok(at);
        }
        if let Some(at) = self.classless_read(read) {
            return Ok(at);
        }
        if let Some(at) = self.lacking_read(read) {
            return Ok(at);
        }
        if let Some(absent) =
            self.absent_union_read(&read.kind, read.slot, &read.result, read.atom)?
        {
            return Ok(FieldAt::Known(Some(absent)));
        }
        if let Some(value) = self.singleton_field(&read.kind, &read.result) {
            return Ok(FieldAt::Known(Some((value, Rep::Int32))));
        }
        self.place_read(read)
    }

    /// An intrinsic of `Math` no store replaced: a constant's Number, or a function the build holds whole.
    fn intrinsic_read(&mut self, read: &NamedRead) -> Result<Option<FieldAt>, String> {
        if read.kind != Val::Math {
            return Ok(None);
        }
        let atom = read.atom;
        let replaced = |record| {
            self.module
                .analysis
                .facts
                .static_field(record, atom)
                .is_some()
        };
        if self
            .module
            .analysis
            .facts
            .record(&read.kind)
            .is_some_and(replaced)
        {
            return Ok(None);
        }
        let name = self.module.program.atoms.get(atom as usize);
        let value = match super::super::ops::MATH_CONSTANTS
            .iter()
            .find(|(constant, _)| Some(*constant) == name)
        {
            Some((_, number)) => Some((code::number(self.b, *number), Rep::Float64)),
            None if name.and_then(super::super::ops::math_intrinsic).is_some() => None,
            None => return Err(format!("the intrinsic {name:?} of Math")),
        };
        Ok(Some(FieldAt::Known(value)))
    }

    /// A read of a closure's own field: its static record's place, or the value the build holds for it.
    fn record_read(&mut self, read: &NamedRead) -> Result<Option<FieldAt>, String> {
        let Some(record) = self.module.analysis.facts.record(&read.kind) else {
            return Ok(None);
        };
        Ok(Some(match self.static_place(record, read.atom)? {
            Some(place) => FieldAt::Sealed(place),
            None => FieldAt::Known(None),
        }))
    }

    /// A field of a kind with no class answers from the edge: an integer is the argument count
    /// (`Edge::ArgumentCount`), any other read gives no place.
    fn classless_read(&mut self, read: &NamedRead) -> Option<FieldAt> {
        if read.kind.class().is_some() || matches!(read.kind, Val::Union(..)) {
            return None;
        }
        Some(FieldAt::Known(match read.result {
            Val::Int(_) => Some((self.edge_call(Edge::ArgumentCount, &[])[0], Rep::Int32)),
            _ => None,
        }))
    }

    /// A field the object's class lacks reads `undefined` (`heap::load_field`): Static, no load.
    fn lacking_read(&self, read: &NamedRead) -> Option<FieldAt> {
        let lacks = read.result == Val::Undefined
            && read
                .kind
                .class()
                .is_some_and(|class| self.module.analysis.facts.field(class, read.atom).is_none());
        lacks.then_some(FieldAt::Known(None))
    }

    /// The field's place in its object's layout, or nothing to read where every write fills the field with one value the
    /// build holds whole, which folds as its stores do.
    fn place_read(&mut self, read: &NamedRead) -> Result<FieldAt, String> {
        let (offset, field) = self.field_of(&read.kind, read.atom)?;
        if field.whole() {
            return Ok(FieldAt::Known(None));
        }
        Ok(FieldAt::Sealed(super::super::object_emit::property_place(
            offset, &field, read.atom,
        )?))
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
