//! JsString: rope flattening.

use super::*;

impl JsString {
    /// Non-materializing shape for aggregate diagnostics: inline flat, shared flat, or rope.
    #[cfg(feature = "profile-aggregate")]
    pub(crate) fn profile_shape(&self) -> usize {
        match &self.repr {
            Repr::Flat(_) => 0,
            Repr::Shared(inner) if inner.flat.get().is_some() => 1,
            Repr::Shared(_) => 2,
        }
    }

    pub(super) fn from_flat(units: FlatUnits) -> Self {
        let repr = match units {
            FlatUnits::Short(_)
            | FlatUnits::Ascii(_)
            | FlatUnits::AsciiSlice(_)
            | FlatUnits::AsciiPrefix(..) => Repr::Flat(units),
            FlatUnits::Wide(_)
            | FlatUnits::WideSlice(_)
            | FlatUnits::WidePrefix(..)
            | FlatUnits::Latin1(_)
            | FlatUnits::Latin1Prefix(..) => Repr::Shared(Rc::new(JsStringInner::flat(units))),
            FlatUnits::Parts(_) => parts::not_written_out(),
        };
        Self { repr }
    }

    /// The string a rope node holds.
    pub(super) fn from_node(node: Rc<JsStringInner>) -> Self {
        match node.flat.get() {
            Some(units) if units.is_ascii() => Self {
                repr: Repr::Flat(units.clone()),
            },
            Some(_) | None => Self {
                repr: Repr::Shared(node),
            },
        }
    }

    /// The halves of a string that is still a rope.
    pub(super) fn rope_halves(&self) -> Option<(Self, Self)> {
        match &self.repr {
            Repr::Flat(_) => None,
            Repr::Shared(inner) => inner
                .halves()
                .map(|(left, right)| (Self::from_node(left), Self::from_node(right))),
        }
    }

    /// Whether the units are flat: not a rope, or a rope already flattened.
    pub(super) fn is_flat(&self) -> bool {
        match &self.repr {
            Repr::Flat(_) => true,
            Repr::Shared(inner) => inner.flat.get().is_some(),
        }
    }

    /// The string as a node a rope can hold.
    pub(super) fn node(&self) -> Rc<JsStringInner> {
        match &self.repr {
            Repr::Flat(units) => Rc::new(JsStringInner::flat(units.clone())),
            Repr::Shared(inner) => inner.clone(),
        }
    }

    /// Text decoded out of data (a file's or a buffer's bytes). Long non-ASCII text keeps the
    /// UTF-8 it came from and makes its units only when a reader needs them
    /// (`JsStringInner::decoded`): such text is mostly a source handed to a compiler, which
    /// reads host text, or data kept for later, and its units would take twice the bytes of
    /// mostly-ASCII text.
    pub(crate) fn decoded(text: &str) -> Self {
        if text.is_ascii() || text.len() < DEFERRED_DECODE_MIN_BYTES {
            return Self::from_text(text);
        }
        charge_materialized_beside(text.len());
        Self::shared(JsStringInner::decoded(Rc::from(text), utf16_len(text)))
    }

    /// `unit_at` of a rope, by its halves down to a flat node; a node of decoded text is
    /// made flat, as its first read makes it.
    #[cold]
    pub(super) fn rope_unit(inner: &Rc<JsStringInner>, index: usize) -> Option<u16> {
        if index >= inner.length as usize {
            return None;
        }
        let (mut node, mut index) = (inner.clone(), index);
        loop {
            if let Some(units) = node.flat.get() {
                return units.unit(index);
            }
            let Some((left, right)) = node.halves() else {
                return Self {
                    repr: Repr::Shared(node),
                }
                .units()
                .get(index);
            };
            if index < left.length as usize {
                node = left;
            } else {
                index -= left.length as usize;
                node = right;
            }
        }
    }

    #[cold]
    pub(super) fn read_rope_unkept<R>(&self, read: impl FnOnce(Units<'_>) -> R) -> R {
        let mut read = Some(read);
        if let Some(result) = self
            .with_ascii_rope_bytes(|bytes| (read.take().expect("read once"))(Units::Ascii(bytes)))
        {
            return result;
        }
        (read.take().expect("read once"))(self.flat_unkept().view())
    }

    /// Whether the string holds the flat form a string record reads in place (`native_string`): its
    /// units held by the record, short or ASCII or wide, rather than a rope, a slice or parts.
    pub fn holds_record_form(&self) -> bool {
        matches!(
            &self.repr,
            Repr::Flat(FlatUnits::Short(_) | FlatUnits::Ascii(_) | FlatUnits::Wide(_))
        )
    }

    /// The flat units when the string already has them: never flattens a rope, so a
    /// reader needs no call on its way.
    #[inline]
    pub fn existing_flat(&self) -> Option<&FlatUnits> {
        match &self.repr {
            Repr::Flat(units) => Some(units),
            Repr::Shared(inner) => inner.flat.get(),
        }
    }

    /// The flat units, flattening a rope on first use.
    #[inline]
    pub(crate) fn flat(&self) -> &FlatUnits {
        let inner = match &self.repr {
            Repr::Flat(units) => return units,
            Repr::Shared(inner) => inner,
        };
        match inner.flat.get() {
            Some(units) => units,
            None => Self::flatten_shared(inner),
        }
    }

    /// The flat units without making a rope flat: a reader that needs the text only while it
    /// runs leaves the rope's halves, which share their storage with the strings they were
    /// cut from, in place of a copy kept for the string's life. Regular-expression matching
    /// flattens V8-v7 RegExp's input variants this way (306 ropes, 995K units).
    pub(crate) fn flat_unkept(&self) -> std::borrow::Cow<'_, FlatUnits> {
        match &self.repr {
            Repr::Flat(units) => std::borrow::Cow::Borrowed(units),
            Repr::Shared(inner) => match inner.flat.get() {
                Some(units) => std::borrow::Cow::Borrowed(units),
                // Decoded text shares no storage a copy could leave in place: its units are
                // made once and kept, so each reader does not decode them again.
                None if inner.unflattened_host().is_some() => {
                    std::borrow::Cow::Borrowed(self.flat())
                }
                None => std::borrow::Cow::Owned(Self::flattened(inner)),
            },
        }
    }

    /// A flat string with this string's units that leaves a rope unflattened (`flat_unkept`):
    /// the copy lives only as long as the returned string. An operation that reads a rope
    /// many times through helpers that take a string uses it in place of the rope, so the
    /// rope does not keep a flat copy of its text for its own life.
    pub fn unkept_flat(&self) -> JsString {
        match &self.repr {
            Repr::Flat(_) => self.clone(),
            Repr::Shared(_) => Self::from_flat(self.flat_unkept().into_owned()),
        }
    }

    /// The units of a rope's runs, or of decoded text, in one canonical allocation.
    pub(super) fn flattened(inner: &Rc<JsStringInner>) -> FlatUnits {
        let length = inner.length as usize;
        if let Some(host) = inner.unflattened_host() {
            return non_ascii_text_units(host);
        }
        if inner.narrow && !inner.ascii {
            let mut bytes = Vec::with_capacity(length);
            inner.for_each_run(|run| match run {
                Units::Ascii(run) | Units::Latin1(run) => bytes.extend_from_slice(run),
                Units::Wide(_) => unreachable!("a narrow rope's runs are narrow"),
            });
            return FlatUnits::Latin1(Rc::from(bytes));
        }
        if inner.ascii {
            return FlatUnits::ascii_with(length, |output| {
                let mut written = 0;
                inner.for_each_run(|run| {
                    if let Units::Ascii(bytes) = run {
                        output[written..written + bytes.len()].write_copy_of_slice(bytes);
                        written += bytes.len();
                    }
                });
            });
        }
        let mut output = Vec::with_capacity(length);
        inner.for_each_run(|run| run.extend_into(&mut output));
        FlatUnits::Wide(Rc::from(output))
    }
}
