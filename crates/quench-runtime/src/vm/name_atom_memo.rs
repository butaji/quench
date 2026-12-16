//! Memoized atom answers for names. Host glue passes the same `&'static str` property
//! names on every call, so the text's address and length usually name its atom; each hit is
//! still confirmed against the atom's text, which keeps a reused address of a transient
//! string from ever answering wrongly. A heap string's atom is the string record's own
//! (`Heap::string_atom`). Entries are dropped when atoms are reassigned (VM reset, snapshot
//! restore).

use super::Atom;

/// Direct-mapped entries: a power of two that holds the distinct names the Node host glue
/// passes on a request path.
const NAME_ATOM_MEMO_ENTRIES: usize = 1 << 9;

#[derive(Clone, Copy)]
struct Entry {
    address: usize,
    len: usize,
    atom: Atom,
}

#[derive(Default)]
pub(super) struct NameAtomMemo {
    entries: super::shape_memo::DirectMappedTable<Entry, NAME_ATOM_MEMO_ENTRIES>,
}

impl NameAtomMemo {
    fn index(name: &str) -> usize {
        let address = name.as_ptr() as usize;
        (address ^ (address >> NAME_ATOM_MEMO_ENTRIES.trailing_zeros()))
            & (NAME_ATOM_MEMO_ENTRIES - 1)
    }

    /// The atom last recorded for text at `name`'s address and length, to be confirmed.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn candidate(&self, name: &str) -> Option<Atom> {
        let entry = self.entries.get(Self::index(name))?;
        (entry.address == name.as_ptr() as usize && entry.len == name.len()).then_some(entry.atom)
    }

    pub(super) fn record(&self, name: &str, atom: Atom) {
        self.entries.set(
            Self::index(name),
            Entry {
                address: name.as_ptr() as usize,
                len: name.len(),
                atom,
            },
        );
    }

    pub(super) fn clear(&self) {
        self.entries.clear();
    }
}
