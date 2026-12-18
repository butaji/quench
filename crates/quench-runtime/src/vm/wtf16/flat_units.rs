//! `FlatUnits`: the flat storage forms of a string's units, with their constructors and reads.

use super::*;

/// Owned handle to shared ASCII text, either direct (`Rc<str>`) or an indirect leaf (`Rc<Box<str>>`).
#[derive(Clone)]
pub(crate) enum AsciiText {
    Str(Rc<str>),
    Leaf(Rc<Box<str>>),
}

impl AsciiText {
    pub(crate) fn as_str(&self) -> &str {
        match self {
            Self::Str(text) => text,
            Self::Leaf(text) => text,
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.as_str().len()
    }

    pub(crate) fn as_ref(&self) -> AsciiRef<'_> {
        match self {
            Self::Str(text) => AsciiRef::Str(text),
            Self::Leaf(text) => AsciiRef::Leaf(text),
        }
    }

    pub(crate) fn to_source_text(&self) -> crate::bytecode::SourceText {
        match self {
            Self::Str(text) => crate::bytecode::SourceText::Local(Rc::clone(text)),
            Self::Leaf(text) => crate::bytecode::SourceText::LocalLeaf(Rc::clone(text)),
        }
    }
}

/// Borrowed reference to shared ASCII text backing a string or slice.
#[derive(Clone, Copy)]
pub(crate) enum AsciiRef<'a> {
    Str(&'a Rc<str>),
    Leaf(&'a Rc<Box<str>>),
}

impl<'a> AsciiRef<'a> {
    pub(crate) fn as_bytes(self) -> &'a [u8] {
        match self {
            Self::Str(text) => text.as_bytes(),
            Self::Leaf(text) => text.as_bytes(),
        }
    }

    pub(crate) fn to_owned(self) -> AsciiText {
        match self {
            Self::Str(text) => AsciiText::Str(Rc::clone(text)),
            Self::Leaf(text) => AsciiText::Leaf(Rc::clone(text)),
        }
    }

    pub(crate) fn matches_subject(
        self,
        subject: &quench_regexp::Subject,
        range: &Range<usize>,
    ) -> bool {
        match self {
            Self::Str(text) => subject.is_ascii_text_of(text, range),
            Self::Leaf(text) => subject.is_ascii_leaf_of(text, range),
        }
    }

    pub(crate) fn to_subject(self, range: Range<usize>) -> quench_regexp::Subject {
        match self {
            Self::Str(text) => quench_regexp::Subject::from_ascii(Rc::clone(text), range),
            Self::Leaf(text) => quench_regexp::Subject::from_ascii_leaf(Rc::clone(text), range),
        }
    }
}

impl FlatUnits {
    /// ASCII `text` in its canonical storage.
    #[inline]
    pub(super) fn ascii(text: &str) -> Self {
        debug_assert!(text.is_ascii());
        Self::ascii_with(text.len(), |bytes| {
            bytes.write_copy_of_slice(text.as_bytes());
        })
    }

    /// The canonical storage of `length` ASCII bytes that `fill` writes in place: short text
    /// inline, longer text straight into its shared allocation, with no staging copy or
    /// zeroing. `fill` must write every byte of the slice it is given.
    pub(super) fn ascii_with(length: usize, fill: impl FnOnce(&mut [MaybeUninit<u8>])) -> Self {
        if length <= SHORT_ASCII_CAPACITY {
            let mut bytes = [0u8; SHORT_ASCII_CAPACITY];
            // SAFETY: `MaybeUninit<u8>` and `u8` share a layout, every byte starts initialized, and
            // `fill` writes only bytes, so the array stays initialized: no per-byte `assume_init` copy.
            fill(unsafe { &mut *(&raw mut bytes[..length] as *mut [MaybeUninit<u8>]) });
            debug_assert!(bytes.is_ascii());
            return Self::Short(ShortAscii {
                length: length as u8,
                bytes,
            });
        }
        let mut storage = Rc::<[u8]>::new_uninit_slice(length);
        fill(Rc::get_mut(&mut storage).expect("a new allocation is unshared"));
        // SAFETY: `fill` wrote every byte.
        let storage = unsafe { storage.assume_init() };
        debug_assert!(storage.is_ascii());
        // SAFETY: `str` and `[u8]` share a layout, and ASCII bytes are UTF-8.
        Self::Ascii(unsafe { Rc::from_raw(Rc::into_raw(storage) as *const str) })
    }

    /// The storage of `length` Latin-1 units that `fill` writes in place, one allocation with no
    /// staging copy. The caller ensures the text holds a unit past U+007F, so it is canonical
    /// Latin-1; `fill` must write every byte it is given.
    #[inline]
    pub(super) fn latin1_with(length: usize, fill: impl FnOnce(&mut [MaybeUninit<u8>])) -> Self {
        let mut storage = Rc::<[u8]>::new_uninit_slice(length);
        fill(Rc::get_mut(&mut storage).expect("a new allocation is unshared"));
        // SAFETY: `fill` wrote every byte.
        Self::Latin1(unsafe { storage.assume_init() })
    }

    /// The number of units, read from the representation without making a view.
    #[inline]
    pub(super) fn len(&self) -> usize {
        match self {
            Self::Short(text) => usize::from(text.length),
            Self::Ascii(text) => text.len(),
            Self::AsciiLeaf(text) => text.len(),
            Self::AsciiSlice(slice) => slice.range.len(),
            Self::Wide(units) => units.len(),
            Self::WideSlice(slice) => slice.range.len(),
            Self::AsciiPrefix(_, length)
            | Self::WidePrefix(_, length)
            | Self::Latin1Prefix(_, length) => *length as usize,
            Self::Latin1(units) => units.len(),
            Self::Parts(_) => parts::not_written_out(),
        }
    }

    /// The unit at `index`, read from the representation without making a view.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn unit(&self, index: usize) -> Option<u16> {
        if let Some(text) = self.ascii_str() {
            return text.as_bytes().get(index).map(|byte| u16::from(*byte));
        }
        match self {
            Self::Wide(units) => units.get(index).copied(),
            Self::WideSlice(slice) => {
                (index < slice.range.len()).then(|| slice.units[slice.range.start + index])
            }
            Self::WidePrefix(buffer, length) => buffer.prefix(*length).get(index).copied(),
            Self::Latin1(units) => units.get(index).map(|byte| u16::from(*byte)),
            Self::Latin1Prefix(buffer, length) => buffer
                .prefix(*length)
                .get(index)
                .map(|byte| u16::from(*byte)),
            Self::Parts(_) => parts::not_written_out(),
            _ => unreachable!("ASCII units handled above"),
        }
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn view(&self) -> Units<'_> {
        match self {
            Self::Short(text) => Units::Ascii(text.as_str().as_bytes()),
            Self::Ascii(_) | Self::AsciiLeaf(_) | Self::AsciiSlice(_) => {
                let (text, range) = self.shared_ascii().expect("shared ASCII storage");
                Units::Ascii(&text.as_bytes()[range])
            }
            Self::Wide(units) => Units::Wide(units),
            Self::WideSlice(slice) => Units::Wide(&slice.units[slice.range.clone()]),
            Self::AsciiPrefix(buffer, length) => Units::Ascii(buffer.prefix(*length)),
            Self::WidePrefix(buffer, length) => Units::Wide(buffer.prefix(*length)),
            Self::Latin1(units) => Units::Latin1(units),
            Self::Latin1Prefix(buffer, length) => Units::Latin1(buffer.prefix(*length)),
            Self::Parts(_) => parts::not_written_out(),
        }
    }

    /// Whether the units are known to be ASCII; a wide slice may be, but is not known to be.
    #[inline]
    pub(crate) fn is_ascii(&self) -> bool {
        !matches!(
            self,
            Self::Wide(_)
                | Self::WideSlice(_)
                | Self::WidePrefix(..)
                | Self::Latin1(_)
                | Self::Latin1Prefix(..)
        )
    }

    /// Whether every unit is at most U+00FF, so the units fit one byte each. Known from the
    /// form: a wide form may hold narrow units too, which it does not claim.
    #[inline]
    pub(crate) fn is_narrow(&self) -> bool {
        matches!(
            self,
            Self::Short(_)
                | Self::Ascii(_)
                | Self::AsciiLeaf(_)
                | Self::AsciiSlice(_)
                | Self::AsciiPrefix(..)
                | Self::Latin1(_)
                | Self::Latin1Prefix(..)
        )
    }

    /// The shared wide storage these units view and the units they cover.
    pub(crate) fn shared_wide(&self) -> Option<(&Rc<[u16]>, Range<usize>)> {
        match self {
            Self::Wide(units) => Some((units, 0..units.len())),
            Self::WideSlice(slice) => Some((&slice.units, slice.range.clone())),
            Self::Short(_)
            | Self::Ascii(_)
            | Self::AsciiLeaf(_)
            | Self::AsciiSlice(_)
            | Self::AsciiPrefix(..)
            | Self::WidePrefix(..)
            | Self::Latin1(_)
            | Self::Latin1Prefix(..)
            | Self::Parts(_) => None,
        }
    }

    /// The text of ASCII units read in place; `None` for wide or unwritten text.
    pub(crate) fn ascii_str(&self) -> Option<&str> {
        Some(match self {
            Self::Short(text) => text.as_str(),
            Self::Ascii(text) => text,
            Self::AsciiLeaf(text) => text,
            Self::AsciiSlice(slice) => &slice.text.as_str()[slice.range.clone()],
            // SAFETY: an ASCII buffer holds only ASCII bytes, which are UTF-8.
            Self::AsciiPrefix(buffer, length) => unsafe {
                std::str::from_utf8_unchecked(buffer.prefix(*length))
            },
            Self::Wide(_)
            | Self::WideSlice(_)
            | Self::WidePrefix(..)
            | Self::Latin1(_)
            | Self::Latin1Prefix(..)
            | Self::Parts(_) => return None,
        })
    }

    /// The shared ASCII storage these units view and the bytes they cover.
    pub(crate) fn shared_ascii(&self) -> Option<(AsciiRef<'_>, Range<usize>)> {
        match self {
            Self::Ascii(text) => Some((AsciiRef::Str(text), 0..text.len())),
            Self::AsciiLeaf(text) => Some((AsciiRef::Leaf(text), 0..text.len())),
            Self::AsciiSlice(slice) => Some((slice.text.as_ref(), slice.range.clone())),
            Self::Short(_)
            | Self::Wide(_)
            | Self::WideSlice(_)
            | Self::AsciiPrefix(..)
            | Self::WidePrefix(..)
            | Self::Latin1(_)
            | Self::Latin1Prefix(..)
            | Self::Parts(_) => None,
        }
    }

    /// The string of these units' `range`, as `JsString::substring`.
    #[inline]
    pub(crate) fn substring(&self, range: Range<usize>) -> JsString {
        JsString::from_flat(self.run(range))
    }

    /// The units `range` of these, sharing ASCII storage when the run is too long to hold
    /// inline. `range` must lie within the units.
    pub(super) fn run(&self, range: Range<usize>) -> Self {
        if range.len() > SHORT_ASCII_CAPACITY
            && let Some((text, own)) = self.shared_ascii()
        {
            if range.len() == own.len() {
                return self.clone();
            }
            return Self::AsciiSlice(Rc::new(AsciiSlice {
                text: text.to_owned(),
                range: own.start + range.start..own.start + range.end,
            }));
        }
        if range.len() >= WIDE_SLICE_MIN_UNITS
            && let Some((units, own)) = self.shared_wide()
        {
            if range.len() == own.len() {
                return self.clone();
            }
            return Self::WideSlice(Rc::new(WideSlice {
                units: Rc::clone(units),
                range: own.start + range.start..own.start + range.end,
            }));
        }
        match self.view().slice(range) {
            // SAFETY: ASCII units are UTF-8.
            Units::Ascii(bytes) => Self::ascii(unsafe { std::str::from_utf8_unchecked(bytes) }),
            Units::Latin1(bytes) => latin1_units(bytes),
            Units::Wide(units) => flat_units(units),
        }
    }

    pub(crate) fn same_storage(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Ascii(left), Self::Ascii(right)) => Rc::ptr_eq(left, right),
            (Self::AsciiLeaf(left), Self::AsciiLeaf(right)) => Rc::ptr_eq(left, right),
            (Self::AsciiSlice(left), Self::AsciiSlice(right)) => Rc::ptr_eq(left, right),
            (Self::Wide(left), Self::Wide(right)) => Rc::ptr_eq(left, right),
            (Self::Latin1(left), Self::Latin1(right)) => Rc::ptr_eq(left, right),
            (Self::WideSlice(left), Self::WideSlice(right)) => Rc::ptr_eq(left, right),
            _ => self.same_prefix_storage(other),
        }
    }

    /// Whether two prefixes share their storage and cover the same length.
    pub(super) fn same_prefix_storage(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Latin1Prefix(left, left_length), Self::Latin1Prefix(right, right_length)) => {
                Rc::ptr_eq(left, right) && left_length == right_length
            }
            (Self::AsciiPrefix(left, left_length), Self::AsciiPrefix(right, right_length)) => {
                Rc::ptr_eq(left, right) && left_length == right_length
            }
            (Self::WidePrefix(left, left_length), Self::WidePrefix(right, right_length)) => {
                Rc::ptr_eq(left, right) && left_length == right_length
            }
            _ => false,
        }
    }
}
