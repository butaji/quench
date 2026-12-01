//! Planning, lowering and body-work entry points of a lane method: the unit a body compiles from, its lowering job, and the body's compile and poll steps.

use super::*;

#[quench_macros::ext(CompiledLanePlanningVm)]
impl Vm {
    /// The call targets a unit binds at `caller`'s `pc`. A call the body left at takes no
    /// inlined callee: its call binds what the inlined frame could not. A pure numeric callee
    /// binds its definition at the edge, as AOT does, so fresh closures of it are one case;
    /// one that is not this realm's own definition makes the unit's bindings invalid.
    fn bindings_in_lane(
        &self,
        program: &ResidualProgram,
        function: u32,
        generic: &[LaneExit],
        targets: &dyn Fn(u32, u32) -> Vec<CallTarget>,
        valid: &std::cell::Cell<bool>,
        caller: u32,
        pc: u32,
    ) -> Vec<CallTarget> {
        if caller == function && generic.contains(&LaneExit::At(pc as usize)) {
            return Vec::new();
        }
        let mut bound = targets(caller, pc);
        for target in &mut bound {
            // A forwarded target keeps its identity: the site calls it through its native.
            if !numeric_callee(program, target.function) || target.through().is_some() {
                continue;
            }
            if let Some(callee) = target.identity()
                && !self
                    .same_realm_user_target(callee)
                    .is_some_and(|(owner, function, _)| {
                        owner == self.active_program && function == target.function
                    })
            {
                valid.set(false);
            }
            target.callee = CalleeBinding::Function;
        }
        each_once(bound)
    }
    /// The unit of `function` inlining at most `budget` callee instructions, if each frame
    /// it inlines is admitted.
    fn plan_unit_in_lane(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        targets: &dyn Fn(u32, u32) -> Vec<CallTarget>,
        trips: &dyn Fn(u32, u32) -> Option<u64>,
        generic: &[LaneExit],
        budget: usize,
    ) -> Option<lane_unit::Unit> {
        let Some(body) = program.function_get(function as usize) else {
            refuse(self, Refusal::NoUnit);
            return None;
        };
        let valid = std::cell::Cell::new(true);
        let unit = lane_unit::with_trips(
            program,
            function,
            body,
            (
                budget,
                self.programs.tiers().lane_body.max_inlined_instructions,
            ),
            &|caller, pc| {
                self.bindings_in_lane(program, function, generic, targets, &valid, caller, pc)
            },
            trips,
            &|callee| program.function_get(callee as usize),
        )
        .or_else(|| {
            refuse(self, Refusal::NoUnit);
            None
        })?;
        if !valid.get() {
            refuse(self, Refusal::InvalidBindings);
            return None;
        }
        unit.frames
            .iter()
            .all(|frame| match frame.target.callee {
                CalleeBinding::Identity(callee) | CalleeBinding::Forwarded { callee, .. } => {
                    self.inlined_target_admitted_in_lane(program, callee, frame.target.function)
                }
                CalleeBinding::Function => {
                    frame.recovery == lane_unit::CallRecovery::RestartCall
                        && numeric_restartable(program, frame.target.function)
                }
            })
            .then_some(unit)
            .or_else(|| {
                refuse(self, Refusal::FrameNotAdmitted);
                None
            })
    }
    /// Plans `function`'s lane body at `budget`: its unit, proofs and lowering, and the
    /// function the code generator compiles. `None` where it does not lower or runs nothing
    /// natively.
    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    fn plan_lane_method(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        targets: &dyn Fn(u32, u32) -> Vec<CallTarget>,
        trips: &dyn Fn(u32, u32) -> Option<u64>,
        captures: &dyn Fn(Value) -> (usize, usize),
        direct: &[DirectCandidates],
        generic: &[LaneExit],
        budget: usize,
        entry: Option<u32>,
        arrays: &[(
            quench_runtime::bytecode::Register,
            quench_runtime::typed_ir::Type,
        )],
        gate: &PlanGate<'_>,
    ) -> Option<(LanePlan, ir::Function)> {
        let LanePrepared {
            unit,
            fields,
            global_reads,
            direct,
            direct_sites,
            closed,
            entry,
            entry_left,
            left_at,
        } = self.prepare_lane_plan(
            program, function, targets, trips, direct, generic, budget, entry, None, gate,
        )?;
        // The body folds Stable facts under its own invalidation word, which its publication
        // sets when one changes (`ProgramStore::publish_lane_method`).
        let invalidation = quench_runtime::code_dependencies::Invalidation::default();
        let construct = |function: u32, pc: u32| self.construct_plan_of(targets, function, pc);
        let job = self.lowering_job(
            LoweringProgram::Running(program),
            function,
            &unit,
            &fields,
            global_reads,
            direct_sites,
            captures,
            invalidation.address(),
            (entry, entry_left, &left_at),
            arrays,
            &construct,
        );
        let mut lowered = job.run().or_else(|| {
            refuse(self, Refusal::NothingNative);
            None
        })?;
        if lowered.region.native == 0 {
            refuse(self, Refusal::NothingNative);
            return None;
        }
        let native = std::mem::replace(&mut lowered.region.function, ir::Function::new());
        Some((
            LanePlan {
                unit,
                lowered,
                fields,
                direct,
                closed,
                function,
                invalidation,
                budget,
                tiers: self.programs.tiers(),
            },
            native,
        ))
    }
    /// What `function`'s lane body at `budget` lowers from (`LanePrepared`): its unit, field
    /// proofs, global reads and direct calls, read from the VM. `None` where it has no unit or
    /// entry, or `gate` decides against it.
    #[allow(clippy::too_many_arguments)]
    fn prepare_lane_plan(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        targets: &dyn Fn(u32, u32) -> Vec<CallTarget>,
        trips: &dyn Fn(u32, u32) -> Option<u64>,
        direct: &[DirectCandidates],
        generic: &[LaneExit],
        budget: usize,
        entry: Option<u32>,
        view: Option<&crate::dispatch_fast::LaneView>,
        gate: &PlanGate<'_>,
    ) -> Option<LanePrepared> {
        let unit = self.plan_unit_in_lane(program, function, targets, trips, generic, budget)?;
        let entry = entry_pc(&unit, entry).or_else(|| {
            refuse(self, Refusal::NoEntry);
            None
        })?;
        let (left_at, entry_left) = left_places(&unit, generic, entry.unwrap_or(0));
        let mut fields = self.unit_fields_in_lane(program, &unit, &left_at, view);
        // Admitting the stores' writes once, here, widens what they widen; the fields then read the widened slots.
        if !self.admit_lane_stores(lane_region::store_domains(&unit.instructions, |site| {
            lane_region::site_loads(&fields, site).map(Vec::as_slice)
        })) {
            fields = self.unit_fields_in_lane(program, &unit, &left_at, view);
        }
        let global_reads = self.global_reads_in_lane(program, function, &unit);
        let (direct, direct_sites) = unit_direct_calls(&unit, direct);
        // What decides against a plan from its unit alone decides before its lowering, the most
        // of a plan's cost (`PlanGate`).
        if !gate(self, &unit, &fields, &direct) {
            return None;
        }
        let closed = unit_closed(
            &unit,
            function,
            |pc| direct_sites.contains_key(&pc),
            targets,
        );
        Some(LanePrepared {
            unit,
            fields,
            global_reads,
            direct,
            direct_sites,
            closed,
            entry,
            entry_left,
            left_at,
        })
    }
    /// Everything the lowering of `unit` reads (`LoweringJob`), taken from the VM now: the
    /// captures of its inlined frames, the VM's facts it may ask (`FactTables`), the names
    /// method caches hold, the running program's constants, its leaves and observed reads.
    #[allow(clippy::too_many_arguments)]
    fn lowering_job<'p>(
        &self,
        program: LoweringProgram<'p>,
        function: u32,
        unit: &lane_unit::Unit,
        fields: &[Option<Vec<NativeFieldLoad>>],
        global_reads: quench_runtime::vm::global_facts::GlobalReads,
        direct_sites: lane_region::DirectSites,
        captures: &dyn Fn(Value) -> (usize, usize),
        invalidation: usize,
        (entry, entry_left, left_at): (Option<usize>, bool, &[usize]),
        arrays: &[(
            quench_runtime::bytecode::Register,
            quench_runtime::typed_ir::Type,
        )],
        construct: &dyn Fn(u32, u32) -> Option<ScalarConstructPlan>,
    ) -> LoweringJob<'p> {
        let frame_captures: Vec<(usize, usize)> = unit
            .frames
            .iter()
            .map(|frame| frame.target.identity().map_or((0, 0), captures))
            .collect();
        let active = self.active_program;
        let constants = self
            .programs
            .residual(active)
            .filter(|running| std::ptr::eq(*running, &*program))
            .map_or(Vec::new(), |_| self.programs.constants(active).to_vec());
        let tables = FactTables::of(self, function, unit, fields, &global_reads, construct);
        let leaves: Vec<usize> = left_at
            .iter()
            .copied()
            .chain(entry_left.then(|| lane_region::entry_leave(unit)))
            .chain(self.adding_stores(unit))
            .collect();
        // The element reads observed, and the direct calls whose results their callees' summaries type.
        let mut number_reads =
            super::osr_compile::observed_reads(&program, unit, arrays, &[], left_at);
        number_reads.extend(lane_region::call_results(&direct_sites, &unit.instructions));
        // A typed element read the interpreter's record observed types its result by the kind (`body_views::typed_reads`).
        let typed = super::body_views::typed_reads(self, function, unit);
        let typed: Vec<_> = typed
            .into_iter()
            .filter(|read| number_reads.iter().all(|seen| seen.pc != read.pc))
            .collect();
        number_reads.extend(typed);
        number_reads.sort_by_key(|read| read.pc);
        LoweringJob {
            views: super::body_views::body_views(self, function, unit),
            function,
            unit: unit.clone(),
            fields: fields.to_vec(),
            global_reads,
            direct_sites,
            frame_captures,
            helpers: Self::process_helpers(),
            facts: self.vm_facts(),
            method_cache_atoms: self.method_cache_atoms.bits().clone(),
            invalidation,
            constants,
            tables,
            leaves,
            number_reads,
            entry,
            program,
        }
    }
    /// The lane helpers of this process, noted for the coverage census.
    fn process_helpers() -> LaneHelpers {
        let helpers = LaneHelper::addresses();
        quench_runtime::jit_coverage::note_native_helpers(helpers);
        LaneHelpers::Process(helpers)
    }
    /// Specialize `function` for lane activations, admitting a body only where its first
    /// instruction runs natively: an entry that leaves at once is pure cost. Code that needs
    /// more memory than a body may take is planned again inlining less.
    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn compile_lane_method(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        targets: &dyn Fn(u32, u32) -> Vec<CallTarget>,
        captures: &dyn Fn(Value) -> (usize, usize),
        direct: Vec<DirectCandidates>,
        generic: &[LaneExit],
    ) -> Option<LaneMethod> {
        // A test-only compile: its unit is minted here, and its lowering takes the body's gate
        // (`LanePlan` lowering mints `UnitKind::Body`).
        let _unit = crate::compiled::admission::test_unit();
        self.host.before_native_compilation();
        let mut budget = lane_unit::MAX_UNIT_INLINED_INSTRUCTIONS;
        let method = loop {
            let Some((mut plan, native)) = self.plan_lane_method(
                program,
                function,
                targets,
                &|_, _| None,
                captures,
                &direct,
                generic,
                budget,
                None,
                &[],
                &|_, _, _, _| true,
            ) else {
                break None;
            };
            match image::compile(
                native,
                plan.lowered.scalar.take(),
                plan.lowered.proven.take(),
                super::jit_backend::CompileLevel::run_default(),
            ) {
                Ok(code) => break plan.finish(&code.code, code.scalar, code.proven),
                Err(reason) if plan.replans(reason) => budget /= REPLAN_BUDGET_DIVISOR,
                Err(_) => break None,
            }
        };
        self.host.after_native_compilation();
        method.inspect(LaneMethod::reserve_scratch)
    }
    /// Plans `function`'s lane body at `budget` and starts compiling its code on the code
    /// generator's thread (`PendingLaneMethod`). An execution-only build (no `jit`) starts no
    /// run-time compile: the plan declines, and the function runs the image's body where one
    /// published and the interpreter otherwise.
    #[allow(clippy::too_many_arguments)]
    fn start_lane_method(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        targets: &dyn Fn(u32, u32) -> Vec<CallTarget>,
        trips: &dyn Fn(u32, u32) -> Option<u64>,
        captures: &dyn Fn(Value) -> (usize, usize),
        direct: &[DirectCandidates],
        generic: &[LaneExit],
        budget: usize,
        entry: Option<u32>,
        (observed, looped): (Option<u32>, Option<(u64, u64)>),
        called: bool,
        caller: &crate::dispatch_fast::LaneView,
        arrays: &[(
            quench_runtime::bytecode::Register,
            quench_runtime::typed_ir::Type,
        )],
    ) -> Result<PendingLaneMethod, Unstarted> {
        #[cfg(feature = "jit")]
        {
            self.start_lane_method_compiled(
                program,
                function,
                targets,
                trips,
                captures,
                direct,
                generic,
                budget,
                entry,
                (observed, looped),
                called,
                caller,
                arrays,
            )
        }
        #[cfg(not(feature = "jit"))]
        {
            let _ = (
                program, function, targets, trips, captures, direct, generic, budget, entry,
                observed, looped, called, caller, arrays,
            );
            Err(Unstarted::Declined)
        }
    }
    /// The unit PCs of stores whose sites added their property to some receiver (they hold
    /// an add entry): each lowers as the store a previous body left at does, through the VM's
    /// adding entries (`LaneHelper::FieldAdd`), which a direct own-slot store cannot be.
    fn adding_stores<'a>(&'a self, unit: &'a lane_unit::Unit) -> impl Iterator<Item = usize> + 'a {
        unit.instructions
            .iter()
            .enumerate()
            .filter(|(_, instruction)| {
                instruction.op().field_store().is_some()
                    && self
                        .field_add_indices
                        .get(self.field_cache_index(instruction.cache_site_index()))
                        != quench_runtime::vm::NO_FIELD_ADD_SET
            })
            .map(|(pc, _)| pc)
    }
    /// Does `work` for `function`'s lane body (`LaneBodyWork`), whose direct callees
    /// `direct` gives; publishes a body whose code compiled while its proofs held. An `entry`
    /// (a caller PC) plans the body to start there, as a running loop enters it.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn body_work_in_lane(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        targets: &dyn Fn(u32, u32) -> Vec<CallTarget>,
        trips: &dyn Fn(u32, u32) -> Option<u64>,
        captures: &dyn Fn(Value) -> (usize, usize),
        direct: &dyn Fn(&Self) -> Vec<DirectCandidates>,
        work: LaneBodyWork<'_>,
        entry: Option<u32>,
    ) -> LaneBodyOutcome {
        // Without the JIT's routes (`jit_routes`) the body declines and the interpreter runs.
        match crate::jit_routes::jit() {
            Some(routes) => (routes.body)(
                self, program, function, targets, trips, captures, direct, work, entry,
            ),
            None => LaneBodyOutcome::Declined,
        }
    }
    /// `body_work_in_lane`'s route, which `jit_routes` installs.
    fn compile_body_work(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        targets: &dyn Fn(u32, u32) -> Vec<CallTarget>,
        trips: &dyn Fn(u32, u32) -> Option<u64>,
        captures: &dyn Fn(Value) -> (usize, usize),
        direct: &dyn Fn(&Self) -> Vec<DirectCandidates>,
        work: LaneBodyWork<'_>,
        entry: Option<u32>,
    ) -> LaneBodyOutcome {
        // A refusal noted while the body plans happened in this function (`quench_runtime::fallback`).
        let _focus = quench_runtime::fallback::focus(program, function, entry.unwrap_or(0));
        let (mut observed, mut looped, mut called, mut arrays) = (None, None, false, Vec::new());
        let caller;
        let mut pending = match work {
            LaneBodyWork::Start {
                generic,
                shrinks,
                observed: seen,
                looped: iterations,
                called: by_bodies,
                caller: view,
                arrays: sampled,
            } => {
                (observed, looped, called, caller, arrays) =
                    (seen, iterations, by_bodies, Some(view), sampled.to_vec());
                (
                    generic.to_vec(),
                    lane_unit::MAX_UNIT_INLINED_INSTRUCTIONS >> shrinks,
                )
            }
            LaneBodyWork::Poll(pending, view) => match self.body_poll_in_lane(program, pending) {
                Ok(outcome) => return outcome,
                Err(replan) => {
                    caller = Some(view);
                    replan
                }
            },
        };
        // A plan again after its code was too large starts at once, from the background
        // thread's result as from the calling thread's; code the thread compiled at once (or
        // the calling thread, without one) publishes at once.
        loop {
            let (generic, budget) = pending;
            // A function with an ahead-of-time body takes it where a first compile would.
            // One the image's body repaid the optimizing compile for (`LaneView::optimize_due`) compiles instead.
            if let Some(unit) = super::admission::ahead_unit(function)
                && !caller.is_some_and(|view| view.optimize_due())
                && let Some(published) =
                    self.install_ahead_body(unit, program, function, entry, &generic)
            {
                if let Some(view) = caller {
                    view.note_compile_level(
                        true,
                        super::ahead_images::ahead_quick_ir(
                            self.programs.tiers(),
                            program,
                            function,
                        ),
                    );
                }
                return LaneBodyOutcome::Published(published);
            }
            let direct = direct(self);
            let started = match self.start_lane_method(
                program,
                function,
                targets,
                trips,
                captures,
                &direct,
                &generic,
                budget,
                entry,
                (observed, looped),
                called,
                caller.expect("a started body names its view"),
                &arrays,
            ) {
                Ok(started) => started,
                Err(Unstarted::Installed(published)) => {
                    return LaneBodyOutcome::Published(published);
                }
                Err(Unstarted::Unpaid) => return LaneBodyOutcome::Unpaid,
                Err(Unstarted::Base) => return LaneBodyOutcome::Base,
                Err(Unstarted::Short) => return LaneBodyOutcome::Short,
                Err(Unstarted::Declined) => return LaneBodyOutcome::Declined,
            };
            // The plan's IR and lowering state, tens of megabytes for the largest bodies, are
            // gone; their pages go back instead of staying this thread's.
            quench_alloc::release_empty_pages();
            match self.body_poll_in_lane(program, Box::new(started)) {
                Ok(outcome) => return outcome,
                Err(replan) => pending = replan,
            }
        }
    }
    /// What a pending body's compile came to, or the feedback and budget to plan it again with
    /// where its code needed more memory than a body may take: half the inlining.
    fn body_poll_in_lane(
        &mut self,
        program: &ResidualProgram,
        pending: Box<dyn std::any::Any>,
    ) -> Result<LaneBodyOutcome, (Vec<LaneExit>, usize)> {
        let pending = crate::compiled::pending_lane(pending);
        if !pending.watch.is_published()
            || pending.plan.direct.iter().any(|callee| {
                callee
                    .method
                    .as_ref()
                    .is_some_and(|method| !method.is_published())
            })
        {
            return Ok(LaneBodyOutcome::Stale);
        }
        let key = pending.key;
        Ok(match pending.poll() {
            Err(pending) => LaneBodyOutcome::Compiling(pending),
            Ok(LaneCompile::Replan(generic, budget)) => {
                return Err((generic, budget / REPLAN_BUDGET_DIVISOR));
            }
            Ok(LaneCompile::Lowered(mut pending, lowered, ir, code)) => {
                self.programs.note_planned_lane_ir(pending.site, ir);
                // The facts it folds are subscribed from now on; what changed while it lowered
                // makes it stale here, as a change after this retires it.
                if !self.lowering_holds(program, &pending, &lowered) {
                    return Ok(LaneBodyOutcome::Stale);
                }
                pending.plan.lowered = lowered;
                let watch = pending.watch.clone();
                let (mut facts, _) = self.fact_watch();
                facts.hold_roots(&watch, pending.plan.lowered.region.stable.roots.clone());
                let watcher: Rc<dyn quench_runtime::code_dependencies::DependentCode> =
                    watch.clone();
                if !pending.plan.dependencies().subscribe(
                    &pending.plan.lowered.region.stable,
                    &watcher,
                    &mut facts,
                ) {
                    refuse(self, Refusal::Dependencies);
                    return Ok(LaneBodyOutcome::Declined);
                }
                let PendingLaneMethod { plan, .. } = *pending;
                plan.finish(&code.code, code.scalar, code.proven)
                    .and_then(|method| {
                        let (mut facts, programs) = self.fact_watch();
                        programs.publish_lane_method(method, &mut facts)
                    })
                    .inspect(|published| self.programs.note_installed_lane(key, published))
                    .map_or(LaneBodyOutcome::Declined, LaneBodyOutcome::Published)
            }
            Ok(LaneCompile::Done(method)) => method
                .and_then(|method| {
                    let (mut facts, programs) = self.fact_watch();
                    programs.publish_lane_method(method, &mut facts)
                })
                .inspect(|published| self.programs.note_installed_lane(key, published))
                .map_or(LaneBodyOutcome::Declined, LaneBodyOutcome::Published),
        })
    }
    /// Whether the VM answers now what `pending`'s plan took from it (`TakenFacts`): the facts
    /// its lowering asked, its global reads, field proofs and inlined frames' captures, and no
    /// method cache naming an atom `lowered` stores in place.
    fn lowering_holds(
        &mut self,
        program: &ResidualProgram,
        pending: &PendingLaneMethod,
        lowered: &lane_region::LoweredLane,
    ) -> bool {
        let (plan, taken) = (&pending.plan, &*pending.taken);
        // A construction's plan is asked of the callee it was planned for: its code tests the
        // callee, so another callee at the site only leaves.
        let construct = |function: u32, pc: u32| {
            taken
                .tables
                .construct_plans
                .get(&(function, pc))
                .and_then(|plan| {
                    crate::dispatch_fast::scalar_construct_plan(self, plan.callee.live()?)
                })
        };
        // A field's formed layout id (the view's own-field hint) is guarded where the code reads
        // it, so a hint that moved since only leaves: the fields compare without it.
        let unformed = |fields: &[Option<Vec<NativeFieldLoad>>]| {
            fields
                .iter()
                .map(|loads| {
                    loads.as_ref().map(|loads| {
                        loads
                            .iter()
                            .map(|load| NativeFieldLoad {
                                formed: None,
                                ..*load
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .collect::<Vec<_>>()
        };
        // A callee whose summary a withdrawal ended since the plan took it types a result the code no longer may.
        plan.direct
            .iter()
            .map(|callee| callee.summary().is_some())
            .eq(taken.callee_summaries.iter().copied())
            && FactTables::of(
                self,
                plan.function,
                &plan.unit,
                &plan.fields,
                &taken.global_reads,
                &construct,
            ) == taken.tables
            && self.global_reads_in_lane(program, plan.function, &plan.unit) == taken.global_reads
            && unformed(&self.unit_fields_in_lane(program, &plan.unit, &taken.left_at, None))
                == unformed(&plan.fields)
            && plan
                .unit
                .frames
                .iter()
                .map(|frame| {
                    frame
                        .target
                        .identity()
                        .map_or((0, 0), |callee| self.callee_capture_slots(callee))
                })
                .eq(taken.frame_captures.iter().copied())
            && lowered
                .region
                .stable
                .atoms
                .iter()
                .all(|atom| !self.method_cache_atoms.bits().contains(*atom as usize))
    }
    /// The scalar plan the construction at `pc` of `function` builds its receiver by: that of
    /// the one callee its site named (`dispatch_fast::scalar_construct_plan`).
    fn construct_plan_of(
        &self,
        targets: &dyn Fn(u32, u32) -> Vec<CallTarget>,
        function: u32,
        pc: u32,
    ) -> Option<ScalarConstructPlan> {
        targets(function, pc)
            .first()
            .and_then(|target| target.identity())
            .and_then(|callee| crate::dispatch_fast::scalar_construct_plan(self, callee))
    }
}
