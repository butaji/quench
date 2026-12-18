//! The code that holds the typed views it proved (`staged::HeldViews`, `StableFacts::views`), and
//! the one event that retires it: a live view changed (`live_view_changed`).

use crate::code_dependencies::{self as deps, space};
use quench_rows::{Dep, Stamp};

thread_local! {
    /// How many times a change of a live view retired holding code (`typed_views_stable`).
    static VIEW_RETIREMENTS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// The one owner of `space::VIEW_HOLDER`: every live view is one subject.
const ANY_VIEW: u32 = 0;

/// The stamp that retires the code holding a typed view at the first change of a live typed array's view: its bytes
/// moved, its length changed, its buffer detached or shared (`live_view_changed`).
pub fn record_typed_views() -> Stamp {
    deps::current_stamp(Dep::owner(space::VIEW_HOLDER, ANY_VIEW))
}

/// A live typed array's view changed (bytes moved, unshared or shared, resized, detached): its
/// relocation count advances, so every proof of a view tests stale, and the code holding views
/// retires, so none reads through a held one again.
pub(crate) fn live_view_changed() {
    super::buffer_bytes::note_relocation();
    let holders = deps::readers(|table| table.take(space::VIEW_HOLDER, ANY_VIEW));
    if holders.is_empty() {
        return;
    }
    VIEW_RETIREMENTS.with(|count| count.set(count.get().saturating_add(1)));
    holders.into_iter().for_each(|code| code.retire());
}

#[cfg(test)]
#[path = "view_holders/tests.rs"]
mod view_holder_tests;
