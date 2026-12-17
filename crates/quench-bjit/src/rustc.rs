use super::{Imm32, Reloc, Stencil, class, trailing_jump};
use quench_stack::lazy::{Compute, Fresh, SharedLazy};

/// One CPU variant's stencils, and what `build.rs` counted over them (`build/checks.rs`).
#[doc(hidden)]
pub struct RawLibrary {
    /// Rows that adjust or use the stack, where a pinned register would spill.
    pub stencils_with_stack_frame: usize,
    /// Rows whose hot path does not end with the continuation jump the stitcher drops.
    pub stencils_not_ending_in_continuation: usize,
    /// One entry a row, sorted by name: `ROW_FIELDS` little-endian `u32`s, its name's start and length in
    /// `names`, its code's start and length in `code`, its hot part's length, and its first relocation and
    /// their count in `relocs`.
    pub index: &'static [u8],
    /// First key of each block after the first. Kept separate so a lookup
    /// does not fault in both the name and index columns at every pivot.
    pub splits: &'static [Split],
    pub names: &'static [u8],
    pub code: &'static [u8],
    /// Eight bytes a relocation, as `build.rs` read it from the object: (offset `u16`, class, index, addend `i32`).
    pub relocs: &'static [u8],
}

/// The `u32` fields of a `RawLibrary::index` entry.
const ROW_FIELDS: usize = 7;
/// The bytes of a field of an index entry, and of a relocation entry.
const INDEX_FIELD_BYTES: usize = 4;
const RELOC_BYTES: usize = 8;
/// An index entry's fields, in order: the name's start and length, the code's start and length, the hot part's
/// length, and the first relocation and their count.
const NAME_START: usize = 0;
const NAME_LEN: usize = 1;
const CODE_START: usize = 2;
const CODE_LEN: usize = 3;
const HOT_LEN_FIELD: usize = 4;
const RELOC_START: usize = 5;
const RELOC_COUNT: usize = 6;
/// A relocation entry's kind, index and addend bytes (its offset is the first two).
const RELOC_KIND: usize = 2;
const RELOC_INDEX: usize = 3;
const RELOC_ADDEND: usize = 4;

// The tables are the `quench-stencils` crate's (its build compiles every row), linked into the binary by
// `quench-layers`: the runtime crates depend on this crate alone, so they compile while the stencils build.
unsafe extern "Rust" {
    safe static QUENCH_STENCILS_BASELINE: &'static RawLibrary;
    safe static QUENCH_STENCILS_V3: &'static RawLibrary;
}

thread_local! {
    /// The library an ahead compile on this thread takes its stencils from (`with_library`), in
    /// place of this CPU's.
    static TARGET_V3: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Whether stencils come from the x86-64-v3 library: the ahead compile's target's choice
/// (`with_library`), else this CPU's, probed once at first use.
pub(crate) fn uses_v3() -> bool {
    TARGET_V3
        .get()
        .unwrap_or_else(|| *HOST_V3.get(()))
}

/// This CPU's x86-64-v3 support, probed once at first use.
static HOST_V3: SharedLazy<Compute<bool>> = SharedLazy::computed(super::runs_x86_64_v3);

/// The library stencils come from (`uses_v3`).
fn library() -> &'static RawLibrary {
    if uses_v3() {
        QUENCH_STENCILS_V3
    } else {
        QUENCH_STENCILS_BASELINE
    }
}

/// Runs `f` with this thread's stencils from the x86-64-v3 library (`v3`) or the baseline one
/// instead of this CPU's: an AOT image's base bodies are stencils for the CPU the image targets,
/// which is not the compiling CPU's (`aot_image::base`). Memoized stencils are kept per library.
pub fn with_library<R>(v3: bool, f: impl FnOnce() -> R) -> R {
    let previous = TARGET_V3.replace(Some(v3));
    let result = f();
    TARGET_V3.set(previous);
    result
}

/// Rows of the chosen library that keep a stack frame.
pub fn stencils_with_stack_frame() -> usize {
    library().stencils_with_stack_frame
}

/// Rows of the chosen library whose hot path does not end with the continuation jump.
pub fn stencils_not_ending_in_continuation() -> usize {
    library().stencils_not_ending_in_continuation
}

/// One index entry: its `u32` fields, little-endian.
type IndexEntry = [u8; INDEX_FIELD_BYTES * ROW_FIELDS];

/// The `k`-th `u32` field of an index entry, as a `usize`.
fn entry_field(entry: &IndexEntry, k: usize) -> usize {
    u32::from_le_bytes(
        entry[INDEX_FIELD_BYTES * k..][..INDEX_FIELD_BYTES]
            .try_into()
            .unwrap(),
    ) as usize
}

/// The name of the row an index entry describes, in `library.names`.
fn entry_name<'a>(library: &'a RawLibrary, entry: &IndexEntry) -> &'a [u8] {
    &library.names[entry_field(entry, NAME_START)..][..entry_field(entry, NAME_LEN)]
}

/// The relocations and absolute immediates of an index entry's code, as a stencil keeps them.
fn entry_patches(library: &RawLibrary, entry: &IndexEntry) -> (Vec<Reloc>, Vec<Imm32>) {
    let (mut relocs, mut imm32) = (Vec::new(), Vec::new());
    let raw_relocs = &library.relocs[RELOC_BYTES * entry_field(entry, RELOC_START)..]
        [..RELOC_BYTES * entry_field(entry, RELOC_COUNT)];
    for raw in raw_relocs.as_chunks::<RELOC_BYTES>().0 {
        let (offset, kind, index) = (
            u32::from(u16::from_le_bytes([raw[0], raw[1]])),
            raw[RELOC_KIND],
            u32::from(raw[RELOC_INDEX]),
        );
        let addend = i32::from_le_bytes(raw[RELOC_ADDEND..RELOC_BYTES].try_into().unwrap());
        match kind {
            class::ABS32 => imm32.push(Imm32 {
                offset,
                index,
                negate: false,
                addend: addend as u32,
            }),
            other => relocs.push(Reloc {
                offset,
                class: other,
                index,
                addend: i64::from(addend),
            }),
        }
    }
    (relocs, imm32)
}

/// A compact prefix routes the search. A tie always consults the full
/// key, so arbitrary names, including long common prefixes, remain exact.
#[doc(hidden)]
pub struct Split {
    row: u32,
    prefix: [u8; PREFIX_BYTES],
}

const PREFIX_BYTES: usize = 28;

impl Split {
    pub const fn new(row: u32, name: &str) -> Self {
        let mut prefix = [0; PREFIX_BYTES];
        let mut i = 0;
        while i < name.len() && i < PREFIX_BYTES {
            prefix[i] = name.as_bytes()[i];
            i += 1;
        }
        Self { row, prefix }
    }
}

impl RawLibrary {
    fn find(&self, name: &str) -> Option<&IndexEntry> {
        let entries = self
            .index
            .as_chunks::<{ INDEX_FIELD_BYTES * ROW_FIELDS }>()
            .0;
        let key = Split::new(0, name);
        let pivot = self.splits.partition_point(|split| {
            split
                .prefix
                .cmp(&key.prefix)
                .then_with(|| entry_name(self, &entries[split.row as usize]).cmp(name.as_bytes()))
                .is_le()
        });
        let (before, after) = self.splits.split_at(pivot);
        let start = before.last().map_or(0, |s| s.row as usize);
        let end = after.first().map_or(entries.len(), |s| s.row as usize);
        let block = &entries[start..end];
        let i = block
            .binary_search_by(|entry| entry_name(self, entry).cmp(name.as_bytes()))
            .ok()?;
        Some(&block[i])
    }
}

/// The stencil of the row function `name`, if the object has it.
pub fn stencil(name: &str) -> Option<Stencil> {
    let library = library();
    let entry = library.find(name)?;
    let code = &library.code[entry_field(entry, CODE_START)..][..entry_field(entry, CODE_LEN)];
    let hot_len = entry_field(entry, HOT_LEN_FIELD);
    let (relocs, imm32) = entry_patches(library, entry);
    let tail = trailing_jump(code, &relocs, hot_len);
    Some(Stencil {
        code: std::borrow::Cow::Borrowed(code),
        relocs,
        imm32,
        tail,
        hot_len,
    })
}

/// Stencils memoized by library (`uses_v3`) and key (`memoized`): each is built once and leaked, so it
/// lives for the life of the process.
pub type Memo<K> =
    SharedLazy<Fresh<std::sync::Mutex<std::collections::HashMap<(bool, K), &'static Stencil>>>>;

/// The stencil of `key` in `memo`, built on the key's first use from the library name `name_of` gives it;
/// a name the library lacks is an error, and the next use builds again.
pub fn memoized<K: std::hash::Hash + Eq + Copy>(
    memo: &'static Memo<K>,
    key: K,
    name_of: impl FnOnce(K) -> Result<String, String>,
) -> Result<&'static Stencil, String> {
    let key_in_library = (uses_v3(), key);
    let mut table = memo.get(()).lock().map_err(|e| e.to_string())?;
    if let Some(&found) = table.get(&key_in_library) {
        return Ok(found);
    }
    let name = name_of(key)?;
    let stencil = stencil(&name).ok_or_else(|| format!("no stencil row {name}"))?;
    let stencil: &'static Stencil = Box::leak(Box::new(stencil));
    table.insert(key_in_library, stencil);
    Ok(stencil)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directory_matches_every_row_and_rejects_extensions() {
        for table in [QUENCH_STENCILS_BASELINE, QUENCH_STENCILS_V3] {
            for entry in table
                .index
                .as_chunks::<{ INDEX_FIELD_BYTES * ROW_FIELDS }>()
                .0
            {
                let name = std::str::from_utf8(entry_name(table, entry)).unwrap();
                assert_eq!(table.find(name), Some(entry), "{name}");
                assert!(table.find(&format!("{name}\0")).is_none());
            }
            assert!(table.find("").is_none());
            assert!(table.find("\u{10ffff}").is_none());
        }
    }
}
