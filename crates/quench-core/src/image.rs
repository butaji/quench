//! The boot image: a booted machine, written once and read back in place.
//!
//! A run starts from the DSL's booted state and the library artifact (`pipeline::library`). The
//! image holds that state after both: the term store (its nodes, its index and its symbols), the
//! facts, the rules, the boot cells, the globals and the library root. The term store is mapped
//! read-only and used where it lies (`term::Base`); the rest is decoded, which is small.
//!
//! Layout, all little-endian `u32` words except the byte strings (padded to a word):
//! * a header (`HEADER_WORDS`): magic, version, the DSL digest (two words), the term count, the
//!   nil term, the item words, the blob bytes, the symbol count, the index slots, the library root
//!   (`NONE` for none);
//! * the node records: a tag and two payload words each (`term::base`);
//! * the list items, as terms;
//! * the blob: byte strings, then the symbol names;
//! * the symbol table: `(offset, length)` of each name in the blob;
//! * the index: the store's open-addressing index over every node (`T + 1`, 0 empty);
//! * the name slots: the symbol index over the names (`Sym + 1`, 0 empty), built at write time;
//! * the tail: facts, rule terms, boot cells, globals, emitted printers, library root.
//!
//! The file name carries the DSL digest and `load` checks it again, so a stale image is never read.
//! Only a store that holds no freed node is written, and only on a little-endian host, where the
//! item slices of the mapping are valid `T`s.

use std::fs::File;
use std::path::Path;

use rustc_hash::FxHashMap;

use crate::fact::Facts;
use crate::kernel::Machine;
use crate::residual::seed::{Library, ProgramCode};
use crate::rule::{Rule, Rules};
use crate::term::{Base, Layout, Map, NAME_BYTES, NodeRef, RECORD_WORDS, Store, Sym, T, TAG_BYTES, TAG_COUNT, TAG_F64, TAG_INT, TAG_LIST, TAG_SYM, WORD, index_for};

const MAGIC: u32 = u32::from_le_bytes(*b"QIMG");
const VERSION: u32 = 5;
/// The library root of a machine with none.
pub(super) const NONE: u32 = u32::MAX;
const HEADER_WORDS: usize = 12;
const H_MAGIC: usize = 0;
const H_VERSION: usize = 1;
const H_DIGEST_LO: usize = 2;
const H_DIGEST_HI: usize = 3;
const H_COUNT: usize = 4;
const H_NIL: usize = 5;
const H_ITEMS: usize = 6;
const H_BLOB: usize = 7;
const H_NAMES: usize = 8;
const H_SLOTS: usize = 9;
const H_LIBRARY: usize = 10;
const H_NAME_SLOTS: usize = 11;
/// The index holds this many slots per term at least: a lookup always finds an empty slot.
const SLOTS_PER_TERM: usize = 2;
const MIN_SLOTS: usize = 1 << 10;
/// Each name is an offset and a length.
const HALF_BITS: u32 = 32;

/// A writer of image words.
#[derive(Default)]
pub struct Out {
    bytes: Vec<u8>,
}

impl Out {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn word(&mut self, w: u32) {
        self.bytes.extend(w.to_le_bytes());
    }

    pub fn words(&mut self, ws: &[u32]) {
        ws.iter().for_each(|&w| self.word(w));
    }

    pub fn t(&mut self, t: T) {
        self.word(t.0);
    }

    pub fn sym(&mut self, s: Sym) {
        self.word(s.0);
    }

    /// A count or an offset, which fits a word.
    pub fn count(&mut self, n: usize) {
        self.word(word_of(n));
    }
}

/// A reader of image words, bounded: a term is below `terms` and a symbol below `names`.
pub struct In<'a> {
    bytes: &'a [u8],
    at: usize,
    terms: usize,
    names: usize,
}

impl<'a> In<'a> {
    #[must_use]
    pub fn new(bytes: &'a [u8], at: usize, terms: usize, names: usize) -> Self {
        Self { bytes, at, terms, names }
    }

    /// The offset the next read starts at.
    #[must_use]
    pub fn position(&self) -> usize {
        self.at
    }

    pub fn word(&mut self) -> Option<u32> {
        let w = word_at(self.bytes, self.at)?;
        self.at += WORD;
        Some(w)
    }

    pub fn t(&mut self) -> Option<T> {
        let w = self.word()?;
        self.check_term(w)
    }

    fn check_term(&self, w: u32) -> Option<T> {
        ((w as usize) < self.terms).then_some(T(w))
    }

    pub fn sym(&mut self) -> Option<Sym> {
        let w = self.word()?;
        ((w as usize) < self.names).then_some(Sym(w))
    }

    /// A count and that many words, as the byte range they occupy (read in place).
    pub fn span(&mut self) -> Option<std::ops::Range<usize>> {
        let n = self.count()?;
        let range = self.at..self.at + n * WORD;
        self.bytes.get(range.clone())?;
        self.at = range.end;
        Some(range)
    }

    /// A count of elements that each take a word: no more than the words left.
    pub fn count(&mut self) -> Option<usize> {
        let n = self.word()? as usize;
        (n <= (self.bytes.len() - self.at) / WORD).then_some(n)
    }

    /// The terms of a counted list.
    pub fn terms(&mut self) -> Option<Vec<T>> {
        let n = self.count()?;
        (0..n).map(|_| self.t()).collect()
    }
}

fn word_of(n: usize) -> u32 {
    u32::try_from(n).expect("the image holds fewer than 2^32 words")
}

fn word_at(bytes: &[u8], at: usize) -> Option<u32> {
    let w: [u8; WORD] = bytes.get(at..at + WORD)?.try_into().ok()?;
    Some(u32::from_le_bytes(w))
}

/// The image of `m`, written for `digest`, with its library root and the compiled forms of the
/// library and of the partial evaluator. `None` when `m` cannot be written faithfully.
#[must_use]
pub fn write(m: &Machine, digest: u64, lib: Option<(T, &Library, &ProgramCode, &[u32])>) -> Option<Vec<u8>> {
    encode(m, digest, lib).map(|out| out.bytes)
}

/// The library's compiled forms of `store`'s boot image, from the offset the machine recorded.
#[must_use]
pub(crate) fn library_forms(store: &crate::term::Store, at: usize) -> Option<LibraryForms> {
    read_forms(store.image_bytes(), at, store.base_len(), store.name_count())
}

/// The machine of the image at `path`, if it is there, is well formed and was written for `digest`.
#[must_use]
pub fn load(path: &Path, digest: u64) -> Option<Machine> {
    let map = Map::open(&File::open(path).ok()?).ok()?;
    let image = read_image(map.bytes(), digest)?;
    let base = Base::new(map, image.layout);
    let store = Store::from_base(base, image.name_slots);
    let mut rules = Rules::default();
    for t in image.rules {
        rules.add(Rule::parse(&store, t).ok()?);
    }
    let cells = crate::term::CellLiveness::pinned(image.heap.len());
    Some(Machine {
        input: None,
        store,
        facts: image.facts,
        rules,
        heap: image.heap,
        cells,
        globals: image.globals,
        emitted: image.emitted,
        out: Vec::new(),
        pinned: Vec::new(),
        library: image.library,
        library_forms: image.forms,
        teardown: crate::pipeline::Teardown::default(),
        slots: Vec::new(),
        heads: None,
    })
}

/// The sections of the image, as the writer lays them out.
#[derive(Default)]
struct Sections {
    records: Vec<u32>,
    items: Vec<u32>,
    blob: Vec<u8>,
    names: Vec<u32>,
}

fn encode(m: &Machine, digest: u64, lib: Option<(T, &Library, &ProgramCode, &[u32])>) -> Option<Out> {
    let st = &m.store;
    if st.live() != st.len() || !m.out.is_empty() || !m.pinned.is_empty() {
        return None;
    }
    let mut s = node_sections(st);
    for name in st.names() {
        s.names.extend([word_of(s.blob.len()), word_of(name.len())]);
        s.blob.extend_from_slice(name.as_bytes());
    }
    pad(&mut s.blob);
    let slots = (st.len() * SLOTS_PER_TERM).next_power_of_two().max(MIN_SLOTS);
    let views: Vec<NodeRef> = (0..st.len()).map(|i| st.node(T(word_of(i)))).collect();
    let index = index_for(&views, slots);
    let name_slots = st.name_slots();
    let mut out = Out::new();
    let library = lib.map_or(NONE, |(t, _, _, _)| t.0);
    let header = [MAGIC, VERSION, low(digest), high(digest), word_of(st.len()), st.nil.0, word_of(s.items.len()), word_of(s.blob.len()), word_of(st.name_count()), word_of(slots), library, word_of(name_slots.len())];
    out.words(&header);
    out.words(&s.records);
    out.words(&s.items);
    out.bytes.extend_from_slice(&s.blob);
    out.words(&s.names);
    out.words(&index);
    out.words(name_slots);
    encode_tail(m, lib, &mut out);
    Some(out)
}

fn low(d: u64) -> u32 {
    d as u32
}

fn high(d: u64) -> u32 {
    (d >> HALF_BITS) as u32
}

/// The node records, the items and the blob of `st`.
fn node_sections(st: &Store) -> Sections {
    let mut s = Sections::default();
    for i in 0..st.len() {
        let rec = match st.node(T(word_of(i))) {
            NodeRef::Int(v) => split(TAG_INT, v as u64),
            NodeRef::F64(bits) => split(TAG_F64, bits),
            NodeRef::Sym(sym) => [TAG_SYM, sym.0, 0],
            NodeRef::Bytes(b) => {
                let at = s.blob.len();
                s.blob.extend_from_slice(b);
                [TAG_BYTES, word_of(at), word_of(b.len())]
            }
            NodeRef::List(xs) => {
                let at = s.items.len();
                s.items.extend(xs.iter().map(|t| t.0));
                [TAG_LIST, word_of(at), word_of(xs.len())]
            }
        };
        s.records.extend(rec);
    }
    pad(&mut s.blob);
    s
}

fn split(tag: u32, v: u64) -> [u32; RECORD_WORDS] {
    [tag, low(v), high(v)]
}

fn pad(blob: &mut Vec<u8>) {
    while !blob.len().is_multiple_of(WORD) {
        blob.push(0);
    }
}

/// What `read_image` makes of an image: the store's layout, and the rest decoded.
struct Image {
    layout: Layout,
    name_slots: Vec<u32>,
    facts: Facts,
    rules: Vec<T>,
    heap: Vec<Vec<T>>,
    globals: FxHashMap<Sym, T>,
    emitted: Vec<(T, T)>,
    library: Option<T>,
    forms: Option<usize>,
}

/// Checks and reads the image in `bytes`, written for `digest`.
fn read_image(bytes: &[u8], digest: u64) -> Option<Image> {
    let h = checked_header(bytes, digest)?;
    let layout = layout_of(&h, bytes.len())?;
    let names_n = h[H_NAMES] as usize;
    check_records(bytes, &layout, h[H_ITEMS] as usize, h[H_BLOB] as usize, names_n)?;
    let name_slots = read_name_slots(bytes, &layout, h[H_NAME_SLOTS] as usize)?;
    let tail = layout.index + (layout.slots + h[H_NAME_SLOTS] as usize) * WORD;
    let mut input = In::new(bytes, tail, layout.count, names_n);
    let facts = Facts::decode(&mut input)?;
    let rules = input.terms()?;
    let (heap, globals, emitted) = read_cells(&mut input)?;
    let (library, forms) = read_library(h[H_LIBRARY], &input);
    Some(Image { layout, name_slots, facts, rules, heap, globals, emitted, library, forms })
}

/// The header words of an image written for `digest`; `None` for another format or digest.
fn checked_header(bytes: &[u8], digest: u64) -> Option<Vec<u32>> {
    let h: Vec<u32> = (0..HEADER_WORDS).map(|i| word_at(bytes, i * WORD)).collect::<Option<_>>()?;
    let digest_ok = h[H_DIGEST_LO] == low(digest) && h[H_DIGEST_HI] == high(digest);
    (h[H_MAGIC] == MAGIC && h[H_VERSION] == VERSION && digest_ok).then_some(h)
}

/// The section offsets of an image of `h`'s counts, which must fit in `len` bytes.
fn layout_of(h: &[u32], len: usize) -> Option<Layout> {
    let count = h[H_COUNT] as usize;
    let slots = h[H_SLOTS] as usize;
    if count == 0 || !slots.is_power_of_two() || slots <= count {
        return None;
    }
    let records = HEADER_WORDS * WORD;
    let items = records + count * RECORD_WORDS * WORD;
    let blob = items + h[H_ITEMS] as usize * WORD;
    let names = blob + (h[H_BLOB] as usize).next_multiple_of(WORD);
    let index = names + h[H_NAMES] as usize * NAME_BYTES;
    let name_slots = index + slots * WORD + h[H_NAME_SLOTS] as usize * WORD;
    if name_slots > len || (h[H_LIBRARY] != NONE && h[H_LIBRARY] as usize >= count) {
        return None;
    }
    let nil = T(h[H_NIL]);
    ((nil.0 as usize) < count).then_some(Layout { count, nil, records, items, blob, index, slots, names: h[H_NAMES] as usize, table: names })
}

/// The symbol index of the image, as its `count` slots.
fn read_name_slots(bytes: &[u8], layout: &Layout, count: usize) -> Option<Vec<u32>> {
    let at = layout.index + layout.slots * WORD;
    let words = bytes.get(at..at + count * WORD)?;
    Some(words.chunks_exact(WORD).map(|w| u32::from_le_bytes(w.try_into().expect("a word"))).collect())
}

/// Checks every record and item of the store against its sections.
fn check_records(bytes: &[u8], layout: &Layout, items_n: usize, blob_n: usize, names_n: usize) -> Option<()> {
    for i in 0..layout.count {
        let at = layout.records + i * RECORD_WORDS * WORD;
        let (tag, a, b) = (word_at(bytes, at)?, word_at(bytes, at + WORD)?, word_at(bytes, at + WORD + WORD)?);
        let ok = match tag {
            TAG_INT | TAG_F64 => true,
            TAG_SYM => (a as usize) < names_n,
            TAG_BYTES => (a as usize).checked_add(b as usize)? <= blob_n,
            TAG_LIST => (a as usize).checked_add(b as usize)? <= items_n,
            TAG_COUNT.. => false,
        };
        ok.then_some(())?;
    }
    (0..items_n).all(|k| word_at(bytes, layout.items + k * WORD).is_some_and(|t| (t as usize) < layout.count)).then_some(())
}

mod library;
mod tail;
use tail::{encode_tail, read_cells, read_library};
pub(crate) use tail::LibraryForms;
use tail::read_forms;

#[cfg(test)]
mod tests {
    use super::{load, write};
    use crate::dsl;
    use crate::term::T;

    /// A booted machine, written and read back, has the same terms, names, facts and rules.
    #[test]
    fn image_round_trips_the_booted_machine() {
        let m = dsl::boot().expect("the DSL boots");
        let bytes = write(&m, 7, None).expect("a booted machine is written");
        let path = std::env::temp_dir().join(format!("quench-image-test-{}.img", std::process::id()));
        std::fs::write(&path, &bytes).expect("the test image is written");
        let back = load(&path, 7);
        std::fs::remove_file(&path).ok();
        let back = back.expect("the image is read back");
        assert_eq!(back.store.len(), m.store.len());
        assert_eq!(back.store.nil, m.store.nil);
        assert!(back.store.names().eq(m.store.names()));
        for i in 0..m.store.len() {
            let t = T(u32::try_from(i).expect("term"));
            assert_eq!(back.store.node(t), m.store.node(t), "term {i}");
        }
        assert_eq!(back.rules.terms().count(), m.rules.terms().count());
        assert!(load(&path, 7).is_none(), "a removed image is not read");
    }

    #[test]
    fn image_for_another_digest_is_refused() {
        let m = dsl::boot().expect("the DSL boots");
        let bytes = write(&m, 7, None).expect("written");
        let path = std::env::temp_dir().join(format!("quench-image-digest-{}.img", std::process::id()));
        std::fs::write(&path, &bytes).expect("written");
        let refused = load(&path, 8).is_none();
        std::fs::remove_file(&path).ok();
        assert!(refused);
    }
}
