//! `kind`: the variant numbers of `Operation` that the dispatchers choose their arms by, and the
//! `OpKind` markers that type each variant's operands.

use super::variants::Operation;

pub const ANY: u16 = 0;

pub use super::variants::kind_types;
pub use super::variants::kinds::*;

/// One variant of `Operation`: its marker in `kind_types`, its kind number, and its fields, which
/// `fields` extracts from an operation that is that variant.
pub trait OpKind<W, P> {
    /// The variant's kind number (`kinds`).
    const KIND: u16;
    /// The variant's fields (`kind_types::VFields`).
    type Fields;
    /// The variant's fields where `op` is that variant.
    fn fields(op: Operation<W, P>) -> Option<Self::Fields>;
}

/// Whether a dispatcher instantiated for `kind` runs an arm of `variants`.
pub(crate) const fn admits(kind: u16, variants: &[u16]) -> bool {
    if kind == ANY {
        return true;
    }
    let mut at = 0;
    while at < variants.len() {
        if variants[at] == kind {
            return true;
        }
        at += 1;
    }
    false
}

/// Whether a dispatcher instantiated for `kind` runs a catch-all arm after arms for `variants`.
#[inline]
pub(crate) const fn outside(kind: u16, variants: &[u16]) -> bool {
    kind == ANY || !admits(kind, variants)
}

/// Whether a dispatcher instantiated for `kind` runs a catch-all arm after the arms of every group of `groups`.
pub(crate) const fn outside_groups(kind: u16, groups: &[&[u16]]) -> bool {
    let mut at = 0;
    while at < groups.len() {
        if !outside(kind, groups[at]) {
            return false;
        }
        at += 1;
    }
    true
}
