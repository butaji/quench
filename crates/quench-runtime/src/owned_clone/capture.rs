//! Walks a structured clone into owned nodes, one per object identity.
use super::{Graph, Metadata, Node, Value, get, num};
use crate::{BuiltinBrand as B, BuiltinData as D, NativeContext, RootId, RootedError};

struct Capture {
    roots: Vec<RootId>,
    nodes: Vec<Option<Node>>,
}

impl Capture {
    fn value(&mut self, c: &mut NativeContext<'_>, r: RootId) -> Result<Value, RootedError> {
        if let Some(value) = scalar(c, r)? {
            return Ok(value);
        }
        if let Some(index) = self.existing(c, r)? {
            return Ok(Value::Ref(index));
        }
        let id = self.nodes.len();
        self.roots.push(r);
        self.nodes.push(None);
        let node = match c.clone_metadata_rooted(r)? {
            Some(metadata) => self.metadata_node(c, r, metadata)?,
            None => self.graph_node(c, r)?,
        };
        self.nodes[id] = Some(node);
        Ok(Value::Ref(id))
    }

    fn existing(&self, c: &mut NativeContext<'_>, r: RootId) -> Result<Option<usize>, RootedError> {
        for (index, old) in self.roots.iter().enumerate() {
            if c.strict_equal_rooted(*old, r)? {
                return Ok(Some(index));
            }
        }
        Ok(None)
    }

    fn metadata_node(
        &mut self,
        c: &mut NativeContext<'_>,
        r: RootId,
        metadata: Metadata,
    ) -> Result<Node, RootedError> {
        Ok(match metadata {
            Metadata::SharedBuffer(backing) => Node::SharedBuffer(backing),
            Metadata::RegExp(source, flags) => Node::RegExp(source, flags),
            Metadata::Error(kind) => self.error_node(c, r, kind)?,
            Metadata::Buffer {
                bytes,
                shared,
                detached,
                maximum,
                resizable,
            } => buffer_node(bytes, shared, detached, maximum, resizable)?,
            Metadata::View {
                kind,
                buffer,
                offset,
                length,
                tracking,
            } => Node::View {
                kind,
                buffer: self.value(c, buffer)?,
                offset,
                length,
                tracking,
            },
        })
    }

    fn error_node(
        &mut self,
        c: &mut NativeContext<'_>,
        r: RootId,
        kind: String,
    ) -> Result<Node, RootedError> {
        let message = self.optional_field(c, r, "message")?;
        let stack = self.optional_field(c, r, "stack")?;
        let cause = self.optional_field(c, r, "cause")?;
        Ok(Node::Error {
            kind,
            message,
            stack,
            cause,
        })
    }

    fn optional_field(
        &mut self,
        c: &mut NativeContext<'_>,
        r: RootId,
        name: &str,
    ) -> Result<Option<Value>, RootedError> {
        let key = c.string_rooted(name);
        let descriptor = c.own_property_descriptor_rooted(r, key)?;
        if c.rooted_value(descriptor).unwrap().is_undefined() {
            return Ok(None);
        }
        let v = get(c, descriptor, "value")?;
        Ok(Some(self.value(c, v)?))
    }

    fn graph_node(&mut self, c: &mut NativeContext<'_>, r: RootId) -> Result<Node, RootedError> {
        match c.builtin_data_rooted(r)? {
            Some(data) => self.builtin_node(c, data),
            None => self.plain_node(c, r),
        }
    }

    fn builtin_node(&mut self, c: &mut NativeContext<'_>, data: D) -> Result<Node, RootedError> {
        Ok(match data {
            D::Map(entries) => Node::Map(self.map_entries(c, entries)?),
            D::Set(entries) => Node::Set(self.set_entries(c, entries)?),
            D::Primitive {
                brand: B::Date,
                value,
            } => Node::Date(c.to_number(value)?),
            D::Primitive { value, .. } => Node::Boxed(self.value(c, value)?),
            _ => return Err(RootedError::host("unsupported owned clone node")),
        })
    }

    fn map_entries(
        &mut self,
        c: &mut NativeContext<'_>,
        entries: Vec<(RootId, RootId)>,
    ) -> Result<Vec<(Value, Value)>, RootedError> {
        let mut out = Vec::new();
        for (k, v) in entries {
            out.push((self.value(c, k)?, self.value(c, v)?))
        }
        Ok(out)
    }

    fn set_entries(
        &mut self,
        c: &mut NativeContext<'_>,
        entries: Vec<RootId>,
    ) -> Result<Vec<Value>, RootedError> {
        let mut out = Vec::new();
        for v in entries {
            out.push(self.value(c, v)?)
        }
        Ok(out)
    }

    fn plain_node(&mut self, c: &mut NativeContext<'_>, r: RootId) -> Result<Node, RootedError> {
        let array = c.is_array_rooted(r)?;
        let length = if array {
            num(c, r, "length")? as u32
        } else {
            0
        };
        let mut props = Vec::new();
        for k in c.enumerable_own_keys_rooted(r, false, true)? {
            let key = c.to_string_code_units(k)?;
            let v = c.get_property_rooted(r, k)?;
            props.push((key, self.value(c, v)?))
        }
        Ok(if array {
            Node::Array(length, props)
        } else {
            Node::Object(props)
        })
    }
}

/// A value that needs no node: primitives, and strings and bigints (which are rooted values too).
fn scalar(c: &mut NativeContext<'_>, r: RootId) -> Result<Option<Value>, RootedError> {
    let v = c
        .rooted_value(r)
        .ok_or_else(|| RootedError::host("invalid clone root"))?;
    if let Some(immediate) = immediate(v) {
        return Ok(Some(immediate));
    }
    if let Some(s) = c.string_code_units(r)? {
        return Ok(Some(Value::String(s)));
    }
    if !c.is_object_rooted(r)? {
        return Ok(Some(Value::BigInt(c.to_string(r)?)));
    }
    Ok(None)
}

fn immediate(v: crate::Value) -> Option<Value> {
    if v.is_undefined() {
        return Some(Value::Undefined);
    }
    if v.is_null() {
        return Some(Value::Null);
    }
    v.as_bool()
        .map(Value::Bool)
        .or_else(|| v.as_number().map(Value::Number))
}

fn buffer_node(
    bytes: Vec<u8>,
    shared: bool,
    detached: bool,
    maximum: usize,
    resizable: bool,
) -> Result<Node, RootedError> {
    if shared || detached {
        return Err(RootedError::host(
            "Unsupported shared/detached owned clone backing",
        ));
    }
    Ok(Node::Buffer {
        bytes,
        maximum,
        resizable,
    })
}

pub fn capture(
    c: &mut NativeContext<'_>,
    source: RootId,
    transfers: &[RootId],
) -> Result<Graph, RootedError> {
    // Core clone owns original getter order, source rooting, transfer validation and
    // detach commit. Subsequent export walks the resulting getter-free clone.
    let cloned = c.structured_clone_with_transfers_rooted(source, transfers)?;
    {
        let mut cap = Capture {
            roots: Vec::new(),
            nodes: Vec::new(),
        };
        let root = cap.value(c, cloned)?;
        Ok(Graph {
            root,
            nodes: cap.nodes.into_iter().map(Option::unwrap).collect(),
        })
    }
}
