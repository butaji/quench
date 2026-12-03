//! The lane-method and base-body entry points of a base body: the body's inlinable callees, its site facts and the lane method it installs.

use super::*;

#[path = "lane_methods/data.rs"]
mod data;
use self::data::*;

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
        // SAFETY: `base_region::function` links its code behind `entry_body`, of the lane body ABI.
        let entry = unsafe { std::mem::transmute::<*mut u8, BodyEntry>(memory.pointer()) };
        // `entry_rows` follows `entry_body` (`base_region::rows_entry_offset`).
        let rows = super::base_region::row_entries(
            memory.pointer().addr(),
            body.number_guards,
            body.uses_this,
        );
        Some(Self {
            dependencies: super::lane_compile::LaneDependencies::of(std::iter::empty(), &direct),
            stable: StableFacts {
                globals: body.stable,
                holders: body.holders,
                chains: body.chains,
                atoms: body.atoms,
                instanceofs: body.instanceofs,
                layouts: body.layouts,
                slots: body.slot_types,
                ..Default::default()
            },
            invalidation,
            _code: Some(memory),
            entry,
            recovery_space: crate::dispatch_fast::LaneRecoverySpace::inlined(&body.frames)
                .reaching(body.scratch),
            fault_poll: direct
                .iter()
                .any(|callee| callee.body.as_ref().is_some_and(|body| body.fault_poll)),
            names_shapes: body.names_shapes || !direct.is_empty(),
            exits: ExitTable::default(),
            scratch_width,
            framed: true,
            caller_registers: registers,
            frame_reach: body.scratch,
            amortizes: body.loops
                || body.covered
                    >= tiers.amortizing_instructions(crate::compiled::admission::Tier::Base)
                || !direct.is_empty(),
            direct,
            proven_calls: false,
            closed,
            _records: body.records,
            constructors: body.constructors,
            inlined: body.frames,
            scalar: None,
            rows,
            realm_bound,
            proven: None,
            summary: None,
            withdrawn: Default::default(),
        })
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
        let entry = Self::linked_entry(entry);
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

/// The facts of a program's sites that its code folds (`Vm::site_facts`).
pub(super) struct SiteFacts {
    pub(super) constructors: Vec<Option<Value>>,
    pub(super) presences: Vec<Option<quench_runtime::vm::in_presence::InPresence>>,
    pub(super) globals: Option<quench_runtime::vm::global_facts::GlobalReads>,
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

    /// The facts of the program's sites the code folds, where it `folds`: the constructors its
    /// `instanceof` rows name, its membership tests, and its global names' accesses, which read the
    /// global object's slots under its layout.
    fn site_facts(
        &mut self,
        folds: bool,
        program: &ResidualProgram,
        function: u32,
        (code, parameters): (&[WideInstruction], &[Value]),
        body: &quench_runtime::bytecode::Function,
    ) -> SiteFacts {
        if !folds {
            return SiteFacts {
                constructors: Vec::new(),
                presences: Vec::new(),
                globals: None,
            };
        }
        SiteFacts {
            constructors: self.instanceof_constructors(program, code, parameters),
            presences: self.membership_facts(code),
            globals: Some(self.global_table(
                program,
                function,
                &super::osr_compile::loop_unit(body),
                GlobalTable::Base,
            )),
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
        let _mark = quench_runtime::trace::CompileMark::begin("b-jit", "body", function, 0, || {
            program
                .function_get(function as usize)
                .map_or(0, |body| body.instructions().count())
        });
        // What the body's rows leave to helpers is noted at this function's instructions (`quench_runtime::fallback`).
        let _focus = quench_runtime::fallback::focus(program, function, 0);
        let Some(body) = program.function_get(function as usize) else {
            return LaneBodyOutcome::Declined;
        };
        let masks: Option<&std::rc::Rc<RegisterMasks>> =
            program.shared_register_root_masks(function);
        let code: Vec<_> = body.instructions().collect();
        // The region keeps the function's whole code (a function's span is all of it), which the rest reads back.
        let Some(region) =
            LoopRegion::of_function(code, self.programs.constants(self.active_program), masks)
        else {
            return LaneBodyOutcome::Declined;
        };
        let seen = observed(parameters);
        let callees = self.stitch_callees(program, function, region.instructions(), &direct(self));
        let invalidation = Invalidation::default();
        // Where the VM and the program run specialized, the code holds Stable facts: stores run in place for the atoms no method cache names, prototype-held reads fold.
        let folds = self.specialized && program.specialized;
        let SiteFacts {
            constructors,
            presences,
            globals,
        } = self.site_facts(
            folds,
            program,
            function,
            (region.instructions(), parameters),
            body,
        );
        let classes = self.class_prototypes(program, function, region.instructions(), parameters);
        let reads = |site: u16| self.native_field_read_descriptors(site);
        let instanceofs = |pc: usize| {
            constructors
                .get(pc)
                .copied()
                .flatten()
                .and_then(|constructor| {
                    self.instanceof_fact(constructor)
                        .map(|fact| (constructor, fact))
                })
        };
        let adds = |site: u16, atom, chained| self.native_field_add(site, atom, chained);
        let names = |site: u16, atom| self.native_function_name(site, atom);
        let fields = |site: u16| self.field_cache_filled(site);
        let known = Known {
            program,
            stitch: &self.programs.tiers().stitch,
            stores: folds.then(|| self.method_cache_atoms.bits()),
            reads: folds.then_some(&reads as &dyn Fn(u16) -> Vec<NativeFieldLoad>),
            adds: folds.then_some(
                &adds
                    as &dyn Fn(
                        u16,
                        quench_runtime::bytecode::Atom,
                        bool,
                    )
                        -> Option<quench_runtime::staged::add_plan::AddSite>,
            ),
            names: folds.then_some(
                &names
                    as &dyn Fn(
                        u16,
                        quench_runtime::bytecode::Atom,
                    )
                        -> Option<(quench_runtime::staged::add_plan::Transition, u64)>,
            ),
            invalidation: Some(invalidation.address()),
            constants: self.programs.constants(self.active_program),
            typeof_names: &self.typeof_names,
            instanceofs: folds
                .then_some(&instanceofs as &dyn Fn(usize) -> Option<(Value, InstanceofFact)>),
            presences: folds.then_some(presences.as_slice()),
            fields: folds.then_some(&fields as &dyn Fn(u16) -> bool),
            globals: globals.as_ref(),
            classes: if folds { classes.as_slice() } else { &[] },
            shapes: &[],
        };
        let speculated = widened(generic);
        // The typed kind each element record observed (`dispatch_fast::typed_element_kind`), from the region's header.
        let typed: Vec<_> = self
            .programs
            .views_in_lane(self.active_program)
            .and_then(|views| views.get(function as usize))
            .and_then(quench_runtime::vm::program_store::derived_lane_view)
            .map(|view| {
                (region.header as usize..=region.backedge as usize)
                    .map(|pc| crate::dispatch_fast::typed_element_kind(view, pc))
                    .collect()
            })
            .unwrap_or_default();
        let spec = BodySpec {
            function,
            registers: body.registers,
            known,
            realm: Some(self.realm_proof()),
            widened: &speculated,
            seen: &seen,
            kinds: &[],
            typed: &typed,
        };
        // SAFETY: the callees' views and entry cells outlive the body that owns them (`DirectCallee`).
        let Ok(built) =
            (unsafe { build_body(&region, &spec, &callees, super::process_lane_helpers()) })
        else {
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

    /// The prototypes `function`'s class-typed parameters enter with (`DeclaredTypes::parameter_classes`), each resolved
    /// from the value the entry observed in its register (`class_prototype_of`), with the named reads `code` makes of it.
    fn class_prototypes(
        &self,
        program: &ResidualProgram,
        function: u32,
        code: &[WideInstruction],
        parameters: &[Value],
    ) -> Vec<ClassProto> {
        let (Some(declared), Some(body)) = (
            program.declared_types.as_deref(),
            program.function_get(function as usize),
        ) else {
            return Vec::new();
        };
        let Some(start) = body.source_span.map(|span| span.start) else {
            return Vec::new();
        };
        declared
            .parameter_classes
            .iter()
            .filter(|entry| entry.function == start)
            .filter_map(|entry| {
                let register =
                    super::region_facts::parameter_register(body, usize::from(entry.parameter))?;
                let value = *parameters.get(usize::from(register))?;
                self.class_prototype_of(program, code, (register, value), entry.class)
            })
            .collect()
    }

    /// The class prototype the instance `value` in `register` enters with, where it is a direct object whose prototype's
    /// `constructor` is the class constructor (`is_class_constructor`) whose source span starts at `class`. Its members are
    /// the prototype's own data values of the names `code` reads of the register that the instance does not own (its exact
    /// shape holds no such name, else the prototype's value would not be the read's). Which prototype is a choice of what to
    /// fold: the entry checks the receiver's exact shape and link.
    fn class_prototype_of(
        &self,
        program: &ResidualProgram,
        code: &[WideInstruction],
        (register, instance): (Register, Value),
        class: u32,
    ) -> Option<ClassProto> {
        instance.direct_object_index()?;
        let receiver = self.object_data(instance)?;
        let shape = receiver.exact_shape();
        let link = receiver.proto_link();
        let prototype = Value::direct_object(link.object_record_id()?);
        let data = self.object_data(prototype)?;
        let slot = self.shape_slot(data.shape(), self.lookup_atom("constructor")?)?;
        let constructor = self.heap_reads().property_get(data, slot)?;
        let Some(quench_runtime::tier_surface::FunctionRecord {
            kind: quench_runtime::tier_surface::FunctionKind::User(_, index),
            ..
        }) = self.function_record(constructor)
        else {
            return None;
        };
        let body = program.function_get(*index as usize)?;
        if !body.is_class_constructor || body.source_span.map(|span| span.start) != Some(class) {
            return None;
        }
        Some(ClassProto {
            register,
            shape,
            link: link.bits(),
            holder: data.exact_shape(),
            members: self.folded_members(code, register, shape, prototype),
        })
    }

    /// The prototype's own data values of the names `code` reads of `register` that the instance's exact `shape` does not
    /// hold, each with its value's bits.
    fn folded_members(
        &self,
        code: &[WideInstruction],
        register: Register,
        shape: u32,
        prototype: Value,
    ) -> Vec<(Atom, u64)> {
        code.iter()
            .filter_map(|instruction| match instruction.field_lookup()? {
                FieldLookup::Atom { atom, base, .. } if base.register_index() == Some(register) => {
                    Some(atom)
                }
                _ => None,
            })
            .filter(|atom| self.shape_slot(shape, *atom).is_none())
            .filter_map(|atom| Some((atom, self.own_data_bits(prototype, atom)?)))
            .collect()
    }
}
