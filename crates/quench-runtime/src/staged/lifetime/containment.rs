//! The fixpoint that keeps a record at `Placed::Region` when a value it holds is held only by records of its own
//! activation.
//!
//! Every candidate site (`lifetime::candidate`) starts as a region. A site is demoted when some holder names it and
//! the holder does not contain it. A holder is a word the solve tracks: a program cell (`Objects::cells`), a link
//! (`Objects::links`), an abstract store cell (`Abstract::stored_cells`), a binding slot (`Bindings::bound_slots`) or
//! a returned value (`Solved::returned`). The last two have no owning site and always demote. A site-keyed holder `H`
//! contains `S` only where all of these hold:
//! 1. `H` is still a region (the fixpoint's current state).
//! 2. `H` is not leaked (`Objects::leaked`): no call receives it, no return or binding takes it, no record cell
//!    stores it, so only registers of its activation name it.
//! 3. `H` and `S` have the same owner function.
//!
//! Soundness. A region record is made by an instruction the owner's allocation prefix holds, so it is made once per
//! activation of its owner, and its words live in that activation's frame until the activation returns. Claim: every
//! value of a region record that is not leaked is named only by registers and words of records of the same
//! activation. Paths out of an activation are the call arguments and receivers, returns, bindings and cells, and each
//! of these leaks the value (`Objects::leaked`, the solver's own invariant for `made_in_activation`) or demotes it.
//! Demotion covers the other holders: an unseen call or step reaches only released sites, which are not candidates.
//! So a container `H` of activation `k` is named only in `k`, and a value stored into a word of `H` is written in `k`,
//! from a register of `k` or a word loaded from a record of `k`: it is a record of `k`, which is the only activation
//! that can read `H`'s words. Both records die when `k` returns, and the collector's stack scan roots the container's
//! words while it is alive (`mark_stack`), so a container never names a freed record and the contained record is
//! never freed before a container that reads it.
//!
//! Not a container: a site a call receives, even one of the same owner, since a recursive call's activation could
//! store its own record into the container's words. This is why `H` must not be leaked.
//!
//! Escapes. Before the holders are read, every site an escape names (`Confined::escaped`: a pass to a callee whose
//! parameter is not confined, a store into a home that is not a region of its own activation, a binding write, a
//! return) is demoted. A pass to a confined parameter names no escape, so the site stays a region across it.

use crate::bitset::BitSet;
use crate::staged::abstract_flow::Solved;
use crate::staged::abstract_objects::Position;
use crate::staged::abstract_stage::{Abstract, AbstractValue, Site};

/// A value a word of the solve holds, with the site whose word it is (`None` for a binding or a returned value).
type Holder = (Option<Site>, AbstractValue);

/// The sites of `candidate` (indexed by site) that keep `Placed::Region` after the containment fixpoint. `escaped`
/// are the sites an escape names; each is demoted before the holders are read.
pub(super) fn region_sites(
    stage: &Abstract,
    solved: &[Option<Solved>],
    candidate: BitSet,
    escaped: &[Site],
) -> BitSet {
    let mut region = candidate;
    for &site in escaped {
        region.remove(site as usize);
    }
    while demote_once(stage, solved, &mut region) {}
    region
}

/// Every value a word of the solve holds, in the order the fixpoint reads them. Read lazily: the solve's
/// stores are fixed while the fixpoint runs, so each pass reads them again without a buffer.
fn holders<'a>(stage: &'a Abstract, solved: &'a [Option<Solved>]) -> impl Iterator<Item = Holder> + 'a {
    let cells = stage.objects.cells.iter().map(|(&(site, _), slot)| (Some(site), slot.value));
    let links = stage.objects.links.iter().map(|(&site, slot)| (Some(site), slot.value));
    let stored = stage.stored_cells().map(|(site, value)| (Some(site), value));
    let bound = stage.bindings().bound_slots().map(|slot| (None, slot.value));
    let returned = solved.iter().flatten()
        .flat_map(|body| body.exits.normal.into_iter().chain(body.exits.abrupt))
        .map(|slot| (None, slot.value));
    cells.chain(links).chain(stored).chain(bound).chain(returned)
}

/// One pass of the fixpoint: demotes each region site a holder names that the holder does not contain. Whether any
/// was demoted; the caller repeats until none is.
fn demote_once(stage: &Abstract, solved: &[Option<Solved>], region: &mut BitSet) -> bool {
    let mut demoted = false;
    for (holder, value) in holders(stage, solved) {
        for &site in stage.reachable_sites(value) {
            if region.contains(site as usize) && !contains(stage, region, holder, site) {
                region.remove(site as usize);
                demoted = true;
            }
        }
    }
    demoted
}

/// Whether `holder`'s word holds `site`'s record only within the activation both belong to (the rules in the module
/// doc). A holder without a site contains nothing.
fn contains(stage: &Abstract, region: &BitSet, holder: Option<Site>, site: Site) -> bool {
    let Some(holder) = holder else {
        return false;
    };
    region.contains(holder as usize)
        && !stage.objects.leaked.contains(holder as usize)
        && owner(stage, holder) == owner(stage, site)
}

/// The function whose instruction makes `site`'s record; `None` for a site no instruction makes.
fn owner(stage: &Abstract, site: Site) -> Option<u32> {
    match stage.sites[site as usize].0 {
        Position::Allocation(owner, _) => Some(owner),
        _ => None,
    }
}
