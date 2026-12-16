//! The first tier of a function's code: its first runs execute the record the load emitted,
//! unlowered, and a later call lowers it. Lowering costs about a thousand instructions per
//! bytecode instruction, interpreting one about fifty (octane-code-load lowering nothing:
//! -11.9% instructions). Only a loop-free body that never suspends runs unlowered, and it
//! lowers only at a call boundary with no frame of it live and before any lane view derives
//! from it (`Vm::promote_tier0_if_due`): frames and views name code by function index and pc.

use std::cell::Cell;
use std::rc::Rc;

use quench_stack::lazy::Block;

use super::{Function, FunctionSlot, ProgramKind, RecordUse, RegisterRoots, ResidualProgram};
use crate::vm::tier_policy::{Depth, Tiers, Unit, promotion_due};

/// A function's unlowered record, and whether a lane view derived from it, in any program sharing
/// the record (`ResidualProgram::pin_tier0`). Its runs are the program's `runs(u)`.
#[derive(Clone, Debug)]
pub(crate) struct Tier0 {
    record: Rc<Function>,
    pinned: Cell<bool>,
}

impl Tier0 {
    #[inline]
    pub(super) fn record(&self) -> &Function {
        &self.record
    }
}

/// A slot's unlowered copy, materialized by its first run from the slot's unlowered record
/// (`ResidualProgram::tier0_record`); empty where the function runs lowered only. A full collection
/// also drops it once the function has lowered and no frame runs the copy
/// (`ResidualProgram::release_lowered_tier0`): a lowered function kept its unlowered copy beside
/// its record for good (jsdom-d3-startup: 6K such copies).
pub(super) struct Tier0Block;

impl Block for Tier0Block {
    type Source = ();
    type Ready = Box<Tier0>;
    type Ctx<'c> = (&'c ResidualProgram, usize);
    /// The function runs lowered: it has no unlowered copy.
    type Error = ();

    fn materialize((): &(), (program, index): Self::Ctx<'_>) -> Result<Box<Tier0>, ()> {
        let slot = &program.functions[index];
        if slot.header().kind.is_async() || slot.header().kind.is_generator() {
            return Err(());
        }
        // Copied before any run derives facts into it (its call plan, its decoded form): the
        // unlowered record stays as the load left it for the lowering.
        let held = slot
            .unlowered
            .with(|unlowered| unlowered.map(|unlowered| unlowered.function(slot.header())));
        let mut function = match held {
            Some(function) if !runs_unlowered(program, index, &function) => {
                // The lowering this read goes on to takes the record unpacked here, not again.
                slot.unlowered
                    .set(Some(super::Unlowered::Record(Rc::new(function))));
                return Err(());
            }
            Some(function) => function,
            None => {
                let Some(function) = program
                    .encoded_unlowered(index)
                    .filter(|function| runs_unlowered(program, index, function))
                else {
                    return Err(());
                };
                function
            }
        };
        // Every register is a root and starts `undefined`: no liveness runs for it.
        function.register_roots = RegisterRoots::new(false);
        function.decoded.prime_loop(&function.code, &function.wide);
        Ok(Box::new(Tier0 {
            record: Rc::new(function),
            pinned: Cell::new(false),
        }))
    }
}

impl FunctionSlot {
    /// A change to a record still running unlowered makes it the compiled one.
    pub(super) fn settle_tier0(&mut self) {
        if self.record.get().is_none()
            && let Some(tier0) = self.tier0.release(())
        {
            let _ = self.record.set(tier0.record);
        }
    }
}

/// Whether function `index`, unlowered, may run as it is.
fn runs_unlowered(program: &ResidualProgram, index: usize, function: &Function) -> bool {
    index != crate::vm::ROOT_FUNCTION_ID as usize
        && program.kind != ProgramKind::Wasm
        && !function.loops()
        && !function.suspends()
}

impl ResidualProgram {
    /// The record function `index`'s first runs execute: a copy of the load's unlowered
    /// record where it may run unlowered.
    pub(super) fn tier0_record(&self, index: usize) -> Option<&Function> {
        self.functions[index]
            .tier0
            .demand((self, index))
            .ok()
            .map(|tier0| tier0.record())
    }

    /// The unlowered copy of function `index`, where it runs unlowered and no lane view pins it.
    fn unpinned_tier0(&self, index: usize) -> Option<&Tier0> {
        let slot = &self.functions[index];
        if slot.record.get().is_some() {
            return None;
        }
        slot.tier0
            .peek()
            .map(|tier0| &**tier0)
            .filter(|tier0| !tier0.pinned.get())
    }

    /// Whether function `index` runs unlowered, unpinned, and with `runs` runs is due to move from
    /// `from` to `to` (`promotion_due`).
    pub(crate) fn tier0_due(
        &self,
        index: usize,
        runs: u32,
        from: Depth,
        to: Depth,
        tiers: &Tiers,
    ) -> bool {
        self.unpinned_tier0(index).is_some() && promotion_due(runs, Unit::Function, from, to, tiers)
    }

    /// Whether function `index` runs unlowered and unpinned: due at once, with no runs to wait for.
    pub(crate) fn tier0_due_now(&self, index: usize) -> bool {
        self.unpinned_tier0(index).is_some()
    }

    /// Whether function `index` still runs unlowered after its lowering, due, was blocked by a live
    /// frame of it, and with `runs` runs is due to move from `from` to `to`: a recursion that never
    /// unwinds to a call free of it, as a renderer's tree walk. Its lane view then derives from the
    /// unlowered record, which pins it, instead of every call leaving the lane.
    pub(crate) fn tier0_blocked(
        &self,
        index: usize,
        runs: u32,
        from: Depth,
        to: Depth,
        tiers: &Tiers,
    ) -> bool {
        self.runs_tier0(index) && promotion_due(runs, Unit::Function, from, to, tiers)
    }

    /// Whether function `index` still runs its unlowered record, from which no lane view
    /// derives where the derivation may wait (`ProgramStore::entry_lane_view`).
    pub(crate) fn runs_tier0(&self, index: usize) -> bool {
        let slot = &self.functions[index];
        slot.record.get().is_none() && slot.tier0.peek().is_some()
    }

    /// Keeps function `index` unlowered for good where it runs unlowered: a lane view of some
    /// program sharing this record derived from it, and views name code by pc.
    pub(crate) fn pin_tier0(&self, index: usize) {
        if let Some(tier0) = self.functions[index]
            .tier0
            .peek()
            .filter(|_| self.runs_tier0(index))
        {
            tier0.pinned.set(true);
        }
    }

    /// Drops function `index`'s unlowered copy where it has lowered: its calls read the
    /// lowered record, and it lowered only with no frame of it live.
    ///
    /// # Safety
    /// Called at a full collection with no frame of any program sharing this residual running
    /// the function, and nothing else holding a reference into the copy.
    pub(crate) unsafe fn release_lowered_tier0(&self, index: usize) {
        if let Some(slot) = self.functions.get(index)
            && slot.record.get().is_some()
        {
            // SAFETY: the caller's; a lowered record answers every read of the slot.
            unsafe { slot.tier0.release_shared(()) };
        }
    }

    /// Lowers function `index` from the load's unlowered record. Its frames, none live,
    /// read the lowered record from now on; the unlowered copy stays with the program, as a
    /// record handed out earlier may still be read.
    pub(crate) fn promote_tier0(&self, index: usize) {
        let slot = &self.functions[index];
        if slot.tier0.peek().is_some() {
            slot.record
                .get_or_init(|| Rc::new(self.built_record(index, RecordUse::Kept)));
        }
    }
}

impl ResidualProgram {
    /// Function `index`'s lowered record, lowering it now where it would run unlowered: what an
    /// ahead compile reads, since a tier-0 record has no liveness (`RegisterRoots::new(false)`)
    /// and its PCs are not the lowered record's, which every later run executes.
    pub fn lowered_function(&self, index: usize) -> &Function {
        self.function(index);
        self.promote_tier0(index);
        self.function(index)
    }
}
