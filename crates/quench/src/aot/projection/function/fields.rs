//! The field and object accesses of a function's rows: named reads and stores of records, the static folds that
//! emit nothing, and a construction's record from the arena.
use super::super::homes;
use super::super::module::Edge;
use super::super::refusal::Missing;
use super::{Definer, solved};
use quench_layers::engine::closed::{
    ElementAt, ElementStore, ElementWrite, FieldAt, Homes, Rep, StoreAt, convert, held_rep, initial_word,
};
use quench_layers::engine::closed_code::frontend::Variable;
use quench_layers::engine::closed_code::{self as code, ir, ir::types};
use quench_runtime::bytecode::{Operand, Register, WideInstruction};
use quench_runtime::staged::abstract_frame::{Access, Effect, Slot, Snapshot};
use quench_runtime::staged::abstract_stage::Site;
use quench_runtime::staged::lifetime::Placement;
use quench_runtime::staged::sealed::Held;

/// The element plans of one instruction: a read's, a store's and a literal definition's (`ClosedPlans`).
pub(super) type ElementPlans = (Option<ElementAt>, Option<ElementStore>, Option<ElementWrite>);

impl Definer<'_, '_, '_> {
    /// Supply the shared property row with a sealed place or a value held by the solve.
    pub(super) fn field_plans(
        &self,
        pc: usize,
        instruction: WideInstruction,
        before: &Snapshot,
    ) -> Result<(Option<FieldAt>, Option<StoreAt>), Missing> {
        let Some(Effect::Field { base, atom, access }) = before.effect else {
            return Ok((None, None));
        };
        let name = || self.module.program.atoms.get(atom as usize).unwrap_or("?");
        // The receiver must be a record even when its field has no residual word.
        let records = quench_runtime::typed_ir::Type::language(quench_runtime::ValueType::Object)
            .join(quench_runtime::typed_ir::Type::language(quench_runtime::ValueType::Function));
        if !base.ty.is_subtype(records) {
            return Err(Missing::NotRecord { name: name().to_owned() });
        }
        if let Access::Read(destination, _) = access {
            if self.defines_static(pc, instruction, destination)? {
                return Ok((Some(FieldAt::Known(None)), None));
            }
        }
        let place = self
            .module
            .storage
            .place(&*self.module.stage().sites(base.value), atom)
            .map_err(|why| Missing::Place { name: name().to_owned(), why })?;
        match (access, place) {
            (Access::Read(..), Some(place)) => Ok((Some(FieldAt::Sealed(place)), None)),
            (Access::Store(_), Some(place)) => Ok((None, Some(StoreAt::Sealed(place)))),
            (Access::Store(value), None)
                if homes::rep_of(&*self.module.stage(), before.slots[usize::from(value)])? == Some(Rep::Static) =>
            {
                Ok((None, Some(StoreAt::Folded)))
            }
            _ => Err(Missing::NoWordField { name: name().to_owned() }),
        }
    }

    /// The element plans of an indexed access the solve proves one word of its array's records (`Effect::Element`):
    /// the element place those records keep (`Storage::element_place`). A read takes the read plan; a store and a
    /// literal's definition take the store and the write plans, and the row reads the one its operation uses. An
    /// access the solve does not bound takes none, and the row refuses it.
    pub(super) fn element_plans(&self, before: &Snapshot) -> Result<ElementPlans, String> {
        let Some(Effect::Element { base, bounded: true, write }) = before.effect else {
            return Ok((None, None, None));
        };
        let stage = self.module.stage();
        let place = self
            .module
            .storage
            .element_place(stage.sites(base.value))?
            .ok_or("an element of records that keep no element word")?;
        let Some(value) = write else {
            return Ok((Some(ElementAt::Indexed(place)), None, None));
        };
        // An int32 widens into a binary64 element; any other representation must be the element's own.
        let widen = match (homes::rep_of(&stage, value)?, place.held) {
            (Some(Rep::Int32), Held::Float64) => true,
            (Some(Rep::Int32), Held::Int32) | (Some(Rep::Float64), Held::Float64) | (Some(Rep::Word), Held::Word) => false,
            _ => return Err("an element stored a representation its place does not keep".into()),
        };
        Ok((
            None,
            Some(ElementStore { place, widen, through: None, grow: None, step: None }),
            Some(ElementWrite { place, widen, kept: None }),
        ))
    }

    /// Writes `value` of representation `rep` to `register`'s home.
    pub(super) fn write(
        &mut self,
        register: Register,
        value: ir::Value,
        rep: Rep,
        before: &Snapshot,
    ) -> Result<(), Missing> {
        let (builder, mut homes) = self.registers(before);
        homes.write(builder, register, value, rep);
        homes.refused.map_or(Ok(()), Err)
    }

    /// Whether `instruction` is a Static fold: it only moves a value the build holds whole (a closure of the program,
    /// a constant) into a register or an environment slot, so it emits nothing. Every read of such a slot reads the
    /// value whole too (its fact is the join of its stores), so no store needs to happen.
    pub(super) fn static_fold(
        &self,
        pc: usize,
        instruction: WideInstruction,
        before: &Snapshot,
    ) -> Result<bool, Missing> {
        use quench_runtime::bytecode::{Decoder, FieldLayout, InstructionField};
        // An import is read from its exporter's cell at run time, never a value the build holds whole.
        if self.module.stage().import_read(self.index, pc as u32).is_some() {
            return Ok(false);
        }
        if let Some(Effect::Open(slot)) = before.effect {
            let program = self.module.program;
            return Ok(program.function(solved(self.module, self.index)?.source as usize).plain_local(program, usize::from(slot)));
        }
        // Calls can have observable effects even when their result is static.
        let family = instruction.op().staged();
        if instruction.op().makes_script_call() {
            return Ok(false);
        }
        let binding = matches!(family, Some(Decoder::Names | Decoder::Local));
        if !binding && !matches!(family, Some(Decoder::Value | Decoder::Literal | Decoder::Proved)) {
            return Ok(false);
        }
        if let Some(register) = instruction.defined_register() {
            return self.defines_static(pc, instruction, register);
        }
        if binding && instruction.op().field_layout(InstructionField::A) == FieldLayout::Register {
            let stored = before.slots[usize::from(instruction.register_a())];
            return Ok(homes::rep_of(&*self.module.stage(), stored)? == Some(Rep::Static));
        }
        Ok(false)
    }

    /// Whether `instruction` at `pc` defines `register` with a value the build holds whole, as the solve holds it
    /// where each successor starts.
    pub(super) fn defines_static(&self, pc: usize, instruction: WideInstruction, register: Register) -> Result<bool, Missing> {
        let solved = solved(self.module, self.index)?;
        let defined = solved.normal_result(pc, instruction, register);
        Ok(match defined {
            Some(slot) => homes::rep_of(&*self.module.stage(), slot)? == Some(Rep::Static),
            None => false,
        })
    }

    /// A record of the construction at `pc`, from the arena: as many words as its site's records keep fields
    /// (`closed::Storage`), its site the one the solve gives the result the construction defines.
    pub(super) fn allocate(&mut self, pc: usize, result: Register) -> Result<ir::Value, Missing> {
        let after = self.module.solved[self.index as usize]
            .as_ref()
            .and_then(|solve| solve.before.get(pc + 1).and_then(Option::as_ref))
            .ok_or(Missing::Unread)?;
        let value = after.slots[usize::from(result)].value;
        let site = match *self.module.stage().sites(value) {
            [site] => site,
            _ => return Err(Missing::NoLayout),
        };
        Ok(self.record(site))
    }

    /// The record of an array literal at `site` (`Effect::Allocated`): its elements' place must be one the storage keeps.
    pub(super) fn allocate_array(&mut self, site: Site) -> Result<ir::Value, String> {
        match self.module.storage.element_place(&[site])? {
            Some(_) => Ok(self.record(site)),
            None => Err("an array literal whose elements keep no place".into()),
        }
    }

    /// The same storage backs a literal and a constructor's receiver. The site's proven lifetime picks where its words
    /// live (`Lifetime::placement`): static data, the activation's stack frame, the arena, or variables.
    pub(super) fn record(&mut self, site: Site) -> ir::Value {
        let bytes = self.module.storage.bytes(site);
        let address = match self.module.plans[site as usize].lifetime().placement() {
            Placement::Register => return self.declare_fields(site),
            Placement::StaticData => {
                let data = self.module.static_record(site, bytes);
                super::super::module::data_address(self.builder, data)
            }
            Placement::ActivationFrame => code::record_slot(self.builder, types::I64, bytes as u32),
            Placement::Collector => {
                let bytes = code::constant(self.builder, types::I64, bytes as i64);
                self.edge(Edge::Allocate, &[bytes])[0]
            }
        };
        self.module.storage.initialize(self.builder, site, address);
        address
    }

    /// The variables of a record `Placement::Register` keeps, in place of its memory: each named field's, declared here
    /// and given the word its memory would start with (`initial_word`). The record's own word is a constant no row
    /// reads, since every use of the record is a field access (`register_field`) or a copy of the word.
    fn declare_fields(&mut self, site: Site) -> ir::Value {
        for (atom, place) in self.module.storage.field_places(site) {
            let rep = held_rep(place.held);
            let Some(ty) = homes::machine(rep) else {
                continue;
            };
            let variable = self.builder.declare_var(ty);
            if let Some(value) = initial_word(self.builder, place.held) {
                self.builder.def_var(variable, value);
            }
            self.fields.insert((site, atom), (variable, rep));
        }
        code::constant(self.builder, types::I64, 0)
    }

    /// A field access of a record kept in variables: a read defines its result from the field's variable, a store writes
    /// the variable from its value's home. Whether `before`'s row was one. The proof of `Lifetime::Register` makes every
    /// use of such a record one of these or a copy, so no row of it reaches memory.
    pub(super) fn register_field(&mut self, before: &Snapshot) -> Result<bool, Missing> {
        let Some(Effect::Field { base, atom, access }) = before.effect else {
            return Ok(false);
        };
        let Some(site) = self.register_site(base) else {
            return Ok(false);
        };
        let (variable, rep) = self.field_variable(site, atom)?;
        match access {
            Access::Read(destination, _) => {
                let value = self.builder.use_var(variable);
                self.write(destination, value, rep, before)?;
            }
            Access::Store(source) => {
                let (builder, mut homes) = self.registers(before);
                let (word, held) = homes
                    .read(builder, Operand::register(source))
                    .ok_or(Missing::NoWordOperand)?;
                let converted = convert(builder, word, held, rep).map_err(|held| Missing::Conversion { held, rep })?;
                builder.def_var(variable, converted);
            }
        }
        Ok(true)
    }

    /// The site a field base names, where that site's records are kept in variables: its base names no other site.
    fn register_site(&self, base: Slot) -> Option<Site> {
        let stage = self.module.stage();
        match *stage.sites(base.value) {
            [site] if self.module.plans[site as usize].lifetime().placement() == Placement::Register => Some(site),
            _ => None,
        }
    }

    /// The variable and representation holding field `atom` of `site`'s record (`declare_fields`).
    fn field_variable(&self, site: Site, atom: u32) -> Result<(Variable, Rep), Missing> {
        self.fields.get(&(site, atom)).copied().ok_or_else(|| Missing::NoRegisterField {
            name: self.module.program.atoms.get(atom as usize).unwrap_or("?").to_owned(),
        })
    }
}
