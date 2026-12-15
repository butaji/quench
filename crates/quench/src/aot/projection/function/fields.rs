//! The field and object accesses of a function's rows: named reads and stores of records, the Static reads a row
//! defines without a word, and a construction's record from the arena. Which access a row makes, its receiver's sites and
//! whether the receiver is a record are the solve's sealed answers (`Proofs::field_at`, `element_at`, `constructed_at`).
use super::super::homes;
use super::super::refusal::Missing;
use super::allocated::Emitted;
use super::Definer;
use quench_layers::engine::closed::{
    ClosedProofs, ElementAt, ElementStore, ElementWrite, FieldAt, Homes, Rep, StoreAt, held_rep, initial_word,
};
use quench_layers::engine::closed_code::frontend::Variable;
use quench_layers::engine::closed_code::{self as code, ir, ir::types};
use quench_runtime::bytecode::{Atom, Register};
use quench_runtime::staged::lifetime::{Placed};
use quench_facts::held::{ConstantKind, StoredProof, StoredValue};
use quench_runtime::staged::proofs::{Access, Property, RowFacts, Site};
use quench_runtime::staged::proofs::Constructed;
use quench_runtime::staged::sealed::Held;

/// The element plans of one instruction: a read's, a store's and a literal definition's (`ClosedPlans`).
pub(super) type ElementPlans = (Option<ElementAt>, Option<ElementStore>, Option<ElementWrite>);

/// A named access the solve proves of one row, copied out of the query: its atom, its access, its receiver's one site
/// (`Field::sole_site`) and its receiver's sites where the solve proves it a record (`Field::record_sites`).
pub(super) struct FieldAccess {
    pub(super) atom: Atom,
    access: Access,
    sole: Option<Site>,
    records: Result<Vec<Site>, Atom>,
}

impl Definer<'_, '_, '_> {
    /// Supply the shared property row with a sealed place or a value held by the solve.
    pub(super) fn field_plans(
        &mut self,
        pc: usize,
        static_result: bool,
        tickets: &mut ClosedProofs,
    ) -> Result<(Option<FieldAt>, Option<StoreAt>), Missing> {
        let module = self.module;
        let Some(field) = self.field_access(pc) else {
            return Ok((None, None));
        };
        let (atom, access) = (field.atom, field.access);
        // The receiver must be a record even when its field has no residual word.
        let sites = field.records.map_err(|atom| Missing::NotRecord { name: module.atom_name(atom).to_owned() })?;
        if let Some(plans) = self.register_read(pc, access, atom)? {
            return Ok(plans);
        }
        // A read whose result is Static is the caller's value, not a word of the record (`ClosedPlans::static_result`).
        if static_result && matches!(access, Access::Read(..)) {
            return Ok((Some(FieldAt::Known(None)), None));
        }
        self.refuse_error_name(access, atom, &sites)?;
        if let Some(plans) = self.register_store(pc, access, atom, tickets)? {
            return Ok(plans);
        }
        let place = module.storage.place(&sites, atom).map_err(|why| Missing::Place { name: module.atom_name(atom).to_owned(), why })?;
        match (access, place) {
            (Access::Read(..), Some(place)) => Ok((Some(FieldAt::Sealed(place)), None)),
            (Access::Store(_), Some(place)) => {
                let proof = tickets.push(self.stored(pc, atom)?);
                Ok((None, Some(StoreAt::Sealed(place, proof))))
            }
            (Access::Store(value), None)
                if homes::proven_rep(self.proven(|proofs| proofs.rep_at(self.index, pc, value)))? == Some(Rep::Static) =>
            {
                Ok((None, Some(StoreAt::Folded)))
            }
            _ => Err(Missing::NoWordField { name: module.atom_name(atom).to_owned() }),
        }
    }

    /// The plan of a read of a field of a record kept in variables (`Placement::Register`): the variable's value, which
    /// the row's `Known` plan takes. `None` where the record is kept in memory, or the access is no read.
    fn register_read(&mut self, pc: usize, access: Access, atom: Atom) -> Result<Option<(Option<FieldAt>, Option<StoreAt>)>, Missing> {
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
        atom: Atom,
        tickets: &mut ClosedProofs,
    ) -> Result<Option<(Option<FieldAt>, Option<StoreAt>)>, Missing> {
        match (access, self.register_access(pc)) {
            (Access::Store(_), Some((site, _, _))) => {
                let (variable, rep) = self.field_variable(site, atom)?;
                let proof = tickets.push(self.stored(pc, atom)?);
                Ok(Some((None, Some(StoreAt::Variable { variable, rep, proof }))))
            }
            _ => Ok(None),
        }
    }

    /// Refuses a store of `atom` into `sites` where it is the `name` of an Error record: its printer reads the record's
    /// class word where a name would be.
    fn refuse_error_name(&self, access: Access, atom: Atom, sites: &[Site]) -> Result<(), Missing> {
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
        let Some((sites, write)) = module.world.proven(|proofs| match proofs.property_at(self.index, pc)? {
            Property::Element(element) => Some((element.sites().to_vec(), element.write())),
            Property::Field(_) => None,
        }) else {
            return Ok((None, None, None));
        };
        let place = module
            .storage
            .element_place(&sites)?
            .ok_or("an element of records that keep no element word")?;
        let Some(proof) = write else {
            return Ok((Some(ElementAt::Indexed(place)), None, None));
        };
        let rep = homes::proven_rep(proof).map_err(|why| why.to_string())?;
        // An int32 widens into a binary64 element; any other representation must be the element's own.
        let widen = match (rep, place.held) {
            (Some(Rep::Int32), Held::Float64) => true,
            (Some(Rep::Int32), Held::Int32) | (Some(Rep::Float64), Held::Float64) | (Some(Rep::Word), Held::Word) => false,
            _ => return Err("an element stored a representation its place does not keep".into()),
        };
        let store = tickets.push(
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

    /// A record of the construction at `pc`, from the arena: as many words as its site's records keep fields
    /// (`closed::Storage`), its site the one the solve gives the result the construction defines.
    pub(super) fn allocate(&mut self, pc: usize, result: Register) -> Result<Emitted, Missing> {
        let module = self.module;
        let site = module
            .world
            .proven(|proofs| proofs.constructed_at(self.index, pc, result))
            .map_err(|why| match why {
                Constructed::Unread => Missing::Unread,
                Constructed::Unnamed => Missing::NoLayout,
            })?;
        Ok(self.record(self.proof_of(site)))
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
    fn register_access(&self, pc: usize) -> Option<(Site, Atom, Access)> {
        let module = self.module;
        let field = self.field_access(pc)?;
        let register = |site: &Site| matches!(module.world.proven(|proofs| proofs.placed(*site)), Placed::Register(_));
        let site = field.sole.filter(register)?;
        Some((site, field.atom, field.access))
    }

    /// The named access row `pc` makes, copied out of the solve (`Proofs::property_at`): `None` where the row names none.
    pub(super) fn field_access(&self, pc: usize) -> Option<FieldAccess> {
        self.proven(|proofs| match proofs.property_at(self.index, pc)? {
            Property::Field(field) => Some(FieldAccess {
                atom: field.atom(),
                access: field.access(),
                sole: field.sole_site(),
                records: field.record_sites().map(<[Site]>::to_vec),
            }),
            Property::Element(_) => None,
        })
    }

    /// Defines the variable of a register-kept field with the word it takes: the word leaves its store only with the proof
    /// its `StoredValue` carries, as a sealed store's does (`optic::FieldLens::put`).
    fn define_field(&mut self, variable: Variable, value: StoredValue<ir::Value>) {
        self.builder.def_var(variable, value.word());
    }

    /// The proof that the field store at `pc` may hold its value in its object's home (`Proofs::store_proof`): a
    /// refusal where the rule refuses it.
    fn stored(&self, pc: usize, atom: Atom) -> Result<StoredProof, Missing> {
        self.proven(|proofs| proofs.store_proof(self.index, pc)).ok_or_else(|| Missing::StoreHome {
            name: self.module.atom_name(atom).to_owned(),
        })
    }

    /// The variable and representation holding field `atom` of `site`'s record (`declare_fields`).
    fn field_variable(&self, site: Site, atom: Atom) -> Result<(Variable, Rep), Missing> {
        self.fields.get(&(site, atom)).copied().ok_or_else(|| Missing::NoRegisterField {
            name: self.module.atom_name(atom).to_owned(),
        })
    }
}
