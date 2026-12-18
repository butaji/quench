//! String records: a one-unit ASCII string's single record, any other string's own.
use super::string_record::StringRecord;
use super::*;
use crate::staged::string_layout::{KIND_ASCII, STRING_VIEW_MIN_UNITS, StringText};
use crate::vm::wtf16::Units;
use std::ops::Range;

impl Heap {
    /// Allocates a string record. Strings have no legacy-slot form, so their space holds as
    /// many records as the legacy slots do (`STRING_RECORD_CAPACITY`); exhausting it is out
    /// of memory, as exhausting the slots is.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn alloc_string(&mut self, string: JsString) -> Value {
        match string.single_ascii_unit() {
            None => self.alloc_string_record(string),
            Some(unit) => self.alloc_ascii_unit_string(string, unit),
        }
    }

    /// `alloc_string` of the string of `units` (`JsString::from_unit_run`): a one-unit ASCII
    /// run that has its record is answered without building the string.
    #[inline]
    pub fn alloc_unit_run(&mut self, units: Units<'_>) -> Value {
        if let Units::Ascii(&[unit]) = units
            && let Some(strings) = self.ascii_unit_strings.peek()
            && !strings[usize::from(unit)].is_undefined()
        {
            return strings[usize::from(unit)];
        }
        self.alloc_string(JsString::from_unit_run(units))
    }

    /// `alloc_unit_run` of the ASCII run `bytes`: a short run of two units or more is written
    /// inline into its record, charged as `alloc_string_record` charges it, with none of the
    /// general string's representation dispatch (an exec's captures: ~230 Ir each before).
    #[inline]
    pub(crate) fn alloc_ascii_run(&mut self, bytes: &[u8]) -> Value {
        if bytes.len() == 1 {
            return self.alloc_unit_run(Units::Ascii(bytes));
        }
        self.alloc_flat_record(Units::Ascii(bytes))
    }

    /// Run the caller's range rule on borrowed units. A full range keeps the
    /// source, and a proper slice owns only the selected units. Canonicalize
    /// non-ASCII cuts because their result may fit a narrower representation.
    pub(crate) fn alloc_string_slice(
        &mut self,
        source: Value,
        select: impl FnOnce(Units<'_>) -> Option<Range<usize>>,
    ) -> Option<Value> {
        let text = self.flat_text(source)?;
        let units = text.units();
        let range = select(units)?;
        if range == (0..units.len()) {
            return Some(source);
        }
        let start = range.start;
        let part = units.get_range(range)?;
        if let Units::Ascii(bytes) = part
            && bytes.len() >= STRING_VIEW_MIN_UNITS as usize
            && let Some(id) = source.direct_string_index()
            && super::small_strings::small_string_local(id).is_none()
        {
            // SAFETY: `source` is a live string Value, and `flat_text` made its record flat.
            let record = *unsafe { self.string_records.get_live(id) };
            if record.text().kind == KIND_ASCII {
                // A view names its owner's run, so the slice names the owner and offsets its run.
                let owner = record.view_owner().unwrap_or(id);
                let run = record.text().run + start as u32;
                let text = StringText::view(KIND_ASCII, bytes.len() as u32, run, owner);
                return Some(self.insert_string_record(StringRecord::flat(text, true)));
            }
        }
        Some(match part {
            Units::Ascii(&[unit]) => self.alloc_ascii_run(&[unit]),
            Units::Ascii(_) => {
                let record = self.store_flat_string(part);
                self.insert_string_record(record)
            }
            Units::Latin1(_) | Units::Wide(_) => self.alloc_string(JsString::from_unit_run(part)),
        })
    }

    /// `alloc_ascii_run` of the `len` ASCII bytes that `fill` writes, given the flat ASCII bytes
    /// of `sources` read in place, with no copy of any source. A short string is filled on the
    /// stack and written into its inline record; a longer one is filled straight into its flat
    /// payload, which becomes the record's. `None` when a source is not flat ASCII, before any
    /// record is made.
    #[inline]
    pub(crate) fn alloc_ascii_derived<const N: usize>(
        &mut self,
        sources: [Value; N],
        len: usize,
        fill: impl FnOnce(&mut [u8], [&[u8]; N]),
    ) -> Option<Value> {
        debug_assert!(len <= crate::vm::wtf16::MAX_STRING_UNITS);
        if len <= crate::vm::wtf16::SHORT_ASCII_CAPACITY {
            let mut inline = [0u8; crate::vm::wtf16::SHORT_ASCII_CAPACITY];
            self.with_ascii_sources(sources, |bytes| fill(&mut inline[..len], bytes))?;
            return Some(self.alloc_ascii_run(&inline[..len]));
        }
        let mut out = vec![0u8; len];
        self.with_ascii_sources(sources, |bytes| fill(&mut out, bytes))?;
        Some(self.alloc_flat_record(Units::Ascii(&out)))
    }

    /// `build` run on the flat ASCII bytes of `sources`, each read in place from its record or
    /// small string. The heap is only read while `build` runs: it makes no record, so nothing
    /// moves or is freed under the bytes. `None`, before `build` runs, when a source is not flat
    /// ASCII.
    pub(crate) fn with_ascii_sources<const N: usize, R>(
        &self,
        sources: [Value; N],
        build: impl FnOnce([&[u8]; N]) -> R,
    ) -> Option<R> {
        let texts = sources.map(|source| self.flat_text(source));
        let mut bytes: [&[u8]; N] = [&[]; N];
        for (slot, text) in bytes.iter_mut().zip(&texts) {
            let Units::Ascii(units) = text.as_ref()?.units() else {
                return None;
            };
            *slot = units;
        }
        Some(build(bytes))
    }

    /// The string of the one Latin-1 code unit `unit` past ASCII, one record per unit while
    /// no collection empties the table (`ascii_unit_strings`); `None` for any other unit.
    pub(crate) fn latin1_unit_string(&mut self, unit: u16) -> Option<Value> {
        let index = usize::from(unit);
        if !(ASCII_UNITS..UNIT_STRINGS).contains(&index) {
            return None;
        }
        if let Some(strings) = self.ascii_unit_strings.peek()
            && !strings[index].is_undefined()
        {
            return Some(strings[index]);
        }
        let value = self.alloc_string_record(JsString::from_units(&[unit]));
        let Ok(strings) = self.ascii_unit_strings.demand_mut(());
        strings[index] = value;
        Some(value)
    }

    /// `alloc_string` of a one-unit ASCII string: the one record of that unit.
    #[inline(never)]
    fn alloc_ascii_unit_string(&mut self, string: JsString, unit: u8) -> Value {
        let Ok(strings) = self.ascii_unit_strings.demand_mut(());
        let cached = strings[usize::from(unit)];
        if !cached.is_undefined() {
            return cached;
        }
        let value = self.alloc_string_record(string);
        if let Some(strings) = self.ascii_unit_strings.peek_mut() {
            strings[usize::from(unit)] = value;
        }
        value
    }

    /// The record of `string`: a flat string's text copied into the string arenas, a rope's
    /// halves as records of their own.
    #[inline]
    fn alloc_string_record(&mut self, string: JsString) -> Value {
        match string.rope_halves() {
            None => self.alloc_flat_record(string.units()),
            Some((left, right)) => self.alloc_rope(left, right),
        }
    }

    /// Ensures `value` lives as a `flat` or `rope` entry in `self.string_records` and returns its id.
    fn ensure_rope_child_id(&mut self, value: Value) -> u32 {
        if let Some(id) = value.direct_string_index()
            && super::small_strings::small_string_local(id).is_none()
        {
            // SAFETY: caller passes a live string Value.
            if unsafe { self.string_records.get_live(id) }.held_slot().is_some() {
                // SAFETY: `id` names a live parts or pieces string.
                unsafe { self.write_out_string(id) };
            }
            return id;
        }
        let text = self.string(value).expect("rope child is a string");
        self.alloc_string_record(text)
            .direct_string_index()
            .expect("rope child allocated in string_records")
    }

    /// Allocates a zero-copy `StringRecord::rope` of `left` then `right` without copying their text.
    pub(crate) fn alloc_rope_pair(&mut self, left: Value, right: Value) -> Value {
        let left_id = self.ensure_rope_child_id(left);
        let right_id = self.ensure_rope_child_id(right);
        // SAFETY: `ensure_rope_child_id` returned live entries in `string_records`.
        let left_rec = *unsafe { self.string_records.get_live(left_id) };
        let right_rec = *unsafe { self.string_records.get_live(right_id) };
        let len = left_rec
            .text()
            .len
            .checked_add(right_rec.text().len)
            .filter(|&total| total as usize <= crate::vm::wtf16::MAX_STRING_UNITS)
            .expect("a string's length is within MAX_STRING_UNITS");
        let ascii = left_rec.ascii() && right_rec.ascii();
        self.insert_string_record(StringRecord::rope(len, left_id, right_id, ascii))
    }

    /// The record of a rope of `left` then `right`, each allocated as a record of its own.
    fn alloc_rope(&mut self, left: JsString, right: JsString) -> Value {
        let len = u32::try_from(left.len() + right.len())
            .expect("a string's length is within MAX_STRING_UNITS");
        let (left, right) = (self.alloc_string_record(left), self.alloc_string_record(right));
        let (Some(left), Some(right)) = (left.direct_string_index(), right.direct_string_index())
        else {
            unreachable!("a rope half is a string record");
        };
        let ascii = self.record_is_ascii(left) && self.record_is_ascii(right);
        self.insert_string_record(StringRecord::rope(len, left, right, ascii))
    }

    /// The record of the flat `units`, copied into the string arenas.
    #[inline]
    pub(crate) fn alloc_flat_record(&mut self, units: Units<'_>) -> Value {
        self.insert_string_record(self.store_flat_string(units))
    }

    /// Only the finished record needs exclusive access to the heap. A fresh
    /// run can be populated while its source is still borrowed from the arena.
    fn store_flat_string(&self, units: Units<'_>) -> StringRecord {
        let ascii = matches!(units, Units::Ascii(_));
        StringRecord::flat(self.string_arenas.store(units), ascii)
    }

    /// Whether the record `record_id` holds ASCII units, as just inserted.
    fn record_is_ascii(&self, record_id: u32) -> bool {
        // SAFETY: the caller names a record it just inserted, so it is live.
        unsafe { self.string_records.get_live(record_id) }.ascii()
    }

    /// Inserts `record` in the string record space and charges it as `alloc_string_record` does.
    #[inline]
    pub(super) fn insert_string_record(&mut self, record: StringRecord) -> Value {
        self.charge_materialized_text();
        let payload = record.payload_bytes();
        let weight = 1 + payload / payload_unit();
        self.payload_bytes = self.payload_bytes.saturating_add(payload);
        self.allocated += weight;
        match self.string_records.try_insert(record) {
            Ok(record_id) => Value::direct_string(record_id),
            Err(_) => panic!("string record space exhausted"),
        }
    }
}
