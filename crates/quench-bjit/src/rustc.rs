use super::{Imm32, Reloc, Stencil, class, trailing_jump};
use quench_stack::lazy::{Block, Fresh, SharedLazy};
use std::convert::Infallible;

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
        .unwrap_or_else(|| *HOST_V3.demand(()).unwrap_or_else(|never| match *never {}))
}

/// This CPU's x86-64-v3 support, probed once at first use.
struct HostV3;

impl Block for HostV3 {
    type Source = ();
    type Ready = bool;
    type Ctx<'c> = ();
    type Error = Infallible;

    fn materialize((): &(), (): ()) -> Result<bool, Infallible> {
        Ok(super::runs_x86_64_v3())
    }
}

static HOST_V3: SharedLazy<HostV3> = SharedLazy::new(());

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

/// The stencil of the row function `name`, if the object has it.
pub fn stencil(name: &str) -> Option<Stencil> {
    let library = library();
    let (entries, _) = library
        .index
        .as_chunks::<{ INDEX_FIELD_BYTES * ROW_FIELDS }>();
    let entry = &entries[entries
        .binary_search_by(|entry| entry_name(library, entry).cmp(name.as_bytes()))
        .ok()?];
    let code = &library.code[entry_field(entry, CODE_START)..][..entry_field(entry, CODE_LEN)];
    let hot_len = entry_field(entry, HOT_LEN_FIELD);
    let (relocs, imm32) = entry_patches(library, entry);
    let tail = trailing_jump(code, &relocs, hot_len);
    Some(Stencil {
        code: code.to_vec(),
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

/// The stencil memoized under `key` in `memo`, built by `build` on the key's first use; a build that
/// fails is an error, and the next use builds again.
pub fn memoized<K: std::hash::Hash + Eq + Copy>(
    memo: &'static Memo<K>,
    key: K,
    build: impl FnOnce() -> Result<Stencil, String>,
) -> Result<&'static Stencil, String> {
    let key = (uses_v3(), key);
    let mut table = memo
        .demand(())
        .unwrap_or_else(|never| match *never {})
        .lock()
        .map_err(|e| e.to_string())?;
    if let Some(&found) = table.get(&key) {
        return Ok(found);
    }
    let stencil: &'static Stencil = Box::leak(Box::new(build()?));
    table.insert(key, stencil);
    Ok(stencil)
}
