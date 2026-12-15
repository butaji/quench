//! What Object.keys, Object.values and Object.entries list.

use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EnumerableOwnPropertyKind {
    Key,
    Value,
    KeyValue,
}

impl EnumerableOwnPropertyKind {
    /// What `Object.keys`, `Object.values` or `Object.entries` lists.
    pub fn of(native: Native) -> Option<Self> {
        match native {
            Native::ObjectKeys => Some(Self::Key),
            Native::ObjectValues => Some(Self::Value),
            Native::ObjectEntries => Some(Self::KeyValue),
            _ => None,
        }
    }
}

