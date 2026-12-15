//! The lane body's tier machine: the effects of a body's depth moves. The depth is typed (`quench_rows::depth_state`)
//! and lives in the view's `LaneMemo` (`memo_entry`); the cost layer decides each move (`MemoEntry::decide`). The
//! residuals live in the program's `Bodies`, keyed by (function, depth): an installed depth's residual is the one the
//! memo holds under its key. This module names the effects a move has on the entry cell native callers read: a closed
//! body's publication, its withdrawal, and the repoint an eviction makes.
//!
//! ```text
//! memo          move                      effect
//! Zero          decide: Stencil | Full    Compiling
//! Compiling     install(residual, cap)    Stencil | Full (the cell publishes where native code calls the body)
//! Stencil|Full  retire                    Zero            (the cell withdraws)
//! ```
//!
//! Whether a tier may run at all is a separate fact with one home: `tier_policy::tier_may_run`. The run's cap
//! (`CapFor`) is the mode half: it admits a depth or it does not, so no mode check is made here.

use super::engine_types::{EntryCell, LaneMemo, LaneResidual};
use super::memo_entry::DepthState;
use crate::trace::Channel;
use quench_rows::cost::{CostTable, Ir, Prices, Runs, Unit, entry_saving, threshold};
use quench_rows::depth::Depth;
use quench_rows::depth_state::{AnyDepth, Admits, CapFor, CapLevel, Capped, Full, Stencil};
use quench_rows::lifecycle::{self, Change, Entry};
use quench_rows::memo::Memo;
use quench_rows::residual::Certificate;
use quench_rows::{Dep, Dependencies, FunctionId, Space, Stamp};
use std::hash::Hash;
use std::rc::Rc;

/// The key of a body residual: the function, and the depth its residual is installed at.
pub type BodyKey = (FunctionId, Depth);

/// The body memo of a program: every installed body's residual by (function, depth).
pub type Bodies = Residuals<BodyKey, LaneResidual>;

/// A keyed memo of residuals: each published residual by key, resting on its owner function's dependency in this
/// memo's own registry. A function's residuals share that dependency, so retiring the function evicts all of them, and
/// the memo hands them back for their owners' eviction handlers. The registry holds one space, so an owner number
/// names its function.
pub struct Residuals<K, R> {
    memo: Memo<K, AnyDepth, Rc<R>>,
    registry: Dependencies,
}

/// The one space of a residual memo's registry: every dependency in it is an owner.
const OWNER_SPACE: Space = Space::from_raw(0);

impl<K: Hash + Eq + Clone, R> Residuals<K, R> {
    /// An empty residual memo.
    pub fn new() -> Self {
        Self { memo: Memo::new(), registry: Dependencies::new() }
    }

    /// The residual held under `key`, if the memo holds it.
    pub fn get(&self, key: &K) -> Option<&Rc<R>> {
        self.memo.get(key)
    }

    /// Holds `residual` under `key`, published at `depth` and resting on `owner`'s current generation, so its enrollment
    /// cannot be stale. The residual's exit certificate is `certificate`. Returns the held residual.
    pub fn insert(&mut self, owner: FunctionId, key: K, depth: Depth, residual: R, certificate: Certificate) -> Rc<R> {
        let stamps = [self.stamp(owner)];
        let residual = Rc::new(residual);
        let entry = match depth {
            Depth::Full => lifecycle::publish::<Full, _>(Rc::clone(&residual), certificate, &stamps, &mut self.registry).map(Entry::erase),
            _ => lifecycle::publish::<Stencil, _>(Rc::clone(&residual), certificate, &stamps, &mut self.registry).map(Entry::erase),
        };
        let entry = entry.expect("a residual enrolls on its owner's current generation");
        self.memo.insert(key, entry);
        residual
    }

    /// Removes the residual held under `key` and frees its frame: the withdrawal of a residual the memo gives up.
    pub fn remove(&mut self, key: &K) -> Option<Rc<R>> {
        let entry = self.memo.remove(key)?;
        self.registry.release(entry.frame());
        Some(entry.into_residual())
    }

    /// Retires `owner`'s dependency: evicts every residual of the owner and returns them, keyed, for the owners'
    /// eviction handlers.
    pub fn retire(&mut self, owner: FunctionId) -> Vec<(K, Rc<R>)> {
        let change = Change { dependency: owner_dependency(owner) };
        self.memo.retire(&mut self.registry, &change).1
    }

    /// The current stamp of `owner`'s dependency: the one its residuals rest on.
    fn stamp(&self, owner: FunctionId) -> Stamp {
        let dependency = owner_dependency(owner);
        Stamp { dependency, generation: self.registry.generation(dependency) }
    }
}

/// The dependency of `owner`'s residuals in its memo's registry.
fn owner_dependency(owner: FunctionId) -> Dep {
    Dep::owner(OWNER_SPACE, owner.raw())
}

/// The depth of the installed residual the memo stands at, if any: a full residual's, or a stencil's.
fn installed_depth(memo: &LaneMemo) -> Option<Depth> {
    match memo.state() {
        DepthState::Stencil(_) => Some(Depth::Stencil),
        DepthState::Full(_) => Some(Depth::Full),
        DepthState::Zero(_) | DepthState::Compiling(_) => None,
    }
}

/// The residual the body of `function` runs at under `memo`: the installed depth's, which the body memo holds. A view
/// keeps it beside its memo (`LaneView::set_resident`), so only installs and evictions consult the memo.
pub fn resident(memo: &LaneMemo, bodies: &Bodies, function: FunctionId) -> Option<Rc<LaneResidual>> {
    bodies.get(&(function, installed_depth(memo)?)).cloned()
}

/// Moves the body's memo by the cost layer's decision after `runs` entries, priced as `unit`, under `cap`
/// (`MemoEntry::decide`). The memo is taken out of its slot for the move. A decision that newly compiles the body at
/// full depth is reported (`report_install`).
pub fn decide(slot: &mut LaneMemo, table: &CostTable, prices: &Prices, unit: Unit, runs: Runs, cap: CapFor) {
    let memo = std::mem::replace(slot, LaneMemo::start());
    let was_optimizing = optimizing(&memo);
    let decided = match cap {
        CapFor::NoJit(cap) => memo.decide(table, prices, unit, runs, cap),
        CapFor::BJit(cap) => memo.decide(table, prices, unit, runs, cap),
        CapFor::UJit(cap) => memo.decide(table, prices, unit, runs, cap),
        CapFor::Compile(cap) => memo.decide(table, prices, unit, runs, cap),
    };
    let memo = decided.started();
    if !was_optimizing && optimizing(&memo) {
        report_install(table, prices, unit, runs);
    }
    *slot = memo;
}

/// `QUENCH_TRACE=laws`: an optimizing install the decision admitted, on `runs` entries. Its threshold is the Ir the
/// promotion must repay: the entries `cost::threshold` names, at the saving an entry makes (`cost::entry_saving`).
#[cold]
#[inline(never)]
fn report_install(table: &CostTable, prices: &Prices, unit: Unit, runs: Runs) {
    if !Channel::Laws.on() {
        return;
    }
    let saving = entry_saving(table, unit, Depth::Stencil, Depth::Full).unwrap_or(Ir::ZERO);
    let repaid = match threshold(table, prices, unit, Depth::Stencil, Depth::Full) {
        Runs::MAX => "never".to_owned(),
        entries => (saving * entries).get().to_string(),
    };
    eprintln!("QUENCH_INSTALL unit={} runs={} saving={} threshold={repaid}", unit.ops, runs.get(), saving.get());
}

/// Installs `residual` as the depth the memo's compile decided, where `cap` admits that depth. The memo keeps the
/// residual under (function, depth) and its code counts the residual's exit certificate in the thread's Jones census
/// while it is installed (`PublishedCode::count_exits`). Returns the installed residual; otherwise the residual is
/// handed back and nothing moves.
pub fn install(
    slot: &mut LaneMemo,
    bodies: &mut Bodies,
    function: FunctionId,
    residual: LaneResidual,
    cap: CapFor,
) -> Result<Rc<LaneResidual>, LaneResidual> {
    let memo = std::mem::replace(slot, LaneMemo::start());
    let code = Rc::clone(&residual.method);
    let certificate = residual.certificate;
    let installed = match (cap, compiling(&memo), optimizing(&memo)) {
        (CapFor::BJit(cap), true, false) => stencil(memo, cap),
        (CapFor::UJit(cap), true, false) => stencil(memo, cap),
        (CapFor::Compile(cap), true, false) => stencil(memo, cap),
        (CapFor::UJit(cap), _, true) => full(memo, cap),
        (CapFor::Compile(cap), _, true) => full(memo, cap),
        _ => Err(memo),
    };
    match installed {
        Ok((memo, depth)) => {
            *slot = memo;
            code.count_exits(certificate);
            Ok(bodies.insert(function, (function, depth), depth, residual, certificate))
        }
        Err(memo) => {
            *slot = memo;
            Err(residual)
        }
    }
}

/// Installs the stencil a stencil compile decided, where `cap` admits it.
fn stencil<C: CapLevel>(memo: LaneMemo, cap: Capped<C>) -> Result<(LaneMemo, Depth), LaneMemo>
where
    Stencil: Admits<C>,
{
    memo.install_stencil(cap).map(|memo| (memo, Depth::Stencil))
}

/// Installs the full residual a full compile decided, over the stencil it kept, where `cap` admits it.
fn full<C: CapLevel>(memo: LaneMemo, cap: Capped<C>) -> Result<(LaneMemo, Depth), LaneMemo>
where
    Full: Admits<C>,
{
    memo.install_full(cap).map(|memo| (memo, Depth::Full))
}

/// Publishes an installed body's method to the entry cell where native code calls it.
pub fn publish(cell: &EntryCell, residual: &LaneResidual) {
    cell.publish(&residual.method);
}

/// Retires the body's installed depth (`MemoEntry::retire`), removes its residual from the body memo, releases its
/// code's exits from the Jones census (`PublishedCode::release_exits`), and withdraws the entry cell's body with it.
/// The residual handed back is the body's, which its frame leaves through; a full residual's retirement may leave its
/// stencil installed, which the memo keeps.
pub fn withdraw(slot: &mut LaneMemo, bodies: &mut Bodies, cell: &EntryCell, function: FunctionId) -> Option<Rc<LaneResidual>> {
    cell.withdraw();
    let memo = std::mem::replace(slot, LaneMemo::start());
    match memo.retire() {
        Ok((depth, memo)) => {
            *slot = memo;
            let residual = bodies.remove(&(function, depth))?;
            residual.method.release_exits();
            Some(residual)
        }
        Err(memo) => {
            *slot = memo;
            None
        }
    }
}

/// The body memo's eviction handler: the residual of `(function, depth)` was evicted by `Bodies::retire`. The memo's
/// depth falls below it, and the entry cell repoints to the highest lower residual the memo still holds, or withdraws
/// where none remains. Returns that residual, the view's new resident one.
pub fn evicted(slot: &mut LaneMemo, bodies: &Bodies, cell: &EntryCell, (function, depth): BodyKey) -> Option<Rc<LaneResidual>> {
    let memo = std::mem::replace(slot, LaneMemo::start());
    *slot = drop_depth(memo, depth);
    match [Depth::Full, Depth::Stencil]
        .into_iter()
        .filter(|lower| *lower < depth)
        .find_map(|lower| bodies.get(&(function, lower)).cloned())
    {
        Some(lower) => {
            publish(cell, &lower);
            Some(lower)
        }
        None => {
            cell.withdraw();
            None
        }
    }
}

/// Retires the memo's installed depths at or above `depth`, leaving it at the highest depth below.
fn drop_depth(memo: LaneMemo, depth: Depth) -> LaneMemo {
    match installed_depth(&memo) {
        Some(held) if held >= depth => match memo.retire() {
            Ok((_, memo)) => drop_depth(memo, depth),
            Err(memo) => memo,
        },
        Some(_) | None => memo,
    }
}

/// Gives up the compile the memo began, where its outcome publishes no body (`MemoEntry::abandon`): the body is at
/// the depth it held before, zero facts or the stencil a full compile kept, and the next decision is made from there.
pub fn abandon(slot: &mut LaneMemo) {
    let memo = std::mem::replace(slot, LaneMemo::start());
    *slot = memo.abandon();
}

/// Whether the memo holds a decided compile that has not run (`Compiling`).
pub fn compiling(memo: &LaneMemo) -> bool {
    matches!(memo.state(), DepthState::Compiling(_))
}

/// Whether the memo decided the optimizing compile of an installed stencil: a full residual over the stencil it keeps.
pub fn optimizing(memo: &LaneMemo) -> bool {
    matches!(memo.state(), DepthState::Compiling(compiling) if compiling.is_full())
}
