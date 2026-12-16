//! The store: one program's memo entries, kept in one file across runs.
//!
//! An entry is a block's ready value as bytes (`payload`), the keys of the blocks it is composed
//! of (`children`), and the observed assumptions it relied on. Entries are addressed by
//! [`EntryId`]: a stored entry by its index position in the file, a recorded one after them.
//!
//! `open` checks the file once (engine, program, every entry's extent). A foreign, stale or
//! truncated file is an empty store bound to the same path, so the next `publish` replaces it.
//! Past that edge lookups are trusted.
//!
//! - Reactive: `retire` drops the entries that assumed a dependency and records a tombstone, so
//!   the next run neither hits them nor reads them as live.
//! - Lazy: a stored entry's payload is borrowed from the mapping; its children are decoded on the
//!   first `entry` call.
//! - Prefetch: `open` advises the head of the last run's first-use order, and each `entry` advises
//!   the entry the order ranks next.

mod format;
mod mapped;

use crate::assume::{Assumption, DepId};
use crate::deps::DepIndex;
use crate::digest::Digest;
use crate::key::{EngineId, MemoKey};
use crate::order::FirstUse;
use crate::persist::Kind;
use format::{Entry, IndexRecord, Layout};
use mapped::Mapped;
use std::cell::OnceCell;
use std::collections::HashMap;
use std::fs;
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};

/// An entry's id: its index position in the file, then the entries recorded this run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntryId(pub u32);

/// The entries of the last run's first-use order advised at open.
const PREFETCH_HEAD: usize = 16;

pub struct Store {
    path: Option<PathBuf>,
    program: Digest,
    engine: EngineId,
    stored: Option<Stored>,
    fresh: Vec<Fresh>,
    by_key: HashMap<(MemoKey, u16), EntryId>,
    tombstones: Vec<DepId>,
    deps: Option<DepIndex>,
    order: FirstUse,
    live: usize,
}

/// A file that checked at open: its mapping, its sections, and each stored entry's state.
struct Stored {
    map: Mapped,
    layout: Layout,
    retired: Vec<bool>,
    children: Vec<OnceCell<Box<[MemoKey]>>>,
}

/// An entry recorded this run.
struct Fresh {
    key: MemoKey,
    kind: Kind,
    payload: Vec<u8>,
    children: Vec<MemoKey>,
    assumptions: Vec<Assumption>,
    retired: bool,
}

impl Store {
    /// The store of `program` under `dir`, in `<dir>/<program as 32 hex>.qmem`.
    pub fn open(dir: &Path, program: Digest, engine: EngineId) -> Store {
        let path = dir.join(format!("{:032x}.qmem", program.0));
        Self::load(Some(path), program, engine)
    }

    /// A store with no file: `publish` is a no-op.
    pub fn in_memory(program: Digest, engine: EngineId) -> Store {
        Self::load(None, program, engine)
    }

    /// The first-use order: the last run's, and this run's as it is demanded.
    pub fn order(&self) -> &FirstUse {
        &self.order
    }

    pub fn len(&self) -> usize {
        self.live
    }

    pub fn is_empty(&self) -> bool {
        self.live == 0
    }

    /// The live entry of `key` and `kind`, if any.
    pub fn get(&self, key: &MemoKey, kind: Kind) -> Option<EntryId> {
        if let Some(&id) = self.by_key.get(&(*key, kind.0))
            && !self.fresh_entry(id).retired
        {
            return Some(id);
        }
        let stored = self.stored.as_ref()?;
        let index = stored.find(&key.to_bytes(), kind.0)?;
        (!stored.retired[index]).then_some(EntryId(index as u32))
    }

    /// The payload and child keys of entry `id`. Records the demand for the first-use order and
    /// advises the entry that order ranks next.
    pub fn entry(&self, id: EntryId) -> (&[u8], &[MemoKey]) {
        if let Some(next) = self.order.note(id) {
            self.advise(next);
        }
        let base = self.stored_count();
        let index = id.0 as usize;
        if index >= base {
            let fresh = &self.fresh[index - base];
            return (&fresh.payload, &fresh.children);
        }
        let stored = self
            .stored
            .as_ref()
            .expect("a stored id names a stored entry");
        let entry = stored.entry(index);
        let children =
            stored.children[index].get_or_init(|| format::keys(entry.children).collect());
        (entry.payload, &children[..])
    }

    /// Records an entry, or returns the live entry already recorded under `key` and `kind`.
    /// An entry whose assumptions name a tombstoned dependency is recorded retired.
    pub fn record(
        &mut self,
        key: MemoKey,
        kind: Kind,
        payload: &[u8],
        children: &[MemoKey],
        assumptions: &[Assumption],
    ) -> EntryId {
        if let Some(id) = self.get(&key, kind) {
            return id;
        }
        let id = EntryId(
            u32::try_from(self.stored_count() + self.fresh.len()).expect("fewer than 2^32 entries"),
        );
        let retired = assumptions
            .iter()
            .any(|a| self.tombstones.binary_search(&a.dep).is_ok());
        if let Some(deps) = &mut self.deps {
            deps.add(id, assumptions);
        }
        if !retired {
            self.live += 1;
        }
        self.fresh.push(Fresh {
            key,
            kind,
            payload: payload.to_vec(),
            children: children.to_vec(),
            assumptions: assumptions.to_vec(),
            retired,
        });
        self.by_key.insert((key, kind.0), id);
        // A miss is the block's first demand too: it ranks in this run's first-use order.
        self.order.note(id);
        id
    }

    /// Retires every live entry that assumed `dep`, and tombstones `dep`. Returns the retired ids.
    pub fn retire(&mut self, dep: DepId) -> Vec<EntryId> {
        let dependents = self.deps().dependents(dep);
        let retired = dependents
            .into_iter()
            .filter(|id| self.retire_one(*id))
            .collect();
        if let Err(at) = self.tombstones.binary_search(&dep) {
            self.tombstones.insert(at, dep);
        }
        retired
    }

    /// Writes the live entries, their order and the tombstones to the file, replacing it. The
    /// store then reopens that file, so entry ids are the published ones.
    pub fn publish(&mut self) -> io::Result<()> {
        let Some(path) = self.path.clone() else {
            return Ok(());
        };
        let bytes = self.encode();
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let mut temp = path.clone().into_os_string();
        temp.push(format!(".tmp.{}", std::process::id()));
        fs::write(&temp, &bytes)?;
        fs::rename(&temp, &path)?;
        *self = Self::load(Some(path), self.program, self.engine);
        Ok(())
    }

    fn bare(path: Option<PathBuf>, program: Digest, engine: EngineId) -> Store {
        Store {
            path,
            program,
            engine,
            stored: None,
            fresh: Vec::new(),
            by_key: HashMap::new(),
            tombstones: Vec::new(),
            deps: None,
            order: FirstUse::from_last_run(Vec::new()),
            live: 0,
        }
    }

    fn load(path: Option<PathBuf>, program: Digest, engine: EngineId) -> Store {
        let opened = path.as_deref().and_then(Mapped::open).and_then(|map| {
            let layout = Layout::open(map.bytes(), engine, program)?;
            Some((map, layout))
        });
        let Some((map, layout)) = opened else {
            return Self::bare(path, program, engine);
        };
        let bytes = map.bytes();
        let mut tombstones = layout.tombstones(bytes);
        tombstones.sort_unstable();
        tombstones.dedup();
        let order = FirstUse::from_last_run(layout.order(bytes));
        let retired = retired_at_open(bytes, &layout, &tombstones);
        let live = retired.iter().filter(|retired| !**retired).count();
        let children = (0..layout.count).map(|_| OnceCell::new()).collect();
        let store = Store {
            path,
            stored: Some(Stored {
                map,
                layout,
                retired,
                children,
            }),
            tombstones,
            order,
            live,
            ..Self::bare(None, program, engine)
        };
        store.advise_open();
        store
    }

    fn advise_open(&self) {
        let Some(stored) = &self.stored else {
            return;
        };
        stored.map.will_need(stored.layout.index_span());
        for id in self.order.head(PREFETCH_HEAD) {
            self.advise(*id);
        }
    }

    fn advise(&self, id: EntryId) {
        let index = id.0 as usize;
        if let Some(stored) = self.stored.as_ref().filter(|s| index < s.layout.count) {
            stored.map.will_need(stored.span(index));
        }
    }

    fn stored_count(&self) -> usize {
        self.stored.as_ref().map_or(0, |stored| stored.layout.count)
    }

    fn fresh_entry(&self, id: EntryId) -> &Fresh {
        &self.fresh[id.0 as usize - self.stored_count()]
    }

    fn retired_flag(&mut self, id: EntryId) -> Option<&mut bool> {
        let index = id.0 as usize;
        let stored_count = self.stored_count();
        if index < stored_count {
            self.stored
                .as_mut()
                .map(|stored| &mut stored.retired[index])
        } else {
            self.fresh
                .get_mut(index - stored_count)
                .map(|fresh| &mut fresh.retired)
        }
    }

    fn retire_one(&mut self, id: EntryId) -> bool {
        let Some(retired) = self.retired_flag(id) else {
            return false;
        };
        if *retired {
            return false;
        }
        *retired = true;
        self.live -= 1;
        true
    }

    /// The dependency index, built on the first retirement (so a run that retires nothing reads no
    /// stored assumptions).
    fn deps(&mut self) -> &mut DepIndex {
        if self.deps.is_none() {
            self.deps = Some(self.build_deps());
        }
        self.deps.as_mut().expect("built above")
    }

    fn build_deps(&self) -> DepIndex {
        let stored_count = self.stored_count();
        let stored = self.stored.iter().flat_map(|stored| {
            (0..stored.layout.count)
                .map(move |index| (EntryId(index as u32), stored.assumptions(index)))
        });
        let fresh = self.fresh.iter().enumerate().map(|(index, fresh)| {
            (
                EntryId((stored_count + index) as u32),
                fresh.assumptions.clone(),
            )
        });
        DepIndex::build(stored.chain(fresh))
    }

    /// The file's bytes for the current state: live entries in key order, then their first-use
    /// order renumbered, then the tombstones.
    fn encode(&mut self) -> Vec<u8> {
        let mut live = self.live_entries();
        live.sort_unstable_by_key(|(key, kind, _)| (*key, *kind));
        let mut renumber = vec![None; self.stored_count() + self.fresh.len()];
        for (position, (_, _, id)) in live.iter().enumerate() {
            renumber[id.0 as usize] = Some(EntryId(position as u32));
        }
        self.order
            .remap(|id| renumber.get(id.0 as usize).copied().flatten());
        let order: Vec<u32> = self.order.this_run().iter().map(|id| id.0).collect();
        let mut out = Vec::new();
        format::write_header(&mut out, self.engine, self.program);
        let mut records = Vec::with_capacity(live.len());
        for (key, kind, id) in live {
            let offset = out.len();
            self.write_entry(&mut out, id);
            records.push(IndexRecord { key, kind, offset });
        }
        format::write_sections(&mut out, &records, &order, &self.tombstones);
        out
    }

    fn live_entries(&self) -> Vec<([u8; MemoKey::BYTES], u16, EntryId)> {
        let stored = self.stored.iter().flat_map(|stored| {
            (0..stored.layout.count)
                .filter(move |&index| !stored.retired[index])
                .map(move |index| {
                    let record = stored.record(index);
                    (record.key, record.kind, EntryId(index as u32))
                })
        });
        let base = self.stored_count();
        let fresh = self
            .fresh
            .iter()
            .enumerate()
            .filter(|(_, fresh)| !fresh.retired)
            .map(|(index, fresh)| {
                (
                    fresh.key.to_bytes(),
                    fresh.kind.0,
                    EntryId((base + index) as u32),
                )
            });
        stored.chain(fresh).collect()
    }

    fn write_entry(&self, out: &mut Vec<u8>, id: EntryId) {
        let index = id.0 as usize;
        if let Some(stored) = self.stored.as_ref().filter(|s| index < s.layout.count) {
            let entry = stored.entry(index);
            out.extend_from_slice(&stored.map.bytes()[entry.start..entry.end]);
        } else {
            let fresh = self.fresh_entry(id);
            format::write_entry(
                out,
                fresh.kind,
                fresh.key,
                &fresh.children,
                &fresh.assumptions,
                &fresh.payload,
            );
        }
    }
}

/// Which stored entries name a tombstoned dependency. Without tombstones, none: the common run
/// reads no assumption.
fn retired_at_open(bytes: &[u8], layout: &Layout, tombstones: &[DepId]) -> Vec<bool> {
    (0..layout.count)
        .map(|index| {
            !tombstones.is_empty()
                && layout.entry(bytes, index).is_some_and(|entry| {
                    format::assumptions(entry.assumptions)
                        .any(|a| tombstones.binary_search(&a.dep).is_ok())
                })
        })
        .collect()
}

impl Stored {
    fn record(&self, index: usize) -> IndexRecord {
        self.layout
            .record(self.map.bytes(), index)
            .expect("records were checked at open")
    }

    fn entry(&self, index: usize) -> Entry<'_> {
        self.layout
            .entry(self.map.bytes(), index)
            .expect("entries were checked at open")
    }

    fn span(&self, index: usize) -> Range<usize> {
        let entry = self.entry(index);
        entry.start..entry.end
    }

    fn assumptions(&self, index: usize) -> Vec<Assumption> {
        format::assumptions(self.entry(index).assumptions).collect()
    }

    /// The index position of `key` and `kind`, by binary search over the sorted index.
    fn find(&self, key: &[u8; MemoKey::BYTES], kind: u16) -> Option<usize> {
        let (mut low, mut high) = (0, self.layout.count);
        while low < high {
            let mid = low + (high - low) / 2;
            let record = self.record(mid);
            if (record.key, record.kind) < (*key, kind) {
                low = mid + 1;
            } else {
                high = mid;
            }
        }
        if low == self.layout.count {
            return None;
        }
        let record = self.record(low);
        ((record.key, record.kind) == (*key, kind)).then_some(low)
    }
}
