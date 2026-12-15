//! Strings joined from many parts: a transient plan of slices (`JsStringBuilder`), and a
//! template literal's parts.
use super::*;

/// Parts a builder holds before it allocates: a replacement's prefix, substitution and
/// rest, or a short join, need no allocation beside the result.
const BUILDER_INLINE_PARTS: usize = 4;

struct StringPart {
    units: FlatUnits,
    range: Range<usize>,
}

/// A transient concatenation plan, not a guest rope. Slices retain only the
/// canonical storage. Overflow stops storage growth, but callers still
/// perform all replacement effects before finish reports the error.
pub(in crate::vm) struct JsStringBuilder {
    parts: smallvec::SmallVec<[StringPart; BUILDER_INLINE_PARTS]>,
    length: Result<usize, StringBuildError>,
}

impl Default for JsStringBuilder {
    fn default() -> Self {
        Self {
            parts: smallvec::SmallVec::new(),
            length: Ok(0),
        }
    }
}

impl JsStringBuilder {
    pub(in crate::vm) fn append(&mut self, string: &JsString) {
        let units = string.flat();
        let length = units.view().len();
        self.append_units(units.clone(), 0..length);
    }

    pub(in crate::vm) fn append_slice(&mut self, string: &JsString, range: Range<usize>) {
        self.append_units(string.flat().clone(), range);
    }

    fn append_units(&mut self, units: FlatUnits, range: Range<usize>) {
        if range.is_empty() {
            return;
        }
        let Ok(current) = self.length else {
            return;
        };
        self.length = checked_string_length(current, range.len());
        if self.length.is_err() {
            self.parts.clear();
            return;
        }
        if let Some(previous) = self.parts.last_mut()
            && previous.units.same_storage(&units)
            && previous.range.end == range.start
        {
            previous.range.end = range.end;
            return;
        }
        if self.parts.try_reserve(1).is_err() {
            self.length = Err(StringBuildError::Allocation);
            self.parts.clear();
            return;
        }
        self.parts.push(StringPart { units, range });
    }

    pub(in crate::vm) fn finish(self) -> Result<JsString, StringBuildError> {
        let length = self.length?;
        if self.parts.iter().all(|part| part.units.is_ascii()) {
            return Ok(self.finish_ascii(length));
        }
        // Parts of narrow (ASCII or Latin-1) text join as one byte per unit.
        if self.parts.iter().all(|part| part.units.is_narrow()) {
            return Ok(self.finish_narrow(length));
        }
        Ok(self.finish_wide(length))
    }

    /// The parts, all ASCII, joined into an ASCII string of `length` units.
    fn finish_ascii(&self, length: usize) -> JsString {
        JsString::from_flat(FlatUnits::ascii_with(length, |output| {
            write_parts::<u8>(&self.parts, output);
        }))
    }

    /// The parts, all narrow, joined one byte per unit.
    fn finish_narrow(&self, length: usize) -> JsString {
        JsString::from_flat(latin1_units(&join_units::<u8>(&self.parts, length)))
    }

    /// The parts joined as `length` UTF-16 units, stored narrow when every unit is Latin-1.
    fn finish_wide(&self, length: usize) -> JsString {
        let storage = join_units::<u16>(&self.parts, length);
        // Wide parts can contribute only narrow units; such text is stored narrow.
        if storage.iter().all(|unit| *unit <= LATIN1_MAX_UNIT) {
            return JsString::from_flat(flat_units(&storage));
        }
        JsString::from_flat(FlatUnits::Wide(storage))
    }
}

/// A unit type that parts join into: a Latin-1 byte, or a UTF-16 unit.
trait JoinUnit: Copy {
    /// Writes `units` onto `target`, which is exactly their length.
    fn write_run(target: &mut [MaybeUninit<Self>], units: Units<'_>);
}

impl JoinUnit for u8 {
    fn write_run(target: &mut [MaybeUninit<u8>], units: Units<'_>) {
        match units {
            Units::Ascii(run) | Units::Latin1(run) => {
                target.write_copy_of_slice(run);
            }
            Units::Wide(_) => unreachable!("a narrow join takes no wide part"),
        }
    }
}

impl JoinUnit for u16 {
    fn write_run(target: &mut [MaybeUninit<u16>], units: Units<'_>) {
        match units {
            Units::Ascii(bytes) | Units::Latin1(bytes) => {
                for (unit, byte) in target.iter_mut().zip(bytes) {
                    unit.write(u16::from(*byte));
                }
            }
            Units::Wide(run) => {
                target.write_copy_of_slice(run);
            }
        }
    }
}

/// Writes `parts` in order into `output`, which holds exactly their total length.
fn write_parts<U: JoinUnit>(parts: &[StringPart], output: &mut [MaybeUninit<U>]) {
    let mut written = 0;
    for part in parts {
        let units = part.units.view().slice(part.range.clone());
        U::write_run(&mut output[written..written + units.len()], units);
        written += units.len();
    }
    assert_eq!(written, output.len(), "the parts fill the string's length");
}

/// `parts` joined as `length` units of `U` in one new shared allocation.
fn join_units<U: JoinUnit>(parts: &[StringPart], length: usize) -> Rc<[U]> {
    let mut storage = Rc::<[U]>::new_uninit_slice(length);
    let output = Rc::get_mut(&mut storage).expect("a new allocation is unshared");
    write_parts(parts, output);
    // SAFETY: `write_parts` wrote every unit.
    unsafe { storage.assume_init() }
}

impl JsString {
    /// `parts` in order as one string: copied once into storage of their total length while
    /// that is short, else joined one after another as `concat` joins two, which keeps long
    /// text shared rather than copied.
    pub(in crate::vm) fn concat_all(parts: &[Self]) -> Result<Self, StringBuildError> {
        let length = parts
            .iter()
            .try_fold(0, |length, part| checked_string_length(length, part.len()))?;
        if !Self::copies_whole(length) {
            let mut joined = Self::from_text("");
            for part in parts {
                joined.push_js_string(part);
            }
            return Ok(joined);
        }
        let mut builder = JsStringBuilder::default();
        for part in parts {
            builder.append(part);
        }
        builder.finish()
    }

    /// ASCII `parts` in order as one string of their total `length`, written straight into
    /// its storage: inline when short, else one allocation.
    pub(crate) fn from_ascii_parts<'a>(
        length: usize,
        parts: impl Iterator<Item = &'a [u8]>,
    ) -> Self {
        Self::from_flat(FlatUnits::ascii_with(length, |output| {
            let mut written = 0;
            for part in parts {
                output[written..written + part.len()].write_copy_of_slice(part);
                written += part.len();
            }
            assert_eq!(written, output.len(), "the parts fill the string's length");
        }))
    }

    /// ASCII text of `length` bytes that `fill` writes in place (`FlatUnits::ascii_with`):
    /// `fill` must write every byte it is given.
    pub(crate) fn from_ascii_filled(
        length: usize,
        fill: impl FnOnce(&mut [MaybeUninit<u8>]),
    ) -> Self {
        Self::from_flat(FlatUnits::ascii_with(length, fill))
    }

    /// Latin-1 text of `length` units that `fill` writes in place (`FlatUnits::latin1_with`):
    /// `fill` must write every byte it is given, and the text must hold a unit past U+007F.
    pub(crate) fn from_latin1_filled(
        length: usize,
        fill: impl FnOnce(&mut [MaybeUninit<u8>]),
    ) -> Self {
        Self::from_flat(FlatUnits::latin1_with(length, fill))
    }

    /// Whether `length` units are copied whole into a joined string (`concat_all`).
    pub(in crate::vm) fn copies_whole(length: usize) -> bool {
        length <= ROPE_LEAF_MAX_UNITS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concatenation_plan_preserves_units_and_merges_adjacent_slices() {
        let source = JsString::from_units(&[0xD800, b'a' as u16, 0xDC00]);
        let mut plan = JsStringBuilder::default();
        plan.append_slice(&source, 0..1);
        plan.append_slice(&source, 1..3);
        assert_eq!(plan.parts.len(), 1);
        plan.append(&source);
        drop(source);
        assert_eq!(
            plan.finish().unwrap().units(),
            &[0xD800, b'a' as u16, 0xDC00, 0xD800, b'a' as u16, 0xDC00]
        );
    }
}
