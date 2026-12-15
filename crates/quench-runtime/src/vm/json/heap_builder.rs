//! The heap side of JSON.parse: values built as the parse goes, objects taking the layout
//! their keys lead to, and the cache of layouts and strings later parses reuse.


pub(super) mod parse_cache;
use parse_cache::{JSON_CACHE_STRING_BYTES, JsonParseCache, JsonParseState};
use quench_edge::id::{JsonEdge, JsonPath};
use quench_edge::{Id, LayoutId, ShapeId};

type PathId = Id<JsonPath>;
type EdgeId = Id<JsonEdge>;

mod revival;
pub(super) use revival::JsonRevivalBuilder;

mod snapshot_nodes;
pub(super) use snapshot_nodes::{JsonNode, JsonSnapshot};

use super::*;

/// A layout a parse met: the shape objects whose keys led here take, and the edge its latest
/// object went on along, which the next object of the layout is expected to take (V8's
/// expected transition, `JsonParser::ScanJsonPropertyKey`).
struct JsonLayout {
    shape: ShapeId,
    expected: EdgeId,
}

/// A key added to a layout: the bytes of the key's text when it is ASCII and needs no
/// escape (`key_bytes`), which the source is compared with in place of scanning its key, its
/// atom, and the layout the add leads to.
struct JsonLayoutEdge {
    key: Range<u32>,
    atom: Atom,
    to: LayoutId,
    first: EdgeId,
}

/// Where an object's keys have led so far: its layout, `JSON_UNPLANNED` once a key repeats;
/// the edge its latest key took; and the context its first key is expected from
/// (`JsonHeapBuilder::prediction`).
#[derive(Clone, Copy)]
pub(super) struct JsonObjectLayout {
    layout: PathId,
    last: EdgeId,
    context: EdgeId,
}

/// The layout of an object whose keys repeat one, which therefore needs a property store
/// per key rather than one shape (`JsonHeapBuilder::object`); and an edge not taken yet.
const JSON_UNPLANNED: LayoutId = LayoutId::from_raw(u32::MAX);
/// The layout of an object before its first key.
const JSON_EMPTY_LAYOUT: LayoutId = LayoutId::from_raw(0);
/// The edge a layout or context expects next, or the last edge an object took, before any.
const JSON_NO_EDGE: u32 = u32::MAX;
/// `JSON_NO_EDGE` as an edge.
const NO_EDGE: EdgeId = EdgeId::from_raw(JSON_NO_EDGE);
/// The context of an object that is no member's value, nor within one.
const JSON_ROOT_CONTEXT: u32 = 0;

/// Builds heap values as the parse goes. The heap does not collect inside a native call, so
/// values gathered for an array or object stay valid until their container holds them, and
/// the shapes and string values below stay valid for the parse.
pub(super) struct JsonHeapBuilder<'v> {
    vm: &'v mut Vm,
    array_prototype: Value,
    object_prototype: Value,
    /// The first property store that failed; the parse finishes and then reports it.
    pub(super) error: Option<JsError>,
    /// What earlier parses learned, taken from the VM for this parse and handed back when
    /// it ends (`Drop`).
    cache: std::mem::ManuallyDrop<Box<JsonParseState>>,
}

/// What JSON parses learn and later parses reuse (`JsonParseState`), boxed so a parse takes
/// it from the VM and hands it back by moving one pointer.
pub(super) enum JsonBuildError {
    Parse(JsonParseError),
    Runtime(JsError),
}

/// A hash of ASCII run `bytes` from its length and its first and last words: runs the
/// table holds are compared whole, so the hash need not read every byte.
#[inline(always)]
fn ascii_run_hash(bytes: &[u8]) -> u64 {
    let ends = if bytes.len() < WORD_BYTES {
        short_run_ends(bytes)
    } else {
        let word =
            |at: usize| u64::from_le_bytes(bytes[at..at + WORD_BYTES].try_into().expect("a word"));
        (word(0), word(bytes.len() - WORD_BYTES))
    };
    rustc_hash::FxBuildHasher.hash_one((bytes.len(), ends))
}

/// The bytes of a run shorter than a word, as two values that together with its length
/// determine it, read without a loop (as wyhash reads short keys): its first and last four
/// bytes, which overlap below eight, else its first, middle and last bytes.
#[inline(always)]
pub(super) fn short_run_ends(bytes: &[u8]) -> (u64, u64) {
    const HALF_WORD: usize = WORD_BYTES / 2;
    let length = bytes.len();
    let half = |at: usize| {
        u64::from(u32::from_le_bytes(
            bytes[at..at + HALF_WORD].try_into().expect("half a word"),
        ))
    };
    if length >= HALF_WORD {
        (half(0), half(length - HALF_WORD))
    } else if length > 0 {
        let byte = |at: usize| u64::from(bytes[at]);
        (byte(0) | byte(length >> 1) << u8::BITS, byte(length - 1))
    } else {
        (0, 0)
    }
}

impl<'v> JsonHeapBuilder<'v> {
    pub(super) fn new(vm: &'v mut Vm) -> Self {
        let globals = vm.realm.globals;
        let object_prototype = vm.realm_object_prototype(globals);
        let mut cache = vm.shape.json_parse_cache.0.take().unwrap_or_default();
        cache.prepare(vm.heap.collection_epoch(), object_prototype, || {
            Vm::empty_object(object_prototype).shape()
        });
        Self {
            array_prototype: vm.array_prototype_for_realm(globals),
            object_prototype,
            error: None,
            cache: std::mem::ManuallyDrop::new(cache),
            vm,
        }
    }

    pub(super) fn finish(
        mut self,
        parsed: Result<Value, JsonParseError>,
    ) -> Result<Value, JsonBuildError> {
        let value = parsed.map_err(JsonBuildError::Parse)?;
        match self.error.take() {
            Some(error) => Err(JsonBuildError::Runtime(error)),
            None => Ok(value),
        }
    }

    /// The atom of key `units`.
    fn atom(&mut self, units: Units<'_>) -> Atom {
        let Units::Ascii(bytes) = units else {
            return self.vm.intern_unit_run_atom(units);
        };
        if let Some(&atom) = self.cache.ascii_keys.get(bytes) {
            return atom;
        }
        let atom = self.vm.intern_unit_run_atom(units);
        self.cache.ascii_keys.insert(bytes.into(), atom);
        atom
    }

    /// The first key of a nested object is predicted by its parent member.
    /// The empty path predicts the first key at the root. Later keys use their own path.
    #[inline(always)]
    fn prediction(&mut self, object: &JsonObjectLayout) -> &mut EdgeId {
        if object.layout == JSON_EMPTY_LAYOUT && object.context != NO_EDGE {
            &mut self.cache.edges[object.context.index()].first
        } else {
            &mut self.cache.layouts[object.layout.index()].expected
        }
    }

    #[inline]
    fn learn(&mut self, object: &mut JsonObjectLayout, edge: EdgeId) {
        *self.prediction(object) = edge;
        object.follow(edge, self.cache.edges[edge.index()].to);
    }

    /// Moves `object` on by an add of `atom`: along the edge this parse made for it, else
    /// along a new one. A key the layout holds already leaves the object unplanned.
    fn advance(&mut self, object: &mut JsonObjectLayout, atom: Atom) {
        let layout = object.layout;
        if layout == JSON_UNPLANNED {
            return;
        }
        // An index key is no shape's: the object is built key by key into its indexed store.
        if self.vm.atom_class(atom).contains(AtomClass::ARRAY_INDEX) {
            object.layout = JSON_UNPLANNED;
            return;
        }
        if let Some(&edge) = self.cache.edge_index.get(&(layout, atom)) {
            return self.learn(object, edge);
        }
        let shape = self.cache.layouts[layout.index()].shape;
        if self
            .vm
            .property_shape_slot(shape, PropertyKey::string(atom))
            .is_some()
        {
            object.layout = JSON_UNPLANNED;
            return;
        }
        let next = self.vm.transition_shape(shape, atom);
        let to = self.layout_after_add(next);
        let key = self.key_source_range(atom);
        self.cache.edges.push(JsonLayoutEdge { key, atom, to, first: NO_EDGE });
        self.cache.first_keys.push(JSON_NO_EDGE);
        let edge = (self.cache.edges.len() - 1) as u32;
        self.cache.edge_index.insert((layout, atom), edge);
        self.learn(object, edge);
    }

    /// The layout an add leads to in `shape`: a new one, or `JSON_UNPLANNED` for a dictionary.
    fn layout_after_add(&mut self, shape: ShapeId) -> PathId {
        if self.vm.shape_is_dictionary(shape) {
            return JSON_UNPLANNED;
        }
        self.cache.layouts.push(JsonLayout {
            shape,
            expected: NO_EDGE,
        });
        LayoutId::from_raw((self.cache.layouts.len() - 1) as u32)
    }

    /// The range of the key's text in `key_bytes`, which the source of the key is matched
    /// against.
    fn key_source_range(&mut self, atom: Atom) -> Range<u32> {
        // A key that is not plain ASCII has no source text to match: its range is out of
        // bounds.
        let text = self.vm.atom_name(atom);
        if text
            .bytes()
            .all(|byte| byte.is_ascii() && !STRING_RUN_ENDS.contains(usize::from(byte)))
        {
            let start = self.cache.key_bytes.len() as u32;
            self.cache.key_bytes.extend_from_slice(text.as_bytes());
            start..self.cache.key_bytes.len() as u32
        } else {
            u32::MAX..u32::MAX
        }
    }

    /// An object of keys one repeats: each key stored in turn, as CreateDataProperty does,
    /// so a repeated key keeps its first position and takes its last value.
    #[cold]
    fn unplanned_object(
        &mut self,
        keys: std::vec::Drain<'_, Atom>,
        values: std::vec::Drain<'_, Value>,
    ) -> Value {
        let object = self
            .vm
            .heap
            .alloc_object(Vm::empty_object(self.object_prototype));
        for (atom, value) in keys.zip(values) {
            let key = PropertyKey::string(atom);
            let stored = match self.vm.object_data(object).map(|data| data.shape()) {
                Some(shape) if self.vm.property_shape_slot(shape, key).is_none() => self
                    .vm
                    .create_shape_data_property(object, key, value, DEFAULT_DATA_ATTRIBUTES),
                _ => self.vm.set_property(object, atom, value),
            };
            if let Err(error) = stored {
                self.error.get_or_insert(error);
            }
        }
        object
    }

    /// The string value of ASCII run `bytes`: the one made for the same run before.
    fn ascii_string(&mut self, bytes: &[u8]) -> Value {
        let hash = ascii_run_hash(bytes);
        // The cache's fields borrow apart through one reference to it.
        let cache = &mut **self.cache;
        let text =
            |range: &Range<u32>| &cache.string_bytes[range.start as usize..range.end as usize];
        if let Some((_, value)) = cache
            .strings
            .find(hash, |(range, _)| same_ascii(text(range), bytes))
        {
            return *value;
        }
        let value = self.vm.heap.alloc_ascii_run(bytes);
        if cache.string_bytes.len() + bytes.len() > JSON_CACHE_STRING_BYTES {
            return value;
        }
        let start = cache.string_bytes.len() as u32;
        cache.string_bytes.extend_from_slice(bytes);
        let range = start..cache.string_bytes.len() as u32;
        let string_bytes = &cache.string_bytes;
        cache
            .strings
            .insert_unique(hash, (range, value), |(range, _)| {
                ascii_run_hash(&string_bytes[range.start as usize..range.end as usize])
            });
        value
    }
}

/// The cache goes back to the VM for the next parse unless this parse grew it large.
impl Drop for JsonHeapBuilder<'_> {
    fn drop(&mut self) {
        // SAFETY: the builder is dropping, so nothing reads the cache after this.
        let mut cache = unsafe { std::mem::ManuallyDrop::take(&mut self.cache) };
        cache.trim_keys();
        if cache.small() {
            self.vm.shape.json_parse_cache = JsonParseCache(Some(cache));
        }
    }
}

impl JsonBuilder for JsonHeapBuilder<'_> {
    type Value = Value;
    type Key = Atom;
    type Layout = JsonObjectLayout;
    const KEEPS_SOURCE: bool = false;
    fn literal(&mut self, value: JsonLiteral) -> Value {
        match value {
            JsonLiteral::Null => Value::NULL,
            JsonLiteral::True => Value::TRUE,
            JsonLiteral::False => Value::FALSE,
        }
    }
    fn number(&mut self, value: f64) -> Value {
        Value::number(value)
    }
    fn integer(&mut self, value: i32) -> Value {
        Value::integer(value)
    }
    #[inline(always)]
    fn string(&mut self, units: JsonStringUnits<'_>) -> Value {
        match units {
            JsonStringUnits::Run(Units::Ascii(bytes)) => self.ascii_string(bytes),
            units => self
                .vm
                .heap
                .alloc_string(JsString::from_unit_run(units.units())),
        }
    }
    fn layout(&mut self, parent: Option<&JsonObjectLayout>) -> JsonObjectLayout {
        let context = match parent {
            Some(parent) if parent.last != NO_EDGE => parent.last + 1,
            _ => JSON_ROOT_CONTEXT,
        };
        JsonObjectLayout {
            layout: JSON_EMPTY_LAYOUT,
            last: NO_EDGE,
            context,
        }
    }
    #[inline(always)]
    fn expected_key(
        &mut self,
        object: &mut JsonObjectLayout,
        matches: impl Fn(&[u8]) -> bool,
    ) -> Option<(Atom, usize)> {
        if object.layout == JSON_UNPLANNED {
            return None;
        }
        let edge = *self.prediction(object);
        let entry = self.cache.edges.get(edge.index())?;
        let key = self
            .cache
            .key_bytes
            .get(entry.key.start as usize..entry.key.end as usize)?;
        if !matches(key) {
            return None;
        }
        object.follow(edge, entry.to);
        Some((entry.atom, key.len()))
    }
    fn key(&mut self, object: &mut JsonObjectLayout, units: Units<'_>) -> Atom {
        let atom = self.atom(units);
        self.advance(object, atom);
        atom
    }
    /// An array of the gathered `values`, built with one allocation and one copy of the
    /// slice into its elements (`Heap::alloc_literal_array_from_parts`).
    fn array(&mut self, values: std::vec::Drain<'_, Value>) -> Value {
        self.vm
            .heap
            .alloc_literal_array_from_parts(self.array_prototype, &[values.as_slice()])
    }
    fn object(
        &mut self,
        object: JsonObjectLayout,
        keys: std::vec::Drain<'_, Atom>,
        values: std::vec::Drain<'_, Value>,
    ) -> Value {
        if object.layout == JSON_UNPLANNED {
            return self.unplanned_object(keys, values);
        }
        let shape = self.cache.layouts[object.layout.index()].shape;
        self.vm
            .heap
            .alloc_object_with_properties(self.object_prototype, shape, values.as_slice())
    }
    fn primitive(&mut self, value: Value, _source: Range<usize>) -> Value {
        value
    }
    fn stacks(&mut self) -> JsonStacks<Value, Atom, JsonObjectLayout> {
        std::mem::take(&mut self.cache.stacks)
    }
    fn keep_stacks(&mut self, mut stacks: JsonStacks<Value, Atom, JsonObjectLayout>) {
        stacks.clear();
        self.cache.stacks = stacks;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_keys_belong_to_the_parent_edge_and_misses_do_not_advance() {
        let mut vm = Vm::new(crate::test_host::TestHost::default());
        let mut b = JsonHeapBuilder::new(&mut vm);
        let mut root = b.layout(None);
        b.key(&mut root, Units::Ascii(b"left"));
        let mut left = b.layout(Some(&root));
        let x = b.key(&mut left, Units::Ascii(b"x"));
        b.key(&mut root, Units::Ascii(b"right"));
        let mut right = b.layout(Some(&root));
        let y = b.key(&mut right, Units::Ascii(b"y"));

        let mut root = b.layout(None);
        assert!(b.expected_key(&mut root, |key| key == b"left").is_some());
        let mut left = b.layout(Some(&root));
        assert_eq!(b.expected_key(&mut left, |key| key == b"y"), None);
        assert_eq!(b.expected_key(&mut left, |key| key == b"x"), Some((x, 1)));
        assert!(b.expected_key(&mut root, |key| key == b"right").is_some());
        let mut right = b.layout(Some(&root));
        assert_eq!(b.expected_key(&mut right, |key| key == b"y"), Some((y, 1)));
        b.key(&mut right, Units::Ascii(b"y"));
        assert_eq!(right.layout, JSON_UNPLANNED);
    }
}
