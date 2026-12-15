//! The lane-method and base-body entry points of a base body: the body's inlinable callees, its site facts and the lane method it installs.

use super::*;
use crate::compiled::entry_cell::RowEntries;
use quench_runtime::vm::engine_types::EntryFacts;

#[path = "lane_methods/data.rs"]
mod data;
use self::data::*;

#[path = "lane_methods/class_protos.rs"]
mod class_protos;
use self::class_protos::*;

#[cfg(feature = "jit")]
#[path = "lane_methods/folded.rs"]
mod folded;
#[cfg(feature = "jit")]
use self::folded::*;

#[path = "lane_methods/keyed.rs"]
mod keyed;
use self::keyed::*;
use self::keyed::Slot;
use crate::compiled::base_region::arg_facts::ArgFacts;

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
        entry: EntryFacts,
        view: &crate::compiled::lane_interface::LaneView,
    ) -> Option<Self> {
        let placed = place_base_body(function, &body)?;
        let amortizes = base_amortizes(tiers, &body, &direct, view);
        Some(base_lane_method(
            body,
            placed,
            registers,
            direct,
            amortizes,
            (closed, realm_bound),
            invalidation,
            entry,
        ))
    }
}

/// The lane method of a base body placed as `placed`: its folded Stable facts, its entry and its calls.
fn base_lane_method(
    mut body: Body,
    placed: (CodeMemory, BodyEntry, Option<RowEntries>),
    registers: u16,
    direct: Box<[DirectCallee]>,
    amortizes: bool,
    (closed, realm_bound): (bool, bool),
    invalidation: Invalidation,
    entry_facts: EntryFacts,
) -> LaneMethod {
    let (memory, entry, rows) = placed;
    LaneMethod {
        entry_facts,
        dependencies: super::lane_compile::LaneDependencies::of(std::iter::empty(), &direct),
        stable: body.take_stable(),
        invalidation,
        _code: Some(memory),
        entry,
        resumes: body.resumes,
        recovery_space: crate::compiled::lane_interface::recovery_space_reaching(crate::compiled::lane_interface::recovery_space_inlined(&body.frames), body.scratch),
        fault_poll: base_fault_poll(&direct),
        names_shapes: body.names_shapes || !direct.is_empty(),
        exits: ExitTable::default(),
        scratch_width: window_width(&body.frames, registers),
        framed: true,
        caller_registers: registers,
        frame_reach: body.scratch,
        amortizes,
        calls: quench_runtime::vm::engine_types::BodyCalls::of(direct, false),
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
    }
}

/// `body`'s code placed as executable memory for `function` (dumped where native code is dumped), with its lane entry
/// and its row entries.
fn place_base_body(
    function: u32,
    body: &Body,
) -> Option<(CodeMemory, BodyEntry, Option<RowEntries>)> {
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
            &body.rows,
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
    Some((memory, entry, rows))
}

/// Whether a base body of `body` pays for its entry: the bytecodes it covers and its loops run per
/// entry, as the lane measured them at `view`, repay it, or it makes direct calls.
fn base_amortizes(
    tiers: &Tiers,
    body: &Body,
    direct: &[DirectCallee],
    view: &crate::compiled::lane_interface::LaneView,
) -> bool {
    crate::compiled::lane_facts::EntryWork {
        loop_work: crate::compiled::lane_facts::LoopWork::of_code(body.loops).measured_at(view),
        calls: !direct.is_empty(),
        length: body.covered,
    }
    .amortizes(tiers, crate::compiled::admission::Tier::Base)
}

/// Whether any direct callee of a base body is a body that polls by fault.
fn base_fault_poll(direct: &[DirectCallee]) -> bool {
    direct
        .iter()
        .any(|callee| callee.body.as_ref().is_some_and(|body| body.fault_poll))
}

#[quench_macros::ext(LaneMethodOps3)]
impl LaneMethod {
    /// The base body of an AOT image the system linker placed at `entry` (`aot_image::object`), of
    /// the lane body ABI as a b-jit body's (`base_region::function`), for a function of `registers`
    /// registers whose rows reach `scratch` past them. It inlines nothing and folds no Stable fact;
    /// its proven calls read the image's records (`BoundCalls`), and `invalidation` is the image's word.
    pub fn of_linked_base(
        entry: usize,
        registers: u16,
        scratch: usize,
        invalidation: Invalidation,
    ) -> Self {
        let entry = Self::linked_entry(entry);
        Self {
            entry_facts: EntryFacts::of(true),
            dependencies: super::lane_compile::LaneDependencies::of(std::iter::empty(), &[]),
            stable: StableFacts::default(),
            invalidation,
            _code: None,
            entry,
            resumes: crate::compiled::base_region::ResumeTable::empty(),
            recovery_space: crate::compiled::lane_interface::recovery_space_reaching(crate::compiled::lane_interface::recovery_space_inlined(&[]), scratch),
            fault_poll: false,
            names_shapes: false,
            exits: ExitTable::default(),
            scratch_width: 0,
            framed: true,
            caller_registers: registers,
            frame_reach: scratch,
            amortizes: true,
            calls: quench_runtime::vm::engine_types::BodyCalls::None,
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
    /// The feedback owners (`SpecializedRegion::site_owner`) of the PCs of `function`'s view, which a body's plan
    /// subscribes to.
    fn site_owners(&self, function: u32, pcs: std::ops::RangeInclusive<usize>) -> Box<[u32]> {
        self.programs
            .views_in_lane(self.active.program)
            .and_then(|views| views.get(function as usize))
            .and_then(quench_runtime::vm::program_store::derived_lane_view)
            .map(|view| {
                // SAFETY: the view's first record is its own region's, and every PC of the region is one of its records.
                pcs.map(|pc| unsafe {
                    quench_runtime::vm::engine_types::SpecializedRegion::site_owner(
                        view.records.base(),
                        pc,
                    )
                })
                .collect()
            })
            .unwrap_or_default()
    }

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
        let body = program.function_get(function as usize)?;
        // The callee's feedback as its own region reads it (`region_operand_specializations`), and the owners of its sites.
        let pcs = 0..=body.instructions().count().saturating_sub(1);
        let feedback = Feedback {
            kinds: crate::compiled::lane_interface::region_operand_specializations(
                self,
                self.active.program,
                function,
                pcs.clone(),
            )
            .into(),
            sites: self.site_owners(function, pcs),
        };
        InlineBody::of(
            body,
            program.shared_register_root_masks(function),
            self.programs.constants(self.active.program),
            feedback,
        )
    }

    /// The callees `candidates` (the callees each call site of `code`, the function's, reached, by
    /// PC) a stitch calls by their entries or inlines, and the Stable fact that holds each one's
    /// callee register (`Vm::callee_facts`).
    pub fn stitch_callees(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        code: &[WideInstruction],
        candidates: &[DirectCandidates],
    ) -> Callees {
        let (stable, natives) = self.callee_facts(program, function, code, candidates);
        // An arrow inlines as any callee does, unless it reads `this`: its lexical `this` is no receiver a site binds
        // (`inline::Refused::Receiver`), and a leave inside it makes its activation with its lexical `this` (`call_this_in_lane`).
        let inline_body = |callee: &DirectCallee| {
            self.inlinable_callee(program, callee.callee, callee.target.function)
        };
        Callees::of(code, candidates, &inline_body, stable, natives)
    }

    /// The realm a stitch finds its inlined callees in: the active one, which its entry proves active.
    pub fn realm_proof(&self) -> RealmProof {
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

    /// Publishes the built body of `function`, compiled for the argument facts `key`, once its entry pays, binding the
    /// callees it names to `caller` (the view of `function`). Its keyed callees and demands are adopted once it publishes.
    fn publish_base_body(
        &mut self,
        built: Body,
        (function, registers, key): (u32, u16, ArgFacts),
        mut callees: Callees,
        (code, invalidation): (&[WideInstruction], Invalidation),
        caller: &crate::compiled::lane_interface::LaneView,
        entry: EntryFacts,
    ) -> LaneBodyOutcome {
        let closed = callees.closed(code, |pc| {
            crate::compiled::lane_interface::site_targets_in_lane(self, caller, pc as u32).is_empty()
        });
        // A body proves its realm at entry (`base_region::function::assemble`); its inlined callees are that
        // realm's (`inlinable_callee`), and so must its direct ones be for a realm switch to leave it standing.
        let realm_bound = callees
            .owned
            .iter()
            .all(|callee| self.same_realm_user_target(callee.callee).is_some());
        let keyed = std::mem::take(&mut callees.keyed);
        let Some(method) = LaneMethod::of_base_body(
            self.programs.tiers(),
            built,
            function,
            registers,
            callees.owned,
            (closed, realm_bound),
            invalidation,
            entry,
            caller,
        ) else {
            return LaneBodyOutcome::Declined;
        };
        let outcome = self.install_base_method(method, code, caller, Slot::of(key));
        if matches!(outcome, LaneBodyOutcome::Published(_)) {
            adopt_keyed(caller, keyed);
        }
        outcome
    }

    fn install_base_method(
        &mut self,
        mut method: LaneMethod,
        code: &[WideInstruction],
        caller: &crate::compiled::lane_interface::LaneView,
        slot: Slot,
    ) -> LaneBodyOutcome {
        // A body native callers call by its entry (`bind_callees`) pays for itself whatever its
        // length, as a Cranelift body does (`start_lane_method`).
        if !method.amortizes_entry() && !caller.called_by_bodies() {
            refuse(self, Refusal::NotAmortized);
            return LaneBodyOutcome::Short;
        }
        // Recovery uses the exit word itself. Only the trace reads per-PC descriptions.
        if self.programs.js_jit_diagnostics_enabled() {
            method.exits = ExitTable::of_code(code);
        }
        bind_callees(method.calls.callees(), caller);
        match slot {
            Slot::Generic => self.publish_lane_method_outcome(method),
            Slot::Keyed(key) => self.publish_keyed_outcome(method, caller, key),
        }
    }

    fn publish_lane_method_outcome(&mut self, method: LaneMethod) -> LaneBodyOutcome {
        {
            let (mut facts, programs) = self.fact_watch();
            programs.publish_lane_method(method, &mut facts)
        }
        .map_or(LaneBodyOutcome::Declined, LaneBodyOutcome::Published)
    }

    /// Publishes `method` as the keyed body of `key` on `caller`'s view (`LaneView::publish_keyed`).
    fn publish_keyed_outcome(
        &mut self,
        method: LaneMethod,
        caller: &crate::compiled::lane_interface::LaneView,
        key: ArgFacts,
    ) -> LaneBodyOutcome {
        match self.publish_lane_method_outcome(method) {
            LaneBodyOutcome::Published(published) if publish_keyed(caller, key, published.clone()) => {
                LaneBodyOutcome::Published(published)
            }
            _ => LaneBodyOutcome::Declined,
        }
    }

    /// Admit the same decoded instructions that the region will own.
    #[cfg(feature = "jit")]
    fn admit_base_body(
        &self,
        body: &quench_runtime::bytecode::Function,
        code: &[quench_runtime::bytecode::WideInstruction],
        parameters: &[Value],
        caller: &crate::compiled::lane_interface::LaneView,
    ) -> Result<(), LaneBodyOutcome> {
        let facts = super::admission::UnitFacts {
            covers: super::base_region::covers(code),
            amortizes: super::body_may_amortize(
                self.programs.tiers(),
                body,
                crate::compiled::admission::Tier::Base,
                code.iter().copied(),
            ),
            called_by_bodies: caller.called_by_bodies(),
            indexes_typed: indexes_typed_parameter(code, |register| {
                parameters
                    .get(usize::from(register))
                    .is_some_and(|value| self.is_typed_array(*value))
            }),
            ..Default::default()
        };
        let request = super::admission::UnitRequest {
            kind: super::admission::UnitKind::Base,
            facts,
        };
        match super::admission::specialize(request) {
            super::admission::Decision::Compile(_) => Ok(()),
            super::admission::Decision::Short => {
                refuse(self, Refusal::NotAmortized);
                Err(LaneBodyOutcome::Short)
            }
            super::admission::Decision::Declined => Err(LaneBodyOutcome::Declined),
        }
    }

    /// Decode the body once. Admission inspects the same rows the region takes ownership of.
    /// The base body of `function` compiled for the argument facts `key` its callers prove (`ArgFacts::UNKNOWN` for the
    /// generic body): published to `caller`'s generic or keyed slot (`Slot`).
    pub fn base_body_work(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        parameters: &[Value],
        caller: &crate::compiled::lane_interface::LaneView,
        direct: &dyn Fn(&Self) -> Vec<DirectCandidates>,
        key: ArgFacts,
    ) -> LaneBodyOutcome {
        // An execution-only build (no `jit`) stitches no stencil body.
        #[cfg(not(feature = "jit"))]
        {
            let _ = (program, function, parameters, caller, direct, key);
            return LaneBodyOutcome::Declined;
        }
        #[cfg(feature = "jit")]
        self.base_body_work_compiled(program, function, parameters, caller, direct, key)
    }

    #[cfg(feature = "jit")]
    fn base_body_work_compiled(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        parameters: &[Value],
        caller: &crate::compiled::lane_interface::LaneView,
        direct: &dyn Fn(&Self) -> Vec<DirectCandidates>,
        key: ArgFacts,
    ) -> LaneBodyOutcome {
        let Some(body) = program.function_get(function as usize) else {
            return LaneBodyOutcome::Declined;
        };
        let code: Vec<_> = body.instructions().collect();
        if let Err(outcome) = self.admit_base_body(body, &code, parameters, caller) {
            return outcome;
        }
        let _mark = quench_runtime::trace::CompileMark::begin("b-jit", "body", function, 0, || code.len());
        let Some(inputs) = self.folded_inputs(program, function, body, code, parameters, direct, key) else {
            return LaneBodyOutcome::Declined;
        };
        let Ok(built) =
            self.build_folded_body(program, &inputs, (function, body.registers))
        else {
            return LaneBodyOutcome::Declined;
        };
        self.publish_base_body(
            built,
            (function, body.registers, key),
            inputs.callees,
            (inputs.region.instructions(), inputs.invalidation),
            caller,
            EntryFacts::of(body.call_plan(program).addresses_locals),
        )
    }
}
