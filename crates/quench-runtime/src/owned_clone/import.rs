//! Rebuilds a captured owned graph inside a runtime, allocating nodes before filling them.
use super::{Graph, Node, Value};
use crate::{NativeContext, RootId, RootedError};

fn primitive(
    c: &mut NativeContext<'_>,
    v: &Value,
    roots: &[Option<RootId>],
) -> Result<RootId, RootedError> {
    Ok(match v {
        Value::Undefined => c.undefined(),
        Value::Null => c.null(),
        Value::Bool(b) => c.boolean(*b),
        Value::Number(n) => c.number(*n),
        Value::String(s) => c.string_units_rooted(s),
        Value::BigInt(s) => c.clone_bigint_rooted(s)?,
        Value::Ref(i) => roots
            .get(*i)
            .copied()
            .flatten()
            .ok_or_else(|| RootedError::host("unallocated owned clone reference"))?,
    })
}

fn define(
    c: &mut NativeContext<'_>,
    o: RootId,
    k: &[u16],
    v: RootId,
    enumerable: bool,
) -> Result<(), RootedError> {
    let k = c.string_units_rooted(k);
    if !c.define_data_property_rooted(o, k, v, true, enumerable, true)? {
        return Err(RootedError::host("cannot define clone property"));
    }
    Ok(())
}

pub fn import(c: &mut NativeContext<'_>, g: &Graph) -> Result<RootId, RootedError> {
    let mut roots = vec![None; g.nodes.len()];
    allocate_plain(c, g, &mut roots)?;
    allocate_views(c, g, &mut roots)?;
    for (i, node) in g.nodes.iter().enumerate() {
        let r = roots[i].unwrap();
        fill(c, node, r, &roots)?;
    }
    primitive(c, &g.root, &roots)
}

fn allocate_plain(
    c: &mut NativeContext<'_>,
    g: &Graph,
    roots: &mut [Option<RootId>],
) -> Result<(), RootedError> {
    for (i, node) in g.nodes.iter().enumerate() {
        if matches!(node, Node::View { .. }) {
            continue;
        }
        let operands = if let Node::Boxed(v) = node {
            vec![primitive(c, v, roots)?]
        } else {
            vec![]
        };
        roots[i] = Some(c.clone_allocate_rooted(node, &operands)?)
    }
    Ok(())
}

fn allocate_views(
    c: &mut NativeContext<'_>,
    g: &Graph,
    roots: &mut [Option<RootId>],
) -> Result<(), RootedError> {
    for (i, node) in g.nodes.iter().enumerate() {
        if let Node::View { buffer, .. } = node {
            let b = primitive(c, buffer, roots)?;
            roots[i] = Some(c.clone_allocate_rooted(node, &[b])?)
        }
    }
    Ok(())
}

fn fill(
    c: &mut NativeContext<'_>,
    node: &Node,
    r: RootId,
    roots: &[Option<RootId>],
) -> Result<(), RootedError> {
    match node {
        Node::Object(props) | Node::Array(_, props) => fill_properties(c, r, props, roots),
        Node::Map(entries) => fill_map(c, r, entries, roots),
        Node::Set(entries) => fill_set(c, r, entries, roots),
        Node::Error {
            message,
            stack,
            cause,
            ..
        } => fill_error(
            c,
            r,
            [("message", message), ("stack", stack), ("cause", cause)],
            roots,
        ),
        _ => Ok(()),
    }
}

fn fill_properties(
    c: &mut NativeContext<'_>,
    r: RootId,
    props: &[(Vec<u16>, Value)],
    roots: &[Option<RootId>],
) -> Result<(), RootedError> {
    for (k, v) in props {
        let v = primitive(c, v, roots)?;
        define(c, r, k, v, true)?
    }
    Ok(())
}

fn fill_map(
    c: &mut NativeContext<'_>,
    r: RootId,
    entries: &[(Value, Value)],
    roots: &[Option<RootId>],
) -> Result<(), RootedError> {
    for (k, v) in entries {
        let k = primitive(c, k, roots)?;
        let v = primitive(c, v, roots)?;
        c.clone_collection_insert_rooted(r, &[k, v], true)?;
    }
    Ok(())
}

fn fill_set(
    c: &mut NativeContext<'_>,
    r: RootId,
    entries: &[Value],
    roots: &[Option<RootId>],
) -> Result<(), RootedError> {
    for v in entries {
        let v = primitive(c, v, roots)?;
        c.clone_collection_insert_rooted(r, &[v], false)?;
    }
    Ok(())
}

fn fill_error(
    c: &mut NativeContext<'_>,
    r: RootId,
    fields: [(&str, &Option<Value>); 3],
    roots: &[Option<RootId>],
) -> Result<(), RootedError> {
    for (name, field) in fields {
        if let Some(v) = field {
            let v = primitive(c, v, roots)?;
            define(c, r, &name.encode_utf16().collect::<Vec<_>>(), v, false)?
        }
    }
    Ok(())
}
