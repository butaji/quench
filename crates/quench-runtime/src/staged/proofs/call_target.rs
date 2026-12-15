//! What the solve proves of a call row's target, in the lowering's terms (`Proofs::target_at`).
use super::Site;

/// What the solve proves of the call a row makes (`Effect`'s call families), in the lowering's terms.
#[must_use]
#[derive(Debug, PartialEq, Eq)]
pub enum Target {
    /// The host row proved the call only writes a line.
    Line,
    /// The one closed body the call's callee names.
    Direct(u32),
    /// A `super(...)` whose parent is the one closed body, entered with the frame's `this`; the construction answers `this`.
    Super(u32),
    /// A `super(...)` of an Error base: the one `this` record `Site` is tagged an Error record, its message written to it.
    SuperError(Site),
    /// A clock sample.
    Clock,
    /// An array construction with a dense length, held at its site.
    Allocated(Site),
    /// The callee is a finite set of known closures: the source functions of each, in site order.
    Among(Vec<u32>),
    /// The callee is read but its body is not one the solve names.
    Ambiguous,
    /// The row proves no callee at all.
    Unresolved,
}
