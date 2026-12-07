//! JsString: string concat.

use super::*;

/// A rope of `left` then `right`, each a node of its own.
fn rope_of(left: &JsString, right: &JsString) -> JsString {
    JsString::shared(JsStringInner::concat(left.node(), right.node()))
}

/// Whether a piece is short enough to join flat rather than stand as a rope leaf of its own.
fn is_short_piece(piece: &JsString) -> bool {
    piece.len() <= ROPE_LEAF_MAX_UNITS
}

/// `tail` appended past the end of a Latin-1 prefix whose string is `length` units long: the
/// new length, if the tail is narrow and fits the buffer.
fn latin1_tail_length(buffer: &AppendBuffer<u8>, length: u32, tail: Units<'_>) -> Option<u32> {
    match tail {
        Units::Ascii(bytes) | Units::Latin1(bytes) => buffer.append(length, bytes.iter().copied()),
        Units::Wide(_) => None,
    }
}

/// `tail` appended past the end of a wide prefix whose string is `length` units long: the new
/// length, if the tail fits the buffer.
fn wide_tail_length(buffer: &AppendBuffer<u16>, length: u32, tail: Units<'_>) -> Option<u32> {
    match tail {
        Units::Ascii(bytes) | Units::Latin1(bytes) => {
            buffer.append(length, bytes.iter().map(|byte| u16::from(*byte)))
        }
        Units::Wide(units) => buffer.append(length, units.iter().copied()),
    }
}

impl JsString {
    /// This string then `text`, or `InvalidLength` past `MAX_STRING_UNITS`. Text built by ASCII
    /// appends is made in place of the copy `push_js_string` takes: `text` written past this
    /// string's end in its append buffer.
    #[inline(always)]
    pub(crate) fn concat(&self, text: &Self) -> Result<Self, StringBuildError> {
        checked_string_length(self.len(), text.len())?;
        let joined = self
            .appended_ascii_prefix(text)
            // Wide text built by appends (a decode that met a unit past ASCII) grows the same way.
            .or_else(|| self.appended_latin1_prefix(text))
            .or_else(|| self.appended_wide_prefix(text))
            .unwrap_or_else(|| {
                let mut joined = self.clone();
                joined.push_js_string(text);
                joined
            });
        Ok(joined)
    }

    /// This ASCII prefix with the ASCII `text` appended past its end in its buffer, if it fits.
    fn appended_ascii_prefix(&self, text: &Self) -> Option<Self> {
        if let (Repr::Flat(FlatUnits::AsciiPrefix(buffer, length)), Some(Units::Ascii(bytes))) =
            (&self.repr, text.existing_units())
            && let Some(length) = buffer.append(*length, bytes.iter().copied())
        {
            return Some(Self {
                repr: Repr::Flat(FlatUnits::AsciiPrefix(buffer.clone(), length)),
            });
        }
        None
    }

    /// This Latin-1 prefix with `text` appended past its end in its buffer, if `text` is narrow
    /// and it fits.
    fn appended_latin1_prefix(&self, text: &Self) -> Option<Self> {
        if let Repr::Shared(inner) = &self.repr
            && let Some(FlatUnits::Latin1Prefix(buffer, length)) = inner.flat.get()
            && let Some(tail) = text.existing_units()
            && let Some(length) = latin1_tail_length(buffer, *length, tail)
        {
            return Some(Self::from_flat(FlatUnits::Latin1Prefix(
                buffer.clone(),
                length,
            )));
        }
        None
    }

    /// This wide prefix with `text` appended past its end in its buffer, if it fits.
    fn appended_wide_prefix(&self, text: &Self) -> Option<Self> {
        if let Repr::Shared(inner) = &self.repr
            && let Some(FlatUnits::WidePrefix(buffer, length)) = inner.flat.get()
            && let Some(tail) = text.existing_units()
            && let Some(length) = wide_tail_length(buffer, *length, tail)
        {
            return Some(Self::from_flat(FlatUnits::WidePrefix(
                buffer.clone(),
                length,
            )));
        }
        None
    }

    pub(crate) fn push_js_string(&mut self, text: &Self) {
        if self.len() == 0 {
            *self = text.clone();
            return;
        }
        if text.len() == 0 {
            return;
        }
        if self.append_in_place(text) {
            return;
        }
        *self = self.rope_join(text);
    }

    /// `self` then `text` as a rope, or as flat text where the policy joins short flat pieces.
    fn rope_join(&self, text: &Self) -> Self {
        // A long slice stays a view of the text it was cut from: a copy to join a short piece
        // would hold the run twice, and a text cut, given a unit and joined back (V8-v7
        // RegExp's input variants, 2-4 KB each) once more per variant. V8 joins a sliced
        // string the same way, by a cons string.
        if matches!(
            self.existing_flat(),
            Some(FlatUnits::AsciiSlice(_) | FlatUnits::WideSlice(_))
        ) && self.len() > APPEND_BUFFER_MIN_UNITS
        {
            return rope_of(self, text);
        }
        // A flattened rope joins as the flat text it holds.
        if self.existing_flat().is_some() && text.existing_flat().is_some() && is_short_piece(text)
        {
            return Self::extended(self, text);
        }
        self.quickjs_join(text)
    }

    /// The QuickJS policy: a short flat piece joins the flat side it meets, whether that is the
    /// other operand or the facing half of a rope operand.
    fn quickjs_join(&self, text: &Self) -> Self {
        match (self.rope_halves(), text.rope_halves()) {
            (Some((left, right)), None)
                if is_short_piece(text) && right.is_flat() && is_short_piece(&right) =>
            {
                rope_of(&left, &Self::extended(&right, text))
            }
            (None, Some((left, right)))
                if self.len() <= FLAT_PREFIX_MAX_UNITS
                    && left.is_flat()
                    && is_short_piece(&left) =>
            {
                rope_of(&Self::joined(self, &left), &right)
            }
            _ => rope_of(self, text),
        }
    }

    /// Flat `left` then flat `right`, which is short: copied into storage of their exact
    /// length while `left` is short too, else into an append buffer later appends extend.
    pub(super) fn extended(left: &Self, right: &Self) -> Self {
        if left.len() <= APPEND_BUFFER_MIN_UNITS {
            return Self::joined(left, right);
        }
        match (left.units(), right.units()) {
            (Units::Ascii(head), Units::Ascii(tail)) => {
                let buffer = AppendBuffer::made_of(head.iter().copied(), tail.iter().copied());
                let length = stored_length(buffer.filled());
                Self::from_flat(FlatUnits::AsciiPrefix(buffer, length))
            }
            (
                Units::Ascii(head) | Units::Latin1(head),
                Units::Ascii(tail) | Units::Latin1(tail),
            ) => {
                let buffer = AppendBuffer::made_of(head.iter().copied(), tail.iter().copied());
                let length = stored_length(buffer.filled());
                Self::from_flat(FlatUnits::Latin1Prefix(buffer, length))
            }
            (head, tail) => {
                let buffer = AppendBuffer::made_of(head.iter(), tail.iter());
                let length = stored_length(buffer.filled());
                Self::from_flat(FlatUnits::WidePrefix(buffer, length))
            }
        }
    }

    /// Two flat pieces in one copy, straight into the joined storage when both are ASCII (a
    /// template literal's pieces, a key built from parts, a rope's last leaf and the text
    /// appended to it).
    pub(super) fn joined(left: &Self, right: &Self) -> Self {
        if let (Repr::Flat(FlatUnits::Short(head)), Repr::Flat(FlatUnits::Short(tail))) =
            (&left.repr, &right.repr)
            && let Some(joined) = head.joined(tail)
        {
            return Self {
                repr: Repr::Flat(FlatUnits::Short(joined)),
            };
        }
        if let (Some(Units::Ascii(head)), Some(Units::Ascii(tail))) =
            (left.existing_units(), right.existing_units())
        {
            let units = FlatUnits::ascii_with(head.len() + tail.len(), |bytes| {
                let (start, end) = bytes.split_at_mut(head.len());
                start.write_copy_of_slice(head);
                end.write_copy_of_slice(tail);
            });
            return Self {
                repr: Repr::Flat(units),
            };
        }
        let mut flat = JsStringBuilder::default();
        flat.append(left);
        flat.append(right);
        flat.finish()
            .expect("a copied concatenation is within the string length limit")
    }

    /// Appends flat `text` into this string's append buffer past its end, when this string
    /// ends where the buffer does and `text` fits: an ASCII prefix only grows its length.
    pub(super) fn append_in_place(&mut self, text: &Self) -> bool {
        let Some(tail) = text.existing_units() else {
            return false;
        };
        if let (Repr::Flat(FlatUnits::AsciiPrefix(buffer, length)), Units::Ascii(bytes)) =
            (&mut self.repr, tail)
        {
            return buffer
                .append(*length, bytes.iter().copied())
                .map(|appended| *length = appended)
                .is_some();
        }
        if let Some(FlatUnits::Latin1Prefix(buffer, length)) = self.existing_flat() {
            let Some(length) = latin1_tail_length(buffer, *length, tail) else {
                return false;
            };
            *self = Self::from_flat(FlatUnits::Latin1Prefix(buffer.clone(), length));
            return true;
        }
        let Some(FlatUnits::WidePrefix(buffer, length)) = self.existing_flat() else {
            return false;
        };
        let Some(length) = wide_tail_length(buffer, *length, tail) else {
            return false;
        };
        *self = Self::from_flat(FlatUnits::WidePrefix(buffer.clone(), length));
        true
    }

    pub(crate) fn repeat(&self, count: usize) -> Self {
        let mut count = count;
        let mut result = Self::from_str("");
        let mut power = self.clone();
        while count > 0 {
            if count & 1 != 0 {
                result.push_js_string(&power);
            }
            count >>= 1;
            if count > 0 {
                let node = power.node();
                power = Self::shared(JsStringInner::concat(node.clone(), node));
            }
        }
        result
    }

    pub(crate) fn find_units(&self, search: Units<'_>, start: usize) -> Option<usize> {
        self.units().find(search, start)
    }
}
