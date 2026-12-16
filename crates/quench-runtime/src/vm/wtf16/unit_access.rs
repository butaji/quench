//! JsString: unit access.

use super::*;

/// Bytes a reference-counted allocation adds before its payload: its strong and weak counts.
const RC_HEADER_BYTES: usize = 2 * std::mem::size_of::<usize>();

impl JsString {
    #[quench_macros::test_visible]
    /// The units `range` of this string (`String.prototype.slice` and its kin). A long ASCII
    /// result shares this string's storage; any other result is copied.
    pub(crate) fn substring(&self, range: Range<usize>) -> Self {
        self.flat().substring(range)
    }

    #[inline]
    pub fn units(&self) -> Units<'_> {
        self.flat().view()
    }

    /// IsLessThan's order of two strings, by code units: the one definition every string
    /// comparison (relational operators, the default sort, JIT helpers) takes. Two inline
    /// ASCII texts compare in place; two strings already flat compare their views in place
    /// (`Units::cmp`), never flattening a rope; only a rope not yet flat is flattened first.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn order(&self, other: &Self) -> std::cmp::Ordering {
        if let (Repr::Flat(FlatUnits::Short(left)), Repr::Flat(FlatUnits::Short(right))) =
            (&self.repr, &other.repr)
        {
            return left.order(right);
        }
        if let (Some(left), Some(right)) = (self.existing_units(), other.existing_units()) {
            return left.cmp(&right);
        }
        self.units().cmp(&other.units())
    }

    /// The unit at `index`. A long rope not yet flat answers its first `ROPE_WALK_READS`
    /// reads by walking its halves, so a reader that looks at a unit or two (a file-sized
    /// source built as `prefix + text + suffix` checked at its ends) leaves its leaves shared
    /// instead of keeping a flat copy for the rope's life; a reader that keeps reading, a
    /// scan, makes it flat as `units` would and then reads it in place.
    #[inline]
    pub(crate) fn unit_at(&self, index: usize) -> Option<u16> {
        if let Repr::Shared(inner) = &self.repr
            && inner.flat.get().is_none()
            && inner.length as usize >= ROPE_WALK_MIN_UNITS
            && inner.rope_reads.get() < ROPE_WALK_READS
        {
            inner.rope_reads.set(inner.rope_reads.get() + 1);
            return Self::rope_unit(inner, index);
        }
        self.units().get(index)
    }

    /// `read` of this string's units, for a reader that reads them once. A long rope not yet
    /// flat answers its first `ROPE_WALK_READS` reads (counted with `unit_at`'s) from a copy
    /// made for the read, so its leaves stay shared with the strings they were cut from
    /// instead of a flat copy kept for the rope's life; a rope read again and again is made
    /// flat as `units` makes it. Hashing and comparing an eval's source (multi-inspector
    /// code-load: 20 sources of 2.1 MB, each made flat by its eval-cache lookup) read this way.
    pub(crate) fn read_units<R>(&self, read: impl FnOnce(Units<'_>) -> R) -> R {
        if let Repr::Shared(inner) = &self.repr
            && inner.flat.get().is_none()
            && inner.length as usize >= ROPE_WALK_MIN_UNITS
            && inner.rope_reads.get() < ROPE_WALK_READS
            && inner.unflattened_host().is_none()
        {
            inner.rope_reads.set(inner.rope_reads.get() + 1);
            return Self::read_rope_unkept(self, read);
        }
        read(self.units())
    }

    #[inline]
    pub fn len(&self) -> usize {
        match &self.repr {
            Repr::Flat(units) => units.len(),
            Repr::Shared(inner) => inner.length as usize,
        }
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub(crate) fn capacity(&self) -> usize {
        if let Some(host) = self.unflattened_host() {
            return host.len();
        }
        if let Some(bytes) = Self::ascii_capacity(self.flat()) {
            return bytes;
        }
        self.wide_capacity(self.flat())
    }

    /// The storage of an ASCII flat string, or `None` for the other kinds.
    fn ascii_capacity(flat: &FlatUnits) -> Option<usize> {
        Some(match flat {
            FlatUnits::Short(_) => 0,
            FlatUnits::Ascii(text) => text.len(),
            // The storage belongs to the string sliced; the slice owns its record.
            FlatUnits::AsciiSlice(_) => std::mem::size_of::<AsciiSlice>(),
            FlatUnits::AsciiPrefix(buffer, length) => buffer.charge(*length),
            _ => return None,
        })
    }

    /// The storage and host text of a flat string that is not ASCII.
    fn wide_capacity(&self, flat: &FlatUnits) -> usize {
        match flat {
            FlatUnits::Wide(units) => {
                std::mem::size_of_val(&**units) + self.existing_host().map_or(0, |host| host.len())
            }
            // As an ASCII slice: the storage belongs to the string sliced.
            FlatUnits::WideSlice(_) => {
                std::mem::size_of::<WideSlice>() + self.existing_host().map_or(0, |host| host.len())
            }
            FlatUnits::WidePrefix(buffer, length) => {
                buffer.charge(*length) + self.existing_host().map_or(0, |host| host.len())
            }
            FlatUnits::Latin1(units) => {
                std::mem::size_of_val(&**units) + self.existing_host().map_or(0, |host| host.len())
            }
            FlatUnits::Latin1Prefix(buffer, length) => {
                buffer.charge(*length) + self.existing_host().map_or(0, |host| host.len())
            }
            FlatUnits::Parts(_) => parts::not_written_out(),
            FlatUnits::Short(_)
            | FlatUnits::Ascii(_)
            | FlatUnits::AsciiSlice(_)
            | FlatUnits::AsciiPrefix(..) => {
                unreachable!("ASCII storage is counted by `ascii_capacity`")
            }
        }
    }

    /// The string's unit storage and host text, each as (address, bytes), for the memory
    /// report. It reads the string as it is: a rope not yet flattened reports its own node,
    /// whose halves are strings of their own, and is not flattened to be measured (that
    /// kept a flat copy for the string's life, so a report inflated the memory it reported).
    pub(crate) fn memory_parts(&self) -> ((usize, usize), Option<(usize, usize)>) {
        let Some(flat) = self.existing_flat() else {
            return (self.shared_node_parts(), self.host_part());
        };
        let unit_storage = match flat {
            // Inline units live in the string's own allocation.
            FlatUnits::Short(text) => (text.bytes.as_ptr() as usize, 0),
            FlatUnits::Ascii(text) => (
                Rc::as_ptr(text) as *const u8 as usize,
                RC_HEADER_BYTES + text.len(),
            ),
            // Shared storage is reported once by its address, whichever string holds it.
            FlatUnits::AsciiSlice(slice) => (
                Rc::as_ptr(&slice.text) as *const u8 as usize,
                RC_HEADER_BYTES + slice.text.len(),
            ),
            FlatUnits::Wide(units) => (
                Rc::as_ptr(units) as *const u16 as usize,
                RC_HEADER_BYTES + std::mem::size_of_val(&**units),
            ),
            FlatUnits::WideSlice(slice) => (
                Rc::as_ptr(&slice.units) as *const u16 as usize,
                RC_HEADER_BYTES + std::mem::size_of_val(&*slice.units),
            ),
            FlatUnits::Latin1(units) => (
                Rc::as_ptr(units) as *const u8 as usize,
                RC_HEADER_BYTES + std::mem::size_of_val(&**units),
            ),
            FlatUnits::AsciiPrefix(buffer, _) => buffer.storage(),
            FlatUnits::WidePrefix(buffer, _) => buffer.storage(),
            FlatUnits::Latin1Prefix(buffer, _) => buffer.storage(),
            FlatUnits::Parts(_) => parts::not_written_out(),
        };
        (unit_storage, self.host_part())
    }

    /// The node of a shared string: its allocation's address and size.
    fn shared_node_parts(&self) -> (usize, usize) {
        let Repr::Shared(inner) = &self.repr else {
            unreachable!("a flat representation always has flat units");
        };
        (
            Rc::as_ptr(inner) as usize,
            RC_HEADER_BYTES + std::mem::size_of::<JsStringInner>(),
        )
    }

    /// The host storage of a string that has one, by address and size.
    fn host_part(&self) -> Option<(usize, usize)> {
        self.existing_host().map(|host| {
            (
                Rc::as_ptr(host) as *const u8 as usize,
                RC_HEADER_BYTES + host.len(),
            )
        })
    }
}
