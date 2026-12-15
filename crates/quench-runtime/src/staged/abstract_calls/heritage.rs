//! The prototype links a class constructor takes from its heritage, and what `Object`/`Reflect` read of them. A class
//! `extends` its heritage by `Object.setPrototypeOf` on its constructor (`compile::class::link_heritage`), and a
//! `super(...)` reads its parent as the constructor's prototype (`compile::ast::call::super_constructor`). A closure's
//! link is its `Objects::links` entry, the one place the solve keeps a record's prototype.
use super::super::abstract_frame::Slot;
use super::super::abstract_program::Location;
use super::super::abstract_stage::{Abstract, Site};
use super::Passed;
use crate::heap::Native;
use crate::staged::Allocation;

/// The effect of a call whose natives are all prototype setters or getters, where the links answer it: `setPrototypeOf`
/// links the closure it sets and answers it; `getPrototypeOf` answers the closure's link. `None` leaves the call to the
/// caller, which releases it.
pub(super) fn prototype_effect(
    stage: &mut Abstract,
    natives: &[Native],
    passed: &Passed,
) -> Option<Slot> {
    if natives.iter().all(|native| {
        matches!(
            native,
            Native::ObjectSetPrototypeOf | Native::ReflectSetPrototypeOf
        )
    }) {
        return set_prototype(stage, passed);
    }
    if natives.iter().all(|native| {
        matches!(
            native,
            Native::ObjectGetPrototypeOf | Native::ReflectGetPrototypeOf
        )
    }) {
        return get_prototype(stage, passed);
    }
    None
}

/// `setPrototypeOf(target, parent)` on one closure the solve sees, not released: the closure's link joins `parent`, and
/// the call answers `target`.
fn set_prototype(stage: &mut Abstract, passed: &Passed) -> Option<Slot> {
    let target = passed.at(0);
    let &[site] = stage.sites(target.value) else {
        return None;
    };
    let closure = matches!(stage.allocation(site), Allocation::Closure { .. });
    if !closure || stage.objects.released.contains(site as usize) {
        return None;
    }
    stage.inherit_link(site, passed.at(1));
    Some(target)
}

/// `getPrototypeOf(target)` where `target` is one site with a link the solve holds: the link, read as a dependency of
/// the site so a later link re-runs the read. A site with no link keeps the realm's prototype, so the call is released.
fn get_prototype(stage: &mut Abstract, passed: &Passed) -> Option<Slot> {
    let &[site] = stage.sites(passed.at(0).value) else {
        return None;
    };
    stage.watch(Location::Object(site));
    stage.objects.links.get(&site).copied()
}

impl Abstract {
    /// Joins `parent` into the prototype link of `site`, and re-runs its readers where the link grew.
    fn inherit_link(&mut self, site: Site, parent: Slot) {
        let old = self
            .objects
            .links
            .get(&site)
            .copied()
            .unwrap_or(Slot::UNSET);
        let new = old.join(self, parent);
        if new != old || !self.objects.links.contains_key(&site) {
            self.objects.links.insert(site, new);
            self.changed(Location::Object(site));
        }
    }
}
