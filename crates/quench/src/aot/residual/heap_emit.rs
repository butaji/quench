//! The heap's code in a residual function (`emit`, `heap`): an object is the address of its
//! fields, a word each at the offset of its place in the class; a construction bumps the
//! arena and calls the constructor with the object as its first parameter; a field is one load
//! or store; parameters and calls pass numbers in their kind's register and objects as addresses.
use super::emit::{Emitter, Held};
use super::kinds::{self, Intrinsic, Val};
use super::lower::{Edge, Key};
use quench_layers::engine::closed::{ClosedPlans, FieldAt, Rep, SlotAt, StoreAt};
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::{
    ControlFlowLayout, Decoder, FieldBase, FieldLookup, ImmediateRole, Register, RegisterWindow,
    Traits, WideInstruction,
};
use quench_runtime::staged::{sealed, Domain, NumberOperation};
use quench_runtime::staged::machine::{Binary, MachineScalar, Relation};
use quench_runtime::staged::residual_word as word;

impl Emitter<'_, '_> {
    /// `null`: the address 0.
    pub(super) fn null(&mut self) -> Held {
        Held::Pointer(code::constant(self.b, self.module.pointer, 0))
    }

    /// Binds the function's parameters: its `this` first where it is an object, then each
    /// parameter of a number or object kind.
    pub(super) fn parameters(&mut self, entry: ir::Block) -> Result<(), String> {
        let mut next = self.b.block_params(entry).to_vec().into_iter();
        if self.module.analysis.facts.bound(self.index) {
            let environment = next.next().ok_or("a bound closure without its record")?;
            let var = self.vars.get(self.b, Key::Environment);
            self.b.def_var(var, environment);
        }
        if self.kinds.this.is_pointer() {
            let this = next.next().ok_or("a constructor without its object")?;
            let var = self.vars.get(self.b, Key::This);
            self.b.def_var(var, this);
        }
        for (slot, kind) in self.kinds.params.clone().iter().enumerate() {
            let held = match (kind.held_rank(), kind.is_pointer()) {
                (Some(rank), _) => {
                    Held::Number(next.next().ok_or("a parameter without its value")?, rank)
                }
                (None, true) => Held::Pointer(next.next().ok_or("a parameter without its value")?),
                (None, false) if *kind == Val::Boolean => {
                    Held::Boolean(next.next().ok_or("a parameter without its value")?)
                }
                (None, false) if kind.held_pair() => Held::Bytes(
                    next.next().ok_or("a parameter without its bytes")?,
                    next.next().ok_or("a parameter without its length")?,
                ),
                _ => continue,
            };
            self.save_argument(slot, held);
            self.write(slot, kind, held);
        }
        self.copy_unhomed();
        Ok(())
    }

    /// Saves the parameter at positional argument `slot` in its own variable, which an `arguments` read reaches after
    /// the register that held it is reused (`Key::Argument`).
    fn save_argument(&mut self, slot: usize, held: Held) {
        let (key, value) = match held {
            Held::Number(value, rank) => (Key::Argument(slot, rank), value),
            Held::Pointer(value) => (Key::Argument(slot, super::lower::POINTER_ELEMENT), value),
            Held::Bytes(bytes, length) => {
                self.save_var(Key::ArgumentBytes(slot), bytes);
                return self.save_var(Key::ArgumentLength(slot), length);
            }
            _ => return,
        };
        self.save_var(key, value);
    }

    fn save_var(&mut self, key: Key, value: ir::Value) {
        let var = self.vars.get(self.b, key);
        self.b.def_var(var, value);
    }

    /// Copies each parameter no register homes into its local slot (`kinds::unhomed`). Every value is read before
    /// any local is written: a local slot can be another parameter's entry key (`registers` may be below the
    /// parameter count).
    fn copy_unhomed(&mut self) {
        let function = self
            .module
            .program
            .function(self.module.analysis.bodies.origin(self.index));
        let copies: Vec<(usize, Val, Held)> = kinds::unhomed(function)
            .into_iter()
            .filter_map(|argument| {
                let argument = usize::from(argument);
                let kind = self.kinds.params.get(argument).cloned()?;
                let held = self.read(argument, &kind);
                Some((argument, kind, held))
            })
            .collect();
        for (argument, kind, held) in copies {
            self.write(self.registers + argument, &kind, held);
        }
    }

    /// The byte offset and kind of field `atom` of an object of kind `object` (one class, or a union whose classes
    /// keep it at one place).
    pub(super) fn field_of(&self, object: &Val, atom: u32) -> Result<(usize, Val), String> {
        let classes: Vec<u32> = match object {
            Val::Union(classes, _) => classes.get().to_vec(),
            object => vec![object
                .class()
                .ok_or_else(|| format!("a field of {object:?}, no object"))?],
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
    fn static_place(&self, function: u32, atom: u32) -> Result<Option<sealed::Place>, String> {
        let (index, kind) = self
            .module
            .analysis
            .facts
            .static_field(function, atom)
            .ok_or("a field no store wrote (a closure's, or an intrinsic of Math)")?;
        if kind.whole() {
            return Ok(None);
        }
        super::object_emit::place(index * super::heap::FIELD_BYTES, kind).map(Some)
    }

    /// The address of closure `function`'s static record, which holds its own fields (`heap::Facts::statics`) a
    /// word each, where `instruction` is a named field step whose base is that closure: the base's word for
    /// the row (`Homes::read`).
    pub(super) fn statics(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<Option<(usize, ir::Value)>, String> {
        if instruction.op().staged() != Some(Decoder::Property) {
            return Ok(None);
        }
        // The base's home: a register, or a local (a fused local read) past the registers.
        let registers = self.registers;
        let base = match super::heap::field_lookup_if_role(instruction) {
            Some(FieldLookup::Atom { base, .. }) => base
                .register_index()
                .map(usize::from)
                .or_else(|| base.local_index().map(|slot| registers + usize::from(slot))),
            _ => instruction.field_store_register().map(usize::from),
        };
        let Some(base) = base else { return Ok(None) };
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
            fields * super::heap::FIELD_BYTES,
            self.module.pointer,
        );
        Ok(Some((base, record)))
    }

    /// The address of the environment record `function` keeps: the entry's static one, or the one this function
    /// allocated at its entry (`environment_record`).
    pub(super) fn record_of(&mut self, function: u32) -> ir::Value {
        if function == self.module.analysis.facts.entry {
            let facts = &self.module.analysis.facts;
            let words = 1 + facts.env.get(function as usize).map_or(0, Vec::len);
            let key = facts.statics.len() as u32;
            return self.data.cell(
                self.b,
                key,
                words * super::heap::FIELD_BYTES,
                self.module.pointer,
            );
        }
        let var = self.vars.get(self.b, Key::Record);
        self.b.use_var(var)
    }

    /// `bytes` for an environment record, aligned to `closed_code::CLOSURE_RECORD_ALIGN`, so a closure set's word holds
    /// its tag in the address's low bits: a collected cell of a size class of that multiple is (its page's cells lie
    /// side by side from the page's start), and a region's bump, which keeps words, is aligned up past one more word.
    fn aligned_record(&mut self, bytes: usize) -> ir::Value {
        const ALIGN: usize = code::CLOSURE_RECORD_ALIGN as usize;
        if !self.kinds.region {
            return self.arena_object(bytes.next_multiple_of(ALIGN), |word| word == 0);
        }
        let bumped = self.arena_object(bytes + ALIGN - super::heap::FIELD_BYTES, |word| word == 0);
        let machine = code::scalar_machine(self.b);
        let raised = machine.raw_binary_imm(Binary::Add, bumped, code::CLOSURE_TAG_MASK);
        machine.raw_binary_imm(Binary::And, raised, !code::CLOSURE_TAG_MASK)
    }

    /// The function's environment record, where it keeps one (`Facts::records`): its words (the maker's record,
    /// then each slot) from the arena, the first its maker's record where it is a bound closure, else 0.
    pub(super) fn environment_record(&mut self) -> Result<(), String> {
        let facts = &self.module.analysis.facts;
        if !facts.records(self.index) {
            return Ok(());
        }
        let words = 1 + facts.env.get(self.index as usize).map_or(0, Vec::len);
        let bound = facts.bound(self.index);
        let record = self.aligned_record(words * super::heap::FIELD_BYTES);
        let maker = match bound {
            true => {
                let var = self.vars.get(self.b, Key::Environment);
                self.b.use_var(var)
            }
            false => code::constant(self.b, self.module.pointer, 0),
        };
        quench_layers::engine::closed::field_write(
            self.b,
            record,
            sealed::Place::word(0, sealed::Held::Word),
            maker,
        );
        let var = self.vars.get(self.b, Key::Record);
        self.b.def_var(var, record);
        // A parameter its closures capture starts in the record (`kinds::unhomed`).
        let function = self
            .module
            .program
            .function(self.module.analysis.bodies.origin(self.index));
        for argument in kinds::unhomed(function) {
            let argument = usize::from(argument);
            let facts = &self.module.analysis.facts;
            let (Some(param), Some(slot)) = (
                self.kinds.params.get(argument).cloned(),
                facts
                    .env
                    .get(self.index as usize)
                    .and_then(|locals| locals.get(argument))
                    .cloned(),
            ) else {
                continue;
            };
            if slot.whole() || param == Val::Unset {
                continue;
            }
            let place =
                super::object_emit::place((1 + argument) * super::heap::FIELD_BYTES, &slot)?;
            let word = match (
                self.read(self.registers + argument, &param),
                slot.held_rank(),
            ) {
                (Held::Number(value, from), Some(rank)) => self.widen(value, from, rank),
                (Held::Pointer(value), None) => value,
                _ => return Err(format!("a parameter of {param:?} in a slot of {slot:?}")),
            };
            quench_layers::engine::closed::field_write(self.b, record, place, word);
        }
        Ok(())
    }

    /// The environment slot an environment-local row of a function that shares its locals, or a capture row,
    /// reads or writes (`closed::SlotAt`): the slot's place in its record (word 0 links the maker's record), out
    /// as many links as the capture's depth from this closure's maker's record; `Known` for a slot every store
    /// fills with a value the build holds whole; `None` for any other row.
    fn slot_plan(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<Option<SlotAt>, String> {
        let traits = instruction.op().traits();
        let Some((function, slot, links)) = self.env_slot(instruction)? else {
            return Ok(None);
        };
        let kind = self.env_kind(function, slot);
        if kind.whole() {
            return Ok(Some(SlotAt::Known));
        }
        let place = super::object_emit::place((1 + slot) * super::heap::FIELD_BYTES, &kind)?;
        let stores = traits.has(Traits::CAPTURE_STORE) || traits.has(Traits::STORES_LOCAL_SLOT);
        let stored = match stores {
            true => kinds::register(state, instruction.register_a())?.held_rank(),
            false => None,
        };
        let widen = slot_widen(stored, kind.held_rank(), &kind)?;
        let (record, links) = self.slot_record(function, links);
        Ok(Some(SlotAt::Sealed {
            record,
            links,
            place,
            widen,
        }))
    }

    /// The record an environment slot's row reads or writes through, and the links it walks from it: the entry's
    /// record is static, with no links to walk; this function's own record stands where no link is walked.
    fn slot_record(&mut self, function: u32, links: u16) -> (ir::Value, u16) {
        match function == self.module.analysis.facts.entry {
            true => (self.record_of(function), 0),
            false if links == 0 && function == self.index => (self.record_of(function), 0),
            false => {
                let var = self.vars.get(self.b, Key::Environment);
                (self.b.use_var(var), links)
            }
        }
    }

    /// The property plans of the instruction at `pc` (`closed::ClosedPlans`), read off the layout facts: a
    /// named read's place or the value the build holds for it, a named store's place or nothing to do.
    pub(super) fn plans(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<ClosedPlans, String> {
        // An environment slot a capture or a shared record's local row reads or writes (`slot_plan`).
        if let Some(slot) = self.slot_plan(state, instruction)? {
            return Ok(ClosedPlans {
                slot: Some(slot),
                ..ClosedPlans::default()
            });
        }
        match instruction.op().staged() {
            Some(Decoder::Property) => {}
            Some(Decoder::Call) => {
                return Ok(ClosedPlans {
                    call: true,
                    ..ClosedPlans::default()
                });
            }
            // A dense `switch`'s branch table over its int32 case slot (`kinds::transfer` proved it one).
            Some(Decoder::WasmJump) => {
                return Ok(ClosedPlans {
                    table: true,
                    ..ClosedPlans::default()
                });
            }
            Some(Decoder::Generic) => {
                let number = self.number_plan(pc, state, instruction);
                if let Some(
                    remainder @ NumberOperation::Remainder(
                        quench_runtime::staged::numeric::RemainderOperation {
                            domain: Domain::Float64,
                            ..
                        },
                    ),
                ) = number
                {
                    return self.remainder_plan(state, remainder);
                }
                if number.is_none() {
                    if let Some(concat) = self.concat_plan(pc, state, instruction)? {
                        return Ok(concat);
                    }
                }
                // A comparison's facts decide its domain whether it branches or is a value (a boolean).
                let generic = instruction.op().control_flow_layout()
                    == ControlFlowLayout::ConditionalJump
                    || (number.is_none() && self.compares(state, instruction));
                let truncated = self.truncating(state, instruction);
                let absence = self.absence(state, instruction);
                return Ok(ClosedPlans {
                    generic,
                    number,
                    truncated,
                    absence,
                    ..ClosedPlans::default()
                });
            }
            // `this` of a function whose `this` is an object: the word the frame holds (`Homes::this`).
            Some(Decoder::Value) if instruction.op().traits().has(Traits::THIS_LEAF) => {
                return Ok(ClosedPlans {
                    this: self.kinds.this.is_pointer(),
                    ..ClosedPlans::default()
                });
            }
            Some(Decoder::Value) => return self.value_plan(pc, state, instruction),
            // An environment local and a frame local are frame slots; a checked row on a slot the edge proved
            // initialized is its plain row (the fact names its slot, so it applies to that slot's local rows alone).
            // A literal's field definition writes the field's place, as a store does (`Operation::defined`).
            Some(Decoder::Names) if instruction.op().traits().has(Traits::OWN_FIELD_WRITE) => {
                return Ok(ClosedPlans {
                    store: Some(self.field_store(state, instruction)?),
                    ..ClosedPlans::default()
                });
            }
            // A read of a name no binding holds raises its ReferenceError, built here at the edge (`kinds::unbound`).
            Some(Decoder::Proved) if kinds::raises_unbound(instruction) => {
                return Ok(ClosedPlans {
                    unbound: Some(self.reference_error(pc, instruction.atom_index())?),
                    ..ClosedPlans::default()
                });
            }
            // A name's value is a host object or `undefined` the build holds whole (`ops::load_name`): no row reads it.
            Some(Decoder::Names) if instruction.op().loads_name() => {
                return Ok(ClosedPlans::default());
            }
            // The async iterator of the interface's lines is the build's whole (`stdin_lines::async_iterator`).
            Some(Decoder::Names)
                if instruction.defined_register().is_some()
                    && self
                        .after(pc)?
                        .get(usize::from(instruction.result_register()))
                        == Some(&Val::LineIterator) =>
            {
                return Ok(ClosedPlans::default());
            }
            Some(Decoder::Names | Decoder::Local) => {
                let initialized = self.module.analysis.bodies.initialized(
                    self.index,
                    quench_runtime::staged::window_slot(instruction.imm()),
                );
                return Ok(ClosedPlans {
                    environment: true,
                    initialized,
                    cleanup: super::stdin_lines::cleans(instruction),
                    ..ClosedPlans::default()
                });
            }
            // An await of a step of standard input's lines resumes with its result (`stdin_lines`).
            Some(Decoder::Flow) if super::stdin_lines::resumes(state, instruction) => {
                return Ok(ClosedPlans {
                    resumes: true,
                    ..ClosedPlans::default()
                });
            }
            Some(Decoder::Literal) => return self.literal_plan(pc, state, instruction),
            // A truthiness branch on a register whose kind decides it is decided (`Operation::decided`).
            Some(Decoder::Flow) if instruction.op().traits().has(Traits::TRUTHINESS_JUMP) => {
                return Ok(ClosedPlans {
                    truth: kinds::register(state, instruction.register_a())?.truth(),
                    ..ClosedPlans::default()
                });
            }
            Some(Decoder::Element) => return self.element_plan(pc, state, instruction),
            _ => return Ok(ClosedPlans::default()),
        }
        if instruction.op().immediate_role() == ImmediateRole::FieldLookup {
            return Ok(ClosedPlans {
                field: Some(self.field_read(pc, state, instruction)?),
                ..ClosedPlans::default()
            });
        }
        Ok(ClosedPlans {
            store: Some(self.field_store(state, instruction)?),
            ..ClosedPlans::default()
        })
    }

    /// Where a named read of an object's field is: its place, or a method or prototype the build knows
    /// whole (no code), or a host object's value read at the edge (`process.argv.length`).
    fn field_read(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<FieldAt, String> {
        let Some(FieldLookup::Atom { atom, base, .. }) = instruction.field_lookup() else {
            return Err("a field read by site".into());
        };
        let result = self.after(pc)?[usize::from(instruction.result_register())].clone();
        if matches!(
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
        ) {
            return Ok(FieldAt::Known(None));
        }
        // A field of `this` a store made available is the stored pointer, with no load (`field_cache`).
        if base == FieldBase::THIS && self.fields.available(pc, atom) {
            let var = self.vars.get(self.b, Key::Field(atom));
            let value = self.b.use_var(var);
            return Ok(FieldAt::Known(Some((value, Rep::Word))));
        }
        let slot = super::stdin_lines::base_slot(instruction, self.registers);
        let kind = match slot {
            Some(slot) => state
                .get(slot)
                .cloned()
                .ok_or("a field base past the frame")?,
            None => self.kinds.this.clone(),
        };
        // A probe of a dynamic word's tag (`Val::StringProbe`): whether it holds a string, once it holds no nullish.
        if let (Val::Dynamic(..), Val::StringProbe(_), Some(slot)) = (&kind, &result, slot) {
            self.non_nullish(slot, &kind)?;
            let Held::Pointer(boxed) = self.read(slot, &kind) else {
                return Err("a dynamic word held as no word".into());
            };
            let string = word::is_tagged(code::scalar_machine(self.b), boxed, word::STRING_TAG);
            return Ok(FieldAt::Known(Some((string, Rep::Byte))));
        }
        // A primitive's absent field (`ops::absent_from_primitive`): `undefined`, once a dynamic word holds no nullish.
        if let (Val::Dynamic(..), Val::Undefined, Some(slot)) = (&kind, &result, slot) {
            self.non_nullish(slot, &kind)?;
            return Ok(FieldAt::Known(None));
        }
        if let Some(at) = self.line_field(instruction, slot.unwrap_or_default(), &kind, &result)? {
            return Ok(at);
        }
        // A run-time string's length, and its methods, which the build holds whole (`ops::string_field`).
        if kind.string_value() {
            return Ok(FieldAt::Known(match result {
                Val::Int(_) => Some((
                    self.string_length(slot.ok_or("a length of this")?, &kind)?,
                    Rep::Int32,
                )),
                _ => None,
            }));
        }
        if let (Val::Bytes, Val::Int(_), Some(slot)) = (&kind, &result, slot) {
            let Held::Bytes(_, count) = self.read(slot, &kind) else {
                return Err("a length of no edge row's string".into());
            };
            return Ok(FieldAt::Known(Some((
                code::count(self.b, count),
                Rep::Int32,
            ))));
        }
        // A Static text's length is the constant the analysis folded (`ops::field`).
        if let (Val::Text(_), Val::Int(length)) = (&kind, &result) {
            if length.min == length.max {
                let length = code::constant(self.b, ir::types::I32, length.min);
                return Ok(FieldAt::Known(Some((length, Rep::Int32))));
            }
        }
        // An array's `length`: a growing array's record holds it; a fixed literal's is its count, Static. A field of
        // another object that holds a length it read is an ordinary field.
        // A union of growing arrays' length: the length word of the record it holds (`heap::field`).
        if let (Val::Int(_), Val::Arrays(_)) = (&result, &kind) {
            return Ok(FieldAt::Sealed(sealed::Place::word(
                super::heap::GROWN_LENGTH,
                sealed::Held::Int32,
            )));
        }
        if let (Val::Length(bound), Val::Array(..)) = (&result, &kind) {
            let site = bound.site;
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
            return Ok(FieldAt::Known(Some((length, Rep::Int32))));
        }
        // An intrinsic of `Math` no store replaced: a constant's Number, or a function the build holds whole.
        let replaced = |record| {
            self.module
                .analysis
                .facts
                .static_field(record, atom)
                .is_some()
        };
        if kind == Val::Math
            && !self
                .module
                .analysis
                .facts
                .record(&kind)
                .is_some_and(replaced)
        {
            let name = self.module.program.atoms.get(atom as usize);
            return Ok(FieldAt::Known(
                match super::ops::MATH_CONSTANTS
                    .iter()
                    .find(|(constant, _)| Some(*constant) == name)
                {
                    Some((_, number)) => Some((code::number(self.b, *number), Rep::Float64)),
                    None if name.and_then(super::ops::math_intrinsic).is_some() => None,
                    None => return Err(format!("the intrinsic {name:?} of Math")),
                },
            ));
        }
        if let Some(record) = self.module.analysis.facts.record(&kind) {
            return Ok(match self.static_place(record, atom)? {
                Some(place) => FieldAt::Sealed(place),
                None => FieldAt::Known(None),
            });
        }
        if kind.class().is_none() && !matches!(kind, Val::Union(..)) {
            return Ok(FieldAt::Known(match result {
                Val::Int(_) => Some((self.edge_call(Edge::ArgumentCount, &[])[0], Rep::Int32)),
                _ => None,
            }));
        }
        // A field the object's class lacks reads `undefined` (`heap::load_field`): Static, no load.
        if result == Val::Undefined
            && kind
                .class()
                .is_some_and(|class| self.module.analysis.facts.field(class, atom).is_none())
        {
            return Ok(FieldAt::Known(None));
        }
        if let Some(read) = self.absent_union_read(&kind, slot, &result, atom)? {
            return Ok(FieldAt::Known(Some(read)));
        }
        if let Some(value) = self.singleton_field(&kind, &result) {
            return Ok(FieldAt::Known(Some((value, Rep::Int32))));
        }
        let (offset, field) = self.field_of(&kind, atom)?;
        // A field every write fills with one value the build holds whole folds, as its stores do.
        if field.whole() {
            return Ok(FieldAt::Known(None));
        }
        Ok(FieldAt::Sealed(super::object_emit::property_place(
            offset, &field, atom,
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

    /// Where a named store goes: its field's place, where the value's kind is one the field holds; a
    /// store to a prototype writes a method, a Static fact the build folded (`heap::Facts::methods`).
    fn field_store(&self, state: &[Val], instruction: WideInstruction) -> Result<StoreAt, String> {
        let target = match super::heap::written_object(instruction) {
            Some(register) => kinds::register(state, register)?,
            None => self.kinds.this.clone(),
        };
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
        let (offset, field) = self.field_of(&target, instruction.atom_index())?;
        // A field every write fills with one value the build holds whole (a closure, a text) folds.
        if field.whole() {
            return Ok(StoreAt::Folded);
        }
        let place = super::object_emit::property_place(offset, &field, instruction.atom_index())?;
        let value = kinds::register(state, instruction.register_a())?;
        let holds = field_holds(&value, &field);
        if !holds {
            return Err(format!("a store of {value:?} to a field of {field:?}"));
        }
        Ok(StoreAt::Sealed(place))
    }

    /// The register a named store writes from into a field that holds its value in another form, and that form's
    /// word and representation: an int32, `undefined` or `null` in an int32-or-absent field (`Val::Optional`) is its
    /// word (`closed_code::ABSENT_INT32` where absent), `undefined` or `null` in a `NumberOptional` field NaN, a string
    /// in a field of strings (`Val::Str`) its string value. The store's row reads that word for the register
    /// (`Homes::read`).
    pub(super) fn converted_store(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<Option<(usize, ir::Value, Rep)>, String> {
        if !instruction.op().traits().has(Traits::OWN_FIELD_WRITE) {
            return Ok(None);
        }
        let value = kinds::register(state, instruction.register_a())?;
        // An int32 or an integer may go to a field that holds the other form (`heap::held_integer`).
        let integer =
            value.held_rank() == Some(kinds::RANK_INT32) || matches!(value, Val::Integer(_));
        if !super::emit::absent(&value)
            && !(value.string() && value != Val::Str)
            && !integer
            && !one_closure(&value)
            && !super::dynamic::admitted()
        {
            return Ok(None);
        }
        let Some(field) = self.converted_field(state, instruction, integer)? else {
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

    /// The length `new Array(n)` takes of the `n` in `register`: its int32, where it is one at or above 0. A Number no
    /// int32 holds, or a negative one, restarts the run as the engine's (whose RangeError it raises).
    fn constructed_length(&mut self, state: &[Val], register: Register) -> Result<Held, String> {
        let kind = kinds::register(state, register)?;
        let length = match self.read(usize::from(register), &kind) {
            Held::Number(number, kinds::RANK_NUMBER) => self.int32_or_restart(number),
            Held::Number(int32, _) => int32,
            _ => return Err(format!("an array length of {kind:?}")),
        };
        if kind.range().is_none_or(|range| range.min < 0) {
            let machine = code::scalar_machine(self.b);
            let sized = machine.raw_compare_imm(Relation::SignedGreaterEqual, length, 0);
            self.restart_unless(|b, on, restart| code::branch(b, sized, on, restart));
        }
        Ok(Held::Number(length, kinds::RANK_INT32))
    }

    /// The word an int32-or-absent field holds for the register's value at `slot`: an int32 sign-extended,
    /// `undefined` and `null` as the absent word (`closed_code::ABSENT_INT32`).
    fn optional_word(&mut self, slot: usize, value: &Val) -> ir::Value {
        match self.read(slot, value) {
            Held::Number(int32, kinds::RANK_INT32) => code::sign_extended(self.b, int32),
            held => self.absent_optional(held, value),
        }
    }

    /// A construction of a known function: an object of its class from the arena, which the
    /// function then fills as its `this`.
    pub(super) fn construct(
        &mut self,
        pc: usize,
        state: &[Val],
        callee: Register,
        window: RegisterWindow,
    ) -> Result<Held, String> {
        let (class, record) = match kinds::register(state, callee)? {
            Val::Closure(class) => (class, None),
            // A bound closure's construction passes its maker's record, as its call does (`Emitter::called`).
            Val::Bound(function) => {
                let Held::Pointer(record) = self.read(usize::from(callee), &Val::Bound(function))
                else {
                    return Err("a bound construction of no record".into());
                };
                (function, Some(record))
            }
            // `new Date()`: the time value the clock edge reads, which the Date holds whole (`Val::Date`).
            Val::Constructor(Intrinsic::Date) => return Ok(self.time_value()),
            // `new Array(n)` of an n known only at run time: a growing array of n holes (`heap::construct`).
            Val::Constructor(Intrinsic::Array)
                if window.count == 1
                    && self
                        .module
                        .analysis
                        .facts
                        .grown((self.index, pc as u32))
                        .is_some() =>
            {
                let length = self.constructed_length(state, window.base)?;
                return self.ranged_holes(pc, length).map(Held::Pointer);
            }
            // `new Array()` and `new Object()`: the literals `[]` and `{}` of this site (`heap::construct`).
            Val::Constructor(Intrinsic::Array) => return self.holes(pc).map(Held::Pointer),
            Val::Constructor(Intrinsic::Object) => return Ok(Held::Pointer(self.object_at(pc)?)),
            Val::Constructor(intrinsic) => {
                return Ok(Held::Pointer(self.failure(pc, state, intrinsic, window)?));
            }
            callee => return Err(format!("a construction of {callee:?}")),
        };
        // The object is the class of the copy that runs (`heap::construct`), whose origin's prototype holds its defaults.
        let bodies = &self.module.analysis.bodies;
        let body = bodies.callee(self.index, pc, class);
        // A bound construction runs its own constructor: its record is the forwarded method's maker, not the class's.
        let constructor = record.map_or_else(|| self.forwarded_constructor(body).unwrap_or(body), |_| body);
        let object = self.constructed(pc, body, constructor);
        // The fields its prototype holds `null` for start as `null` (`heap::Facts::defaults`).
        let facts = &self.module.analysis.facts;
        let defaults = facts
            .defaults
            .get(bodies.origin(body))
            .into_iter()
            .flatten()
            .filter_map(|&atom| facts.field(body, atom).map(|field| (atom, field)))
            .map(|(atom, (index, kind))| {
                (
                    atom,
                    self.module.analysis.field_offset(body, index),
                    kind.clone(),
                )
            })
            .collect::<Vec<_>>();
        for (atom, offset, kind) in defaults {
            let null = code::constant(self.b, self.module.pointer, 0);
            let place = super::object_emit::property_place(offset, &kind, atom)?;
            quench_layers::engine::closed::field_write(self.b, object, place, null);
        }
        self.call_function(state, constructor, record, Some(object), window)?;
        Ok(Held::Pointer(object))
    }

    /// The object a construction at `pc` of `class` makes, tagged: its words the tag or `constructor` writes first
    /// left as the cell holds them (`stored_first`).
    fn constructed(&mut self, pc: usize, class: u32, constructor: u32) -> ir::Value {
        let stored = self.stored_words(class, constructor);
        let tagged = self.tagged(class);
        let object = self.allocate(pc, self.module.analysis.object_bytes(class), |word| {
            tagged(word) || stored.contains(&word)
        });
        self.tag(object, class);
        object
    }

    /// `new Error(message)` (`heap::construct`): an error record (`unwind::ERROR_WORDS`): its class word, then its
    /// message's bytes and length, which the text rows build from the message's pieces (`print::Sink::Text`).
    pub(super) fn failure(
        &mut self,
        pc: usize,
        state: &[Val],
        intrinsic: Intrinsic,
        window: RegisterWindow,
    ) -> Result<ir::Value, String> {
        let name = super::ops::INTRINSICS
            .iter()
            .find(|(_, row)| *row == intrinsic)
            .map(|(name, _)| *name)
            .ok_or("an intrinsic with no name")?;
        let class = super::host::unwind::ERROR_NAMES
            .iter()
            .position(|error| *error == name)
            .ok_or_else(|| format!("a construction of {name}"))?;
        let pointer = self.module.pointer;
        let message = match window.count {
            0 => None,
            _ => Some(kinds::register(state, window.base)?),
        };
        let (bytes, length) = match message {
            None | Some(Val::Undefined) => {
                let none = code::constant(self.b, pointer, 0);
                (none, none)
            }
            Some(kind) => {
                self.edge_call(Edge::TextBegin, &[]);
                super::print::print(
                    self,
                    super::print::Sink::Text,
                    usize::from(window.base),
                    &kind,
                )?;
                let length_at = self.length_slot();
                let bytes = self.edge_call(Edge::TextEnd, &[length_at])[0];
                (bytes, code::slot_word(self.b, pointer, length_at))
            }
        };
        Ok(self.error_record(pc, class, bytes, length))
    }

    /// The ReferenceError a read of the unbound name `atom` raises (`kinds::unbound`): its message is the engine's,
    /// "`name` is not defined".
    pub(super) fn reference_error(&mut self, pc: usize, atom: u32) -> Result<ir::Value, String> {
        let name = self
            .module
            .program
            .atoms
            .get(atom as usize)
            .ok_or("a name past the atoms")?;
        let message = format!("{name} is not defined");
        let pointer = self.module.pointer;
        let length = code::constant(self.b, pointer, message.len() as i64);
        let bytes = self.data.address(self.b, message.into_bytes(), pointer);
        Ok(self.error_record(pc, super::host::unwind::REFERENCE_ERROR, bytes, length))
    }

    /// An error record of class word `class` (`unwind::ERROR_NAMES`) and the message of `length` bytes at `bytes`,
    /// allocated at `pc`.
    pub(super) fn error_record(
        &mut self,
        pc: usize,
        class: usize,
        bytes: ir::Value,
        length: ir::Value,
    ) -> ir::Value {
        let pointer = self.module.pointer;
        let words = super::host::unwind::ERROR_WORDS;
        let record = self.allocate(pc, words * super::heap::FIELD_BYTES, |word| word < words);
        let class = code::constant(self.b, pointer, class as i64);
        for (word, value) in [class, bytes, length].into_iter().enumerate() {
            quench_layers::engine::closed::field_write(
                self.b,
                record,
                sealed::Place::word(word, sealed::Held::Word),
                value,
            );
        }
        record
    }

    /// A call a handler protects: Cranelift's `try_call`, whose call site names the handler's landing in the site
    /// table (`unwind`), which takes the error the throw passes and goes to the handler (`Emitter::catch`). The call's
    /// results, where it returns.
    pub(super) fn protected_call(
        &mut self,
        callee: ir::FuncRef,
        arguments: &[ir::Value],
        handler: quench_runtime::bytecode::Handler,
    ) -> Result<Vec<ir::Value>, String> {
        let (landing, normal) =
            code::protected_call(self.b, callee, arguments, self.module.pointer);
        let error = self.b.block_params(landing)[0];
        self.catch(self.at, handler, error)?;
        self.b.switch_to_block(normal);
        Ok(self.b.block_params(normal).to_vec())
    }
}

/// Whether a store of a value held at rank `stored` into an environment slot of `kind` widens it: an int32 widens to
/// the slot's word (`closed::widened`), an int32-or-absent word is no binary64's and cannot be stored there.
fn slot_widen(stored: Option<u8>, slot: Option<u8>, kind: &Val) -> Result<bool, String> {
    Ok(match (stored, slot) {
        (Some(from), Some(to)) if from == to => false,
        (Some(kinds::RANK_INT32), Some(_)) => true,
        (Some(kinds::RANK_OPTIONAL), Some(_)) => {
            return Err(format!(
                "an int32-or-absent value stored to a slot of {kind:?}"
            ));
        }
        _ => false,
    })
}

/// Whether `value` is one closure, plain or bound, which a field of a closure set holds as its tagged word.
fn one_closure(value: &Val) -> bool {
    matches!(value, Val::Closure(_) | Val::Bound(_))
}

/// Whether a store of `value` into a field of `field` writes a word the field holds, as it is or in the field's form
/// (`Emitter::converted_store`).
fn field_holds(value: &Val, field: &Val) -> bool {
    if matches!(field, Val::Dynamic(..)) {
        // Boxed (`dynamic`).
        return super::dynamic::boxable(value);
    }
    match (value.held_rank(), field.held_rank()) {
        // An integer in a field of int32s is its checked int32.
        (Some(from), Some(to)) => {
            from <= to || matches!((value, field), (Val::Integer(_), Val::Int(_)))
        }
        (None, None) => word_holds(value, field),
        // `undefined` or `null` in an int32-or-absent field is its absent word.
        _ => super::emit::absent(value) && field.may_be_absent(),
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
