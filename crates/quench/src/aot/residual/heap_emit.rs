//! The heap's code in a residual function (`emit`, `heap`): an object is the address of its
//! fields, a word each at the offset of its place in the class; a construction bumps the
//! arena and calls the constructor with the object as its first parameter; a field is one load
//! or store; parameters and calls pass numbers in their kind's register and objects as addresses.
use super::emit::{Emitter, Held};
use super::kinds::{self, Intrinsic, Val};
use super::lower::{Edge, Key};
use quench_layers::engine::NATIVE_FUNCTION_NAMESPACE;
use quench_layers::engine::closed::{ClosedPlans, FieldAt, Rep, SlotAt, StoreAt};
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::{
    ControlFlowLayout, Decoder, FieldBase, FieldLookup, ImmediateRole, Register, RegisterWindow, Traits,
    WideInstruction,
};
use quench_runtime::staged::sealed;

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
                (None, false) if kind.held_bytes() => Held::Bytes(
                    next.next().ok_or("a parameter without its bytes")?,
                    next.next().ok_or("a parameter without its length")?,
                ),
                _ => continue,
            };
            self.write(slot, kind, held);
        }
        // A parameter no register homes is its local slot's (`kinds::unhomed`).
        let function = self
            .module
            .program
            .function(self.module.analysis.bodies.origin(self.index));
        for argument in kinds::unhomed(function) {
            let argument = usize::from(argument);
            let Some(kind) = self.kinds.params.get(argument).cloned() else {
                continue;
            };
            let held = self.read(argument, &kind);
            self.write(self.registers + argument, &kind, held);
        }
        Ok(())
    }

    /// The byte offset and kind of field `atom` of an object of kind `object` (one class, or a union whose classes
    /// keep it at one place).
    pub(super) fn field_of(&self, object: &Val, atom: u32) -> Result<(usize, Val), String> {
        let classes: Vec<u32> = match object {
            Val::Union(classes, _) => classes.to_vec(),
            object => vec![object.class().ok_or("a field of no object")?],
        };
        self.module.analysis.field_place(&classes, atom)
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
        let base = match instruction.field_lookup() {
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

    /// The function's environment record, where it keeps one (`Facts::records`): its words (the maker's record,
    /// then each slot) from the arena, the first its maker's record where it is a bound closure, else 0.
    pub(super) fn environment_record(&mut self) -> Result<(), String> {
        let facts = &self.module.analysis.facts;
        if !facts.records(self.index) {
            return Ok(());
        }
        let words = 1 + facts.env.get(self.index as usize).map_or(0, Vec::len);
        let bound = facts.bound(self.index);
        let size = code::constant(
            self.b,
            self.module.pointer,
            (words * super::heap::FIELD_BYTES) as i64,
        );
        let record = self.edge_call(Edge::ArenaAllocate, &[size])[0];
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
        let widen = stores
            && kinds::register(state, instruction.register_a())?.held_rank()
                == Some(kinds::RANK_INT32)
            && kind.held_rank() == Some(kinds::RANK_NUMBER);
        // The entry's record is static: its address, with no links to walk.
        let (record, links) = match function == self.module.analysis.facts.entry {
            true => (self.record_of(function), 0),
            false if links == 0 && function == self.index => (self.record_of(function), 0),
            false => {
                let var = self.vars.get(self.b, Key::Environment);
                (self.b.use_var(var), links)
            }
        };
        Ok(Some(SlotAt::Sealed {
            record,
            links,
            place,
            widen,
        }))
    }

    /// The environment slot `instruction` reads or writes as (function, slot, links): a capture's target scope
    /// and slot, or a shared record's own local. `None` for any other row.
    fn env_slot(&self, instruction: WideInstruction) -> Result<Option<(u32, usize, u16)>, String> {
        let traits = instruction.op().traits();
        let facts = &self.module.analysis.facts;
        if traits.has(Traits::CAPTURE_LOAD) || traits.has(Traits::CAPTURE_STORE) {
            let scopes = super::heap::scopes(facts, self.index, instruction.capture_depth());
            let Some(target) = scopes.last().copied() else {
                return Err("a capture of no known environment".into());
            };
            Ok(Some((target, usize::from(instruction.capture_slot()), instruction.capture_depth())))
        } else if (traits.has(Traits::ENV_LOCAL_ACCESS) || traits.has(Traits::ENV_LOCAL_LOAD))
            && facts.boxed.get(self.index as usize) == Some(&true)
        {
            let slot = usize::from(quench_runtime::staged::window_slot(instruction.imm()));
            Ok(Some((self.index, slot, 0)))
        } else {
            Ok(None)
        }
    }

    /// The kind an environment slot holds (`heap::Facts::env`), `Unset` where no store has filled it.
    fn env_kind(&self, function: u32, slot: usize) -> Val {
        self.module
            .analysis
            .facts
            .env
            .get(function as usize)
            .and_then(|locals| locals.get(slot))
            .cloned()
            .unwrap_or(Val::Unset)
    }

    /// The word a capture store writes into a closure-set slot (`Val::Closures`) for the closure or bound closure
    /// or `null` its register holds: the set's tagged word (`Emitter::conform`), which the row reads for the
    /// register (`Homes::read`). Any other value keeps its own word.
    fn converted_capture(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<Option<(usize, ir::Value, Rep)>, String> {
        let Some((function, slot, _)) = self.env_slot(instruction)? else {
            return Ok(None);
        };
        let slot_kind = self.env_kind(function, slot);
        let register = usize::from(instruction.register_a());
        let value = kinds::register(state, instruction.register_a())?;
        if !matches!(slot_kind, Val::Closures(..))
            || !matches!(value, Val::Closure(_) | Val::Bound(_) | Val::Null)
        {
            return Ok(None);
        }
        let held = self.read(register, &value);
        match self.conform(held, &value, &slot_kind)? {
            Held::Pointer(word) => Ok(Some((register, word, Rep::Word))),
            _ => Err(format!("a closure stored to a closure set of function {} held no word", self.index)),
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
                if number.is_none() {
                    if let Some(concat) = self.concat_plan(pc, state, instruction)? {
                        return Ok(concat);
                    }
                }
                // A comparison's facts decide its domain whether it branches or is a value (a boolean).
                let generic = instruction.op().control_flow_layout()
                    == ControlFlowLayout::ConditionalJump
                    || (number.is_none() && self.compares(state, instruction));
                return Ok(ClosedPlans {
                    generic,
                    number,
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
            Some(Decoder::Names | Decoder::Local) => {
                let initialized = self.module.analysis.bodies.initialized(
                    self.index,
                    quench_runtime::staged::window_slot(instruction.imm()),
                );
                return Ok(ClosedPlans {
                    environment: true,
                    initialized,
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
                | Val::Prototype(_)
                | Val::Method(_)
                | Val::Push(_)
                | Val::Pop(_)
                | Val::Join(_)
        ) {
            return Ok(FieldAt::Known(None));
        }
        // A field of `this` a store made available is the stored pointer, with no load (`field_cache`).
        if base == FieldBase::THIS && self.fields.available(pc, atom) {
            let var = self.vars.get(self.b, Key::Field(atom));
            let value = self.b.use_var(var);
            return Ok(FieldAt::Known(Some((value, Rep::Word))));
        }
        let registers = self.registers;
        let kind = match (base.register_index(), base.local_index()) {
            (Some(register), _) => kinds::register(state, register)?,
            (None, Some(slot)) => state
                .get(registers + usize::from(slot))
                .cloned()
                .ok_or("a local past the frame")?,
            (None, None) => self.kinds.this.clone(),
        };
        // An array's `length`: a growing array's record holds it; a fixed literal's is its count, Static. A field of
        // another object that holds a length it read is an ordinary field.
        // A union of growing arrays' length: the length word of the record it holds (`heap::field`).
        if let (Val::Int(_), Val::Arrays(_)) = (&result, &kind) {
            return Ok(FieldAt::Sealed(sealed::Place::word(
                super::heap::GROWN_LENGTH,
                sealed::Held::Int32,
            )));
        }
        if let (Val::Length(site), Val::Array(..)) = (&result, &kind) {
            let site = *site;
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
        let (offset, field) = self.field_of(&kind, atom)?;
        // A field every write fills with one value the build holds whole folds, as its stores do.
        if field.whole() {
            return Ok(FieldAt::Known(None));
        }
        Ok(FieldAt::Sealed(super::object_emit::place(offset, &field)?))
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
        let place = super::object_emit::place(offset, &field)?;
        let value = kinds::register(state, instruction.register_a())?;
        let holds = match (value.held_rank(), field.held_rank()) {
            (Some(from), Some(to)) => from <= to,
            (None, None) => {
                (value.is_pointer() && field.is_pointer())
                    || (matches!(value, Val::Boolean | Val::Bool(_)) && field == Val::Boolean)
                    || (value.string() && field == Val::Str)
            }
            // `undefined` or `null` in an int32-or-absent field is its NaN (`absent_store`).
            _ => super::emit::absent(&value) && matches!(field, Val::Optional(..) | Val::NumberOptional(_)),
        };
        if !holds {
            return Err(format!("a store of {value:?} to a field of {field:?}"));
        }
        Ok(StoreAt::Sealed(place))
    }

    /// The register a named store writes from into a field that holds its value in another form, and that form's
    /// word and representation: `undefined` or `null` in an int32-or-absent field (`Val::Optional`) is NaN, a string
    /// in a field of strings (`Val::Str`) its string value. The store's row reads that word for the register
    /// (`Homes::read`).
    pub(super) fn converted_store(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<Option<(usize, ir::Value, Rep)>, String> {
        if instruction.op().traits().has(Traits::CAPTURE_STORE) {
            return self.converted_capture(state, instruction);
        }
        if !instruction.op().traits().has(Traits::OWN_FIELD_WRITE) {
            return Ok(None);
        }
        let value = kinds::register(state, instruction.register_a())?;
        if !super::emit::absent(&value) && !(value.string() && value != Val::Str) {
            return Ok(None);
        }
        let target = match super::heap::written_object(instruction) {
            Some(register) => kinds::register(state, register)?,
            None => self.kinds.this.clone(),
        };
        if target.class().is_none() && !matches!(target, Val::Union(..)) {
            return Ok(None);
        }
        let (_, field) = self.field_of(&target, instruction.atom_index())?;
        let register = instruction.register_a();
        Ok(match field {
            Val::Optional(..) | Val::NumberOptional(_) => Some((
                usize::from(register),
                code::number(self.b, f64::NAN),
                Rep::Float64,
            )),
            Val::Str => {
                let held = self.read(usize::from(register), &value);
                let string = super::print::string(self, held, &value)?;
                Some((usize::from(register), string, Rep::Word))
            }
            _ => None,
        })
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
                let Held::Pointer(record) =
                    self.read(usize::from(callee), &Val::Bound(function))
                else {
                    return Err("a bound construction of no record".into());
                };
                (function, Some(record))
            }
            // `new Date()`: the time value the clock edge reads, which the Date holds whole (`Val::Date`).
            Val::Constructor(Intrinsic::Date) => {
                let time = self.edge_call(Edge::TimeValue, &[])[0];
                return Ok(Held::Number(time, kinds::RANK_NUMBER));
            }
            // `new Array(n)` of an n known only at run time: a growing array of n holes (`heap::construct`).
            Val::Constructor(Intrinsic::Array)
                if window.count == 1
                    && self.module.analysis.facts.grown((self.index, pc as u32)).is_some() =>
            {
                let length = self.read(usize::from(window.base), &kinds::register(state, window.base)?);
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
        let object = self.allocate(pc, self.module.analysis.object_bytes(class));
        self.tag(object, class);
        // The fields its prototype holds `null` for start as `null` (`heap::Facts::defaults`).
        let facts = &self.module.analysis.facts;
        let defaults = facts
            .defaults
            .get(class as usize)
            .into_iter()
            .flatten()
            .filter_map(|atom| facts.field(class, *atom))
            .map(|(index, kind)| {
                (
                    self.module.analysis.field_offset(class, index),
                    kind.clone(),
                )
            })
            .collect::<Vec<_>>();
        for (offset, kind) in defaults {
            let null = code::constant(self.b, self.module.pointer, 0);
            let place = super::object_emit::place(offset, &kind)?;
            quench_layers::engine::closed::field_write(self.b, object, place, null);
        }
        let body = self.module.analysis.bodies.callee(self.index, pc, class);
        self.call_function(state, body, record, Some(object), window)?;
        Ok(Held::Pointer(object))
    }

    /// `new Error(message)` (`heap::construct`): an error record (`unwind::ERROR_WORDS`): its class word, then its
    /// message's bytes and length, which the text rows build from the message's pieces (`print::Sink::Text`).
    fn failure(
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
    fn error_record(
        &mut self,
        pc: usize,
        class: usize,
        bytes: ir::Value,
        length: ir::Value,
    ) -> ir::Value {
        let pointer = self.module.pointer;
        let record = self.allocate(
            pc,
            super::host::unwind::ERROR_WORDS * super::heap::FIELD_BYTES,
        );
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

    /// A call of a known function with the registers of `window` and, for a constructor, its object.
    pub(super) fn call_function(
        &mut self,
        state: &[Val],
        function: u32,
        environment: Option<ir::Value>,
        this: Option<ir::Value>,
        window: RegisterWindow,
    ) -> Result<Held, String> {
        self.note_call();
        let callee = self
            .module
            .analysis
            .functions
            .get(function as usize)
            .and_then(Option::as_ref)
            .ok_or("a call of an unreached function")?;
        let (index, signature) = self
            .module
            .declared
            .get(function as usize)
            .cloned()
            .flatten()
            .ok_or("a call of an undeclared function")?;
        if self.module.analysis.facts.bound(function) != environment.is_some() {
            return Err("a call of a bound closure without its record".into());
        }
        let mut arguments: Vec<ir::Value> = environment
            .into_iter()
            .chain(this.filter(|_| callee.this.is_pointer()))
            .collect();
        for (at, param) in callee.params.iter().enumerate() {
            if param.held_rank().is_none()
                && !param.is_pointer()
                && *param != Val::Boolean
                && !param.held_bytes()
            {
                continue;
            }
            let held = match window.count > at as u16 {
                true => {
                    let kind = kinds::register(state, window.base + at as u16)?;
                    let held = self.read(usize::from(window.base) + at, &kind);
                    self.conform(held, &kind, param)?
                }
                false => Held::Known,
            };
            match (held, param.held_rank()) {
                (Held::Number(value, from), Some(rank)) => {
                    arguments.push(self.widen(value, from, rank))
                }
                (Held::Pointer(value) | Held::Boolean(value), None) => arguments.push(value),
                (Held::Bytes(bytes, length), None) => arguments.extend([bytes, length]),
                _ => return Err(format!("a parameter of {param:?} passed another kind")),
            }
        }
        let name = self
            .b
            .func
            .declare_imported_user_function(ir::UserExternalName::new(
                NATIVE_FUNCTION_NAMESPACE,
                index,
            ));
        let signature = self.b.import_signature(signature);
        let callee_ref = self.b.import_function(ir::ExtFuncData {
            name: ir::ExternalName::user(name),
            signature,
            colocated: true,
            patchable: false,
        });
        // A call whose callee raises nothing (`kinds::FunctionKinds::throws`) needs no handler record.
        let handler = self
            .handler(self.at)
            .filter(|_| callee.throws != Val::Unset);
        let result = match handler {
            Some(handler) => self.protected_call(callee_ref, &arguments, handler)?,
            None => code::call(self.b, callee_ref, &arguments),
        };
        if let [bytes, length] = result[..] {
            return Ok(Held::Bytes(bytes, length));
        }
        let result = result.first().copied();
        Ok(match (callee.returns.held_rank(), result) {
            (Some(rank), Some(value)) => Held::Number(value, rank),
            (None, Some(value)) if callee.returns.is_pointer() => Held::Pointer(value),
            (None, Some(value)) if callee.returns == Val::Boolean => Held::Boolean(value),
            _ => Held::Known,
        })
    }

    /// A call a handler protects: Cranelift's `try_call`, whose call site names the handler's landing in the site
    /// table (`unwind`), which takes the error the throw passes and goes to the handler (`Emitter::catch`). The call's
    /// results, where it returns.
    fn protected_call(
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
