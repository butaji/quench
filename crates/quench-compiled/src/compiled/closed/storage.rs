//! Storage is derived from the solved effects, independently of instruction
//! encoding. A site has one contiguous run of fields in property order.
//! Captured slots and fields share the same packing rule.
use quench_runtime::staged::closed_numbers::{Absent, absent_bytes, absent_number_bits};
use super::{CellWrite, Rep, SlotAt, closed_code, ir};
use quench_runtime::staged::abstract_stage::Site;
use quench_runtime::staged::error_class::{CLASS_WORD, ErrorClass, MESSAGE_WORD, RECORD_WORDS};
use quench_runtime::staged::lifetime::ProofTable;
use quench_runtime::staged::proofs::EnvironmentCell;
use quench_runtime::staged::sealed::{FIELD_BYTES, Held, Place};
use quench_runtime::staged::storage_facts::{ErrorSite, SiteFacts, StorageFacts, held_of};
use quench_runtime::bytecode::Atom;
use quench_facts::held::{ConstantKind, StoredProof, StoredValue};

#[derive(Default)]
pub struct Storage {
    cells: Vec<Option<Place>>,
    cell_words: usize,
    records: Vec<Record>,
    fields: Vec<(Atom, Option<Place>)>,
}

#[derive(Clone, Default)]
struct Record {
    first: usize,
    count: usize,
    words: usize,
    /// The place every element of an array site's records holds, past the field words; `None` where the
    /// site's elements keep no word (no dense length, or a representation no element word holds).
    elements: Option<Place>,
    /// How many elements each record holds, the site's dense length (`StorageFacts`) where `elements` is set.
    length: usize,
    /// The class an Error record holds in its class word (`error_class::CLASS_WORD`), `None` for any other record.
    class: Option<ErrorClass>,
}

impl Storage {
    /// The layout of the storage the solve proves: every environment cell's place, then every site's record.
    pub fn of(facts: &StorageFacts) -> Self {
        let mut storage = Self::with_cells(facts.cells());
        for (site, site_facts) in facts.sites().iter().enumerate() {
            storage.lay_out(site as Site, site_facts);
        }
        storage
    }

    fn with_cells(slots: &[Option<Rep>]) -> Self {
        let mut cell_words = 0;
        let cells = slots.iter().map(|&rep| pack(&mut cell_words, rep, None)).collect();
        Self {
            cells,
            cell_words,
            ..Self::default()
        }
    }

    /// Lays out `site`'s record: its field words in property order, then its element word. An Error record's first words
    /// are its class word and its message word (`error_class`); its other fields follow them.
    fn lay_out(&mut self, site: Site, facts: &SiteFacts) {
        let index = site as usize;
        if self.records.len() <= index {
            self.records.resize(index + 1, Record::default());
        }
        let error = facts.error();
        let record = &mut self.records[index];
        record.first = self.fields.len();
        record.class = error.map(ErrorSite::class);
        if error.is_some() {
            record.words = RECORD_WORDS;
        }
        let message = error.map(ErrorSite::message);
        for &(atom, rep) in facts.fields() {
            let place = match Some(atom) == message {
                true => Some(Place::word(MESSAGE_WORD, Held::Word)),
                false => pack(&mut record.words, rep, Some(atom)),
            };
            record.count += 1;
            self.fields.push((atom, place));
        }
        if let Some(elements) = facts.elements()
            && let Some(held) = held_of(elements.rep())
        {
            record.elements = Some(Place::word(record.words, held));
            record.length = elements.length();
        }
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
    pub fn place(&self, sites: &[Site], atom: Atom) -> Result<Option<Place>, String> {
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

    /// The fields of `site`'s record, in atom order, each with the place it keeps (`lay_out`).
    fn fields_of(&self, site: Site) -> Option<&[(Atom, Option<Place>)]> {
        let record = self.records.get(site as usize)?;
        self.fields.get(record.first..record.first + record.count)
    }

    fn place_in(&self, site: Site, atom: Atom) -> Result<Option<Place>, String> {
        let missing = "a read of a field no store reaches";
        let fields = self.fields_of(site).ok_or(missing)?;
        let at = fields
            .binary_search_by_key(&atom, |field| field.0)
            .map_err(|_| missing)?;
        Ok(fields[at].1)
    }

    /// The places of `site`'s named fields that keep a word, by atom: the variables of a record kept in registers.
    pub fn field_places(&self, site: Site) -> impl Iterator<Item = (Atom, Place)> + '_ {
        self.fields_of(site)
            .unwrap_or_default()
            .iter()
            .filter_map(|&(atom, place)| Some((atom, place?)))
    }

    /// The class of the Error record `site` names, where it is one.
    pub fn error_class(&self, site: Site) -> Option<ErrorClass> {
        self.records.get(site as usize)?.class
    }

    /// The place an Error record's message is held at, where `site` names one.
    pub fn error_message(&self, site: Site) -> Option<Place> {
        self.error_class(site).map(|_| Place::word(MESSAGE_WORD, Held::Word))
    }

    /// Heap records and captured cells have the same initial value, `undefined` (`initial`).
    /// Zero-filled memory would encode an explicit null in a pointer slot, and 0 in a binary64 one.
    pub fn initialize(&self, builder: &mut super::Builder<'_>, site: Site, address: ir::Value) {
        let Some(fields) = self.fields_of(site) else {
            return;
        };
        self.initialize_class(builder, site, address);
        for place in fields.iter().filter_map(|(_, place)| *place) {
            if let Some(value) = initial_word(builder, place.held) {
                super::field_write(
                    builder,
                    address,
                    place,
                    StoredValue::with(value, StoredProof::of_constant(ConstantKind::Undefined)),
                );
            }
        }
        self.initialize_elements(builder, site, address);
    }

    /// The class word of the Error record `site` names, written before its fields.
    fn initialize_class(&self, builder: &mut super::Builder<'_>, site: Site, address: ir::Value) {
        if let Some(class) = self.error_class(site) {
            let word = closed_code::constant(builder, ir::types::I64, class.word() as i64);
            super::field_write(
                builder,
                address,
                Place::word(CLASS_WORD, Held::Word),
                StoredValue::with(word, StoredProof::of_constant(ConstantKind::Class)),
            );
        }
    }

    /// The elements of the literal record `site` names, each `undefined` until its definition runs.
    fn initialize_elements(&self, builder: &mut super::Builder<'_>, site: Site, address: ir::Value) {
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
                super::field_write(
                    builder,
                    address,
                    at,
                    StoredValue::with(value, StoredProof::of_constant(ConstantKind::Undefined)),
                );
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

    /// The access to environment cell `cell`: its place and representation as the solve proves them. Request an address
    /// only for a cell that needs residual storage.
    pub fn cell(
        &self,
        cell: Option<EnvironmentCell>,
        proofs: &mut ProofTable<StoredProof>,
        address: impl FnOnce() -> Option<ir::Value>,
    ) -> Result<Option<SlotAt>, String> {
        let Some(cell) = cell else {
            return Ok(None);
        };
        let (slot, write) = (cell.slot(), cell.write());
        let Some(place) = self.cells[usize::from(slot)] else {
            return Ok(Some(SlotAt::Known));
        };
        let rep = cell.rep().map_err(|why| why.to_string())?;
        // A cell's write takes the word alone: an int32-or-absent word has no conversion to its binary64 there.
        if write && place.held == Held::Float64 && rep == Some(Rep::Optional) {
            return Err("an int32-or-undefined value written to a Number-or-undefined cell".into());
        }
        // A write carries the cell's representation and its store proof: a write the rule refuses has no home to enter.
        let write = match (write, cell.store()) {
            (false, _) => None,
            (true, Some(store)) => Some(CellWrite { rep, store: proofs.push(store) }),
            (true, None) => return Err("an environment write of a value no heap home holds".into()),
        };
        Ok(Some(SlotAt::Sealed {
            record: address().ok_or("a captured slot without storage")?,
            links: 0,
            place,
            write,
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

/// The place of the next word of `words` a field or cell of representation `rep` keeps; `None` where it keeps no word.
/// A named field of an optional representation keeps an optional word whatever its word's class.
fn pack(words: &mut usize, rep: Option<Rep>, property: Option<Atom>) -> Option<Place> {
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
