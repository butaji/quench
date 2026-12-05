//! The lane-method and base-body entry points of a base body: the body's inlinable callees, its site facts and the lane method it installs.

use super::*;

#[path = "lane_methods/data.rs"]
mod data;
use self::data::*;

#[path = "lane_methods/folds.rs"]
mod folds;
use self::folds::*;

#[quench_macros::ext(LaneMethodOps2)]
impl LaneMethod {
    /// The lane body `body`'s code makes of `function`, published to executable memory. It names
    /// no slots, and shapes only in its inline-cache rows, which a compaction retires
    /// (`names_shapes`), so otherwise it depends on nothing but its own entry guards, the callees it calls
    /// by their entries (`direct`, which it owns, and whose records it keeps) and its Stable facts
    /// (the globals that hold the callees it inlines, the atoms its stores hold unnamed by method
    /// caches and the values its folded reads hold of prototypes), whose change retires it and
    /// sets `invalidation`: the word its rows read, whose address its code names.
    fn of_base_body(
        tiers: &Tiers,
        body: Body,
        function: u32,
        registers: u16,
        direct: Box<[DirectCallee]>,
        (closed, realm_bound): (bool, bool),
        invalidation: Invalidation,
    ) -> Option<Self> {
        // Each inlined callee's registers are the frame slots from the caller's end (`Frame::base`).
        let scratch_width = window_width(&body.frames, registers);
        let memory = Self::publish_body_code(&body, function)?;
        // SAFETY: `base_region::function` links its code behind `entry_body`, of the lane body ABI.
        let entry = unsafe { std::mem::transmute::<*mut u8, BodyEntry>(memory.pointer()) };
        // `entry_rows` follows `entry_body` (`base_region::rows_entry_offset`).
        let rows = super::base_region::row_entries(
            memory.pointer().addr(),
            body.number_guards,
            body.uses_this,
        );
        let method = Self {
            _code: Some(memory),
            rows,
            scratch_width,
            ..Self::bare_entry(entry, registers, body.scratch, invalidation)
        };
        Some(
            method
                .with_callees(tiers, &body, direct, (closed, realm_bound))
                .with_body(body),
        )
    }

    /// The code memory of `body`, published for `function`, dumped to the native dump directory where one is set.
    fn publish_body_code(body: &Body, function: u32) -> Option<CodeMemory> {
        let memory = super::code_heap::publishing("b-jit-body", function as usize, || {
            CodeMemory::new(&body.code)
        })?;
        if let Some(directory) = native_dump_directory() {
            dump_native_code(
                directory,
                DumpSite::Body {
                    function,
                    scalar: None,
                },
                &memory,
                "",
            );
        }
        Some(memory)
    }

    /// `self` with the callees `direct` the body calls by their entries: the dependencies they subscribe, the entry costs
    /// they make the body pay for (`amortizes`), and whether their faults poll.
    fn with_callees(
        mut self,
        tiers: &Tiers,
        body: &Body,
        direct: Box<[DirectCallee]>,
        (closed, realm_bound): (bool, bool),
    ) -> Self {
        self.dependencies = super::lane_compile::LaneDependencies::of(std::iter::empty(), &direct);
        self.fault_poll = direct
            .iter()
            .any(|callee| callee.body.as_ref().is_some_and(|body| body.fault_poll));
        self.names_shapes = body.names_shapes || !direct.is_empty();
        self.amortizes = body.loops
            || body.covered
                >= tiers.amortizing_instructions(crate::compiled::admission::Tier::Base)
            || !direct.is_empty();
        self.direct = direct;
        self.closed = closed;
        self.realm_bound = realm_bound;
        self
    }

    /// `self` with the frames `body` inlines and the Stable facts, records and constructors it holds: the recovery room of
    /// its inlined frames reaches the scratch its rows name (`LaneRecoverySpace::reaching`).
    fn with_body(mut self, body: Body) -> Self {
        self.recovery_space =
            crate::dispatch_fast::LaneRecoverySpace::inlined(&body.frames).reaching(body.scratch);
        self.frame_reach = body.scratch;
        self.stable = StableFacts {
            globals: body.stable,
            holders: body.holders,
            chains: body.chains,
            atoms: body.atoms,
            instanceofs: body.instanceofs,
            layouts: body.layouts,
            slots: body.slot_types,
            ..Default::default()
        };
        self._records = body.records;
        self.constructors = body.constructors;
        self.inlined = body.frames;
        self
    }
}

#[quench_macros::ext(LaneMethodOps3)]
impl LaneMethod {
    /// The base body of an AOT image the system linker placed at `entry` (`aot_image::object`), of
    /// the lane body ABI as a b-jit body's (`base_region::function`), for a function of `registers`
    /// registers whose rows reach `scratch` past them. It inlines nothing and folds no Stable fact;
    /// its proven calls read the image's records (`BoundCalls`), and `invalidation` is the image's word.
    pub(crate) fn of_linked_base(
        entry: usize,
        registers: u16,
        scratch: usize,
        invalidation: Invalidation,
    ) -> Self {
        Self::bare_entry(Self::linked_entry(entry), registers, scratch, invalidation)
    }

    /// A lane method that runs `entry` with no code of its own, no callees and no Stable facts: the base every base body
    /// is built over (`LaneMethod::of_base_body`), whose fields it then sets.
    fn bare_entry(
        entry: BodyEntry,
        registers: u16,
        scratch: usize,
        invalidation: Invalidation,
    ) -> Self {
        Self {
            dependencies: super::lane_compile::LaneDependencies::of(std::iter::empty(), &[]),
            stable: StableFacts::default(),
            invalidation,
            _code: None,
            entry,
            recovery_space: crate::dispatch_fast::LaneRecoverySpace::inlined(&[]).reaching(scratch),
            fault_poll: false,
            names_shapes: false,
            exits: ExitTable::default(),
            scratch_width: 0,
            framed: true,
            caller_registers: registers,
            frame_reach: scratch,
            amortizes: true,
            direct: Box::new([]),
            proven_calls: false,
            closed: false,
            _records: Vec::new(),
            constructors: Box::default(),
            inlined: Vec::new(),
            scalar: None,
            rows: None,
            realm_bound: false,
            proven: None,
            summary: None,
            withdrawn: Default::default(),
        }
    }

    /// The lane body entry of a base body placed behind `entry_body` in the object image.
    fn linked_entry(entry: usize) -> BodyEntry {
        // SAFETY: the object linker places the base body behind `entry_body`, of the lane body ABI.
        unsafe { std::mem::transmute::<usize, BodyEntry>(entry) }
    }
}

#[quench_macros::ext(CompiledBaseBodyVm)]
impl Vm {
    /// The body of `function`, which a call site recorded `callee` running, where a body may inline it:
    /// its realm is the active one, so its rows run under the globals the caller's do (the fold is
    /// refused otherwise), and the inlining body proves that realm active at its entry (`RealmProof`).
    fn inlinable_callee(
        &self,
        program: &ResidualProgram,
        callee: Value,
        function: u32,
    ) -> Option<InlineBody> {
        self.same_realm_user_target(callee)?;
        InlineBody::of(
            program.function_get(function as usize)?,
            program.shared_register_root_masks(function),
            self.programs.constants(self.active_program),
        )
    }

    /// The callees `candidates` (the callees each call site of `code`, the function's, reached, by
    /// PC) a stitch calls by their entries or inlines, and the Stable fact that holds each one's
    /// callee register (`Vm::stable_callees`).
    pub(crate) fn stitch_callees(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        code: &[WideInstruction],
        candidates: &[DirectCandidates],
    ) -> Callees {
        let stable = self.stable_callees(
            program,
            function,
            code,
            &Callees::recorded(code, candidates),
        );
        let natives = self.native_callees(program, function, code);
        // An arrow inlines as any callee does, unless it reads `this`: its lexical `this` is no receiver a site binds
        // (`inline::Refused::Receiver`), and a leave inside it makes its activation with its lexical `this` (`call_this_in_lane`).
        let inline_body = |callee: &DirectCallee| {
            self.inlinable_callee(program, callee.callee, callee.target.function)
        };
        Callees::of(code, candidates, &inline_body, stable, natives)
    }

    /// The realm a stitch finds its inlined callees in: the active one, which its entry proves active.
    pub(crate) fn realm_proof(&self) -> RealmProof {
        RealmProof {
            offset: u64::from(Self::realm_globals_offset().unsigned_abs()),
            global: self.realm.globals.to_bits(),
        }
    }

    /// Publishes the built body of `function` once its entry pays, binding the callees it names to `caller`.
    fn publish_base_body(
        &mut self,
        built: Body,
        (function, registers): (u32, u16),
        callees: Callees,
        (code, invalidation): (&[WideInstruction], Invalidation),
        caller: &crate::dispatch_fast::LaneView,
    ) -> LaneBodyOutcome {
        let closed = callees.closed(code, |pc| {
            crate::dispatch_fast::site_targets_in_lane(self, caller, pc as u32).is_empty()
        });
        // A body proves its realm at entry (`base_region::function::assemble`); its inlined callees are that
        // realm's (`inlinable_callee`), and so must its direct ones be for a realm switch to leave it standing.
        let realm_bound = callees
            .owned
            .iter()
            .all(|callee| self.same_realm_user_target(callee.callee).is_some());
        let Some(mut method) = LaneMethod::of_base_body(
            self.programs.tiers(),
            built,
            function,
            registers,
            callees.owned,
            (closed, realm_bound),
            invalidation,
        ) else {
            return LaneBodyOutcome::Declined;
        };
        method.exits = ExitTable::of_code(code);
        // A body native callers call by its entry (`bind_callees`) pays for itself whatever its
        // length, as a Cranelift body does (`start_lane_method`).
        if !method.amortizes_entry() && !caller.called_by_bodies() {
            refuse(self, Refusal::NotAmortized);
            return LaneBodyOutcome::Short;
        }
        bind_callees(&method.direct, caller);
        self.publish_lane_method_outcome(method)
    }

    fn publish_lane_method_outcome(&mut self, method: LaneMethod) -> LaneBodyOutcome {
        {
            let (mut facts, programs) = self.fact_watch();
            programs.publish_lane_method(method, &mut facts)
        }
        .map_or(LaneBodyOutcome::Declined, LaneBodyOutcome::Published)
    }

    /// `function`'s body for lane activations under `--b-jit`: what `parameters` (the entry's)
    /// showed and the places a predecessor left at (`generic`) specialize its rows, and `direct`
    /// (the callees each call site reached) its calls. Declined where the function has no row to
    /// run first, or is too short for its entry to pay (`amortizes_entry`).
    /// The unit `base_body_work` compiles `function` as, or the outcome the gate gives where it
    /// declines (`admission::specialize`): not covered, too short to repay its entry (refused as
    /// `NotAmortized`), or indexing a typed parameter.
    pub(crate) fn base_unit_or_outcome(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        parameters: &[Value],
        caller: &crate::dispatch_fast::LaneView,
    ) -> Result<super::admission::CompiledUnit, LaneBodyOutcome> {
        // An execution-only build (no `jit`) runs no stencil tier.
        #[cfg(not(feature = "jit"))]
        {
            let _ = (program, function, parameters, caller);
            return Err(LaneBodyOutcome::Declined);
        }
        #[cfg(feature = "jit")]
        self.base_unit_or_outcome_compiled(program, function, parameters, caller)
    }

    /// The admission facts of the Base-tier unit of `body`, whose instructions are `code`.
    #[cfg(feature = "jit")]
    fn base_unit_facts(
        &self,
        body: &quench_runtime::bytecode::Function,
        code: &[quench_runtime::bytecode::WideInstruction],
        parameters: &[Value],
        caller: &crate::dispatch_fast::LaneView,
    ) -> super::admission::UnitFacts {
        super::admission::UnitFacts {
            covers: super::base_region::covers(code),
            amortizes: super::body_may_amortize(
                self.programs.tiers(),
                body,
                crate::compiled::admission::Tier::Base,
            ),
            called_by_bodies: caller.called_by_bodies(),
            indexes_typed: indexes_typed_parameter(code, |register| {
                parameters
                    .get(usize::from(register))
                    .is_some_and(|value| self.is_typed_array(*value))
            }),
            ..Default::default()
        }
    }

    #[cfg(feature = "jit")]
    // HAND-WRITTEN [branches per tier]
    // Why: branches on the Base tier admission facts to compile or decline the lane body, outside the tier model.
    // Delete by: route the Base tier admission through the tier model pick, so this function only forwards the decision it gets.
    fn base_unit_or_outcome_compiled(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        parameters: &[Value],
        caller: &crate::dispatch_fast::LaneView,
    ) -> Result<super::admission::CompiledUnit, LaneBodyOutcome> {
        let Some(body) = program.function_get(function as usize) else {
            return Err(LaneBodyOutcome::Declined);
        };
        let code: Vec<_> = body.instructions().collect();
        let facts = self.base_unit_facts(body, &code, parameters, caller);
        match super::admission::specialize(super::admission::UnitRequest {
            kind: super::admission::UnitKind::Base,
            facts,
        }) {
            super::admission::Decision::Compile(unit) => Ok(unit),
            super::admission::Decision::Short => {
                refuse(self, Refusal::NotAmortized);
                Err(LaneBodyOutcome::Short)
            }
            super::admission::Decision::Declined => Err(LaneBodyOutcome::Declined),
            super::admission::Decision::Unpaid | super::admission::Decision::Base => {
                unreachable!("a stencil body's gate decides only Short or Declined")
            }
        }
    }

    /// `base_body_work` for `function`, whose `unit` the gate cleared (`base_unit_or_outcome`).
    pub(crate) fn base_body_work(
        &mut self,
        unit: super::admission::CompiledUnit,
        program: &ResidualProgram,
        function: u32,
        generic: &[LaneExit],
        parameters: &[Value],
        caller: &crate::dispatch_fast::LaneView,
        direct: &dyn Fn(&Self) -> Vec<DirectCandidates>,
    ) -> LaneBodyOutcome {
        // An execution-only build (no `jit`) stitches no stencil body.
        #[cfg(not(feature = "jit"))]
        {
            let _ = (unit, program, function, generic, parameters, caller, direct);
            return LaneBodyOutcome::Declined;
        }
        #[cfg(feature = "jit")]
        self.base_body_work_compiled(unit, program, function, generic, parameters, caller, direct)
    }

    /// The trace mark of `function`'s body compile, which lives until the body is published or declined.
    #[cfg(feature = "jit")]
    fn body_compile_mark(
        program: &ResidualProgram,
        function: u32,
    ) -> quench_runtime::trace::CompileMark {
        quench_runtime::trace::CompileMark::begin("b-jit", "body", function, 0, || {
            program
                .function_get(function as usize)
                .map_or(0, |body| body.instructions().count())
        })
    }

    /// The loop region spanning all of `function`'s code, with the masks of its shared register roots, which the rest of the
    /// body reads back (the function's span is all of its code).
    #[cfg(feature = "jit")]
    fn body_region<'p>(
        &self,
        program: &'p ResidualProgram,
        function: u32,
    ) -> Option<(&'p quench_runtime::bytecode::Function, LoopRegion)> {
        let body = program.function_get(function as usize)?;
        let masks: Option<&std::rc::Rc<RegisterMasks>> =
            program.shared_register_root_masks(function);
        let code: Vec<_> = body.instructions().collect();
        let region =
            LoopRegion::of_function(code, self.programs.constants(self.active_program), masks)?;
        Some((body, region))
    }

    #[cfg(feature = "jit")]
    fn base_body_work_compiled(
        &mut self,
        unit: super::admission::CompiledUnit,
        program: &ResidualProgram,
        function: u32,
        generic: &[LaneExit],
        parameters: &[Value],
        caller: &crate::dispatch_fast::LaneView,
        direct: &dyn Fn(&Self) -> Vec<DirectCandidates>,
    ) -> LaneBodyOutcome {
        let _ = unit;
        let _mark = Self::body_compile_mark(program, function);
        // What the body's rows leave to helpers is noted at this function's instructions (`quench_runtime::fallback`).
        let _focus = quench_runtime::fallback::focus(program, function, 0);
        let Some((body, region)) = self.body_region(program, function) else {
            return LaneBodyOutcome::Declined;
        };
        let callees = self.stitch_callees(program, function, region.instructions(), &direct(self));
        let invalidation = Invalidation::default();
        let Ok(built) = self.build_region_body(
            program,
            (function, body),
            &region,
            &callees,
            (generic, parameters),
            &invalidation,
        ) else {
            return LaneBodyOutcome::Declined;
        };
        self.publish_base_body(
            built,
            (function, body.registers),
            callees,
            (region.instructions(), invalidation),
            caller,
        )
    }

    /// The body of `region`, the loop region of `function`'s `body`, built over `callees` and the facts its code folds
    /// (`site_facts`, `class_prototypes`), where the code `folds` them under the invalidation word `invalidation`.
    #[cfg(feature = "jit")]
    fn build_region_body(
        &mut self,
        program: &ResidualProgram,
        (function, body): (u32, &quench_runtime::bytecode::Function),
        region: &LoopRegion,
        callees: &Callees,
        (generic, parameters): (&[LaneExit], &[Value]),
        invalidation: &Invalidation,
    ) -> Result<Body, String> {
        // Where the VM and the program run specialized, the code holds Stable facts: stores run in place for the atoms no method cache names, prototype-held reads fold.
        let folds = self.specialized && program.specialized;
        let sites = self.site_facts(
            folds,
            program,
            function,
            (region.instructions(), parameters),
            body,
        );
        let classes = self.class_prototypes(program, function, region.instructions(), parameters);
        self.with_fold_hooks(program, folds, &sites, &classes, invalidation, |known| {
            let spec = BodySpec {
                function,
                registers: body.registers,
                known,
                realm: Some(self.realm_proof()),
                widened: &widened(generic),
                seen: &observed(parameters),
                kinds: &[],
                typed: &self.typed_element_kinds(function, region),
            };
            // SAFETY: the callees' views and entry cells outlive the body that owns them (`DirectCallee`).
            unsafe { build_body(region, &spec, callees, super::process_lane_helpers()) }
        })
    }
}
