//! Storage is derived from the solved effects, independently of instruction
//! encoding. A site has one contiguous run of fields in property order.
//! Captured slots and fields share the same packing rule.
use quench_edge::Held;
use quench_runtime::staged::closed_numbers::{Absent, NumberHeld, absent_bytes};
use super::representation::{join, rep_of};
use super::{Rep, SlotAt, closed_code, ir};
use quench_runtime::staged::abstract_flow::Solved;
use quench_runtime::staged::abstract_frame::{Access, Effect, Slot, Snapshot};
use quench_runtime::staged::abstract_stage::{Abstract, Site};
use quench_runtime::staged::sealed::{FIELD_BYTES, Held, Place};
use quench_runtime::bytecode::Atom;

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
}

type Store = ((Site, u32), Option<Rep>);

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
            ("store", rep_of(stage, slot).map_err(|why| ("store", why))?)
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
        for (index, solve) in solved.iter().enumerate() {
            let Some(solve) = solve else { continue };
            for (pc, row) in solve.before.iter().enumerate() {
                let Some(row) = row else { continue };
                let at = |kind, why| format!("function {index}: pc {pc} {kind}: {why}");
                match row.effect {
                    Some(Effect::Environment { slot, value, .. }) => {
                        let rep = rep_of(stage, value).map_err(|why| at("capture", why))?;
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
                    _ => {}
                }
            }
        }
        let mut storage = Self::with_cells(cells);
        storage.seal(&mut stores)?;
        Ok(storage)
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

    /// Even a record with no residual fields needs a distinct address.
    pub fn bytes(&self, site: Site) -> usize {
        self.records
            .get(site as usize)
            .map_or(1, |r| r.words.max(1))
            * FIELD_BYTES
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

    fn place_in(&self, site: Site, atom: Atom) -> Result<Option<Place>, String> {
        let missing = "a read of a field no store reaches";
        let record = self.records.get(site as usize).ok_or(missing)?;
        let fields = &self.fields[record.first..][..record.count];
        let at = fields
            .binary_search_by_key(&atom.raw(), |field| field.0)
            .map_err(|_| missing)?;
        Ok(fields[at].1)
    }

    /// Heap records and captured cells have the same initial value.
    /// Zero-filled memory would encode an explicit null in a pointer slot.
    pub fn initialize(&self, builder: &mut super::Builder<'_>, site: Site, address: ir::Value) {
        let Some(record) = self.records.get(site as usize) else {
            return;
        };
        let mut missing = None;
        for (_, place) in &self.fields[record.first..][..record.count] {
            if let Some(place) = place
                && matches!(place.held, Held::Word | Held::Optional)
            {
                let value = *missing.get_or_insert_with(|| {
                    closed_code::absent(builder, Absent::Undefined)
                });
                let initial = if place.held == Held::Optional {
                    closed_code::optional_of_absent(builder, value)
                } else {
                    value
                };
                super::field_write(builder, address, *place, initial);
            }
        }
    }

    /// A captured word starts as undefined. Static slots need no data.
    pub fn cell_bytes(&self) -> Option<Vec<u8>> {
        if self.cell_words == 0 {
            return None;
        }
        let mut bytes = vec![0; self.cell_words * FIELD_BYTES];
        for place in self.cells.iter().flatten() {
            if place.held == Held::Word {
                let start = place.offset as usize;
                bytes[start..start + FIELD_BYTES]
                    .copy_from_slice(&absent_bytes(Absent::Undefined));
            }
        }
        Some(bytes)
    }

    /// Request an address only for a slot that needs residual storage.
    pub fn cell(
        &self,
        stage: &Abstract,
        effect: Option<Effect>,
        address: impl FnOnce() -> Option<ir::Value>,
    ) -> Result<Option<SlotAt>, String> {
        let Some(Effect::Environment { slot, value, write }) = effect else {
            return Ok(None);
        };
        let Some(place) = self.cells[usize::from(slot)] else {
            return Ok(Some(SlotAt::Known));
        };
        let widen =
            write && place.held == Held::Float64 && rep_of(stage, value)? == Some(Rep::Int32);
        Ok(Some(SlotAt::Sealed {
            record: address().ok_or("a captured slot without storage")?,
            links: 0,
            place,
            widen,
        }))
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

/// The word a field of representation `rep` keeps.
fn held_of(rep: Rep) -> Option<Held> {
    match rep {
        Rep::Int32 => Some(Held::Int32),
        Rep::Float64 => Some(Held::Float64),
        Rep::Word | Rep::Optional => Some(Held::Word),
        Rep::Byte => Some(Held::Byte),
        Rep::Static => None,
    }
}
