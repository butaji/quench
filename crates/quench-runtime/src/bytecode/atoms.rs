use std::cell::{Cell, UnsafeCell};
use std::fmt;
use std::ops::Index;
use std::rc::Rc;

use crate::vm::static_atoms;
use crate::vm::wtf16::JsString;

/// A program's atom names, indexed by atom id.
#[derive(Clone, Debug, Default)]
pub struct AtomTable {
    names: AtomNames,
}

#[derive(Clone, Debug)]
enum AtomNames {
    /// The static atom names (`vm::static_atoms`), the first ids of every table.
    Static,
    /// Names packed into one text, with each name's end offset.
    Packed { text: Rc<str>, ends: Rc<[u32]> },
    /// The first `len` names of a VM's atom sequence, whose ids the program shares.
    Shared {
        sequence: Rc<AtomSequence>,
        /// A program that appends first-call chunks takes the names they add as they come
        /// (`AtomTable::extend_shared`).
        len: Cell<usize>,
    },
    /// A host's prefix followed by the names one compilation added after it.
    Extended {
        parts: Rc<(AtomTable, AtomTable)>,
        // Both parts are owned snapshots. Extending the source cannot grow this view.
        len: usize,
    },
}

impl Default for AtomNames {
    fn default() -> Self {
        Self::Static
    }
}

impl AtomTable {
    /// An explicitly empty table, for decoders that install a caller-owned atom namespace later.
    pub(crate) fn empty() -> Self {
        Self {
            names: AtomNames::Packed {
                text: Rc::from(""),
                ends: Rc::from([]),
            },
        }
    }

    /// The static atom names: the prefix every atom table and sequence begins with.
    pub(crate) fn static_names() -> Self {
        Self {
            names: AtomNames::Static,
        }
    }

    pub(crate) fn from_rcs(values: &[Rc<str>]) -> Self {
        let bytes = values.iter().map(|value| value.len()).sum();
        let mut text = String::with_capacity(bytes);
        let mut ends = Vec::with_capacity(values.len());
        for value in values {
            text.push_str(value);
            ends.push(text.len() as u32);
        }
        Self::new(text, ends)
    }

    pub(crate) fn new(text: String, ends: Vec<u32>) -> Self {
        Self {
            names: AtomNames::Packed {
                text: Rc::from(text),
                ends: Rc::from(ends),
            },
        }
    }

    /// The first `len` names of `sequence`, for a program whose atom ids are the VM's.
    pub fn shared(sequence: Rc<AtomSequence>, len: usize) -> Self {
        assert!(
            len <= sequence.len(),
            "a shared atom prefix lies within its sequence"
        );
        Self {
            names: AtomNames::Shared {
                sequence,
                len: Cell::new(len),
            },
        }
    }

    /// Takes the names of the shared sequence up to `len` into the table: the names a chunk
    /// appended to the program added to the sequence. The names already taken keep their ids.
    pub(crate) fn extend_shared(&self, len: usize) {
        let AtomNames::Shared {
            sequence,
            len: taken,
        } = &self.names
        else {
            panic!("only a shared atom prefix extends")
        };
        assert!(
            taken.get() <= len && len <= sequence.len(),
            "a shared atom prefix extends within its sequence"
        );
        taken.set(len);
    }

    /// Whether the table is a prefix of a VM's sequence, which it can extend.
    pub(crate) fn is_shared(&self) -> bool {
        matches!(self.names, AtomNames::Shared { .. })
    }

    /// Shared names identify one runtime state; resetting a runtime replaces it.
    pub(crate) fn belongs_to(&self, owner: &Rc<AtomSequence>) -> bool {
        matches!(&self.names, AtomNames::Shared { sequence, .. } if Rc::ptr_eq(sequence, owner))
    }

    /// The count of leading names this table takes from `owner`, when it takes all of its
    /// prefix from that sequence: those names are `owner`'s own, under the same ids. The static
    /// prefix is not taken from a sequence, so it is never counted here.
    pub(crate) fn shared_prefix_len(&self, owner: &Rc<AtomSequence>) -> Option<usize> {
        match &self.names {
            AtomNames::Static | AtomNames::Packed { .. } => None,
            AtomNames::Shared { sequence, len } => Rc::ptr_eq(sequence, owner).then(|| len.get()),
            AtomNames::Extended { parts, .. } => {
                let (prefix, _) = &**parts;
                (prefix.shared_prefix_len(owner)? == prefix.len()).then(|| prefix.len())
            }
        }
    }

    /// `prefix`, then `added` under the ids that follow it.
    pub(crate) fn extended(prefix: AtomTable, added: &[Rc<str>]) -> Self {
        Self::joined(prefix, Self::from_rcs(added))
    }

    /// The program's own names `dynamic`, under the static prefix.
    pub(crate) fn above_static(dynamic: AtomTable) -> Self {
        Self::joined(Self::static_names(), dynamic)
    }

    fn joined(prefix: AtomTable, added: AtomTable) -> Self {
        if prefix.is_empty() {
            return added;
        }
        Self {
            names: AtomNames::Extended {
                len: prefix.len() + added.len(),
                parts: Rc::new((prefix, added)),
            },
        }
    }

    /// The storage the names are read from, by identity: equal storage holds equal names.
    #[cfg(any(feature = "native-execution", test))]
    fn storage(&self) -> Option<Storage> {
        match &self.names {
            AtomNames::Packed { text, ends } => Some(Storage::Packed(
                Rc::as_ptr(text) as *const u8,
                Rc::as_ptr(ends) as *const u8,
            )),
            AtomNames::Extended { parts, .. } => Some(Storage::Joined(Rc::as_ptr(parts) as *const u8)),
            AtomNames::Static | AtomNames::Shared { .. } => None,
        }
    }

    // Every atom lookup compares an id against this count, so keep it in the caller.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn len(&self) -> usize {
        match &self.names {
            AtomNames::Static => static_atoms::COUNT,
            AtomNames::Packed { ends, .. } => ends.len(),
            AtomNames::Shared { len, .. } => len.get(),
            AtomNames::Extended { len, .. } => *len,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The atom's text, or `None` for an id outside the table.
    #[inline]
    pub fn get(&self, atom: usize) -> Option<&str> {
        (atom < self.len()).then(|| &self[atom])
    }

    #[inline]
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &str> {
        (0..self.len()).map(|index| &self[index])
    }
}

impl Index<usize> for AtomTable {
    type Output = str;

    #[inline]
    fn index(&self, index: usize) -> &Self::Output {
        match &self.names {
            AtomNames::Static => static_atoms::STATIC_NAMES[index],
            AtomNames::Packed { text, ends } => {
                let end = ends[index] as usize;
                let start = index
                    .checked_sub(1)
                    .map_or(0, |previous| ends[previous] as usize);
                &text[start..end]
            }
            AtomNames::Shared { sequence, len } => {
                assert!(
                    index < len.get(),
                    "atom {index} lies outside the program's prefix"
                );
                sequence.name(index)
            }
            AtomNames::Extended { parts, .. } => {
                let (prefix, added) = &**parts;
                match index.checked_sub(prefix.len()) {
                    Some(added_index) => &added[added_index],
                    None => &prefix[index],
                }
            }
        }
    }
}

/// Identity of a table's storage (`AtomTable::storage`).
#[cfg(any(feature = "native-execution", test))]
#[derive(PartialEq)]
enum Storage {
    Packed(*const u8, *const u8),
    Joined(*const u8),
}

/// Names an `AtomSequence` chunk holds. A chunk is allocated at this capacity and never
/// grows, so its names never move.
const ATOM_SEQUENCE_CHUNK: usize = 256;

/// A base name has a UTF-8 spelling. Appended names retain all JS code
/// units, including lone surrogates that have no lossless UTF-8 spelling.
pub(crate) enum AtomText<'a> {
    Host(&'a str),
    Js(&'a JsString),
}

/// A VM's atom names in id order, shared by every program whose atoms are a prefix of them,
/// and the VM's only record of the names it appends. The base never changes and appended
/// names are never removed or replaced, so a name borrowed from the sequence stays valid as
/// long as the sequence does.
pub struct AtomSequence {
    base: AtomTable,
    /// Names after `base`, in chunks of `ATOM_SEQUENCE_CHUNK`. Only `append` mutates it, and
    /// only by pushing into the last chunk below its capacity or adding a chunk, so no name
    /// moves: a short name's text lives inside its `JsString`.
    appended: UnsafeCell<Vec<Vec<JsString>>>,
}

impl AtomSequence {
    /// Size the initial index for the same growth unit as appended storage.
    pub(crate) const FIRST_CHUNK: usize = ATOM_SEQUENCE_CHUNK;

    pub(crate) fn base(&self) -> &AtomTable {
        &self.base
    }

    pub(crate) fn new(base: AtomTable) -> Self {
        Self {
            base,
            appended: UnsafeCell::new(Vec::new()),
        }
    }

    /// Ownership proves an unchanged prefix without reading its names. Independent tables
    /// and another sequence's appended names still need a semantic comparison at admission.
    #[cfg(any(feature = "native-execution", test))]
    pub fn proves_prefix(self: &Rc<Self>, atoms: &AtomTable) -> bool {
        if atoms.belongs_to(self) {
            return true;
        }
        let Some(base) = self.base.storage() else {
            return false;
        };
        let candidate = match &atoms.names {
            AtomNames::Shared { sequence, len } if len.get() <= self.base.len() => {
                sequence.base.storage()
            }
            _ => atoms.storage(),
        };
        candidate == Some(base)
    }

    pub fn len(&self) -> usize {
        self.base.len() + self.appended_len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The number of names after the base.
    #[quench_macros::test_visible]
    pub(crate) fn appended_len(&self) -> usize {
        // SAFETY: `appended` is borrowed only within this sequence's methods, none of which
        // re-enters another, so no mutable borrow is live here.
        let chunks = unsafe { &*self.appended.get() };
        chunks.last().map_or(0, |last| {
            (chunks.len() - 1) * ATOM_SEQUENCE_CHUNK + last.len()
        })
    }

    pub(crate) fn append(&self, name: JsString) {
        // SAFETY: as in `appended_len`. The outer vector may reallocate, which moves only the
        // chunk headers; a chunk never grows past its capacity, so its names stay in place.
        let chunks = unsafe { &mut *self.appended.get() };
        match chunks.last_mut() {
            Some(last) if last.len() < ATOM_SEQUENCE_CHUNK => last.push(name),
            _ => {
                let mut chunk = Vec::with_capacity(ATOM_SEQUENCE_CHUNK);
                chunk.push(name);
                chunks.push(chunk);
            }
        }
    }

    /// The `offset`th name after the base.
    #[inline]
    pub(crate) fn appended(&self, offset: usize) -> &JsString {
        // SAFETY: as in `appended_len`. The name is never removed and never moves (`append`),
        // so the reference lives as long as `self`.
        let chunks = unsafe { &*self.appended.get() };
        let name: *const JsString =
            &chunks[offset / ATOM_SEQUENCE_CHUNK][offset % ATOM_SEQUENCE_CHUNK];
        unsafe { &*name }
    }

    #[inline]
    pub(crate) fn text(&self, index: usize) -> AtomText<'_> {
        if index < static_atoms::COUNT {
            return AtomText::Host(static_atoms::STATIC_NAMES[index]);
        }
        match index.checked_sub(self.base.len()) {
            None => AtomText::Host(&self.base[index]),
            Some(offset) => AtomText::Js(self.appended(offset)),
        }
    }

    #[inline]
    pub(crate) fn name(&self, index: usize) -> &str {
        match self.text(index) {
            AtomText::Host(name) => name,
            AtomText::Js(name) => name.host_string(),
        }
    }
}

impl fmt::Debug for AtomSequence {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AtomSequence")
            .field("len", &self.len())
            .finish()
    }
}

#[cfg(test)]
#[path = "atoms/tests.rs"]
mod tests;
