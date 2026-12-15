//! The field and object accesses of a function's rows: named reads and stores of records, the static folds that
//! emit nothing, and a construction's record from the arena. Which access a row makes, its receiver's sites and
//! whether the receiver is a record are the solve's sealed answers (`Proofs::field_at`, `element_at`, `constructed_at`).
use super::super::homes;
use super::super::refusal::Missing;
use super::allocated::Emitted;
use super::{Definer, source_of};
use quench_layers::engine::closed::{
    ClosedProofs, ElementAt, ElementStore, ElementWrite, FieldAt, Homes, Rep, StoreAt, held_rep, initial_word,
};
use quench_layers::engine::closed_code::frontend::Variable;
use quench_layers::engine::closed_code::{self as code, ir, ir::types};
use quench_runtime::bytecode::{Register, WideInstruction};
use quench_runtime::staged::lifetime::{Placed};
use quench_facts::held::{ConstantKind, StoredProof, StoredValue};
use quench_runtime::staged::proofs::{Access, RowFacts, Site};
use quench_runtime::staged::proofs::Constructed;
use quench_runtime::staged::sealed::Held;

/// The element plans of one instruction: a read's, a store's and a literal definition's (`ClosedPlans`).
pub(super) type ElementPlans = (Option<ElementAt>, Option<ElementStore>, Option<ElementWrite>);

impl Definer<'_, '_, '_> {
    /// Supply the shared property row with a sealed place or a value held by the solve.
    pub(super) fn field_plans(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        tickets: &mut ClosedProofs,
    ) -> Result<(Option<FieldAt>, Option<StoreAt>), Missing> {
        let module = self.module;
        let Some(field) = module.world.proven(|proofs| proofs.field_at(self.index, pc)) else {
            return Ok((None, None));
        };
        let name = || self.module.program.atoms.get(atom.index()).unwrap_or("?");
        // The receiver must be a record even when its field has no residual word.
        let sites = field.record_sites().map_err(|atom| Missing::NotRecord { name: module.atom_name(atom).to_owned() })?;
        if let Some(plans) = self.register_read(pc, access, atom)? {
            return Ok(plans);
        }
        let defined = match access {
            Access::Read(destination, _) => self.defines_static(pc, instruction, destination)?,
            _ => false,
        };
        if defined {
            return Ok((Some(FieldAt::Known(None)), None));
        }
        self.refuse_error_name(access, atom, sites)?;
        if let Some(plans) = self.register_store(pc, access, atom, tickets)? {
            return Ok(plans);
        }
        let place = module.storage.place(sites, atom).map_err(|why| Missing::Place { name: module.atom_name(atom).to_owned(), why })?;
        match (access, place) {
            (Access::Read(..), Some(place)) => Ok((Some(FieldAt::Sealed(place)), None)),
            (Access::Store(_), Some(place)) => {
                let proof = tickets.stored.push(self.stored(pc, atom)?);
                Ok((None, Some(StoreAt::Sealed(place, proof))))
            }
            (Access::Store(value), None)
                if homes::rep_of(&*self.module.stage(), before.slots[value.index()])? == Some(Rep::Static) =>
            {
                Ok((None, Some(StoreAt::Folded)))
            }
            _ => Err(Missing::NoWordField { name: module.atom_name(atom).to_owned() }),
        }
    }

    /// The plan of a read of a field of a record kept in variables (`Placement::Register`): the variable's value, which
    /// the row's `Known` plan takes. `None` where the record is kept in memory, or the access is no read.
    fn register_read(&mut self, pc: usize, access: Access, atom: u32) -> Result<Option<(Option<FieldAt>, Option<StoreAt>)>, Missing> {
        match (access, self.register_access(pc)) {
            (Access::Read(..), Some((site, _, _))) => {
                let (variable, rep) = self.field_variable(site, atom)?;
                let value = self.builder.use_var(variable);
                Ok(Some((Some(FieldAt::Known(Some((value, rep)))), None)))
            }
            _ => Ok(None),
        }
    }

    /// The plan of a store to a field of a record kept in variables: the variable is defined from the value, under the
    /// proof its lifetime gave the store (`Proofs::store_proof`, `StorePlan::Variable`). `None` where no such record is.
    fn register_store(
        &mut self,
        pc: usize,
        access: Access,
        atom: u32,
        tickets: &mut ClosedProofs,
    ) -> Result<Option<(Option<FieldAt>, Option<StoreAt>)>, Missing> {
        match (access, self.register_access(pc)) {
            (Access::Store(_), Some((site, _, _))) => {
                let (variable, rep) = self.field_variable(site, atom)?;
                let proof = tickets.stored.push(self.stored(pc, atom)?);
                Ok(Some((None, Some(StoreAt::Variable { variable, rep, proof }))))
            }
            _ => Ok(None),
        }
    }

    /// Refuses a store of `atom` into `sites` where it is the `name` of an Error record: its printer reads the record's
    /// class word where a name would be.
    fn refuse_error_name(&self, access: Access, atom: u32, sites: &[Site]) -> Result<(), Missing> {
        let module = self.module;
        let stores_name = matches!(access, Access::Store(_)) && module.atom_name(atom) == "name";
        match stores_name && sites.iter().any(|&site| module.storage.error_class(site).is_some()) {
            true => Err(Missing::ErrorClassName),
            false => Ok(()),
        }
    }

    /// The element plans of an indexed access the solve proves one word of its array's records (`Proofs::element_at`):
    /// the element place those records keep (`Storage::element_place`). A read takes the read plan; a store and a
    /// literal's definition take the store and the write plans, and the row reads the one its operation uses. An
    /// access the solve does not bound takes none, and the row refuses it.
    pub(super) fn element_plans(&self, pc: usize, tickets: &mut ClosedProofs) -> Result<ElementPlans, String> {
        let module = self.module;
        let Some(element) = module.world.proven(|proofs| proofs.element_at(self.index, pc)) else {
            return Ok((None, None, None));
        };
        let place = module
            .storage
            .element_place(element.sites())?
            .ok_or("an element of records that keep no element word")?;
        let Some(proof) = element.write() else {
            return Ok((Some(ElementAt::Indexed(place)), None, None));
        };
        let rep = homes::proven_rep(proof).map_err(|why| why.to_string())?;
        // An int32 widens into a binary64 element; any other representation must be the element's own.
        let widen = match (rep, place.held) {
            (Some(Rep::Int32), Held::Float64) => true,
            (Some(Rep::Int32), Held::Int32) | (Some(Rep::Float64), Held::Float64) | (Some(Rep::Word), Held::Word) => false,
            _ => return Err("an element stored a representation its place does not keep".into()),
        };
        let store = tickets.stored.push(
            self.proven(|proofs| proofs.element_store_proof(self.index, pc))
                .ok_or("an element stored where its array's home may not hold its value")?,
        );
        Ok((
            None,
            Some(ElementStore { place, widen, store, through: None, grow: None, step: None }),
            Some(ElementWrite { place, widen, store, kept: None }),
        ))
    }

    /// Writes `value` of representation `rep` to `register`'s home.
    pub(super) fn write(
        &mut self,
        register: Register,
        value: ir::Value,
        rep: Rep,
        before: &RowFacts,
    ) -> Result<(), Missing> {
        let (builder, mut homes) = self.registers(before);
        homes.write(builder, register, value, rep);
        homes.refused.map_or(Ok(()), Err)
    }

    /// Whether `instruction` is a Static fold: it only moves a value the build holds whole (a closure of the program,
    /// a constant) into a register or an environment slot, so it emits nothing. Every read of such a slot reads the
    /// value whole too (its fact is the join of its stores), so no store needs to happen.
    pub(super) fn static_fold(&self, pc: usize, instruction: WideInstruction) -> Result<bool, Missing> {
        use quench_runtime::bytecode::{Decoder, FieldLayout, InstructionField};
        if let Some(slot) = self.proven(|proofs| proofs.open_at(self.index, pc)) {
            let (program, local) = self.module.set.function(source_of(self.module, self.index)?);
            return Ok(program.function(local as usize).plain_local(program, usize::from(slot)));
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
            let stored = before.slots[instruction.register_a().index()];
            return Ok(homes::rep_of(&*self.module.stage(), stored)? == Some(Rep::Static));
        }
        Ok(false)
    }

    /// Whether `instruction` at `pc` defines `register` with a value the build holds whole, as the solve holds it
    /// where each successor starts.
    pub(super) fn defines_static(&self, pc: usize, instruction: WideInstruction, register: Register) -> Result<bool, Missing> {
        let defined = self.proven(|proofs| proofs.rep_normal(self.index, pc, instruction, register));
        Ok(homes::proven_rep(defined)? == Some(Rep::Static))
    }

    /// A record of the construction at `pc`, from the arena: as many words as its site's records keep fields
    /// (`closed::Storage`), its site the one the solve gives the result the construction defines.
    pub(super) fn allocate(&mut self, pc: usize, result: Register) -> Result<ir::Value, Missing> {
        let after = self.module.solved[self.index as usize]
            .as_ref()
            .and_then(|solve| solve.before.get(pc + 1).and_then(Option::as_ref))
            .ok_or(Missing::Unread)?;
        let value = after.slots[result.index()].value;
        let site = match *self.module.stage().sites(value) {
            [site] => site,
            _ => return Err(Missing::NoLayout),
        };
        Ok(self.record(site))
    }

    /// The record of an array literal at `site` (`Effect::Allocated`): its elements' place must be one the storage keeps.
    pub(super) fn allocate_array(&mut self, site: Site) -> Result<Emitted, String> {
        match self.module.storage.element_place(&[site])? {
            Some(_) => Ok(self.record(self.proof_of(site))),
            None => Err("an array literal whose elements keep no place".into()),
        }
    }

    /// The placement proof of `site`, from the solve's plan table: the only source of a site's placement.
    pub(super) fn proof_of(&self, site: Site) -> Placed {
        self.module.world.proven(|proofs| proofs.placed(site))
    }

    /// The variables of a record `Placed::Register` keeps, in place of its memory: each named field's, declared here
    /// and given the word its memory would start with (`initial_word`). The record's own word is a constant no row
    /// reads, since every use of the record is a field access (`field_plans`) or a copy of the word.
    pub(super) fn declare_fields(&mut self, site: Site) -> ir::Value {
        for (atom, place) in self.module.storage.field_places(site) {
            let rep = held_rep(place.held);
            let Some(ty) = homes::machine(rep) else {
                continue;
            };
            let variable = self.builder.declare_var(ty);
            if let Some(value) = initial_word(self.builder, place.held) {
                self.define_field(variable, StoredValue::with(value, StoredProof::of_constant(ConstantKind::Undefined)));
            }
            self.fields.insert((site, atom), (variable, rep));
        }
        code::constant(self.builder, types::I64, 0)
    }

    /// The record a field access at `pc` names, where that record is kept in variables (`Placed::Register`): its site, the
    /// atom and the access. Its base names no other site.
    fn register_access(&self, pc: usize) -> Option<(Site, u32, Access)> {
        let module = self.module;
        let field = module.world.proven(|proofs| proofs.field_at(self.index, pc))?;
        let register = |site: &Site| matches!(module.world.proven(|proofs| proofs.placed(*site)), Placed::Register(_));
        let site = field.sole_site().filter(register)?;
        Some((site, field.atom(), field.access()))
    }

    /// Defines the variable of a register-kept field with the word it takes: the word leaves its store only with the proof
    /// its `StoredValue` carries, as a sealed store's does (`optic::PlaceLens::put`).
    fn define_field(&mut self, variable: Variable, value: StoredValue<ir::Value>) {
        self.builder.def_var(variable, value.word());
    }

    /// The proof that the field store at `pc` may hold its value in its object's home (`Proofs::store_proof`): a
    /// refusal where the rule refuses it.
    fn stored(&self, pc: usize, atom: u32) -> Result<StoredProof, Missing> {
        self.proven(|proofs| proofs.store_proof(self.index, pc)).ok_or_else(|| Missing::StoreHome {
            name: self.module.atom_name(atom).to_owned(),
        })
    }

    /// The variable and representation holding field `atom` of `site`'s record (`declare_fields`).
    fn field_variable(&self, site: Site, atom: u32) -> Result<(Variable, Rep), Missing> {
        self.fields.get(&(site, atom)).copied().ok_or_else(|| Missing::NoRegisterField {
            name: self.module.atom_name(atom).to_owned(),
        })
    }
}
