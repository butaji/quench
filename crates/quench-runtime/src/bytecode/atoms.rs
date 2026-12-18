use std::cell::{Cell, UnsafeCell};
use std::fmt;
use std::ops::Index;
use std::rc::Rc;

use crate::vm::wtf16::JsString;

/// A program's atom names, indexed by atom id.
#[derive(Clone, Debug, Default)]
pub struct AtomTable {
    names: AtomNames,
}

#[derive(Clone, Debug)]
enum AtomNames {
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
        Self::Packed {
            text: Rc::from(""),
            ends: Rc::from([]),
        }
    }
}

impl AtomTable {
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
    /// prefix from that sequence: those names are `owner`'s own, under the same ids.
    pub(crate) fn shared_prefix_len(&self, owner: &Rc<AtomSequence>) -> Option<usize> {
        match &self.names {
            AtomNames::Shared { sequence, len } => Rc::ptr_eq(sequence, owner).then(|| len.get()),
            AtomNames::Extended { parts, .. } => {
                let (prefix, _) = &**parts;
                (prefix.shared_prefix_len(owner)? == prefix.len()).then(|| prefix.len())
            }
            AtomNames::Packed { .. } => None,
        }
    }

    /// `prefix`, then `added` under the ids that follow it.
    pub(crate) fn extended(prefix: AtomTable, added: &[Rc<str>]) -> Self {
        let added = Self::from_rcs(added);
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

    // Every atom lookup compares an id against this count, so keep it in the caller.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn len(&self) -> usize {
        match &self.names {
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
        let AtomNames::Packed { text, ends } = &self.base.names else {
            return false;
        };
        let (candidate_text, candidate_ends) = match &atoms.names {
            AtomNames::Packed { text, ends } => (text, ends),
            AtomNames::Shared { sequence, len } if len.get() <= ends.len() => {
                let AtomNames::Packed { text, ends } = &sequence.base.names else {
                    return false;
                };
                (text, ends)
            }
            _ => return false,
        };
        Rc::ptr_eq(text, candidate_text) && Rc::ptr_eq(ends, candidate_ends)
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
mod tests {
    use super::*;

    #[test]
    fn namespace_prefix_proof_follows_shared_storage_but_not_foreign_appends() {
        let base = AtomTable::from_rcs(&[Rc::from("alpha"), Rc::from("beta")]);
        let current = Rc::new(AtomSequence::new(base.clone()));
        let source = Rc::new(AtomSequence::new(base.clone()));
        assert!(current.proves_prefix(&base));
        assert!(current.proves_prefix(&AtomTable::shared(source.clone(), 1)));
        current.append(JsString::from_text("current"));
        source.append(JsString::from_text("foreign"));
        assert!(current.proves_prefix(&AtomTable::shared(current.clone(), 3)));
        assert!(current.proves_prefix(&AtomTable::shared(source.clone(), 2)));
        assert!(!current.proves_prefix(&AtomTable::shared(source, 3)));
        let independent = AtomTable::from_rcs(&[Rc::from("alpha"), Rc::from("beta")]);
        assert!(!current.proves_prefix(&independent));
    }

    #[test]
    fn packed_atoms_preserve_empty_and_unicode_boundaries() {
        let values = [Rc::from("alpha"), Rc::from(""), Rc::from("λ")];
        let table = AtomTable::from_rcs(&values);
        assert_eq!(table.iter().collect::<Vec<_>>(), ["alpha", "", "λ"]);
        let cloned = table;
        assert_eq!(&cloned[2], "λ");
    }

    #[test]
    fn extensions_freeze_their_shared_prefix_length() {
        let sequence = Rc::new(AtomSequence::new(AtomTable::default()));
        sequence.append(JsString::from_text("a"));
        let source = AtomTable::shared(sequence.clone(), 1);
        let extended = AtomTable::extended(source.clone(), &[Rc::from("b")]);
        let nested = AtomTable::extended(extended.clone(), &[Rc::from("c"), Rc::from("")]);
        sequence.append(JsString::from_text("later"));
        source.extend_shared(2);
        assert_eq!(source.len(), 2);
        assert_eq!(extended.len(), 2);
        assert_eq!(extended.iter().collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(nested.len(), 4);
        assert_eq!(nested.iter().collect::<Vec<_>>(), ["a", "b", "c", ""]);
        assert_eq!(nested.get(4), None);
    }

    #[test]
    fn shared_prefixes_keep_names_across_appends() {
        let sequence = Rc::new(AtomSequence::new(AtomTable::from_rcs(&[Rc::from("base")])));
        sequence.append(JsString::from_text("first"));
        let prefix = AtomTable::shared(sequence.clone(), 2);
        let first = &prefix[1];
        for index in 0..64 {
            sequence.append(JsString::from_text(&format!("later{index}")));
        }
        assert_eq!(first, "first");
        assert_eq!(prefix.iter().collect::<Vec<_>>(), ["base", "first"]);
        assert_eq!(&AtomTable::shared(sequence, 66)[65], "later63");
    }
}
