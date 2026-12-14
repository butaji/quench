//! What a string's drop frees and what its record is charged for.
use super::*;

impl JsString {
    /// Bytes of flat units this string holds; a rope owns only its node until it flattens.
    #[inline]
    pub(crate) fn flat_unit_bytes(&self) -> usize {
        match self.existing_flat() {
            // A slice holds its record; its root was charged for the units it shares.
            Some(FlatUnits::AsciiSlice(_)) => std::mem::size_of::<AsciiSlice>(),
            Some(FlatUnits::WideSlice(_)) => std::mem::size_of::<WideSlice>(),
            Some(FlatUnits::AsciiPrefix(buffer, length)) => buffer.charge(*length),
            Some(FlatUnits::WidePrefix(buffer, length)) => buffer.charge(*length),
            Some(FlatUnits::Latin1Prefix(buffer, length)) => buffer.charge(*length),
            Some(FlatUnits::Parts(_)) | None => 0,
            Some(units) => match units.view() {
                Units::Ascii(bytes) | Units::Latin1(bytes) => bytes.len(),
                Units::Wide(units) => std::mem::size_of_val(units),
            },
        }
    }
}

impl Clone for JsString {
    #[inline(always)]
    fn clone(&self) -> Self {
        Self {
            repr: self.repr.clone(),
        }
    }
}

impl Clone for Repr {
    /// Inlined at every string copy: the derived match grew past the inliner's budget with
    /// the parts arm, and regexp's string copies paid a call each.
    #[inline(always)]
    fn clone(&self) -> Self {
        match self {
            Self::Flat(units) => Self::Flat(units.clone()),
            Self::Shared(inner) => Self::Shared(Rc::clone(inner)),
        }
    }
}
