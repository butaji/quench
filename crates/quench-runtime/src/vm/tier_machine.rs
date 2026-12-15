//! The lane body's tier machine: the effects of a body's depth moves. The depth is typed (`quench_rows::depth_state`)
//! and lives in the view's `LaneMemo` (`memo_entry`); the cost layer decides each move (`MemoEntry::decide`). This
//! module names the two effects a move has on the entry cell native callers read: a closed body's publication and
//! its withdrawal.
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
use super::memo_entry::{DepthState, Residual};
use crate::trace::Channel;
use quench_rows::cost::{CostTable, Ir, Prices, Runs, Unit, entry_saving, threshold};
use quench_rows::depth::Depth;
use quench_rows::depth_state::CapFor;

/// Moves the body's memo by the cost layer's decision after `runs` entries, priced as `unit`, under `cap`
/// (`MemoEntry::decide`). The memo is taken out of its slot for the move. A decision that newly compiles the body at
/// full depth is reported (`report_install`).
pub fn decide(slot: &mut LaneMemo, table: &CostTable, prices: &Prices, unit: Unit, runs: Runs, cap: CapFor) {
    if slot.stays(prices, unit, runs, cap.cap()) {
        return;
    }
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

/// Installs `residual` as the depth the memo's compile decided (`MemoEntry::install_stencil`, `install_full`), where
/// `cap` admits that depth. Otherwise the residual is handed back and nothing moves.
pub fn install(slot: &mut LaneMemo, residual: LaneResidual, cap: CapFor) -> Result<(), LaneResidual> {
    let memo = std::mem::replace(slot, LaneMemo::start());
    let compiling = match memo.state() {
        DepthState::Compiling(compiling) => Some(compiling.is_full()),
        DepthState::Zero(_) | DepthState::Stencil(_) | DepthState::Full(_) => None,
    };
    let installed = match (cap, compiling) {
        (CapFor::BJit(cap), Some(false)) => memo.install_stencil(residual, cap),
        (CapFor::UJit(cap), Some(false)) => memo.install_stencil(residual, cap),
        (CapFor::Compile(cap), Some(false)) => memo.install_stencil(residual, cap),
        (CapFor::UJit(cap), Some(true)) => memo.install_full(residual, cap),
        (CapFor::Compile(cap), Some(true)) => memo.install_full(residual, cap),
        _ => Err((memo, residual)),
    };
    match installed {
        Ok(memo) => {
            *slot = memo;
            Ok(())
        }
        Err((memo, residual)) => {
            *slot = memo;
            Err(residual)
        }
    }
}

/// Publishes an installed body's method to the entry cell where native code calls it.
pub fn publish(cell: &EntryCell, residual: &LaneResidual) {
    cell.publish(&residual.method);
}

/// Retires the body's installed residual (`MemoEntry::retire`), and withdraws the entry cell's body with it. The
/// residual handed back is the body's last, which its frame leaves through; a full residual's retirement may leave
/// its stencil installed, which the memo keeps.
pub fn withdraw(slot: &mut LaneMemo, cell: &EntryCell) -> Option<LaneResidual> {
    cell.withdraw();
    let memo = std::mem::replace(slot, LaneMemo::start());
    match memo.retire() {
        Ok((residual, memo)) => {
            *slot = memo;
            Some(match residual {
                Residual::Stencil(residual) | Residual::Full(residual) => residual,
            })
        }
        Err(memo) => {
            *slot = memo;
            None
        }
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

/// The residual the body runs at its installed depth: its stencil, or its full residual over it. `None` at depth
/// zero and while a compile is in flight.
pub fn live(memo: &LaneMemo) -> Option<&LaneResidual> {
    match memo.state() {
        DepthState::Stencil(stencil) => Some(stencil.residual()),
        DepthState::Full(full) => Some(full.residual()),
        DepthState::Zero(_) | DepthState::Compiling(_) => None,
    }
}

/// Whether the memo decided the optimizing compile of an installed stencil: a full residual over the stencil it keeps.
pub fn optimizing(memo: &LaneMemo) -> bool {
    matches!(memo.state(), DepthState::Compiling(compiling) if compiling.is_full())
}
