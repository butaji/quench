//! The field and object accesses of a function's rows: named reads and stores of records, the static folds that
//! emit nothing, and a construction's record from the arena. Which access a row makes, its receiver's sites and
//! whether the receiver is a record are the solve's sealed answers (`Proofs::property_at`, `constructed_at`).
use super::super::homes;
use super::super::refusal::Missing;
use super::allocated::Emitted;
use super::Definer;
use quench_layers::engine::closed::{
    ClosedProofs, ElementAt, ElementStore, ElementWrite, FieldAt, LiteralField, Rep, StoreAt, held_rep, initial_word,
};
use quench_layers::engine::closed_code::Variable;
use quench_layers::engine::closed_code::{self as code, ir, ir::types};
use quench_runtime::bytecode::{Atom, Register};
use quench_runtime::staged::lifetime::Placed;
use quench_facts::held::{ConstantKind, StoredProof, StoredValue};
use quench_runtime::staged::proofs::{Access, Element, Field, Site};
use quench_runtime::staged::proofs::Constructed;
use quench_runtime::staged::sealed::Held;

/// The element plans of one instruction: a read's, a store's and a literal definition's (`ClosedPlans`).
pub(super) type ElementPlans = (Option<ElementAt>, Option<ElementStore>, Option<ElementWrite>);

/// Whether a stored element widens into its place: an int32 widens into a binary64 element; any other
/// representation must be the element's own.
fn element_widens(rep: Option<Rep>, held: Held) -> Result<bool, String> {
    match (rep, held) {
        (Some(Rep::Int32), Held::Float64) => Ok(true),
        (Some(Rep::Int32), Held::Int32)
        | (Some(Rep::Float64), Held::Float64)
        | (Some(Rep::Word), Held::Word)
        | (Some(Rep::Byte), Held::Byte)
        | (Some(Rep::MaybeByte), Held::Word) => Ok(false),
        _ => Err("an element stored a representation its place does not keep".into()),
    }
}

impl Definer<'_, '_, '_> {
    /// The plan of a field read that needs no place: the value of the register that holds the
    /// field's one site, or the static result. `None` where neither applies.
    fn held_field_read(
        &mut self,
        field: &Field<'_>,
        register: Option<Site>,
        static_result: bool,
    ) -> Result<Option<FieldAt>, Missing> {
        let access = field.access();
        if let (Access::Read(..), Some(site)) = (access, register) {
            let (variable, rep) = self.field_variable(site, field.atom())?;
            let value = self.builder.use_var(variable);
            return Ok(Some(FieldAt::Known(Some((value, rep)))));
        }
        if static_result && matches!(access, Access::Read(..)) {
            return Ok(Some(FieldAt::Known(None)));
        }
        Ok(None)
    }

    /// Supply the shared property row with a sealed place or a value held by the solve.
    pub(super) fn field_plans(
        &mut self,
        pc: usize,
        static_result: bool,
        field: &Field<'_>,
        tickets: &mut ClosedProofs,
    ) -> Result<(Option<FieldAt>, Option<StoreAt>), Missing> {
        let module = self.module;
        let (atom, access) = (field.atom(), field.access());
        // The receiver must be a record even when its field has no residual word.
        let sites = field.record_sites().map_err(|atom| Missing::NotRecord { name: module.atom_name(atom).to_owned() })?;
        let register = field.sole_site().filter(|&site| matches!(self.proof_of(site), Placed::Register(_)));
        if let Some(read) = self.held_field_read(field, register, static_result)? {
            return Ok((Some(read), None));
        }
        self.refuse_error_name(access, atom, sites)?;
        if let (Access::Store(_), Some(site)) = (access, register) {
            let (variable, rep) = self.field_variable(site, atom)?;
            let proof = tickets.push(self.stored(pc, atom)?);
            return Ok((None, Some(StoreAt::Variable { variable, rep, proof })));
        }
        self.sealed_field_plans(pc, field, sites, tickets)
    }

    /// The plans of a field access whose record keeps the field in memory: its place in the storage, a store's proof,
    /// or the folded store of a static value.
    fn sealed_field_plans(
        &self,
        pc: usize,
        field: &Field<'_>,
        sites: &[Site],
        tickets: &mut ClosedProofs,
    ) -> Result<(Option<FieldAt>, Option<StoreAt>), Missing> {
        let module = self.module;
        let (atom, access) = (field.atom(), field.access());
        let place = module.storage.place(sites, atom).map_err(|why| Missing::Place { name: module.atom_name(atom).to_owned(), why })?;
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

    /// The element plans of an indexed access the solve proves one word of its array's records (`Proofs::property_at`),
    /// at the element place those records keep (`Storage::element_place`): a read takes the read plan, a store and a
    /// literal's definition the store and write plans. An access the solve does not bound takes none.
    pub(super) fn element_plans(&self, pc: usize, element: &Element<'_>, tickets: &mut ClosedProofs) -> Result<ElementPlans, String> {
        let storage = &self.module.storage;
        let place = storage
            .element_place(element.sites())?
            .ok_or("an element of records that keep no element word")?;
        let Some(proof) = element.write() else {
            return Ok((Some(ElementAt::Indexed(place)), None, None));
        };
        let rep = homes::proven_rep(proof).map_err(|why| why.to_string())?;
        let widen = element_widens(rep, place.held)?;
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

    /// A record of the construction at `pc`, from the arena: as many words as its site's records keep fields
    /// (`closed::Storage`), its site the one the solve gives the result the construction defines.
    pub(super) fn allocate(&mut self, pc: usize, result: Register) -> Result<Emitted, Missing> {
        let site = self.proven(|proofs| proofs.constructed_at(self.index, pc, result)).map_err(|why| match why {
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

    /// The field stores of the populated record literal at `pc` makes into `site`'s record (`Proofs::literal_stores`): each
    /// key's sealed place, the register its value is in and the store's proof. A static record keeps its fields already,
    /// and a register-placed record has no sealed place (refused by `NoWordField`).
    pub(super) fn literal_fields(
        &self,
        pc: usize,
        site: Site,
        tickets: &mut ClosedProofs,
    ) -> Result<Vec<LiteralField>, Missing> {
        if matches!(self.proof_of(site), Placed::Static(_)) {
            return Ok(Vec::new());
        }
        let stores = self
            .proven(|proofs| proofs.literal_stores(self.index, pc, site))
            .ok_or(Missing::NoLayout)?;
        let module = self.module;
        stores
            .into_iter()
            .map(|(atom, register, proof)| {
                let name = module.atom_name(atom).to_owned();
                let place = module
                    .storage
                    .place(&[site], atom)
                    .map_err(|why| Missing::Place { name: name.clone(), why })?
                    .ok_or(Missing::NoWordField { name })?;
                Ok(LiteralField { place, register, proof: tickets.push(proof) })
            })
            .collect()
    }

    /// The placement proof of `site`, from the solve's plan table: the only source of a site's placement.
    pub(super) fn proof_of(&self, site: Site) -> Placed {
        self.module.world.proven(|proofs| proofs.placed(site))
    }

    /// The variables of a record `Placed::Register` keeps, in place of its memory: each named field's, declared here
    /// and given the word its memory would start with (`initial_word`). The record's own word is a constant no row
    /// reads, since every use of the record is a field access (`field_plans`) or a copy of the word.
    pub(super) fn declare_fields(&mut self, site: Site) -> ir::Value {
        let module = self.module;
        for (atom, place) in module.storage.field_places(site) {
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

    /// Defines the variable of a register-kept field with the word it takes: the word leaves its store only with the proof
    /// its `StoredValue` carries, as a sealed store's does (`optic::PlaceLens::put`).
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
