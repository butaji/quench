//! The image's data objects, declared by type. A writable object is made only by `Data::rooted`, which returns a
//! `RootedData` and lists its index among the roots in the same step; `Data::finish` builds the root table from
//! that list alone. Read-only data (strings, the root table's own record) is made only by `Data::read_only`, which
//! cannot be writable. So no writable object of the image can exist outside the root table.
use quench_layers::engine::{NativeData, NativeDataAddress};
use quench_runtime::dense_map::DenseMap;
use quench_runtime::staged::lifetime::StaticProof;
use quench_runtime::staged::sealed::FIELD_BYTES;
use quench_runtime::staged::value_encoding::ValueLayout;

/// The symbol of the entry's path, a string value: `process.argv[1]`.
pub(super) const ENTRY_PATH: &str = "quench_entry_path";
/// The data index of the root table, the record `Data::new` makes second (after the entry's path).
pub(super) const ROOTS: u32 = 1;
/// A word's bytes: the root table's count and each range's start and end.
const WORD_BYTES: usize = std::mem::size_of::<u64>();
/// Words of a root range in the root table: its start and its end.
const RANGE_WORDS: usize = 2;

/// The image's data objects in declaration order, by data index.
#[derive(Default)]
pub(super) struct Data {
    records: Vec<NativeData>,
    /// The data index of each writable object, in declaration order: the root table lists exactly these.
    roots: Vec<u32>,
    /// The data index of each string value read so far, by its global text id.
    strings: DenseMap<u32>,
}

/// A writable data object of the image, by its data index. Its only maker is `Data::rooted`, which lists it as a
/// root, so a `RootedData` in hand means the root table holds its range.
#[derive(Clone, Copy)]
pub(super) struct RootedData(u32);

impl RootedData {
    /// The data index of the object.
    pub(super) fn index(self) -> u32 {
        self.0
    }
}

impl Data {
    /// The image's first two records: the entry's path, then the root table, zeroed until `finish` fills it.
    pub(super) fn new(entry_path: &str) -> Self {
        let mut data = Self::default();
        data.read_only(ENTRY_PATH.to_owned(), string_bytes(entry_path));
        let table = data.read_only("quench_roots".to_owned(), vec![0; WORD_BYTES]);
        debug_assert_eq!(table, ROOTS);
        data
    }

    /// A writable object of `bytes`, declared as a root: the only way to make writable data.
    pub(super) fn rooted(&mut self, name: String, bytes: Vec<u8>) -> RootedData {
        let index = self.push(record(name, bytes, true));
        self.roots.push(index);
        RootedData(index)
    }

    /// The static record of `bytes` for the site `proof` proves `Static`: a writable object pinned as a root, never swept.
    /// Its only maker's argument is the site's `StaticProof`, so no other lifetime's record is pinned here.
    pub(super) fn pinned(&mut self, proof: &StaticProof, bytes: Vec<u8>) -> u32 {
        self.rooted(format!("quench_site_{}", proof.site()), bytes).index()
    }

    /// A read-only object of `bytes`; it can never be writable, so it is never a root.
    pub(super) fn read_only(&mut self, name: String, bytes: Vec<u8>) -> u32 {
        self.push(record(name, bytes, false))
    }

    /// The data index of the string value `text` of global text id `id`, declared at its first read.
    pub(super) fn string(&mut self, id: u32, text: &str) -> u32 {
        if let Some(&known) = self.strings.get(&id) {
            return known;
        }
        let at = self.read_only(format!("quench_string_{id}"), string_bytes(text));
        self.strings.insert(id, at);
        at
    }

    /// The records with the root table filled: a count word, then each rooted object's start and end
    /// (`collector::heap_start`).
    pub(super) fn finish(mut self) -> Vec<NativeData> {
        let mut bytes = (self.roots.len() as u64).to_le_bytes().to_vec();
        let mut addresses = Vec::with_capacity(RANGE_WORDS * self.roots.len());
        for &root in &self.roots {
            let length = self.records[root as usize].bytes.len();
            let offset = bytes.len() as u32;
            bytes.resize(bytes.len() + RANGE_WORDS * WORD_BYTES, 0);
            addresses.push(NativeDataAddress { offset, data: root, addend: 0 });
            addresses.push(NativeDataAddress {
                offset: offset + WORD_BYTES as u32,
                data: root,
                addend: length as i64,
            });
        }
        let table = &mut self.records[ROOTS as usize];
        table.bytes = bytes;
        table.data_addresses = addresses;
        self.records
    }

    fn push(&mut self, data: NativeData) -> u32 {
        let index = self.records.len() as u32;
        self.records.push(data);
        index
    }
}

/// A string's bytes as a string value: its length word, then its bytes (`replay_support::text`'s layout).
fn string_bytes(text: &str) -> Vec<u8> {
    let word = ValueLayout::string_length_word(text.len() as u64, !text.is_ascii());
    let mut bytes = word.to_le_bytes().to_vec();
    bytes.extend_from_slice(text.as_bytes());
    bytes
}

fn record(name: String, bytes: Vec<u8>, writable: bool) -> NativeData {
    NativeData {
        name,
        bytes,
        alignment: FIELD_BYTES as u64,
        writable,
        function_addresses: Vec::new(),
        data_addresses: Vec::new(),
    }
}
