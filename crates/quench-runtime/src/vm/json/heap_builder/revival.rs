//! The heap side of a parse a reviver walks: the values a parse builds, recorded as the snapshot
//! the reviver's walk reads.

use super::*;

/// Builds the heap values of a parse that a reviver walks: every value is made by the wrapped
/// `JsonHeapBuilder`, so each heap value is built once, and this builder records the snapshot
/// of the same parse beside it. A node is pushed when its value completes. `pending` holds the
/// nodes no container has taken yet, so the top `n` of it are the children of a container of `n`
/// members, in source order.
pub(in crate::vm::json) struct JsonRevivalBuilder<'v> {
    heap: JsonHeapBuilder<'v>,
    nodes: Vec<JsonNode>,
    children: Vec<u32>,
    members: Vec<(Atom, u32)>,
    pending: Vec<u32>,
    roots: Vec<crate::heap::RootId>,
}

impl<'v> JsonRevivalBuilder<'v> {
    pub(in crate::vm::json) fn new(vm: &'v mut Vm) -> Self {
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
    pub(in crate::vm::json) fn finish(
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
            self.heap.vm.core.heap.release_root(root);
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
        if self.heap.vm.core.heap.string(value).is_some() {
            let root = self.heap.vm.core.heap.root(value);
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
