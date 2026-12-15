//! A pending loop region's watch, the calls its code names, and the poll that publishes its code
//! (`PendingOsrRegionOps1`).

use super::*;
use crate::compiled::Refusal;

#[quench_macros::ext(PendingOsrRegionOps1)]
impl PendingOsrRegion {
    /// Subscribes its watch to the facts its code names; whether they hold.
    pub fn watch(
        &self,
        facts: &mut quench_runtime::vm::tier_queries::FactWatch<'_>,
        programs: &quench_runtime::vm::program_store::ProgramStore,
    ) -> bool {
        facts.hold_roots(&self.watch, self.facts.roots.clone());
        let watch: Rc<dyn quench_runtime::code_dependencies::DependentCode> = self.watch.clone();
        let mut stamps = quench_rows::Stamps::default();
        self.facts.record(facts, &mut stamps)
            && programs.record_root_constants(&self.facts.root_programs(), &mut stamps)
            && facts.subscribe_stamps(stamps.as_slice(), &watch)
    }

    /// The watch a collection that frees any of the callees its code names retires, and those callees
    /// (`ProgramStore::note_pending_native_calls`): while it lowers, those of every plan it may take.
    pub fn native_calls(
        &self,
    ) -> (
        Rc<quench_runtime::code_dependencies::PublishedCode<()>>,
        Box<[quench_runtime::value::Value]>,
    ) {
        let identities = match &self.calls {
            Some(calls) => calls.identities(),
            None => self
                .directs
                .iter()
                .flat_map(|direct| direct.iter().map(|callee| callee.callee))
                .collect(),
        };
        (self.watch.clone(), identities)
    }

    /// Makes it stale where its code names shape ids, which a compaction renumbers.
    pub fn retire_named_shapes(&self) {
        if !self.facts.shape_dependencies.is_empty() {
            self.watch.retire();
        }
    }

    /// What its compile came to, or itself while its code lowers and compiles. A Cranelift
    /// region's Stable facts and roots are its lowering's, which the watch takes here: a fact
    /// that changed while it lowered (a method cache naming an atom it stores in place) fails
    /// the subscription and the code is stale.
    pub fn poll(
        mut self: Box<Self>,
        vm: &mut quench_runtime::vm::Vm,
    ) -> Result<OsrCompile, Box<Self>> {
        let lowered = match self.code.poll() {
            std::task::Poll::Pending => return Err(self),
            std::task::Poll::Ready(_) if !self.watch.is_published() => {
                return Ok(OsrCompile::Stale);
            }
            std::task::Poll::Ready(Some(Some(lowered))) => lowered,
            // The compile's thread ended without a result: its lowering failed.
            std::task::Poll::Ready(_) => {
                return Ok(OsrCompile::Failed(Refusal::Rejected(
                    NativeCompileRejection::Cranelift,
                )));
            }
        };
        Ok(self.finish(vm, lowered))
    }

    /// The compile of a lowering that finished: its calls are subscribed under the facts it lowered
    /// with, and its code is published unless a fact changed or its code failed to lower.
    fn finish(mut self: Box<Self>, vm: &mut quench_runtime::vm::Vm, lowered: LoopLowered) -> OsrCompile {
        let LoopLowered {
            plan,
            stable,
            roots,
            clif,
            rows,
            certificate,
            code,
        } = lowered;
        let (mut facts, programs) = vm.fact_watch();
        let code = match code {
            Ok(code) => code,
            Err(rejection) => {
                return OsrCompile::Failed(Refusal::Rejected(rejection));
            }
        };
        let Some(calls) = plan_calls(&mut self, plan, (stable, roots), &mut facts, programs) else {
            return OsrCompile::Stale;
        };
        publish(*self, (code.as_slice(), certificate), clif.as_deref(), &rows, calls)
    }
}

/// The calls `pending`'s code names once its lowering took plan `plan`: those the lowering owns,
/// else the plan's direct callees, subscribed under the lowered facts (`None` where one changed
/// while it lowered).
fn plan_calls(
    pending: &mut PendingOsrRegion,
    plan: usize,
    (stable, roots): (StableFacts, quench_runtime::folded_roots::FoldedRoots),
    facts: &mut quench_runtime::vm::tier_queries::FactWatch<'_>,
    programs: &quench_runtime::vm::program_store::ProgramStore,
) -> Option<CallCode> {
    if let Some(calls) = pending.calls.take() {
        return Some(calls);
    }
    let (registers, invalidation) = pending.call_frame.clone();
    let direct = pending
        .directs
        .get_mut(plan)
        .map(std::mem::take)
        .unwrap_or_default();
    let calls = if direct.is_empty() {
        CallCode::holding(invalidation)
    } else {
        CallCode::of((Vec::new(), direct, Vec::new()), registers, invalidation)
    };
    pending.facts.roots = roots;
    pending.facts.stable = stable;
    pending.facts.calls = LaneDependencies::of(std::iter::empty(), &calls.direct);
    facts.hold_roots(&pending.watch, pending.facts.roots.clone());
    let watch: Rc<dyn quench_runtime::code_dependencies::DependentCode> = pending.watch.clone();
    let mut stamps = quench_rows::Stamps::default();
    (programs.record_root_constants(&pending.facts.root_programs(), &mut stamps)
        && pending.facts.calls.record(&pending.facts.stable, facts, &mut stamps)
        && facts.subscribe_stamps(stamps.as_slice(), &watch))
    .then_some(calls)
}

/// Publishes a region's lowered `code` as its compiled region, dumping the code, its CLIF and its
/// row table where native dumps are on.
fn publish(
    pending: PendingOsrRegion,
    (code, certificate): (&[u8], quench_rows::residual::Certificate),
    clif: Option<&str>,
    rows: &str,
    calls: CallCode,
) -> OsrCompile {
    let PendingOsrRegion {
        header,
        facts,
        crossing,
        resumes,
        entry_facts,
        proven_entry,
        ..
    } = pending;
    let Some((memory, entry)) = publish_body(code) else {
        return OsrCompile::Failed(Refusal::Rejected(NativeCompileRejection::Publish));
    };
    super::super::entry_cell::reserve_lane_scratch(calls.window());
    dump_published(header, &memory, clif, rows);
    OsrCompile::Done(Box::new(CompiledOsrRegion {
        code: memory,
        entry,
        facts,
        certificate,
        crossing,
        resumes,
        entry_facts,
        proven_entry,
        calls,
        parked: std::cell::Cell::new(None),
        made: std::cell::Cell::new(false),
        region_calls: std::cell::OnceCell::new(),
        dense: std::cell::Cell::new(Vec::new()),
        stamp: std::cell::Cell::new(None),
    }))
}

/// Dumps a published region's code, its CLIF and its row table where native dumps are on.
fn dump_published(header: u32, memory: &super::super::CodeMemory, clif: Option<&str>, rows: &str) {
    if let Some(directory) = native_dump_directory() {
        dump_native_code(
            directory,
            DumpSite::Loop { header },
            memory,
            clif.unwrap_or(""),
            rows,
        );
    }
}
