//! The chain of a nested read: each link reads from the previous link's value, the first from the
//! read's own object and the rest from objects no register names.

use super::*;

/// A nested lookup: each link reads from the previous link's value, the first from `owner`'s
/// object and the rest from objects no register names.
pub(super) fn chain<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    first: (Owner, bool),
    base: S::Word,
    links: &[FieldPlan<'_>],
    miss: S::Miss,
) -> Option<S::Word> {
    let mut object = base;
    let mut from = first;
    for link in links {
        object = read_nested(stage, frame, from, object, *link, miss)?;
        from = (Owner::Temporary, true);
    }
    Some(object)
}
