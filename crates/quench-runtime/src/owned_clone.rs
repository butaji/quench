//! Owned cross-runtime clone draft; no VM handles or reference-counted payloads.
mod capture;
mod import;

pub use capture::capture;
pub use import::import;

use crate::{NativeContext, RootId, RootedError};
#[derive(Clone, Debug)]
pub enum Value {
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    String(Vec<u16>),
    BigInt(String),
    Ref(usize),
}
#[derive(Clone, Debug)]
pub enum Node {
    SharedBuffer(std::sync::Arc<crate::shared_backing::SharedBacking>),
    Object(Vec<(Vec<u16>, Value)>),
    Array(u32, Vec<(Vec<u16>, Value)>),
    Map(Vec<(Value, Value)>),
    Set(Vec<Value>),
    Date(f64),
    Boxed(Value),
    RegExp(Vec<u16>, String),
    Buffer {
        bytes: Vec<u8>,
        maximum: usize,
        resizable: bool,
    },
    View {
        kind: String,
        buffer: Value,
        offset: usize,
        length: usize,
        tracking: bool,
    },
    Error {
        kind: String,
        message: Option<Value>,
        stack: Option<Value>,
        cause: Option<Value>,
    },
}
#[derive(Clone, Debug)]
pub enum Metadata<T = RootId> {
    SharedBuffer(std::sync::Arc<crate::shared_backing::SharedBacking>),
    RegExp(Vec<u16>, String),
    Buffer {
        bytes: Vec<u8>,
        shared: bool,
        detached: bool,
        maximum: usize,
        resizable: bool,
    },
    View {
        kind: String,
        buffer: T,
        offset: usize,
        length: usize,
        tracking: bool,
    },
    Error(String),
}
#[derive(Clone, Debug)]
pub struct Graph {
    pub root: Value,
    pub nodes: Vec<Node>,
}
fn get(c: &mut NativeContext<'_>, o: RootId, k: &str) -> Result<RootId, RootedError> {
    let k = c.string_rooted(k);
    c.get_property_rooted(o, k)
}
fn num(c: &mut NativeContext<'_>, o: RootId, k: &str) -> Result<usize, RootedError> {
    let v = get(c, o, k)?;
    Ok(c.to_number(v)? as usize)
}
