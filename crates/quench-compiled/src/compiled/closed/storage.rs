//! Storage is derived from the solved effects, independently of instruction
//! encoding. A site has one contiguous run of fields in property order.
//! Captured slots and fields share the same packing rule.
use quench_runtime::staged::closed_numbers::{Absent, NumberHeld, absent_bytes, absent_number_bits};
use super::representation::join;
use quench_runtime::staged::proofs::{EnvironmentCell, rep_of_slot};
use super::{Rep, SlotAt, closed_code, ir};
use quench_runtime::staged::abstract_flow::Solved;
use quench_runtime::staged::abstract_frame::{Access, Effect, Slot, Snapshot};
use quench_runtime::staged::abstract_stage::{Abstract, Site};
use quench_runtime::staged::sealed::{FIELD_BYTES, Held, Place};

#[derive(Default)]
pub struct Storage {
    cells: Vec<Option<Place>>,
    cell_words: usize,
    records: Vec<Record>,
    fields: Vec<(u32, Option<Place>)>,
}

#[derive(Clone, Default)]
struct Record {
    first: usize,
    count: usize,
    words: usize,
    /// The place every element of an array site's records holds, past the field words; `None` where the
    /// site's elements keep no word (no dense length, or a representation no element word holds).
    elements: Option<Place>,
    /// How many elements each record holds, the site's dense length (`Abstract::dense_at`) where `elements` is set.
    length: usize,
}

/// The representation the solver proves `slot` takes, as the closed layer's word for it (`Rep`).
fn stored_rep(stage: &Abstract, slot: Slot) -> Result<Option<Rep>, String> {
    rep_of_slot(stage, slot).map(|rep| rep.map(Rep::from)).map_err(|why| why.to_string())
}

type Store = ((Site, u32), Option<Rep>);

/// An element store of an array site: the site and the representation the stored value keeps.
type ElementStore = (Site, Option<Rep>);

/// The element store of an array value `base` holds `value` in: each of its sites keeps the value's representation.
/// A value whose representation is unknown leaves its sites' elements unplaced, so the rows that read or write them
/// refuse while the rest of the module still compiles.
fn collect_element(
    stage: &Abstract,
    (elements, unplaced): (&mut Vec<ElementStore>, &mut Vec<Site>),
    base: Slot,
    value: Slot,
) {
    let sites = stage.sites(base.value);
    match stored_rep(stage, value) {
        Ok(rep) => elements.extend(sites.iter().map(|&site| (site, rep))),
        Err(_) => unplaced.extend_from_slice(sites),
    }
}

/// Stores constrain the payload. A read that can observe a missing integer
/// also requires a distinct absent word, even if no store ever writes nil.
fn collect_fields(
    stage: &Abstract,
    stores: &mut Vec<Store>,
    row: &Snapshot,
    (base, atom, access): (Slot, u32, Access),
) -> Result<(), (&'static str, String)> {
    let (kind, rep) = match access {
        Access::Read(_, Some(NumberHeld::Optional)) => ("read", Some(Rep::Optional)),
        Access::Read(..) => return Ok(()),
        Access::Store(value) => {
            let slot = row.slots[usize::from(value)];
            ("store", stored_rep(stage, slot).map_err(|why| ("store", why))?)
        }
    };
    for &site in stage.sites(base.value) {
        if !stage.data_field(site, atom) {
            return Err((kind, "a property without an ordinary data slot".into()));
        }
        stores.push(((site, atom), rep));
    }
    Ok(())
}

impl Storage {
    /// Collect the storage constraints of all reachable rows once.
    pub fn of(stage: &Abstract, solved: &[Option<Solved>]) -> Result<Self, String> {
        let mut cells = Vec::new();
        let mut stores = Vec::new();
        let mut elements = Vec::new();
        let mut unplaced = Vec::new();
        for (index, solve) in solved.iter().enumerate() {
            let Some(solve) = solve else { continue };
            for (pc, row) in solve.before.iter().enumerate() {
                let Some(row) = row else { continue };
                let at = |kind, why| format!("function {index}: pc {pc} {kind}: {why}");
                match row.effect {
                    Some(Effect::Environment { slot, value, .. }) => {
                        let rep = stored_rep(stage, value).map_err(|why| at("capture", why))?;
                        let index = usize::from(slot);
                        if index >= cells.len() {
                            cells.resize(index + 1, None);
                        }
                        cells[index] = join(cells[index], rep)?;
                    }
                    Some(Effect::Field { base, atom, access }) if stage.host_value(base).is_none() => {
                        collect_fields(stage, &mut stores, row, (base, atom, access))
                            .map_err(|(kind, why)| at(kind, why))?;
                    }
                    Some(Effect::Element { base, write: Some(value), .. }) if stage.host_value(base).is_none() => collect_element(stage, (&mut elements, &mut unplaced), base, value),
                    _ => {}
                }
            }
        }
        let mut storage = Self::with_cells(cells);
        storage.seal(&mut stores)?;
        storage.seal_elements(stage, &mut elements, &unplaced);
        Ok(storage)
    }

    /// Each array site's elements keep one place: the join of every store and definition to its records, placed past
    /// the field words and `dense_at` long. A site whose stores do not join, or that code may hole, keeps none.
    fn seal_elements(&mut self, stage: &Abstract, elements: &mut [ElementStore], unplaced: &[Site]) {
        elements.sort_unstable_by_key(|store| store.0);
        for group in elements.chunk_by(|a, b| a.0 == b.0) {
            let site = group[0].0;
            let joined = group.iter().try_fold(None, |known, &(_, rep)| join(known, rep));
            let (Ok(rep), false) = (joined, unplaced.contains(&site)) else { continue };
            let (Some(held), Some(length)) = (rep.and_then(held_of), stage.dense_at(site)) else { continue };
            if self.records.len() <= site as usize {
                self.records.resize(site as usize + 1, Record::default());
            }
            let record = &mut self.records[site as usize];
            record.elements = Some(Place::word(record.words, held));
            record.length = length as usize;
        }
    }

    fn with_cells(slots: Vec<Option<Rep>>) -> Self {
        let mut cell_words = 0;
        let cells = slots
            .into_iter()
            .map(|rep| pack(&mut cell_words, rep, None))
            .collect();
        Self {
            cells,
            cell_words,
            ..Self::default()
        }
    }

    /// Join writes and observable absence before assigning a property offset.
    /// Static fields remain searchable but occupy no word in the record.
    fn seal(&mut self, stores: &mut [Store]) -> Result<(), String> {
        stores.sort_unstable_by_key(|store| store.0);
        for group in stores.chunk_by(|a, b| a.0 == b.0) {
            let (site, atom) = group[0].0;
            let rep = group
                .iter()
                .try_fold(None, |known, &(_, rep)| join(known, rep))?;
            let index = site as usize;
            if self.records.len() <= index {
                self.records.resize(index + 1, Record::default());
                self.records[index].first = self.fields.len();
            }
            let record = &mut self.records[index];
            let place = pack(&mut record.words, rep, Some(atom));
            record.count += 1;
            self.fields.push((atom, place));
        }
        Ok(())
    }

    /// Even a record with no residual fields needs a distinct address: its field words, then its elements.
    pub fn bytes(&self, site: Site) -> usize {
        self.records
            .get(site as usize)
            .map_or(1, |r| (r.words + r.length).max(1))
            * FIELD_BYTES
    }

    /// The element place every record of `sites` keeps (`Record::elements`), where they agree. `None` where the sites keep
    /// no element word.
    pub fn element_place(&self, sites: &[Site]) -> Result<Option<Place>, String> {
        let mut places = sites.iter().map(|&site| self.records.get(site as usize).and_then(|r| r.elements));
        let first = places.next().ok_or("an element of a value no array holds")?;
        for other in places {
            if other != first {
                return Err("an element the records of its base keep at different places".into());
            }
        }
        Ok(first)
    }

    /// A single load or store is valid only when every possible base
    /// agrees on the offset, machine representation and alias region.
    pub fn place(&self, sites: &[Site], atom: u32) -> Result<Option<Place>, String> {
        let mut places = sites.iter().map(|&site| self.place_in(site, atom));
        let first = places
            .next()
            .ok_or("a field of a value no record holds")??;
        for other in places {
            if other? != first {
                return Err("a field the records of its base keep at different places".into());
            }
        }
        Ok(first)
    }

    /// The fields of `site`'s record, in property order: the run `seal` assigned it.
    fn fields_of(&self, site: Site) -> Option<&[(u32, Option<Place>)]> {
        let record = self.records.get(site as usize)?;
        Some(&self.fields[record.first..][..record.count])
    }

    fn place_in(&self, site: Site, atom: u32) -> Result<Option<Place>, String> {
        let missing = "a read of a field no store reaches";
        let fields = self.fields_of(site).ok_or(missing)?;
        let at = fields
            .binary_search_by_key(&atom, |field| field.0)
            .map_err(|_| missing)?;
        Ok(fields[at].1)
    }

    /// The places of `site`'s named fields that keep a word, by atom: the variables of a record kept in registers.
    pub fn field_places(&self, site: Site) -> Vec<(u32, Place)> {
        self.fields_of(site)
            .unwrap_or_default()
            .iter()
            .filter_map(|&(atom, place)| Some((atom, place?)))
            .collect()
    }

    /// Heap records and captured cells have the same initial value, `undefined` (`initial`).
    /// Zero-filled memory would encode an explicit null in a pointer slot, and 0 in a binary64 one.
    pub fn initialize(&self, builder: &mut super::Builder<'_>, site: Site, address: ir::Value) {
        let Some(fields) = self.fields_of(site) else {
            return;
        };
        for place in fields.iter().filter_map(|(_, place)| *place) {
            if let Some(value) = initial_word(builder, place.held) {
                super::field_write(builder, address, place, value);
            }
        }
        // An element a literal has not defined yet is `undefined` too, since a collection may run before its definition.
        let Some(record) = self.records.get(site as usize) else {
            return;
        };
        if let Some(elements) = record.elements {
            let Some(value) = initial_word(builder, elements.held) else {
                return;
            };
            for index in 0..record.length {
                let at = Place::word(record.words + index, elements.held);
                super::field_write(builder, address, at, value);
            }
        }
    }

    /// A captured word starts as undefined (`initial`). Static slots need no data.
    pub fn cell_bytes(&self) -> Option<Vec<u8>> {
        if self.cell_words == 0 {
            return None;
        }
        let mut bytes = vec![0; self.cell_words * FIELD_BYTES];
        for place in self.cells.iter().flatten() {
            if let Some(initial) = initial(place.held) {
                let start = place.offset as usize;
                bytes[start..start + FIELD_BYTES].copy_from_slice(&initial);
            }
        }
        Some(bytes)
    }

    /// The place of environment slot `slot` in this file's cells, bounds-checked: `None` where the slot keeps no word,
    /// or lies past the cells the solve proved.
    pub fn cell_place(&self, slot: u16) -> Option<Place> {
        self.cells.get(usize::from(slot)).copied().flatten()
    }

    /// Request an address only for a slot that needs residual storage.
    pub fn cell(
        &self,
        stage: &Abstract,
        cell: Option<EnvironmentCell>,
        address: impl FnOnce() -> Option<ir::Value>,
    ) -> Result<Option<SlotAt>, String> {
        let Some(cell) = cell else {
            return Ok(None);
        };
        let (slot, value, write) = (cell.slot(), cell.value(), cell.write());
        let Some(place) = self.cells[usize::from(slot)] else {
            return Ok(Some(SlotAt::Known));
        };
        let rep = stored_rep(stage, value)?;
        // A cell's write takes the word alone: an int32-or-absent word has no conversion to its binary64 there.
        if write && place.held == Held::Float64 && rep == Some(Rep::Optional) {
            return Err("an int32-or-undefined value written to a Number-or-undefined cell".into());
        }
        let widen = write && place.held == Held::Float64 && rep == Some(Rep::Int32);
        Ok(Some(SlotAt::Sealed {
            record: address().ok_or("a captured slot without storage")?,
            links: 0,
            place,
            widen,
        }))
    }
}

/// The word a place of `held` starts with: `undefined`, as a record's fields and elements hold it before their first store.
/// `None` where the place keeps no word `undefined` fits (an int32 or a byte).
pub fn initial_word(builder: &mut super::Builder<'_>, held: Held) -> Option<ir::Value> {
    match held {
        Held::Word => Some(closed_code::absent(builder, Absent::Undefined)),
        Held::Optional => {
            let absent = closed_code::absent(builder, Absent::Undefined);
            Some(closed_code::optional_of_absent(builder, absent))
        }
        Held::Float64 => Some(closed_code::absent_number(builder, Absent::Undefined)),
        Held::Int32 | Held::Byte => None,
    }
}

fn pack(words: &mut usize, rep: Option<Rep>, property: Option<u32>) -> Option<Place> {
    let held = match (property, rep) {
        (Some(_), Some(Rep::Optional)) => Held::Optional,
        _ => rep.and_then(held_of)?,
    };
    let place = Place {
        property,
        ..Place::word(*words, held)
    };
    *words += 1;
    Some(place)
}

/// The bytes a place of `held` starts with, where it holds `undefined` before its first store: a word's
/// `undefined` word, a binary64's `ValueLayout::UNDEFINED_NUMBER` (a read before any store is a Number-or-undefined
/// one, and a read the solve proves a Number follows a store).
fn initial(held: Held) -> Option<[u8; FIELD_BYTES]> {
    match held {
        Held::Word => Some(absent_bytes(Absent::Undefined)),
        Held::Float64 => Some(absent_number_bits(Absent::Undefined).to_le_bytes()),
        Held::Optional | Held::Int32 | Held::Byte => None,
    }
}

/// The word a field of representation `rep` keeps: a Number-or-undefined binary64 a binary64.
fn held_of(rep: Rep) -> Option<Held> {
    match rep {
        Rep::Int32 => Some(Held::Int32),
        Rep::Float64 | Rep::MaybeNumber => Some(Held::Float64),
        Rep::Word | Rep::Optional => Some(Held::Word),
        Rep::Byte => Some(Held::Byte),
        Rep::Static => None,
    }
}
