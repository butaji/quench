//! The heap side of JSON.parse: values built as the parse goes, objects taking the layout
//! their keys lead to, and the cache of layouts and strings later parses reuse.

pub(super) mod parse_cache;
use parse_cache::{JsonParseCache, JsonParseState};

mod snapshot_nodes;
pub(super) use snapshot_nodes::{JsonNode, JsonSnapshot};

use super::*;

/// A layout a parse met: the shape objects whose keys led here take, and the edge its latest
/// object went on along, which the next object of the layout is expected to take (V8's
/// expected transition, `JsonParser::ScanJsonPropertyKey`).
struct JsonLayout {
    shape: u32,
    expected: u32,
}

/// A key added to a layout: the bytes of the key's text when it is ASCII and needs no
/// escape (`key_bytes`), which the source is compared with in place of scanning its key, its
/// atom, and the layout the add leads to.
struct JsonLayoutEdge {
    key: Range<u32>,
    atom: Atom,
    to: u32,
}

/// Where an object's keys have led so far: its layout, `JSON_UNPLANNED` once a key repeats;
/// the edge its latest key took; and the context its first key is expected from
/// (`JsonHeapBuilder::first_keys`).
#[derive(Clone, Copy)]
pub(super) struct JsonObjectLayout {
    layout: u32,
    last: u32,
    context: u32,
}

/// The layout of an object whose keys repeat one, which therefore needs a property store
/// per key rather than one shape (`JsonHeapBuilder::object`); and an edge not taken yet.
const JSON_UNPLANNED: u32 = u32::MAX;
/// The layout of an object before its first key.
const JSON_EMPTY_LAYOUT: u32 = 0;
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
        (byte(0) | byte(length / 2) << u8::BITS, byte(length - 1))
    } else {
        (0, 0)
    }
}

impl<'v> JsonHeapBuilder<'v> {
    pub(super) fn new(vm: &'v mut Vm) -> Self {
        let globals = vm.realm.globals;
        let object_prototype = vm.realm_object_prototype(globals);
        let mut cache = vm.json_parse_cache.0.take().unwrap_or_default();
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

    /// The edge `object` expects its next key to take.
    #[inline(always)]
    fn expected_edge(&self, object: &JsonObjectLayout) -> u32 {
        match object.layout {
            JSON_EMPTY_LAYOUT => self.cache.first_keys[object.context as usize],
            layout => self.cache.layouts[layout as usize].expected,
        }
    }

    /// Moves `object` on along `edge`, which its layout now expects next.
    #[inline(always)]
    fn take(&mut self, object: &mut JsonObjectLayout, edge: u32) {
        match object.layout {
            JSON_EMPTY_LAYOUT => self.cache.first_keys[object.context as usize] = edge,
            layout => self.cache.layouts[layout as usize].expected = edge,
        }
        object.layout = self.cache.edges[edge as usize].to;
        object.last = edge;
    }

    /// Moves `object` on by an add of `atom`: along the edge this parse made for it, else
    /// along a new one. A key the layout holds already leaves the object unplanned.
    fn advance(&mut self, object: &mut JsonObjectLayout, atom: Atom) {
        let layout = object.layout;
        if layout == JSON_UNPLANNED {
            return;
        }
        if let Some(&edge) = self.cache.edge_index.get(&(layout, atom)) {
            return self.take(object, edge);
        }
        let shape = self.cache.layouts[layout as usize].shape;
        if self
            .vm
            .property_shape_slot(shape, PropertyKey::string(atom))
            .is_some()
        {
            object.layout = JSON_UNPLANNED;
            return;
        }
        let next = self.vm.transition_shape(shape, atom);
        let to = if self.vm.shape_is_dictionary(next) {
            JSON_UNPLANNED
        } else {
            self.cache.layouts.push(JsonLayout {
                shape: next,
                expected: JSON_UNPLANNED,
            });
            (self.cache.layouts.len() - 1) as u32
        };
        // A key that is not plain ASCII has no source text to match: its range is out of
        // bounds.
        let text = self.vm.atom_name(atom);
        let key = if text
            .bytes()
            .all(|byte| byte.is_ascii() && !STRING_RUN_ENDS[usize::from(byte)])
        {
            let start = self.cache.key_bytes.len() as u32;
            self.cache.key_bytes.extend_from_slice(text.as_bytes());
            start..self.cache.key_bytes.len() as u32
        } else {
            JSON_UNPLANNED..JSON_UNPLANNED
        };
        self.cache.edges.push(JsonLayoutEdge { key, atom, to });
        self.cache.first_keys.push(JSON_UNPLANNED);
        let edge = (self.cache.edges.len() - 1) as u32;
        self.cache.edge_index.insert((layout, atom), edge);
        self.take(object, edge);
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
            self.vm.json_parse_cache = JsonParseCache(Some(cache));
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
            Some(parent) if parent.last != JSON_UNPLANNED => parent.last + 1,
            _ => JSON_ROOT_CONTEXT,
        };
        JsonObjectLayout {
            layout: JSON_EMPTY_LAYOUT,
            last: JSON_UNPLANNED,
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
        let edge = self.expected_edge(object);
        let entry = self.cache.edges.get(edge as usize)?;
        let key = self
            .cache
            .key_bytes
            .get(entry.key.start as usize..entry.key.end as usize)?;
        if !matches(key) {
            return None;
        }
        let found = (entry.atom, key.len());
        self.take(object, edge);
        Some(found)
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
        let shape = self.cache.layouts[object.layout as usize].shape;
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

/// Builds the heap values of a parse that a reviver walks: every value is made by the wrapped
/// `JsonHeapBuilder`, so each heap value is built once, and this builder records the snapshot
/// of the same parse beside it. A node is pushed when its value completes. `pending` holds the
/// nodes no container has taken yet, so the top `n` of it are the children of a container of `n`
/// members, in source order.
pub(super) struct JsonRevivalBuilder<'v> {
    heap: JsonHeapBuilder<'v>,
    nodes: Vec<JsonNode>,
    children: Vec<u32>,
    members: Vec<(Atom, u32)>,
    pending: Vec<u32>,
    roots: Vec<crate::heap::RootId>,
}

impl<'v> JsonRevivalBuilder<'v> {
    pub(super) fn new(vm: &'v mut Vm) -> Self {
        Self {
            heap: JsonHeapBuilder::new(vm),
            nodes: Vec::new(),
            children: Vec::new(),
            members: Vec::new(),
            pending: Vec::new(),
            roots: Vec::new(),
        }
    }

    /// The heap values and the snapshot of a parse that `parsed` ends with, of `text`.
    pub(super) fn finish(
        mut self,
        parsed: Result<Value, JsonParseError>,
        text: JsString,
    ) -> Result<(Value, JsonSnapshot), JsonBuildError> {
        let value = match parsed {
            Ok(value) => value,
            Err(error) => {
                self.release_roots();
                return Err(JsonBuildError::Parse(error));
            }
        };
        if let Some(error) = self.heap.error.take() {
            self.release_roots();
            return Err(JsonBuildError::Runtime(error));
        }
        let root = self
            .pending
            .pop()
            .expect("a parse that completes leaves its root pending");
        let snapshot = JsonSnapshot {
            text,
            nodes: std::mem::take(&mut self.nodes),
            children: std::mem::take(&mut self.children),
            members: std::mem::take(&mut self.members),
            roots: std::mem::take(&mut self.roots),
            root,
        };
        Ok((value, snapshot))
    }

    /// Releases the roots a parse that failed made.
    fn release_roots(&mut self) {
        for root in self.roots.drain(..) {
            self.heap.vm.heap.release_root(root);
        }
    }

    /// Pushes `node` as pending, after the nodes already pending.
    fn push_node(&mut self, node: JsonNode) {
        self.nodes.push(node);
        self.pending.push((self.nodes.len() - 1) as u32);
    }
}

impl JsonBuilder for JsonRevivalBuilder<'_> {
    type Value = Value;
    type Key = Atom;
    type Layout = JsonObjectLayout;
    const KEEPS_SOURCE: bool = true;
    fn literal(&mut self, value: JsonLiteral) -> Value {
        self.heap.literal(value)
    }
    fn number(&mut self, value: f64) -> Value {
        self.heap.number(value)
    }
    fn integer(&mut self, value: i32) -> Value {
        self.heap.integer(value)
    }
    fn string(&mut self, units: JsonStringUnits<'_>) -> Value {
        self.heap.string(units)
    }
    fn layout(&mut self, parent: Option<&JsonObjectLayout>) -> JsonObjectLayout {
        self.heap.layout(parent)
    }
    fn expected_key(
        &mut self,
        layout: &mut JsonObjectLayout,
        matches: impl Fn(&[u8]) -> bool,
    ) -> Option<(Atom, usize)> {
        self.heap.expected_key(layout, matches)
    }
    fn key(&mut self, layout: &mut JsonObjectLayout, units: Units<'_>) -> Atom {
        self.heap.key(layout, units)
    }
    /// An array of the gathered `values`, whose nodes are the top pending ones.
    fn array(&mut self, values: std::vec::Drain<'_, Value>) -> Value {
        let first = self.pending.len() - values.len();
        let value = self.heap.array(values);
        let start = self.children.len();
        self.children.extend(self.pending.drain(first..));
        self.push_node(JsonNode::Array(start..self.children.len()));
        value
    }
    /// An object of `layout`, whose `keys` pair with the top pending nodes in source order.
    fn object(
        &mut self,
        layout: JsonObjectLayout,
        keys: std::vec::Drain<'_, Atom>,
        values: std::vec::Drain<'_, Value>,
    ) -> Value {
        let first = self.pending.len() - keys.len();
        let start = self.members.len();
        self.members.extend(
            keys.as_slice()
                .iter()
                .copied()
                .zip(self.pending[first..].iter().copied()),
        );
        let value = self.heap.object(layout, keys, values);
        self.pending.truncate(first);
        self.push_node(JsonNode::Object(start..self.members.len()));
        value
    }
    /// A primitive, with the range of its source. A string's value is rooted for the walk.
    fn primitive(&mut self, value: Value, source: Range<usize>) -> Value {
        if self.heap.vm.heap.string(value).is_some() {
            let root = self.heap.vm.heap.root(value);
            self.roots.push(root);
        }
        self.push_node(JsonNode::Primitive { value, source });
        value
    }
    fn stacks(&mut self) -> JsonStacks<Value, Atom, JsonObjectLayout> {
        self.heap.stacks()
    }
    fn keep_stacks(&mut self, stacks: JsonStacks<Value, Atom, JsonObjectLayout>) {
        self.heap.keep_stacks(stacks);
    }
}
