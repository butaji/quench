//! `kind`: the variant numbers of `Operation` that the dispatchers choose their arms by, and the
//! `OpKind` markers that type each variant's operands.

use super::variants::Operation;

pub use super::variants::kind_types;
pub use super::variants::kinds::*;
pub(crate) use super::variants::for_each_kind_marker;

/// A set of operation kinds, as a mask: bit `n` is set where operation kind `n` (`kinds`, counted from 1) is in the
/// set. A dispatcher is instantiated for a set `KIND`, and each arm is kept where its group meets `KIND`
/// (`admits`); `if const` drops the rest at compile time, so a dispatcher for one kind is `KIND` = that kind's marker.
pub trait KindGroup {
    /// The set's bits.
    const MASK: u128;

    /// An analysis projection takes its operation dynamically. Specialized
    /// consumers keep each admitted body in the caller for constant folding.
    const OUTLINE_ARMS: bool = false;
}

/// Every operation kind (every bit): the dispatcher that runs every arm.
pub struct Any_;

impl KindGroup for Any_ {
    const MASK: u128 = !0;
}

/// A group of operation kinds whose mask is the OR of its members' masks: each member is a marker or another group.
macro_rules! kind_group {
    ($(#[$meta:meta])* $name:ident = $($member:ty),+ $(,)?) => {
        $(#[$meta])*
        pub struct $name;

        impl $crate::staged::op_kind::KindGroup for $name {
            const MASK: u128 = $(<$member as $crate::staged::op_kind::KindGroup>::MASK)|+;
        }
    };
}
pub(crate) use kind_group;

/// One variant of `Operation`: its marker in `kind_types`, its kind number, and its fields, which
/// `fields` extracts from an operation that is that variant.
pub trait OpKind<W, P> {
    /// The variant's kind number (`kinds`).
    const KIND: u16;
    /// The variant's fields (`kind_types::VFields`).
    type Fields;
    /// A successful route owns the fields. A miss returns every operand and its proof intact.
    fn split(op: Operation<W, P>) -> Result<Self::Fields, Operation<W, P>>;

    /// A terminal query can discard an unmatched operation.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn fields(op: Operation<W, P>) -> Option<Self::Fields> {
        Self::split(op).ok()
    }
}

/// The fields of `op` where `op` is variant `V` and a dispatcher instantiated for `KIND` admits `V`; else `None`. A
/// dispatcher is a chain of these tests: the first that yields fields runs its step, and the compiled-out ones drop.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn admitted<KIND: KindGroup, V: KindGroup + OpKind<W, P>, W, P>(
    op: Operation<W, P>,
) -> Option<V::Fields> {
    split_admitted::<KIND, V, _, _>(op).ok()
}

/// Partial row selection. Both a statically excluded kind and a different runtime variant
/// pass the original operation to the next route without copying its proof.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn split_admitted<KIND: KindGroup, V: KindGroup + OpKind<W, P>, W, P>(
    op: Operation<W, P>,
) -> Result<V::Fields, Operation<W, P>> {
    if const { admits::<KIND, V>() } {
        V::split(op)
    } else {
        Err(op)
    }
}

/// A routing chain consumes an operation exactly once. Each miss binds it for the next arm.
macro_rules! route {
    ($group:ty, $op:ident, $variant:ty, $fields:pat => $answer:expr) => {
        let $op = match $crate::staged::op_kind::split_admitted::<$group, $variant, _, _>($op) {
            Ok($fields) => return $answer,
            Err(rest) => rest,
        };
    };
}
pub(crate) use route;

/// Whether a dispatcher instantiated for `KIND` runs a catch-all arm after the arms of group `G`: it has a kind
/// outside `G`.
pub(crate) const fn outside<KIND: KindGroup, G: KindGroup>() -> bool {
    KIND::MASK & !G::MASK != 0
}

/// Whether a dispatcher instantiated for `KIND` runs an arm of group `G`: they share a kind.
pub(crate) const fn admits<KIND: KindGroup, G: KindGroup>() -> bool {
    KIND::MASK & G::MASK != 0
}

#[cfg(all(test, not(stencil_build)))]
#[path = "kind/route_tests.rs"]
mod route_tests;
