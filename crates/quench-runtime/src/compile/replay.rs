//! Recompiling one function of a finished program from its source span.
//!
//! A program is compiled whole at load, so every fact one function's code depends on is
//! decided there: which of its locals its closures capture, the slots of the scopes it
//! closes over, and the index of every constant and site it adds to the program's tables.
//! A replay parses the function's text again and emits it against those decisions, adding
//! nothing to the program: each table entry the function makes already exists at the index
//! the replay reaches, and each function nested in it already has its id and its range.

#[cfg(feature = "verify-replay")]
mod method_entries;
mod recompile;
mod wrappers;
pub(super) use wrappers::*;
mod verify_replay;
pub(crate) use super::settled::Settled;
use crate::bytecode::Atom;
#[cfg(feature = "verify-replay")]
use method_entries::method_site_entries;
#[cfg(feature = "source")]
pub(crate) use recompile::recompile_source;
pub(super) use recompile::{wrapped_arrow, wrapped_function};
use rustc_hash::FxHashMap;
use std::ops::{Index, IndexMut};
#[cfg(feature = "verify-replay")]
pub(crate) use verify_replay::verify;
mod chunk_names;
mod contexts;
mod program;
mod recompiled;
mod rewrites;
mod setup;
pub(super) use chunk_names::ChunkNameSites;
pub(crate) use contexts::{
    ArrowContext, ClassMethodContext, ObjectMethodContext, PlainFunctionContext, ReplayCall,
};
pub(crate) use recompiled::Recompiled;
#[cfg(any(feature = "jit", feature = "verify-replay", test))]
pub(crate) use recompiled::recompile;
use recompiled::replay_entries;
pub(crate) use rewrites::{FunctionReplay, Rewrite, RewriteRanges, RewriteStart};
use setup::{
    ReplayAtoms, ReplaySnippet, configure_replay, configure_sites, finish_replayed, parse_wrapped,
    replay_compiler,
};

/// A program-wide table the compiler appends to. At load the compiler owns its entries. A
/// replay reads the finished program's entries and advances a cursor through those the
/// replayed function adds; an entry it writes is kept beside the program's, so a replay never
/// changes the table it reads.
pub(super) enum SiteTable<'a, T> {
    Owned(Vec<T>),
    Replay {
        entries: &'a [T],
        next: usize,
        written: FxHashMap<usize, T>,
    },
    /// The first replay of a function whose load deferred its rewrites: its entries go
    /// straight into the program's table, in the room the load reserved.
    Grow(&'a crate::bytecode::append_vec::AppendVec<T>),
    /// A first-call chunk's: the program's `below` entries, which it reads, then the entries
    /// it adds, at the indices that follow `base`, the program's length when the chunk began
    /// (`below` is empty for a table the program keeps in another form). The program takes
    /// the added entries once they are all made (`ChunkDelta`).
    Delta {
        below: &'a [T],
        base: usize,
        added: Vec<T>,
    },
}

impl<T> Default for SiteTable<'_, T> {
    fn default() -> Self {
        Self::Owned(Vec::new())
    }
}

impl<'a, T: Clone> SiteTable<'a, T> {
    pub(super) fn replay(entries: &'a [T], next: usize) -> Self {
        Self::Replay {
            entries,
            next,
            written: FxHashMap::default(),
        }
    }

    pub(super) fn grow(table: &'a crate::bytecode::append_vec::AppendVec<T>) -> Self {
        Self::Grow(table)
    }

    /// A chunk's table after the program's `base` entries, of which `below` are at hand.
    pub(super) fn delta(below: &'a [T], base: usize) -> Self {
        Self::Delta {
            below,
            base,
            added: Vec::new(),
        }
    }

    /// The index the next entry takes.
    pub(super) fn len(&self) -> usize {
        match self {
            Self::Owned(entries) => entries.len(),
            Self::Grow(table) => table.len(),
            Self::Replay { next, .. } => *next,
            Self::Delta { base, added, .. } => base + added.len(),
        }
    }

    pub(super) fn push(&mut self, value: T) {
        match self {
            Self::Owned(entries) => entries.push(value),
            Self::Grow(table) => table.append(std::iter::once(value)),
            Self::Delta { added, .. } => added.push(value),
            Self::Replay { next, written, .. } => {
                written.insert(*next, value);
                *next += 1;
            }
        }
    }

    /// Moves a replay's cursor past entries a nested function added at load.
    pub(super) fn skip_to(&mut self, index: usize) {
        if let Self::Replay { next, .. } = self {
            *next = index;
        }
    }

    /// Every entry: at load, those made so far; in a replay, the finished program's.
    pub(super) fn as_slice(&self) -> &[T] {
        match self {
            Self::Owned(entries) => entries,
            Self::Grow(table) => table,
            Self::Replay { entries, .. } => entries,
            Self::Delta { .. } => unreachable!("a chunk's passes never read a table whole"),
        }
    }

    pub(super) fn get(&self, index: usize) -> Option<&T> {
        match self {
            Self::Owned(entries) => entries.get(index),
            Self::Grow(table) => table.get(index),
            Self::Replay {
                entries, written, ..
            } => written.get(&index).or_else(|| entries.get(index)),
            Self::Delta { below, base, added } => match index.checked_sub(*base) {
                Some(at) => added.get(at),
                None => below.get(index),
            },
        }
    }

    pub(super) fn get_mut(&mut self, index: usize) -> Option<&mut T> {
        self.get(index)?;
        Some(&mut self[index])
    }

    /// The owned entries; a replay owns none.
    pub(super) fn into_vec(self) -> Vec<T> {
        match self {
            Self::Owned(entries) => entries,
            Self::Replay { .. } | Self::Grow(_) => Vec::new(),
            Self::Delta { added, .. } => added,
        }
    }

    /// The entries a replay wrote, by index.
    #[cfg(feature = "verify-replay")]
    pub(super) fn written(&self) -> impl Iterator<Item = (usize, &T)> {
        match self {
            Self::Owned(_) | Self::Grow(_) | Self::Delta { .. } => None,
            Self::Replay { written, .. } => {
                Some(written.iter().map(|(index, value)| (*index, value)))
            }
        }
        .into_iter()
        .flatten()
    }
}

impl<T: Clone> Index<usize> for SiteTable<'_, T> {
    type Output = T;

    fn index(&self, index: usize) -> &T {
        self.get(index).expect("site index within its table")
    }
}

impl<T: Clone> IndexMut<usize> for SiteTable<'_, T> {
    fn index_mut(&mut self, index: usize) -> &mut T {
        match self {
            Self::Owned(entries) => &mut entries[index],
            Self::Grow(table) => table.entry_mut(index),
            Self::Delta { base, added, .. } => &mut added[index - *base],
            Self::Replay {
                entries, written, ..
            } => written
                .entry(index)
                .or_insert_with(|| entries[index].clone()),
        }
    }
}

impl crate::liveness::MethodArguments for SiteTable<'_, crate::liveness::MethodSite> {
    fn arguments(&self, site: usize) -> crate::liveness::RegisterSet {
        self.as_slice().arguments(site)
    }
}

impl<T> From<Vec<T>> for SiteTable<'_, T> {
    fn from(entries: Vec<T>) -> Self {
        Self::Owned(entries)
    }
}

/// The next index of every table and counter a function's compilation advances.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct TableCursors {
    pub(crate) functions: u32,
    pub(crate) constants: u32,
    pub(crate) cache_sites: u16,
    pub(crate) template_sites: u32,
    pub(crate) method_sites: u32,
    pub(crate) field_sites: u32,
    pub(crate) object_sites: u32,
    pub(crate) regexp_literal_sites: u32,
    pub(crate) literal_templates: u32,
}

/// The names a replay interns: the atoms the program's compilation interned, found by their
/// name's hash. A replay of one of its functions interns only names the load did.
pub(crate) struct ProgramAtomIndex {
    atoms: hashbrown::HashTable<Atom>,
}

fn atom_name_hash(name: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = rustc_hash::FxHasher::default();
    name.hash(&mut hasher);
    hasher.finish()
}

impl ProgramAtomIndex {
    pub(super) fn new(
        interned: impl Iterator<Item = Atom>,
        atoms: &crate::bytecode::AtomTable,
    ) -> Self {
        let mut interned = interned.collect::<Vec<_>>();
        // A name interned twice is found as its first atom.
        interned.sort_unstable();
        let mut index = hashbrown::HashTable::with_capacity(interned.len());
        for atom in interned {
            let name = &atoms[atom as usize];
            let hash = atom_name_hash(name);
            if index
                .find(hash, |&known: &Atom| &atoms[known as usize] == name)
                .is_none()
            {
                index.insert_unique(hash, atom, |&known: &Atom| {
                    atom_name_hash(&atoms[known as usize])
                });
            }
        }
        Self { atoms: index }
    }

    pub(crate) fn find(&self, atoms: &crate::bytecode::AtomTable, name: &str) -> Option<Atom> {
        self.atoms
            .find(atom_name_hash(name), |&atom| &atoms[atom as usize] == name)
            .copied()
    }
}

/// The index of each constant a compilation added, by value: candidates found by their
/// key's hash, then compared with the constants themselves, which are the one record of
/// each value. At load the compiler's own constants back it; a replay finds every constant
/// of the finished program.
/// The indices of the constants of each key hash, in index order.
type Candidates = FxHashMap<u64, smallvec::SmallVec<[u32; 1]>>;

pub(super) enum ConstantIndex<'a> {
    Owned(Candidates),
    Replay {
        /// Each constant's key hash with its index, in hash then index order.
        hashes: &'a [(u64, u32)],
        constants: &'a [crate::bytecode::Constant],
    },
    /// A first-call chunk's: the program's constants as a replay finds them, then the chunk's
    /// own as the load keeps them.
    Delta {
        hashes: &'a [(u64, u32)],
        constants: &'a [crate::bytecode::Constant],
        added: Candidates,
    },
}

impl Default for ConstantIndex<'_> {
    fn default() -> Self {
        Self::Owned(Candidates::default())
    }
}

fn constant_key_hash(key: super::ConstantKey<'_>) -> u64 {
    use std::hash::BuildHasher as _;
    rustc_hash::FxBuildHasher.hash_one(key)
}

/// The first index in `hashes` of a constant of `hash` that `matches`.
fn find_hashed(
    hashes: &[(u64, u32)],
    constants: &[crate::bytecode::Constant],
    hash: u64,
    matches: impl Fn(&crate::bytecode::Constant) -> bool,
) -> Option<u32> {
    let start = hashes.partition_point(|(candidate, _)| *candidate < hash);
    hashes[start..]
        .iter()
        .take_while(|(candidate, _)| *candidate == hash)
        .map(|(_, index)| *index)
        .find(|index| matches(&constants[*index as usize]))
}

impl<'a> ConstantIndex<'a> {
    /// The index of a chunk's constants over `constants` of its program, whose key hashes are
    /// `hashes`.
    pub(super) fn delta(
        hashes: &'a [(u64, u32)],
        constants: &'a [crate::bytecode::Constant],
    ) -> Self {
        Self::Delta {
            hashes,
            constants,
            added: Candidates::default(),
        }
    }

    /// The first index of a constant whose key is `key`; `added` holds the constants the
    /// compiler added, which an owned index names.
    pub(super) fn get(
        &self,
        key: super::ConstantKey<'_>,
        added: &SiteTable<'_, crate::bytecode::Constant>,
    ) -> Option<u32> {
        let hash = constant_key_hash(key);
        let matches =
            |constant: &crate::bytecode::Constant| super::ConstantKey::from(constant) == key;
        let own = |index: &Candidates| {
            index
                .get(&hash)?
                .iter()
                .copied()
                .find(|index| matches(&added[*index as usize]))
        };
        match self {
            Self::Owned(index) => own(index),
            Self::Replay { hashes, constants } => find_hashed(hashes, constants, hash, matches),
            Self::Delta {
                hashes,
                constants,
                added,
            } => find_hashed(hashes, constants, hash, matches).or_else(|| own(added)),
        }
    }

    /// Records the first index of `key`. A replay adds no constant.
    pub(super) fn insert(&mut self, key: super::ConstantKey<'_>, index: u32) {
        match self {
            Self::Owned(entries) | Self::Delta { added: entries, .. } => entries
                .entry(constant_key_hash(key))
                .or_default()
                .push(index),
            Self::Replay { .. } => {
                debug_assert!(false, "a replay adds no constant");
            }
        }
    }
}

/// `ConstantIndex::Replay`'s hashes of `constants`.
pub(super) fn constant_hashes(constants: &[crate::bytecode::Constant]) -> Vec<(u64, u32)> {
    let mut hashes: Vec<(u64, u32)> = constants
        .iter()
        .enumerate()
        .map(|(index, constant)| {
            (
                constant_key_hash(super::ConstantKey::from(constant)),
                index as u32,
            )
        })
        .collect();
    hashes.sort_unstable();
    hashes
}

pub(super) use super::function_table::{
    FunctionEntry, FunctionRecords, FunctionTable, ReleasedFunction,
};

/// Lazily derived views of a finished program that its replays share.
#[derive(Default)]
pub(super) struct ReplayViews {
    pub(super) constants: std::cell::OnceCell<Vec<(u64, u32)>>,
}

/// How a program's functions can be compiled again, one at a time.
pub(crate) struct ProgramReplay {
    pub(super) source_type: oxc_span::SourceType,
    pub(super) root_strict: bool,
    pub(super) module_goal: bool,
    /// The starts of the bodies the load compiled from their source parsed again (`lazy_bodies`),
    /// in order: a replay stands each in, so the code around it compiles as the load did.
    pub(super) lazy_bodies: Box<[u32]>,
    /// The starts of the functions whose bodies the load's check found free of early errors
    /// (`BodyFacts::checked`), sorted. A first-call chunk of one skips its own semantic syntax
    /// check, which repeats the load's. Empty where the load kept no check (a kept form's chunks),
    /// so the chunk checks itself.
    pub(super) checked_bodies: Box<[u32]>,
    pub(super) specialized: bool,
    pub(super) atoms: ProgramAtomIndex,
    /// Where the load left the tables once each function was compiled.
    pub(super) exits: Box<[TableCursors]>,
    /// The functions a replay can compile, by id.
    pub(super) functions: crate::dense_map::DenseMap<FunctionReplay>,
    /// The cache sites the load shared by name (`Compiler::name_shared_cache_site`).
    pub(super) name_shared_sites: super::NameSharedSiteMap,
    /// The program's stubs include arrow functions, and its chunks skim the functions inside them.
    pub(super) direct_stubs: bool,
    /// The name-shared sites the program's chunks give out after its load's.
    pub(super) chunk_name_sites: ChunkNameSites,
    /// In verifying builds, the records of released functions, which their replays must equal.
    #[cfg(feature = "verify-replay")]
    pub(super) released: crate::dense_map::DenseMap<crate::bytecode::Function>,
    pub(super) views: ReplayViews,
}

/// The bodies in the function's source (`start..end`) the load compiled from their source parsed
/// again, its own included.
fn lazy_bodies_within(all: &[u32], start: u32, end: u32) -> rustc_hash::FxHashSet<u32> {
    let from = all.partition_point(|body| *body < start);
    let to = all.partition_point(|body| *body < end);
    all[from..to].iter().copied().collect()
}

#[cfg(test)]
mod tests {
    /// An entry costs a pointer plus its tag however large a record is: a released entry,
    /// which most of a large program's are while it compiles, holds nothing else.
    #[test]
    fn function_entries_hold_records_out_of_line() {
        assert_eq!(size_of::<super::FunctionEntry>(), 2 * size_of::<usize>());
    }
}
