//! The functions a compilation makes, by id: owned at load, or one replayed record.
use crate::bytecode::Atom;

/// A function of a compilation at load that has a record to keep: compiled, or finished and
/// released when a replay can make its record again. A reserved id has no entry until its
/// record arrives, so no value of this type stands for a function never compiled.
/// An entry is boxed when it holds anything: a large program's compilation keeps an entry
/// per function while most of them are released, and an inline record (408 bytes) left
/// each released entry that large (typescript.js: 21.7K entries, 8.9 MB at its compile's
/// peak).
pub(super) enum FunctionEntry {
    Compiled(Box<crate::bytecode::Function>),
    Released(Box<ReleasedFunction>),
}

/// A function finished during its program's load and released: its header, which the
/// function making it may still name, and in verifying builds the record a replay must
/// equal.
pub(super) struct ReleasedFunction {
    pub(super) header: crate::bytecode::FunctionHeader,
}

impl ReleasedFunction {
    pub(super) fn of(function: crate::bytecode::Function) -> Box<Self> {
        Box::new(Self {
            header: crate::bytecode::FunctionHeader::of(&function),
        })
    }
}

/// The functions a compilation makes, by id. A load makes every function, from id 0. A replay
/// makes one record, the replayed function's; the functions nested in it keep the ids and
/// records the load gave them, and the replay reads their headers from the program. A
/// first-call chunk appended to its program makes the functions after the program's, whose
/// headers it reads for the ids before them.
pub(super) enum FunctionTable<'a> {
    Entries {
        /// The functions before the first this compilation makes: none at load.
        program: &'a [crate::bytecode::FunctionSlot],
        /// The id the next reserved function takes.
        next: u32,
        /// Ready entries by id, from `program.len()` on: the id `program.len() + i` is at `entries[i]`.
        /// An id in `program.len()..next` without one is reserved.
        entries: Vec<Option<FunctionEntry>>,
    },
    Replay {
        program: &'a [crate::bytecode::FunctionSlot],
        target: u32,
        next: u32,
        record: Option<Box<crate::bytecode::Function>>,
    },
}

impl Default for FunctionTable<'_> {
    fn default() -> Self {
        Self::chunk(&[])
    }
}

impl<'a> FunctionTable<'a> {
    /// A table whose first id follows the `program`'s functions: a chunk's.
    pub(super) fn chunk(program: &'a [crate::bytecode::FunctionSlot]) -> Self {
        Self::Entries {
            next: program.len() as u32,
            program,
            entries: Vec::new(),
        }
    }

    fn entry(&self, id: u32) -> Option<&FunctionEntry> {
        match self {
            Self::Entries { program, entries, .. } => {
                entries.get(id.checked_sub(program.len() as u32)? as usize)?.as_ref()
            }
            Self::Replay { .. } => None,
        }
    }

    fn entry_mut(&mut self, id: u32) -> Option<&mut FunctionEntry> {
        self.entry_slot_mut(id)?.as_mut()
    }

    /// The slot of `id` in the entries, which holds no entry while the id is reserved.
    fn entry_slot_mut(&mut self, id: u32) -> Option<&mut Option<FunctionEntry>> {
        match self {
            Self::Entries { program, entries, .. } => {
                entries.get_mut(id.checked_sub(program.len() as u32)? as usize)
            }
            Self::Replay { .. } => None,
        }
    }

    /// Gives the reserved `id` its entry, growing the entries to reach it.
    fn put_entry(&mut self, id: u32, entry: FunctionEntry) {
        if let Self::Entries { program, entries, .. } = self
            && let Some(at) = (id as usize).checked_sub(program.len())
        {
            if entries.len() <= at {
                entries.resize_with(at + 1, || None);
            }
            entries[at] = Some(entry);
        }
    }

    /// Whether `id` is a function this table reserved (a load's own, not its program's).
    fn reserved(&self, id: u32) -> bool {
        match self {
            Self::Entries { program, next, .. } => (program.len() as u32..*next).contains(&id),
            Self::Replay { .. } => false,
        }
    }

    /// The id the next function takes.
    pub(super) fn len(&self) -> usize {
        match self {
            Self::Entries { next, .. } => *next as usize,
            Self::Replay { next, .. } => *next as usize,
        }
    }

    pub(super) fn reserve_exact(&mut self, additional: usize) {
        if let Self::Entries { entries, .. } = self {
            entries.reserve(additional);
        }
    }

    /// Moves a replay past the ids of functions the load compiled.
    pub(super) fn seek(&mut self, id: u32) {
        if let Self::Replay { next, .. } = self {
            *next = id;
        }
    }

    /// Takes the next id for a function whose record follows.
    pub(super) fn reserve(&mut self) -> u32 {
        let id = self.len() as u32;
        match self {
            Self::Entries { next, .. } | Self::Replay { next, .. } => *next += 1,
        }
        id
    }

    pub(super) fn set(&mut self, id: u32, function: crate::bytecode::Function) {
        if self.reserved(id) {
            self.put_entry(id, FunctionEntry::Compiled(Box::new(function)));
        } else if let Self::Replay { target, record, .. } = self {
            assert_eq!(id, *target, "a replay makes only its target's record");
            *record = Some(Box::new(function));
        }
    }

    /// A record this compilation made and still holds.
    pub(super) fn get(&self, id: u32) -> Option<&crate::bytecode::Function> {
        match self {
            Self::Replay { target, record, .. } => (id == *target).then_some(record.as_deref()?),
            Self::Entries { .. } => match self.entry(id)? {
                FunctionEntry::Compiled(function) => Some(function),
                _ => None,
            },
        }
    }

    pub(super) fn get_mut(&mut self, id: u32) -> Option<&mut crate::bytecode::Function> {
        match self {
            Self::Replay { target, record, .. } => {
                if id == *target {
                    record.as_deref_mut()
                } else {
                    None
                }
            }
            Self::Entries { .. } => match self.entry_mut(id)? {
                FunctionEntry::Compiled(function) => Some(function),
                _ => None,
            },
        }
    }

    /// The header of a function whose record this compilation does not hold: one a replay
    /// skipped, which the load made, or one the load released; in a chunk, one of its
    /// program's.
    pub(super) fn header_without_record(&self, id: u32) -> Option<crate::bytecode::FunctionHeader> {
        match self {
            Self::Replay { program, .. } => Some(program.get(id as usize)?.header()),
            Self::Entries { program, .. } if (id as usize) < program.len() => {
                Some(program[id as usize].header())
            }
            Self::Entries { .. } => match self.entry(id)? {
                FunctionEntry::Released(released) => Some(released.header),
                _ => None,
            },
        }
    }

    /// Whether function `id` is an arrow, from its record or its released header.
    pub(super) fn is_arrow(&self, id: u32) -> Option<bool> {
        self.get(id)
            .map(|function| function.kind.is_arrow())
            .or_else(|| {
                self.header_without_record(id)
                    .map(|header| header.kind.is_arrow())
            })
    }

    /// Names a released function made from an anonymous definition.
    pub(super) fn name_released(&mut self, id: u32, name: Atom) {
        if let Some(FunctionEntry::Released(released)) = self.entry_mut(id) {
            released.header.inferred_name = Some(name);
        }
    }

    /// Takes the record of a compiled function to finish it.
    /// The entry is removed while the function finishes: the id is reserved again until
    /// `release` or `set` gives it a record.
    pub(super) fn take(&mut self, id: u32) -> Option<crate::bytecode::Function> {
        let slot = self.entry_slot_mut(id)?;
        match slot.take()? {
            FunctionEntry::Compiled(function) => Some(*function),
            released => {
                *slot = Some(released);
                None
            }
        }
    }

    /// Releases a finished function, keeping its header.
    pub(super) fn release(&mut self, id: u32, function: crate::bytecode::Function) {
        if self.reserved(id) {
            self.put_entry(id, FunctionEntry::Released(ReleasedFunction::of(function)));
        }
    }

    pub(super) fn first_mut(&mut self) -> Option<&mut crate::bytecode::Function> {
        match self {
            Self::Entries {
                program: [],
                entries,
                ..
            } => match entries.get_mut(0)?.as_mut()? {
                FunctionEntry::Compiled(function) => Some(function),
                _ => None,
            },
            _ => None,
        }
    }

    /// Every entry, in id order, once all are made; the id of the first reserved function
    /// that has no record otherwise.
    pub(super) fn into_entries(self) -> Result<Vec<FunctionEntry>, u32> {
        match self {
            Self::Entries {
                program,
                next,
                mut entries,
            } => (program.len() as u32..next)
                .map(|id| {
                    let at = id as usize - program.len();
                    entries.get_mut(at).and_then(Option::take).ok_or(id)
                })
                .collect(),
            Self::Replay { record, .. } => {
                Ok(record.into_iter().map(FunctionEntry::Compiled).collect())
            }
        }
    }

    /// A replay's record.
    pub(super) fn into_replayed(self) -> Option<crate::bytecode::Function> {
        match self {
            Self::Entries { .. } => None,
            Self::Replay { record, .. } => record.map(|record| *record),
        }
    }
}

/// What a compilation notes of each function it makes, by id from the first it makes: at
/// load every function's, in a first-call chunk those after its program's.
#[derive(Default)]
pub(super) struct FunctionRecords<T> {
    base: u32,
    entries: Vec<T>,
}

impl<T: Clone + Default> FunctionRecords<T> {
    /// Records for the functions from id `base` on.
    pub(super) fn from_base(base: u32) -> Self {
        Self {
            base,
            entries: Vec::new(),
        }
    }

    fn index(&self, id: u32) -> usize {
        id.checked_sub(self.base)
            .expect("a record lies at or after the first function made") as usize
    }

    pub(super) fn set(&mut self, id: u32, value: T) {
        let at = self.index(id);
        if self.entries.len() <= at {
            self.entries.resize(at + 1, T::default());
        }
        self.entries[at] = value;
    }

    pub(super) fn at(&self, id: u32) -> &T {
        &self.entries[self.index(id)]
    }

    pub(super) fn at_mut(&mut self, id: u32) -> &mut T {
        let at = self.index(id);
        &mut self.entries[at]
    }

    /// The records of ids `from` to `to`.
    pub(super) fn range(&self, from: u32, to: u32) -> &[T] {
        &self.entries[self.index(from)..self.index(to)]
    }

    /// The record of `id`, when it lies among them.
    pub(super) fn get(&self, id: u32) -> Option<&T> {
        self.entries.get(id.checked_sub(self.base)? as usize)
    }

    /// The records from id `from` on.
    pub(super) fn after(&self, from: u32) -> &[T] {
        self.entries
            .get(from.saturating_sub(self.base) as usize..)
            .unwrap_or_default()
    }

    /// The records in id order.
    pub(super) fn as_slice(&self) -> &[T] {
        &self.entries
    }

    pub(super) fn into_vec(self) -> Vec<T> {
        self.entries
    }
}
