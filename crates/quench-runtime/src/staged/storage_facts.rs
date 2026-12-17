//! The storage the solve proves a closed program keeps, decided on the solver's side: which environment cell, which field
//! of a record and which element of an array holds a word, and in which representation (`ClosedRep`). The closed layer
//! lays those words out in memory (`closed::Storage`) and reads only these answers. A site's fields are the named
//! properties its stores and reads name; its elements are the one word each element of its arrays keeps, where the
//! solve proves the array's length.
use crate::bytecode::{Atom, Op};
use crate::typed_ir::Type;
use std::collections::BTreeSet;
use super::abstract_flow::Solved;
use super::abstract_frame::{Access, Effect, Slot, Snapshot};
use super::abstract_stage::{Abstract, Site};
use super::closed_numbers::NumberHeld;
use super::error_class::ErrorClass;
use super::program_set::ProgramSet;
use super::proofs::{ClosedRep, Making, join_reps, rep_of_slot};
use super::sealed::Held;
use super::solved_fold::{RowAt, fold_forward};
use quench_rows::RowRef;
use quench_rows::interpret::{M, Semantics};

/// The storage of a closed program: the representation each environment slot keeps, and each site's fields and elements.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StorageFacts {
    /// The representation each environment slot keeps, by slot (`None`: a slot with no word).
    cells: Vec<Option<ClosedRep>>,
    /// Each site's fields and elements, by site.
    sites: Vec<SiteFacts>,
}

/// What the solve proves of one site's records: its named fields in atom order, each with the representation it keeps
/// (`None`: a field with no word), the word its elements keep, and, for an Error record, its class.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SiteFacts {
    fields: Vec<(Atom, Option<ClosedRep>)>,
    elements: Option<Elements>,
    error: Option<ErrorSite>,
}

/// The layout facts of an Error record (`error_class`): its class, the atom of its message, which the record holds
/// at `error_class::MESSAGE_WORD` whatever the other fields are, and whether that message is an own field at all
/// (`has_message`: its construction gave one).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ErrorSite {
    class: ErrorClass,
    message: Atom,
    has_message: bool,
}

impl ErrorSite {
    /// The class the record's class word names.
    pub fn class(self) -> ErrorClass {
        self.class
    }

    /// The atom of the record's message field.
    pub fn message(self) -> Atom {
        self.message
    }

    /// Whether the record's construction gave it a message, so `message` is one of its own fields.
    pub fn has_message(self) -> bool {
        self.has_message
    }
}

/// The one word every element of a site's arrays keeps, and how many elements each record holds (`Abstract::dense_at`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Elements {
    origin: super::encodings::Origin,
    rep: ClosedRep,
    length: usize,
}

impl Elements {
    /// Guest keys are scaled by the ordinary element row. Fold their
    /// origin into the displacement once, when laying out the record.
    pub fn place(&self, words: usize, held: Held) -> super::sealed::Place {
        super::sealed::Place::elements(words, held, self.origin)
    }

    /// The representation each element keeps.
    pub fn rep(&self) -> ClosedRep {
        self.rep
    }

    /// How many elements each record holds.
    pub fn length(&self) -> usize {
        self.length
    }
}

impl SiteFacts {
    /// The named fields of the site's records, in atom order, each with the representation it keeps.
    pub fn fields(&self) -> &[(Atom, Option<ClosedRep>)] {
        &self.fields
    }

    /// The element word the site's arrays keep, where the solve proves one.
    pub fn elements(&self) -> Option<Elements> {
        self.elements
    }

    /// The Error record facts of the site, where it is an Error record.
    pub fn error(&self) -> Option<ErrorSite> {
        self.error
    }

    /// The representation field `atom` keeps; `None` outside the fields, and `Some(None)` for a field with no word.
    fn field(&self, atom: Atom) -> Option<Option<ClosedRep>> {
        let at = self.fields.binary_search_by_key(&atom, |field| field.0).ok()?;
        Some(self.fields[at].1)
    }
}

/// A read across several receiver sites needs the same machine word at each
/// site. It cannot supply a missing store or change a different reader's ABI.
#[derive(Clone, Copy)]
enum FieldUse {
    Place(Option<ClosedRep>),
    SharedDouble,
    Shared,
    Double,
    Keep,
}

type FieldEntry = ((Site, Atom), FieldUse);

impl FieldUse {
    fn resolve(
        group: &[FieldEntry],
        initial: impl FnOnce(bool) -> Option<ClosedRep>,
    ) -> Result<Option<Option<ClosedRep>>, String> {
        let mut places = group.iter().filter_map(|(_, access)| match access {
            Self::Place(rep) => Some(*rep),
            _ => None,
        });
        // A live constructor also defines a field. Recover it lazily when
        // the named stores did not already establish a place. Shared reads
        // can use a scalar initializer at every site. A reference needs a
        // single identity until the child lifetimes can be joined.
        let first = match places.next() {
            Some(place) => place,
            None => {
                let shared = group.iter().any(|(_, use_)| matches!(use_, Self::Shared | Self::SharedDouble));
                let Some(rep) = initial(shared) else { return Ok(None) };
                Some(rep)
            }
        };
        let rep = places.try_fold(first, join_reps)?;
        if rep == Some(ClosedRep::Int32)
            && group.iter().any(|(_, use_)| matches!(use_, Self::SharedDouble))
            && !group.iter().any(|(_, use_)| matches!(use_, Self::Keep | Self::Shared))
        {
            return join_reps(rep, Some(ClosedRep::Float64)).map(Some);
        }
        Ok(Some(rep))
    }
}

impl StorageFacts {
    /// The storage the solve of `solved` proves, or why it refuses: a field whose stores join no one representation, a
    /// property with no ordinary data slot, or a capture no word holds.
    pub fn of(set: &ProgramSet<'_>, stage: &Abstract, solved: &[Option<Solved>]) -> Result<Self, String> {
        let mut collect = fold_forward(set, solved, &Stores { stage }, Collect::default());
        if let Some(why) = collect.error.take() {
            return Err(why);
        }
        collect.seal(stage, solved)
    }

    /// The representation each environment slot keeps, by slot.
    pub fn cells(&self) -> &[Option<ClosedRep>] {
        &self.cells
    }

    /// Each site's storage, by site.
    pub fn sites(&self) -> &[SiteFacts] {
        &self.sites
    }

    /// Whether field `atom` of `site`'s records keeps a word: a representation with a held word, where a static field or
    /// one with no field keeps none.
    pub fn word_held(&self, site: Site, atom: Atom) -> bool {
        let rep = self.sites.get(site as usize).and_then(|facts| facts.field(atom)).flatten();
        rep.and_then(held_of).is_some()
    }

    /// The site's facts, creating the entry of every site up to it.
    fn site_mut(&mut self, site: Site) -> &mut SiteFacts {
        let index = site as usize;
        if self.sites.len() <= index {
            self.sites.resize_with(index + 1, SiteFacts::default);
        }
        &mut self.sites[index]
    }

    /// Joins the representations each site's field takes over its stores and reads, in atom order per site.
    fn join_fields(
        &mut self, mut fields: Vec<FieldEntry>, stage: &Abstract, solved: &[Option<Solved>],
        nullable: &BTreeSet<Site>,
    ) -> Result<(), String> {
        fields.sort_unstable_by_key(|field| field.0);
        for group in fields.chunk_by(|a, b| a.0 == b.0) {
            let (site, atom) = group[0].0;
            if let Some(rep) = FieldUse::resolve(group, |shared| initializer(stage, solved, site, atom, nullable, shared))? {
                self.site_mut(site).fields.push((atom, rep));
            }
        }
        Ok(())
    }

    /// Each Error record's site holds its class and its message field, at the place `error_class` gives it: the message
    /// field is a word, whatever stores name it (a store of another representation is refused).
    fn mark_errors(&mut self, stage: &Abstract) -> Result<(), String> {
        let message = stage.objects.message;
        for (site, record) in stage.error_sites() {
            let facts = self.site_mut(site);
            match facts.fields.binary_search_by_key(&message, |field| field.0) {
                Ok(at) if facts.fields[at].1 != Some(ClosedRep::Word) => {
                    return Err("an Error record's message kept at a non-word representation".into());
                }
                Ok(_) => {}
                Err(at) => facts.fields.insert(at, (message, Some(ClosedRep::Word))),
            }
            facts.error = Some(ErrorSite {
                class: record.class,
                message,
                has_message: record.has_message,
            });
        }
        Ok(())
    }

    /// Each site's elements keep one word: the join of every store to its arrays, with the length `dense_at` proves. A site
    /// whose stores do not join, or whose arrays the solve may hole, keeps none.
    fn join_elements(&mut self, stage: &Abstract, mut elements: Vec<(Site, Option<ClosedRep>)>, unplaced: &[Site]) {
        elements.sort_unstable_by_key(|store| store.0);
        for group in elements.chunk_by(|a, b| a.0 == b.0) {
            let site = group[0].0;
            let joined = group.iter().try_fold(None, |known, &(_, rep)| join_reps(known, rep));
            let (Ok(Some(rep)), false, Some(length)) = (joined, unplaced.contains(&site), stage.dense_at(site)) else {
                continue;
            };
            self.site_mut(site).elements = Some(Elements {
                origin: stage.element_origin(site),
                rep,
                length: length as usize,
            });
        }
    }
}

/// The stores, captures and element writes the solve's rows make, before each is joined into one representation.
#[derive(Default)]
struct Collect {
    /// Each environment access, by slot, with the representation its value takes.
    captures: Vec<(usize, Option<ClosedRep>)>,
    /// Placement evidence and reader constraints, grouped by site and atom.
    fields: Vec<FieldEntry>,
    /// Record addresses consumed by comparisons while still nullable.
    nullable: BTreeSet<Site>,
    /// Each element write's site, with the representation it stores.
    elements: Vec<(Site, Option<ClosedRep>)>,
    /// The sites an element write names no representation for: their elements keep no place.
    unplaced: Vec<Site>,
    /// The first refusal the rows name, with the row it is at (`None` while every row is admitted).
    error: Option<String>,
}

/// The storage rules as a semantics over the fold's rows: each row's stores, captures and element writes are collected,
/// and the first refusal is kept.
struct Stores<'s> {
    stage: &'s Abstract,
}

impl<'s> Semantics for Stores<'s> {
    type State = Collect;
    type Event = RowAt<'s>;

    fn step(&self, _: RowRef, mut collect: Collect, at: RowAt<'s>) -> M<Collect> {
        if collect.error.is_none()
            && let Err((kind, why)) = collect.row(self.stage, &at)
        {
            collect.error = Some(format!("function {}: pc {} {kind}: {why}", at.function, at.pc));
        }
        M::pure(collect)
    }
}

/// Only identity on two address-bearing registers preserves a missing
/// arm without inspecting a tagged value. A comparison with a constant
/// or a register containing only nil still needs an independent proof.
fn record_identity(stage: &Abstract, at: &RowAt<'_>, reads: &[crate::bytecode::Register]) -> bool {
    let operator = match at.instruction.op() {
        Op::Binary => at.instruction.binary_operator(),
        Op::JumpBinaryFalse => at.instruction.binary_operator_field(),
        _ => return false,
    };
    let identity = super::Comparison::of_operator(operator).record_identity(at.effect).is_some();
    identity && reads.len() == 2 && reads.iter().all(|reg| {
        let slot = at.before.slots[reg.index()];
        slot.ty.is_subtype(super::compare::OPTIONAL_RECORD)
            && !stage.sites(slot.value).is_empty()
            && matches!(rep_of_slot(stage, slot), Ok(Some(ClosedRep::Word)))
    })
}

impl Collect {
    /// Collects one row's storage facts. A refusal names its kind of access, for the message.
    fn row(&mut self, stage: &Abstract, at: &RowAt<'_>) -> Result<(), (&'static str, String)> {
        // A later narrowed read does not prove the comparison preserved
        // the absent arm. Inspect only operands, never stale register slots.
        if matches!(at.instruction.op(), Op::Binary | Op::JumpBinaryFalse)
            && let Some(reads) = &at.decoded.reads
            && !record_identity(stage, at, reads)
        {
            for reg in reads {
                let slot = at.before.slots[reg.index()];
                if Type::UNDEFINED.is_subtype(slot.ty) || Type::language(crate::ValueType::Null).is_subtype(slot.ty) {
                    self.nullable.extend(stage.sites(slot.value).iter().copied());
                }
            }
        }
        match at.effect {
            Some(Effect::Environment { slot, value, .. }) => {
                let rep = representation(stage, value).map_err(|why| ("capture", why))?;
                self.captures.push((usize::from(slot), rep));
            }
            Some(Effect::Field { base, atom, access }) if stage.host_value(base).is_none() => {
                self.field(stage, at.before, (base, atom, access))?;
            }
            Some(Effect::Element { base, write: Some(value), .. }) if stage.host_value(base).is_none() => {
                self.element(stage, base, value);
            }
            _ => {}
        }
        Ok(())
    }

    /// Only stores and optional reads reserve a place. Ordinary reads constrain
    /// existing places. The staged numeric store widens int32 exactly to binary64.
    fn field(
        &mut self,
        stage: &Abstract,
        row: &Snapshot,
        (base, atom, access): (Slot, Atom, Access),
    ) -> Result<(), (&'static str, String)> {
        let (kind, rep) = match access {
            Access::Read(_, Some(NumberHeld::Optional)) => ("read", Some(ClosedRep::Optional)),
            Access::Read(_, held) => {
                let sites = stage.sites(base.value);
                let demand = match held {
                    Some(NumberHeld::Float64) if sites.len() > 1 => FieldUse::SharedDouble,
                    Some(NumberHeld::Float64) => FieldUse::Double,
                    _ if sites.len() > 1 => FieldUse::Shared,
                    _ => FieldUse::Keep,
                };
                self.fields.extend(sites.iter().map(|&site| ((site, atom), demand)));
                return Ok(());
            }
            Access::Store(value) => {
                let slot = row.slots[value.index()];
                ("store", representation(stage, slot).map_err(|why| ("store", why))?)
            }
        };
        for &site in stage.sites(base.value) {
            if !stage.data_field(site, atom) {
                return Err((kind, "a property without an ordinary data slot".into()));
            }
            self.fields.push(((site, atom), FieldUse::Place(rep)));
        }
        Ok(())
    }

    /// An element write of `base`'s arrays: each of its sites keeps the value's representation, or none where no word holds it.
    fn element(&mut self, stage: &Abstract, base: Slot, value: Slot) {
        let sites = stage.sites(base.value);
        match representation(stage, value) {
            Ok(rep) => self.elements.extend(sites.iter().map(|&site| (site, rep))),
            Err(_) => self.unplaced.extend_from_slice(sites),
        }
    }

    /// Joins everything collected into the storage facts.
    fn seal(self, stage: &Abstract, solved: &[Option<Solved>]) -> Result<StorageFacts, String> {
        let cells = joined_cells(&self.captures)?;
        let mut facts = StorageFacts { cells, sites: Vec::new() };
        facts.join_fields(self.fields, stage, solved, &self.nullable)?;
        facts.join_elements(stage, self.elements, &self.unplaced);
        facts.mark_errors(stage)?;
        Ok(facts)
    }
}

/// Recover the reaching definition only for a demanded field without
/// explicit stores. A retired literal has identity but no initializer.
fn initializer(
    stage: &Abstract, solved: &[Option<Solved>], site: Site, atom: Atom, nullable: &BTreeSet<Site>, shared: bool,
) -> Option<ClosedRep> {
    let record = |site: Site| {
        let super::abstract_objects::Position::Allocation(owner, pc) = stage.sites[site as usize].0 else {
            return None;
        };
        let row = solved.get(owner as usize)?.as_ref()?.before.get(pc as usize)?.as_ref()?;
        (Making::at(stage, owner, pc as usize, row)? == Making::Record(site)).then_some(row)
    };
    let row = record(site)?;
    if row.effect.is_some() { return None }
    let (_, source) = stage.literal_inputs(site)?.find(|&(key, _)| key == atom)?;
    let value = row.slots[source.index()];
    // An absent link has no child lifetime. Its register can be static,
    // but a shared field needs the same sentinel word as a present link.
    if shared && value.ty == Type::UNDEFINED {
        return Some(ClosedRep::Word);
    }
    let rep = rep_of_slot(stage, value).ok()??;
    match rep {
        ClosedRep::Int32 | ClosedRep::Float64 | ClosedRep::Byte => Some(rep),
        // A missing child uses the same absent word as an explicit store.
        // Only the present arm contributes an allocation and a lifetime.
        ClosedRep::Word if !shared && value.ty.is_subtype(super::compare::OPTIONAL_RECORD) => {
            let &[child] = stage.sites(value.value) else { return None };
            if nullable.contains(&site) || nullable.contains(&child) { return None }
            let allocation = record(child)?;
            match allocation.effect {
                None => {}
                Some(Effect::EmptyRecord(id)) if id == child => {
                    // A retired record keeps its address. Only an empty
                    // initializer or the default undefined words survive
                    // without stores. Check the original inputs, not the
                    // current contents of a potentially mutated record.
                    stage.plain_named_literal(child)?;
                    if !stage.initially_empty_record(child) {
                        stage.literal_inputs(child)?
                            .all(|(_, source)| allocation.slots[source.index()].ty == Type::UNDEFINED)
                            .then_some(())?;
                    }
                }
                _ => return None,
            }
            Some(rep)
        }
        _ => None,
    }
}

/// The representation each environment slot keeps: the join of every access to it, by slot.
fn joined_cells(captures: &[(usize, Option<ClosedRep>)]) -> Result<Vec<Option<ClosedRep>>, String> {
    let mut cells: Vec<Option<ClosedRep>> = Vec::new();
    for &(index, rep) in captures {
        if index >= cells.len() {
            cells.resize(index + 1, None);
        }
        cells[index] = join_reps(cells[index], rep)?;
    }
    Ok(cells)
}

/// The representation the solver proves `slot` takes, or why no one word holds it.
fn representation(stage: &Abstract, slot: Slot) -> Result<Option<ClosedRep>, String> {
    rep_of_slot(stage, slot).map_err(|why| why.to_string())
}

/// The word a field, cell or element of representation `rep` keeps (`None` where it keeps none: a static reference).
pub fn held_of(rep: ClosedRep) -> Option<Held> {
    match rep {
        ClosedRep::Int32 => Some(Held::Int32),
        ClosedRep::Float64 | ClosedRep::MaybeNumber => Some(Held::Float64),
        ClosedRep::Word | ClosedRep::Optional | ClosedRep::MaybeByte => Some(Held::Word),
        ClosedRep::Byte => Some(Held::Byte),
        ClosedRep::Static => None,
    }
}
