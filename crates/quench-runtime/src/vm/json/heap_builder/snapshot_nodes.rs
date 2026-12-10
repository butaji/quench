//! The parse-time snapshot of a JSON text: the nodes a reviver walks, kept in one arena.

use super::*;

/// A node of the parse-time snapshot (`JsonSnapshot`): a primitive, or a container whose
/// children are a range of the snapshot's flat arrays.
pub(in crate::vm::json) enum JsonNode {
    /// A primitive's parse-time value, and the range of its token in the text the parse read:
    /// UTF-8 bytes of an unflattened host text, else code units.
    Primitive { value: Value, source: Range<usize> },
    /// An array: its children's range in `JsonSnapshot::children`, by index.
    Array(Range<usize>),
    /// An object: its (key, child) range in `JsonSnapshot::members`, in source order. A key
    /// the text repeats appears more than once, and the last of its entries wins.
    Object(Range<usize>),
}

/// The parse-time snapshot of a JSON text that a reviver walks (`json_internalize`), taken by the
/// same parse that builds the heap values. Nodes are indices into one arena, and a container's
/// children are contiguous in the flat arrays, so the snapshot holds no boxed trees. A string
/// primitive's value is rooted (`roots`) until the walk ends, because the reviver may collect.
pub(in crate::vm::json) struct JsonSnapshot {
    /// The text parsed, which the source text of a primitive is sliced from.
    pub(in crate::vm::json) text: JsString,
    pub(in crate::vm::json) nodes: Vec<JsonNode>,
    pub(in crate::vm::json) children: Vec<u32>,
    pub(in crate::vm::json) members: Vec<(Atom, u32)>,
    /// The roots of the string primitives' values; the caller releases them.
    pub(in crate::vm::json) roots: Vec<crate::heap::RootId>,
    /// The node of the parse's root value.
    pub(in crate::vm::json) root: u32,
}

impl JsonSnapshot {
    /// The value and the source range of the primitive at `node`; `None` for a container.
    pub(in crate::vm::json) fn primitive(&self, node: u32) -> Option<(Value, Range<usize>)> {
        match &self.nodes[node as usize] {
            JsonNode::Primitive { value, source } => Some((*value, source.clone())),
            JsonNode::Array(_) | JsonNode::Object(_) => None,
        }
    }

    /// The child of the array at `node` at `index`; `None` for a primitive or an object.
    pub(in crate::vm::json) fn array_child(&self, node: u32, index: usize) -> Option<u32> {
        match &self.nodes[node as usize] {
            JsonNode::Array(range) => self.children[range.clone()].get(index).copied(),
            JsonNode::Primitive { .. } | JsonNode::Object(_) => None,
        }
    }

    /// The child of the object at `node` for `key`: the last entry of that key, as the object's
    /// value for it is; `None` for a primitive or an array.
    pub(in crate::vm::json) fn object_child(&self, node: u32, key: Atom) -> Option<u32> {
        match &self.nodes[node as usize] {
            JsonNode::Object(range) => self.members[range.clone()]
                .iter()
                .rev()
                .find(|(name, _)| *name == key)
                .map(|(_, child)| *child),
            JsonNode::Primitive { .. } | JsonNode::Array(_) => None,
        }
    }

    /// The source text of the token `source` spans, sliced from the text parsed. Only a
    /// reviver that is handed the source makes this string.
    pub(in crate::vm::json) fn source_text(&self, source: Range<usize>) -> JsString {
        match self.text.unflattened_host() {
            Some(host) => JsString::from_text(&host[source]),
            None => JsString::from_unit_run(self.text.units().slice(source)),
        }
    }
}
