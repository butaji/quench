//! JsString: host string interop.

use super::*;

impl JsString {
    pub(super) fn shared(inner: JsStringInner) -> Self {
        Self {
            repr: Repr::Shared(Rc::new(inner)),
        }
    }

    /// The string of ASCII `bytes`, written straight into its canonical storage.
    pub(crate) fn from_ascii_bytes(bytes: &[u8]) -> Self {
        debug_assert!(bytes.is_ascii());
        // SAFETY: ASCII bytes are UTF-8.
        Self::from_flat(FlatUnits::ascii(unsafe {
            std::str::from_utf8_unchecked(bytes)
        }))
    }

    /// The host text of decoded text whose units are not made yet (`JsString::decoded`): a
    /// reader that can take UTF-8 reads it without making them.
    pub(crate) fn unflattened_host(&self) -> Option<&str> {
        match &self.repr {
            Repr::Flat(_) => None,
            Repr::Shared(inner) => inner.unflattened_host(),
        }
    }

    /// `text` as a string, sharing its allocation when it is stored that way: ASCII text too
    /// long to sit inline (`FlatUnits::Ascii`).
    pub(crate) fn from_shared_text(text: &Rc<str>) -> Self {
        if text.is_ascii() && text.len() > SHORT_ASCII_CAPACITY {
            return Self::from_flat(FlatUnits::Ascii(Rc::clone(text)));
        }
        Self::from_text(text)
    }

    /// The shared storage of this flat ASCII string's text: its own, or a copy of inline text.
    pub(crate) fn into_shared_ascii(self) -> Rc<str> {
        if let Repr::Flat(FlatUnits::Ascii(text)) = self.repr {
            return text;
        }
        match self.units() {
            Units::Ascii(bytes) => Rc::from(std::str::from_utf8(bytes).expect("ASCII is UTF-8")),
            Units::Latin1(_) | Units::Wide(_) => unreachable!("an ASCII string's units are bytes"),
        }
    }

    /// Whether this is a rope of ASCII units not made flat yet.
    pub(crate) fn is_unflattened_ascii_rope(&self) -> bool {
        matches!(&self.repr, Repr::Shared(inner) if inner.ascii && inner.flat.get().is_none() && inner.unflattened_host().is_none())
    }

    /// `flat` of a rope not yet flattened, out of line so readers of flat strings stay small.
    #[cold]
    #[inline(never)]
    pub(super) fn flatten_shared(inner: &Rc<JsStringInner>) -> &FlatUnits {
        inner.flat.get_or_init(|| {
            let units = Self::flattened(inner);
            inner.release_halves();
            charge_materialized_units(match units.view() {
                Units::Ascii(bytes) | Units::Latin1(bytes) => bytes.len(),
                Units::Wide(units) => std::mem::size_of_val(units),
            });
            units
        })
    }

    /// `read` of the bytes of an ASCII rope not yet flat, written into a reused buffer instead of
    /// a copy made and freed per read (`flat_unkept`), or `None` for any other string. A reader
    /// that keeps only positions in the units (a search's match ranges) or text it copies out
    /// reads a rope the program keeps (V8-v7 RegExp's input variants) with no allocation.
    pub(crate) fn with_ascii_rope_bytes<R>(&self, read: impl FnOnce(&[u8]) -> R) -> Option<R> {
        let Repr::Shared(inner) = &self.repr else {
            return None;
        };
        if !inner.ascii || inner.flat.get().is_some() {
            return None;
        }
        // Read again and again (a loop of `exec` over one subject), a rope is made flat once, not gathered per read.
        if inner.rope_reads.get() >= ROPE_GATHER_READS {
            Self::flatten_shared(inner);
            return None;
        }
        inner.rope_reads.set(inner.rope_reads.get() + 1);
        thread_local! {
            static ROPE_BYTES: std::cell::Cell<Vec<u8>> = const { std::cell::Cell::new(Vec::new()) };
        }
        // Taken while read, so a nested read (none is expected) fills its own buffer.
        let mut bytes = ROPE_BYTES.with(std::cell::Cell::take);
        bytes.clear();
        bytes.reserve(inner.length as usize);
        inner.for_each_run(|run| {
            if let Units::Ascii(run) = run {
                bytes.extend_from_slice(run)
            }
        });
        debug_assert_eq!(bytes.len(), inner.length as usize);
        let result = read(&bytes);
        // A buffer past this size is not kept for the next read.
        if bytes.capacity() <= ROPE_BYTES_KEPT {
            ROPE_BYTES.with(|kept| kept.set(bytes));
        }
        Some(result)
    }

    /// The host text a `Wide` string made, if any.
    pub(super) fn existing_host(&self) -> Option<&Rc<str>> {
        match &self.repr {
            Repr::Flat(_) => None,
            Repr::Shared(inner) => inner.existing_host(),
        }
    }

    /// `host_string` as an owned copy. A `Wide` string with no cached host text is
    /// transcoded straight into the copy, so a one-off conversion (a script source handed
    /// to the compiler) leaves no second copy on the string.
    pub(crate) fn to_host_owned(&self) -> String {
        if let Some(host) = self.unflattened_host() {
            return host.to_owned();
        }
        // A rope of host texts (a decoded source with text appended) is joined as host text,
        // so its units are never made only to be transcoded back.
        if let Repr::Shared(inner) = &self.repr
            && inner.flat.get().is_none()
            && let Some(text) = inner.joined_host()
        {
            return text;
        }
        match (self.flat(), &self.repr) {
            (
                wide @ (FlatUnits::Wide(_) | FlatUnits::WideSlice(_) | FlatUnits::WidePrefix(..)),
                Repr::Shared(inner),
            ) => inner.cached_host().map_or_else(
                || {
                    let Units::Wide(units) = wide.view() else {
                        unreachable!("wide units")
                    };
                    utf16_lossy(units)
                },
                str::to_owned,
            ),
            _ => self.host_string().to_owned(),
        }
    }

    /// The string as host text: its own units when ASCII, lossy UTF-8 made once otherwise.
    pub fn host_string(&self) -> &str {
        if let Some(host) = self.unflattened_host() {
            return host;
        }
        match self.flat() {
            FlatUnits::Short(text) => text.as_str(),
            FlatUnits::Ascii(text) => text,
            FlatUnits::AsciiSlice(slice) => &slice.text[slice.range.clone()],
            // SAFETY: an ASCII buffer holds only ASCII bytes, which are UTF-8.
            FlatUnits::AsciiPrefix(buffer, length) => unsafe {
                std::str::from_utf8_unchecked(buffer.prefix(*length))
            },
            FlatUnits::Parts(_) => parts::not_written_out(),
            wide @ (FlatUnits::Wide(_)
            | FlatUnits::WideSlice(_)
            | FlatUnits::WidePrefix(..)
            | FlatUnits::Latin1(_)
            | FlatUnits::Latin1Prefix(..)) => match &self.repr {
                Repr::Shared(inner) => inner.host(|| match wide.view() {
                    Units::Wide(units) => Rc::<str>::from(utf16_lossy(units)),
                    Units::Latin1(bytes) => Rc::<str>::from(latin1_text(bytes)),
                    Units::Ascii(_) => unreachable!("wide or Latin-1 units"),
                }),
                Repr::Flat(_) => unreachable!("a flat string held by value is ASCII"),
            },
        }
    }

    /// The unit of a one-unit string, which is ASCII held inline (`FlatUnits::Short`) when
    /// its unit is ASCII; `None` for any other string.
    #[inline(always)]
    pub(crate) fn single_ascii_unit(&self) -> Option<u8> {
        match &self.repr {
            Repr::Flat(FlatUnits::Short(short)) if short.length == 1 => Some(short.bytes[0]),
            _ => None,
        }
    }
}
