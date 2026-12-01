use super::*;
use crate::staged::frame_arm::FrameArm;
mod interpreter_frame;
mod loop_stack;
pub(super) use interpreter_frame::{InterpreterFrame, RowRun};
mod materialized_stops;

/// Values a pooled frame's buffers keep across activations; larger buffers are shrunk.
const RETAINED_FRAME_VALUES: usize = 256;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_cursors_leave_interpreter_decoding_cold() {
        let program =
            crate::Engine::specialize("var n = 3; while (n > 0) n--; throw n;", "native-cursor.js")
                .unwrap();
        let native = crate::NativeJsProgram::compile_eager(program.clone()).unwrap();
        let mut vm = Vm::new(crate::test_host::TestHost::default());
        vm.set_execution_mode(ExecutionMode::NativeOnly);
        let error = vm.execute_native_program(&native, true).unwrap_err();
        assert_eq!(error.thrown_value(), Some(Value::number(0.0)));
        for mode in [ExecutionMode::NativeOnly, ExecutionMode::Compiled] {
            vm.set_execution_mode(mode);
            let cursor = vm.general_cursor(ProgramId::MAIN, native.residual(), 0, true);
            assert!(
                cursor.decoded.is_null(),
                "linked code must not expand interpreter instructions"
            );
            assert!(
                cursor.lane.is_null() && cursor.back_edges.is_none(),
                "linked code must not prepare an interpreter lane"
            );
        }

        let mut interpreter = Vm::new(crate::test_host::TestHost::default());
        interpreter.initialize_for_snapshot(&program).unwrap();
        program.prime_loop_decoding();
        let cursor = interpreter.general_cursor(ProgramId::MAIN, &program, 0, false);
        assert!(
            !cursor.decoded.is_null(),
            "an interpreted loop still expands its dispatch cache"
        );
        let error = interpreter.execute(&program).unwrap_err();
        assert_eq!(error.thrown_value(), Some(Value::number(0.0)));
    }
}

#[derive(Clone, Copy)]
pub struct GeneralCodeCursor {
    program: ProgramId,
    pub(super) function: u32,
    code: *const Instr,
    wide: *const WideInstruction,
    /// Fixed-width expansion of `code`; null while the function is cold.
    decoded: *const WideInstruction,
    /// The function's lane view, or null where the lane does not run.
    pub(super) lane: *const crate::vm::engine_types::LaneView,
    /// The loop work the activation did in the general path while it may still gain a view
    /// (`note_back_edge`); `None` once it cannot.
    back_edges: Option<HotLoop>,
}

/// A view-less JavaScript activation's loops so far (`Vm::note_back_edge`).
#[derive(Clone, Copy)]
struct HotLoop {
    /// Its back edges taken.
    taken: u16,
    /// The instructions those back edges spanned, and the span at which the loop has repaid
    /// a view of the whole function (`LANE_VIEW_LOOP_PAYBACK` per instruction).
    work: u32,
    due: u32,
}

impl HotLoop {
    fn of(function: &crate::bytecode::Function) -> Self {
        let instructions = u32::try_from(function.code.len()).unwrap_or(u32::MAX);
        Self {
            taken: 0,
            work: 0,
            due: instructions.saturating_mul(LANE_VIEW_LOOP_PAYBACK),
        }
    }
}

use crate::vm::tier_policy::{HOT_LOOP_BACK_EDGES, LANE_VIEW_LOOP_PAYBACK};

mod frame_activation;
mod frame_arguments;
mod frame_environments;
mod frame_pushes;
mod general_loop_unwind;
mod lane_exit_frames;
/// A caller suspended by an in-loop frame push, resumed when its callee completes.
pub struct PendingGeneralCall {
    pub caller: usize,
    /// The caller's cursor, still valid on resume: the residual outlives the loop and a hot
    /// decoding, once built, never moves; a cold caller simply keeps reading packed code.
    /// Lane calls leave it to the general loop, which derives it only if it resumes the caller.
    pub caller_cursor: Option<GeneralCodeCursor>,
    pub call_pc: u32,
    pub destination: Register,
    /// Constructor substitution, promise settlement or generator resumption;
    /// ordinary calls yield the returned value directly.
    pub completion: CallCompletion,
    /// The call falls into a return of its result: the caller completes with the callee's
    /// value instead of storing it. Sloppy callers keep their frame (it stays visible to
    /// legacy `caller` reflection), so this chains returns rather than replacing frames.
    pub returns: bool,
    /// `None` only for a lane activation materialized past the guest-call budget, which
    /// `WASM_ACTIVATION_LIMIT` bounds instead.
    pub call_guard: Option<crate::stack::GuestCallGuard>,
    /// The caller's program when the callee belongs to another one: the return or unwind
    /// into the caller makes it executing again. `None` when both share their program.
    pub caller_program: Option<SavedProgram>,
}

/// Already materialized calls, adopted by the ordinary return/unwind loop before resuming.
pub struct RecoveredCalls {
    pub(super) calls: Vec<PendingGeneralCall>,
    pub(super) failure: Option<(u32, JsError)>,
}

/// Where a lane run that no general loop started left its frames (`Vm::native_callback_in_lane`):
/// the program the innermost executes and the error a call the lane made raised there, which
/// the general loop resumes with as it does after its own lane run.
pub struct LaneExit {
    pub executing: ExecutingProgram,
    pub raised: Option<JsError>,
}

/// Where a general loop resumes its entry frame other than at its PC: after a lane run
/// (`LaneExit`), or with the transition its linked native body already made there
/// (`Vm::complete_pushed_call`), which the loop consumes as if its own entry had made it.
pub(super) enum GeneralResume {
    Lane(LaneExit),
    #[cfg(feature = "native-execution")]
    Native(crate::vm::engine_types::JsNativeStep),
}

/// The general loop's executing program: its id and the residual keeping it alive (`None`
/// for the loop's entry program).
pub struct ExecutingProgram {
    pub id: ProgramId,
    pub retained: Option<Rc<ResidualProgram>>,
}

impl ExecutingProgram {
    /// The residual the executing program runs: its retained residual, else the loop's entry.
    #[inline(always)]
    fn residual<'a>(&'a self, entry_program: &'a ResidualProgram) -> &'a ResidualProgram {
        self.retained.as_deref().unwrap_or(entry_program)
    }
}

impl Frame {
    /// Sets the fields every activation places: its function, program, entry PC, environment,
    /// receiver and `with` base. The caller sets its context and `fixed_this`.
    #[inline(always)]
    fn place(&mut self, id: u32, program: ProgramId, env: Value, this: Value, with_base: usize) {
        self.function = id;
        self.program = program;
        self.pc = 0;
        self.pc_is_resume = true;
        self.binding_site_pc = None;
        self.env = env;
        self.this = this;
        self.captured = false;
        self.with_base = with_base;
    }
}

/// Whether an activation's `this` is fixed on its frame (`Frame::fixed_this`): the activation binds its
/// own receiver (`inherits_this` is false: an arrow or an eval reads a lexical `this` instead), and the
/// receiver is initialized (a derived constructor's stays deleted until `super()`). Every frame's
/// `fixed_this` is derived through this one predicate.
#[inline(always)]
pub(super) fn this_is_fixed(inherits_this: bool, this: Value) -> bool {
    !inherits_this && !this.is_deleted()
}

/// An executing program set aside while an in-loop callee of another program runs.
pub struct SavedProgram {
    pub id: ProgramId,
    /// The residual that kept it alive, `None` for the loop's entry program.
    pub retained: Option<Rc<ResidualProgram>>,
}

/// Activations the dispatch loop holds before a Wasm call exhausts the call
/// stack. A Wasm call in the loop pushes a heap frame instead of recursing
/// natively, so the native stack guard does not bound it; the guest call
/// depth does.
pub const WASM_ACTIVATION_LIMIT: usize = crate::stack::MAX_GUEST_CALL_DEPTH;

impl GeneralCodeCursor {
    #[inline(always)]
    fn instruction(self, pc: usize) -> WideInstruction {
        // SAFETY: residual validation establishes every reachable PC and wide
        // operand index, and `decoded` has one entry per code word. This cursor stays local
        // to `run_frame_general_until`: the borrowed entry residual remains alive for the
        // whole call, and a switched residual is retained by `current_program` until the
        // cursor is refreshed. Inline frame pushes are restricted to the same program. The
        // loop refreshes the cursor whenever the active frame changes.
        if !self.decoded.is_null() {
            return unsafe { *self.decoded.add(pc) };
        }
        let packed = unsafe { *self.code.add(pc) };
        if packed.is_wide() {
            // SAFETY: the same validation guarantees this packed wide index is
            // within the current function's wide-instruction table.
            unsafe { *self.wide.add(packed.wide_index()) }
        } else {
            packed.as_wide()
        }
    }
}

impl Vm {
    /// Whether a frame entry may run the lane: execution-only support runs it only for a program
    /// with a loaded AOT image (`Vm::may_run_in_lane`), and instruction profiling must observe every PC.
    const FRAME_ENTRY_LANE_RUNS: bool = crate::DYNAMIC_EXECUTION_ENABLED
        && !cfg!(any(
            feature = "profile-aggregate",
            feature = "profile-memory"
        ));

    /// The general dispatch loop of `run_frame_general_until`, whose caller restores the active
    /// program and realm around it; from a `resume`, it continues where that left.
    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn run_general_loop<const STOPS: bool>(
        &mut self,
        entry_program: &ResidualProgram,
        frame: usize,
        stop_pc: Option<usize>,
        initial_error: Option<JsError>,
        allow_inline_calls: bool,
        pending_calls: &mut Vec<PendingGeneralCall>,
        resume: Option<GeneralResume>,
    ) -> Result<FrameOutcome, JsError> {
        let p = entry_program;
        #[cfg(feature = "native-execution")]
        let mut entered = None;
        let (mut executing_program, mut current_program, raised) = match resume {
            Some(GeneralResume::Lane(LaneExit { executing, raised })) => {
                (executing.id, executing.retained, Some(raised))
            }
            #[cfg(feature = "native-execution")]
            Some(GeneralResume::Native(step)) => {
                entered = Some(step);
                (self.frames[frame].program, None, None)
            }
            None => (self.frames[frame].program, None, None),
        };
        // The residual being executed: the entry program, or the one `current_program`
        // retains after a cross-program tail call. Updated only where that switch happens.
        let mut executing_residual: *const ResidualProgram =
            current_program.as_deref().unwrap_or(entry_program);
        let mut frame = frame;
        // The completion a call the lane made returned from the frame it left in, taken once
        // per lane exit (`LaneCompletion::Returned`) and returned at that instruction.
        let mut returned_in_lane = self.lane_completion.take_returned();
        // The initial Wasm activation is allocated before the dispatch loop and has no
        // caller guard. Account it here so root and reentrant Wasm entries obey the same
        // frame-payload limit as Wasm calls pushed by the loop.
        let _guest_frame = if p.kind == crate::bytecode::ProgramKind::Wasm {
            let function = p.function(self.frames[frame].function as usize);
            let frame_storage_bytes = (usize::from(function.locals)
                + usize::from(function.registers))
            .saturating_mul(std::mem::size_of::<Value>());
            Some(
                crate::stack::GuestCallGuard::enter_with_storage(frame_storage_bytes)
                    .map_err(|crate::stack::StackExhausted| Self::wasm_call_stack_exhausted())?,
            )
        } else {
            None
        };
        let (_stack, raised) = self.enter_general_loop_stack(p.kind, raised)?;
        // Parameter-initialization stops observe every PC, so they run the general path only. An
        // execution-only build enters the lane for a program with a loaded AOT image, whose bodies are
        // the only code it has (`Vm::may_run_in_lane`).
        let fast_lane = !STOPS
            && stop_pc.is_none()
            && (Self::FRAME_ENTRY_LANE_RUNS
                || self.programs.ahead_images(executing_program, p).is_some());
        let initial_function = self.frames[frame].function as usize;
        let mut cursor = self.general_cursor(
            executing_program,
            // SAFETY: as for `p` at the top of the loop.
            unsafe { &*executing_residual },
            initial_function as u32,
            fast_lane,
        );
        let mut pc = self.frames[frame].pc;
        // The active frame's published PC. Frames are boxed, so the slot stays put while that
        // frame is active; every frame change below re-derives it.
        let mut published_pc: *mut usize = &mut self.frames[frame].pc;
        self.active_registers = self.frames[frame].registers.as_mut_ptr();
        if let Some(error) = initial_error {
            pc = self.exception_handler_target(
                p,
                frame,
                initial_function,
                pc.saturating_sub(1) as u32,
                error,
            )?;
        }
        // An error thrown at `throwing_pc` of the running frame: the loop resumes at the
        // handler `unwind_general_loop` finds, popping in-loop activations without one.
        macro_rules! unwind_at {
            ($throwing_pc:expr, $error:expr) => {{
                let mut executing = ExecutingProgram {
                    id: executing_program,
                    retained: current_program.take(),
                };
                let unwound = self.unwind_general_loop(
                    entry_program,
                    frame,
                    pc,
                    $throwing_pc,
                    $error,
                    pending_calls,
                    &mut cursor,
                    &mut executing,
                    fast_lane,
                );
                executing_program = executing.id;
                current_program = executing.retained;
                executing_residual = current_program.as_deref().unwrap_or(entry_program);
                (frame, pc) = unwound?;
                published_pc = &mut self.frames[frame].pc;
            }};
        }
        // A lane exit resumes at its record, which the general path executes, or raises there
        // the error of the call the lane made, as after the loop's own lane run.
        let mut resumes_lane_exit = false;
        // The last step followed a lane run a due collection stopped, or a lane exit (`Vm::enters_in_lane`).
        let mut after_lane_exit = false;
        match raised {
            Some(Some(error)) => {
                let throwing_pc = pc;
                pc += 1;
                unwind_at!(throwing_pc as u32, error);
            }
            Some(None) => resumes_lane_exit = true,
            None => {}
        }
        loop {
            // SAFETY: `executing_residual` points at `entry_program`, borrowed for the whole
            // call, or at the residual `current_program` keeps alive until it is replaced,
            // and it is re-derived at that replacement.
            let p = unsafe { &*executing_residual };
            // Check the stable entry state. A native tail-call result may already
            // have replaced this frame; its old cursor still identifies the call
            // until the TailCall transition below adopts the replacement.
            debug_assert_eq!(cursor.program, self.frames[frame].program);
            debug_assert_eq!(cursor.function, self.frames[frame].function);
            if let Err(error) = self.check_execution_interrupt() {
                let mut executing = ExecutingProgram {
                    id: executing_program,
                    retained: current_program.take(),
                };
                return self
                    .unwind_general_loop(
                        entry_program,
                        frame,
                        pc,
                        pc as u32,
                        error,
                        pending_calls,
                        &mut cursor,
                        &mut executing,
                        fast_lane,
                    )
                    .map(|_| unreachable!("host termination cannot select a guest handler"));
            }
            // A supported native function still returns through the ordinary
            // Return instruction, preserving the dispatch loop's frame and
            // constructor unwind path. Guard misses leave pc at zero.
            let mut native_step: Option<crate::vm::engine_types::JsNativeStep> = None;
            let entering_after_lane_exit =
                std::mem::replace(&mut after_lane_exit, resumes_lane_exit);
            let resumed = std::mem::take(&mut resumes_lane_exit);
            #[cfg(feature = "native-execution")]
            if let Some(step) = entered.take() {
                pc = step.next_pc;
                native_step = Some(step);
            }
            // An execution-only build runs a record only where the lane may run its program: a
            // linked image's body takes the record, or the record it left steps and the lane takes
            // the next one (`Vm::may_run_in_lane`). Without such an image nothing may run it.
            if native_step.is_none()
                && !self.may_run_in_lane(executing_program, p)
                && !(STOPS && stop_pc == Some(pc))
                && !(!resumed && Self::enters_in_lane(cursor.lane, pc, entering_after_lane_exit))
            {
                return Err(self.native_execution_rejected(p, frame, pc));
            }
            if crate::vm::tier_policy::tiers_enter(STOPS)
                && native_step.is_none()
                && !resumed
                && pc == 0
                && let Some(return_pc) = self.js_tier_frame_entry(p, frame)
            {
                pc = return_pc;
                continue;
            }
            if !resumed
                && native_step.is_none()
                && Self::enters_in_lane(cursor.lane, pc, entering_after_lane_exit)
            {
                let mut executing = ExecutingProgram {
                    id: executing_program,
                    retained: current_program.take(),
                };
                pc = self.run_fast_lane(
                    p,
                    cursor.program,
                    cursor.lane,
                    &mut frame,
                    pc,
                    pending_calls,
                    &mut executing,
                    allow_inline_calls,
                );
                returned_in_lane = self.lane_completion.take_returned();
                crate::clock::note_lane_run();
                after_lane_exit = self.heap.should_collect();
                // The lane may leave in a frame of another program, its activations' calls
                // having set the loop's executing program aside as the loop's pushes do.
                executing_program = executing.id;
                current_program = executing.retained;
                executing_residual = current_program.as_deref().unwrap_or(entry_program);
                // Lane calls and returns can leave a different activation, or a new one in the
                // same frame slot; diagnostics below must observe that activation's view.
                if self.frames[frame].function != cursor.function
                    || executing_program != cursor.program
                {
                    cursor = self.general_cursor(
                        executing_program,
                        // SAFETY: as for `p` at the top of the loop.
                        unsafe { &*executing_residual },
                        self.frames[frame].function,
                        fast_lane,
                    );
                }
                // SAFETY: as for `p` at the top of the loop; the lane may have left in another program.
                #[cfg(feature = "profile-lane-exits")]
                let p = unsafe { &*executing_residual };
                #[cfg(feature = "profile-lane-exits")]
                if let Some(instruction) = p
                    .functions
                    .get(self.frames[frame].function as usize)
                    .and_then(|function| function.instructions().nth(pc))
                {
                    super::lane_exits::record(instruction.op());
                    if crate::staged::calls(instruction.op())
                        || crate::staged::Operation::<u64, ()>::is_construction(instruction)
                    {
                        let callee = self.frames[frame]
                            .registers
                            .get(usize::from(instruction.register_b()))
                            .copied();
                        let detail = match callee.and_then(|callee| self.heap.function(callee)) {
                            Some(crate::heap::FunctionRecord {
                                kind:
                                    FunctionKind::Native(
                                        native @ (crate::heap::Native::FunctionBoundCall
                                        | crate::heap::Native::FunctionCall),
                                    ),
                                ..
                            }) => {
                                let receiver = self.frames[frame]
                                    .registers
                                    .get(usize::from(instruction.register_c()))
                                    .copied()
                                    .unwrap_or(Value::UNDEFINED);
                                let target = callee
                                    .and_then(|callee| {
                                        self.forwarded_call(callee, receiver, &[] as &[Value])
                                    })
                                    .map(|forwarded| forwarded.callee);
                                let described = match target
                                    .and_then(|target| self.heap.function(target))
                                {
                                    Some(crate::heap::FunctionRecord {
                                        kind: FunctionKind::Native(target),
                                        ..
                                    }) => format!("native {target:?}"),
                                    Some(crate::heap::FunctionRecord {
                                        kind: FunctionKind::User(program, id),
                                        ..
                                    }) => {
                                        let name =
                                            self.programs.residual(*program).and_then(|code| {
                                                let body = code.function_get(*id as usize)?;
                                                Some(format!(
                                                    "{} same_program={} registers_only={}",
                                                    body.name
                                                        .map(|a| code.atoms[a as usize].to_string())
                                                        .unwrap_or_default(),
                                                    *program == cursor.program,
                                                    body.call_plan(code).registers_only
                                                ))
                                            });
                                        format!("user {}", name.unwrap_or_default())
                                    }
                                    None => "unforwarded".into(),
                                };
                                format!("native {native:?} -> {described}")
                            }
                            Some(crate::heap::FunctionRecord {
                                kind: FunctionKind::Native(native),
                                ..
                            }) => format!("native {native:?}"),
                            Some(crate::heap::FunctionRecord {
                                kind: FunctionKind::User(program, id),
                                ..
                            }) => {
                                let plan = self.programs.residual(*program).and_then(|code| {
                                    let body = code.function_get(*id as usize)?;
                                    Some(format!("user {} same_program={} pc={pc} registers_only={} async={} gen={} class={} self={} args={:?}", body.name.map(|a| code.atoms[a as usize].to_string()).unwrap_or_default(), *program == cursor.program, body.call_plan(code).registers_only, body.is_async, body.is_generator, body.is_class_constructor, body.self_binding_slot.is_some(), body.arguments_slot.is_some()))
                                });
                                plan.unwrap_or_else(|| "user ?".into())
                            }
                            None => "not a function".into(),
                        };
                        let caller =
                            p.function_get(self.frames[frame].function as usize)
                                .map(|f| {
                                    (
                                        f.is_async,
                                        Self::runs_in_lane(cursor.lane, pc),
                                        self.frames.len() - 1 - frame,
                                        pending_calls.len(),
                                    )
                                });
                        super::lane_exits::record_detail(format!(
                            "{:?} {detail} caller(async,arrow,depth,pending)={caller:?}",
                            instruction.op()
                        ));
                    }
                    // merge: is_binary and is_private_in are not Operation constructors on the derivation side; use the Op-level predicates.
                    if matches!(
                        crate::staged::Operation::<u64, ()>::of(instruction),
                        Some(
                            crate::staged::Operation::CloneEnv { .. }
                                | crate::staged::Operation::Return { .. }
                                | crate::staged::Operation::ElementRead { .. }
                                | crate::staged::Operation::ElementWrite { .. }
                                | crate::staged::Operation::CompareJump { .. }
                        )
                    ) || crate::staged::Operation::<u64, ()>::decode_load_name(instruction, ())
                        .is_some()
                        || crate::staged::Operation::<u64, ()>::is_field_read(instruction)
                        || instruction
                            .op()
                            .traits()
                            .has(crate::bytecode::Traits::BINARY_RESULT)
                        || crate::staged::private_in_family(instruction.op())
                        || crate::staged::Operation::<u64, ()>::is_field_store(instruction)
                    {
                        let function = p.function_get(self.frames[frame].function as usize);
                        let name = function
                            .and_then(|f| f.name)
                            .map(|a| p.atoms[a as usize].to_string())
                            .unwrap_or_default();
                        let span = function
                            .map(|f| format!("{:?}", f.source_span))
                            .unwrap_or_default();
                        // A store names its cache site and field, which tell a shared overflow site
                        // (`SHARED_UNCACHED_SITE`) from a polymorphic one.
                        let store =
                            crate::staged::Operation::<u64, ()>::is_field_store(instruction)
                                .then(|| {
                                    format!(
                                        " site={} field={}",
                                        instruction.c(),
                                        &p.atoms[instruction.imm() as usize]
                                    )
                                })
                                .or_else(|| {
                                    crate::staged::Operation::<u64, ()>::decode_load_name(
                                        instruction,
                                        (),
                                    )
                                    .is_some()
                                    .then(|| {
                                        format!(" name={}", &p.atoms[instruction.imm() as usize])
                                    })
                                })
                                .unwrap_or_default();
                        super::lane_exits::record_detail(format!(
                            "{:?} in {name} {span} pc={pc} lane={}{store}",
                            instruction.op(),
                            Self::runs_in_lane(cursor.lane, pc)
                        ));
                    }
                    // A `Return` exit of the loop's own entry frame: which native's call into
                    // JavaScript started this nested run.
                    if crate::staged::returns(instruction.op()) && pending_calls.is_empty() {
                        let starter = self.active_native_callable();
                        let described =
                            match starter.and_then(|callable| self.heap.function(callable)) {
                                Some(crate::heap::FunctionRecord {
                                    kind: FunctionKind::Native(native),
                                    ..
                                }) => {
                                    let name = starter
                                        .and_then(|callable| {
                                            self.own_property(callable, self.runtime_atoms.name)
                                        })
                                        .and_then(|name| {
                                            self.heap.string(name).map(|text| text.to_string())
                                        })
                                        .unwrap_or_default();
                                    format!("{native:?} {name}")
                                }
                                Some(crate::heap::FunctionRecord {
                                    kind: FunctionKind::User(..),
                                    ..
                                }) => "user".into(),
                                None => "none".into(),
                            };
                        super::lane_exits::record_detail(format!(
                            "Return nested run started by {described}"
                        ));
                    }
                    if crate::staged::Operation::<u64, ()>::is_field_read(instruction)
                        && let Some(lookup) = instruction.field_lookup()
                    {
                        let (base, atoms) = match lookup {
                            crate::bytecode::FieldLookup::Site(site) => {
                                let site = p.field_sites[site];
                                (
                                    site.base,
                                    [Some(site.first.0), site.second.map(|second| second.0)],
                                )
                            }
                            crate::bytecode::FieldLookup::Atom { atom, base, .. } => {
                                (base, [Some(atom), None])
                            }
                        };
                        let names = atoms
                            .iter()
                            .flatten()
                            .map(|atom| p.atoms[*atom as usize].to_string())
                            .collect::<Vec<_>>()
                            .join(".");
                        let base = self.resolve_field_base(p, frame, base).ok();
                        let kind = base
                            .and_then(|base| self.heap.get(base))
                            .map_or("immediate", |cell| cell.profile_variant_name());
                        super::lane_exits::record_detail(format!("GetField {names} on {kind}"));
                    }
                    if matches!(
                        crate::staged::Operation::<u64, ()>::of(instruction),
                        Some(
                            crate::staged::Operation::ElementRead { .. }
                                | crate::staged::Operation::ElementWrite { .. }
                        )
                    ) || matches!(
                        crate::staged::Operation::<u64, ()>::decode_literal(instruction, ()),
                        Some(crate::staged::Operation::DefineElement { .. })
                    ) {
                        let (base, key) = match crate::staged::Operation::<u64, ()>::of(instruction)
                        {
                            Some(crate::staged::Operation::ElementRead { .. }) => (
                                self.inert_operand(frame, instruction.operand_b()),
                                self.inert_operand(frame, instruction.operand_c()),
                            ),
                            Some(crate::staged::Operation::ElementWrite { .. }) => (
                                Some(self.read(frame, instruction.register_b())),
                                Some(self.read(frame, instruction.register_c())),
                            ),
                            _ => {
                                let registers = &self.frames[frame].registers;
                                (
                                    registers.get(usize::from(instruction.a())).copied(),
                                    registers
                                        .get(usize::from(instruction.register_b()))
                                        .copied(),
                                )
                            }
                        };
                        let describe = |value: Option<Value>| match value {
                            None => "?".to_string(),
                            Some(v) if v.as_int().is_some() => "int".into(),
                            Some(v) if v.as_number().is_some() => "num".into(),
                            Some(v) if self.heap.string(v).is_some() => {
                                let text = self.heap.string(v).unwrap();
                                match self.lookup_js_atom(text) {
                                    Some(atom) => {
                                        format!("str(plain_key={})", self.plain_named_key(atom))
                                    }
                                    None => "str(new)".into(),
                                }
                            }
                            Some(v) if self.heap.array(v).is_some() => "array".into(),
                            Some(v) => match self.heap.get(v) {
                                _ if let Some(symbol) = self.heap.symbol_data(v) => {
                                    format!("symbol {:?}", symbol.kind)
                                }
                                _ if self.heap.ordinary_object(v).is_some() => {
                                    let data = self.heap.ordinary_object(v).unwrap();
                                    format!(
                                        "ordinary(ext={} side={} nullproto={} dict={})",
                                        data.is_extensible(),
                                        data.has_side_descriptors(),
                                        data.proto().is_null(),
                                        self.shape_is_dictionary(data.shape())
                                    )
                                }
                                Some(cell) => format!("cell {}", cell.profile_variant_name()),
                                None => "other".into(),
                            },
                        };
                        let dense = base.and_then(|base| self.heap.array(base)).map(|array| {
                            (
                                array.elements().len(),
                                array.has_indexed_descriptors(),
                                array.is_frozen(),
                            )
                        });
                        super::lane_exits::record_detail(format!(
                            "{:?} kinds base={} key={} array={dense:?}",
                            instruction.op(),
                            describe(base),
                            describe(key)
                        ));
                    }
                    if matches!(
                        crate::staged::Operation::<u64, ()>::of(instruction),
                        Some(crate::staged::Operation::CompareJump { .. })
                    ) || crate::staged::Operation::<u64, ()>::is_binary(instruction)
                    {
                        let constants = self.programs.constants(cursor.program);
                        let registers = &self.frames[frame].registers;
                        let kind = |operand: crate::bytecode::Operand| {
                            let value = match operand.kind() {
                                Some(crate::bytecode::OperandKind::Register) => {
                                    registers.get(usize::from(operand.payload())).copied()
                                }
                                Some(crate::bytecode::OperandKind::Constant) => {
                                    constants.get(usize::from(operand.payload())).copied()
                                }
                                _ => None,
                            };
                            match value {
                                None => "?",
                                Some(v) if v.as_int().is_some() => "int",
                                Some(v) if v.as_number().is_some() => "num",
                                Some(v) if v.is_undefined() => "undef",
                                Some(v) if v.is_null() => "null",
                                Some(v) if v.as_bool().is_some() => "bool",
                                Some(v) => match self.heap.get(v) {
                                    _ if self.heap.is_string(v) => "str",
                                    Some(Cell::BigInt(_)) => "bigint",
                                    _ => "obj",
                                },
                            }
                        };
                        let operator =
                            if crate::staged::Operation::<u64, ()>::is_binary(instruction) {
                                instruction.binary_operator()
                            } else {
                                u32::from(instruction.a())
                            };
                        super::lane_exits::record_detail(format!(
                            "{:?} op{operator} {} {}",
                            instruction.op(),
                            kind(instruction.operand_b()),
                            kind(instruction.operand_c())
                        ));
                    }
                }
                // Lane calls and returns can leave a different activation, or a new one in the
                // same frame slot; the active frame's PC slot and register file follow it.
                published_pc = &mut self.frames[frame].pc;
                self.active_registers = self.frames[frame].registers.as_mut_ptr();
                // A call the lane made in place failed: it throws at its instruction, as the
                // general path's call would have.
                if let Some(error) = self.lane_completion.take_raised() {
                    let mut executing = ExecutingProgram {
                        id: executing_program,
                        retained: current_program.take(),
                    };
                    // The loop's entry program, as at every unwind: it names the program of
                    // each frame that executes no retained one, which the executing residual
                    // `p` does not once a pending call of another program unwinds.
                    let unwound = self.unwind_general_loop(
                        entry_program,
                        frame,
                        pc + 1,
                        pc as u32,
                        error,
                        pending_calls,
                        &mut cursor,
                        &mut executing,
                        fast_lane,
                    );
                    executing_program = executing.id;
                    current_program = executing.retained;
                    executing_residual = current_program.as_deref().unwrap_or(entry_program);
                    (frame, pc) = unwound?;
                    published_pc = &mut self.frames[frame].pc;
                    continue;
                }
                // A run that stopped at the `await` of the loop's own frame, whose `Await`
                // step would end the loop with it, suspends it here where the awaited value's
                // conversion observes nothing (`stop_awaits_in_lane`); not past a native step, whose next PC may end the function.
                if pending_calls.is_empty()
                    && let Some(outcome) = self.stop_awaits_in_lane(
                        unsafe { &*executing_residual },
                        frame,
                        native_step.is_none().then(|| cursor.instruction(pc)),
                        pc,
                    )
                {
                    return Ok(outcome);
                }
            }
            // The lane may have left in another program's frame (above).
            // SAFETY: as for `p` at the top of the loop.
            let p = unsafe { &*executing_residual };
            if STOPS
                && stop_pc == Some(pc)
                && native_step
                    .as_ref()
                    .is_none_or(|step| step.instruction_pc == pc)
            {
                self.frames[frame].pc = pc;
                self.frames[frame].pc_is_resume = true;
                return Ok(FrameOutcome::ParameterInitializationComplete);
            }
            let native_step = native_step.take();
            let instruction_pc = native_step.as_ref().map_or(pc, |step| step.instruction_pc);
            let ins = cursor.instruction(instruction_pc);
            let step = if let Some(step) = native_step {
                step.result
            } else if !self.may_run_in_lane(cursor.program, p) {
                // An execution-only build steps only a record a loaded AOT image's body left at
                // (`Vm::may_run_in_lane`); without such an image nothing may run the program.
                return Err(self.interpreter_unavailable());
            } else {
                #[cfg(feature = "profile-memory")]
                self.heap.set_memory_allocation_site(
                    cursor.program.raw(),
                    cursor.function,
                    instruction_pc,
                );
                #[cfg(feature = "profile-lane-exits")]
                super::lane_exits::count_general(
                    || {
                        let body = p.function_get(cursor.function as usize);
                        format!(
                            "{} {} @{:?}",
                            p.source_name,
                            body.and_then(|body| body.name)
                                .map(|atom| p.atoms[atom as usize].to_string())
                                .unwrap_or_default(),
                            body.and_then(|body| body.source_span)
                                .map(|span| span.start),
                        )
                    },
                    (cursor.program.raw(), cursor.function),
                    ins.op(),
                );
                pc += 1;
                #[cfg(feature = "profile-aggregate")]
                self.profile.opcode(
                    ins.op() as usize,
                    frame,
                    cursor.program.raw(),
                    cursor.function,
                    instruction_pc,
                );
                #[cfg(feature = "profile-aggregate")]
                self.profile.object_literal_instruction(
                    cursor.program.raw(),
                    cursor.function,
                    instruction_pc,
                    ins.op(),
                );
                #[cfg(not(feature = "profile-aggregate"))]
                self.profile.opcode(ins.op() as usize);
                // Register/local moves and field cache hits cannot allocate, collect or throw, so they
                // need neither the published root-map PC nor the general step result.
                match crate::staged::frame_arm::arm(ins.op()) {
                    FrameArm::LoadLocalPlain => {
                        // SAFETY: validated bytecode bounds the slot by Function.locals.
                        let value = unsafe { self.read_validated_local(frame, ins.local_slot()) };
                        self.write(frame, ins.result_register(), value);
                        continue;
                    }
                    FrameArm::StoreLocalPlain => {
                        let value = self.read(frame, ins.register_a());
                        // SAFETY: validated bytecode bounds the slot by Function.locals.
                        unsafe { self.write_validated_local(frame, ins.local_slot(), value) };
                        if let Some(register) = ins.optional_register_b() {
                            self.write(frame, register, value);
                        }
                        continue;
                    }
                    FrameArm::Move => {
                        self.write(
                            frame,
                            ins.result_register(),
                            self.read(frame, ins.register_b()),
                        );
                        continue;
                    }
                    FrameArm::ConstLoad => {
                        if let Some(value) = self.active_constant(ins.constant_index()) {
                            self.write(frame, ins.result_register(), value);
                            continue;
                        }
                    }
                    FrameArm::LoadCapture => {
                        if let Some(value) = self.cached_plain_capture(
                            frame,
                            ins.capture_depth(),
                            ins.capture_slot(),
                        ) {
                            self.write(frame, ins.result_register(), value);
                            continue;
                        }
                    }
                    FrameArm::JumpIf => {
                        // ToBoolean runs no guest code.
                        let value = self.read(frame, ins.register_a());
                        let truthy = self.truthy(value);
                        #[cfg(feature = "profile-aggregate")]
                        self.profile
                            .branch_value(value.profile_kind() as usize, truthy);
                        if truthy == crate::staged::frame_arm::jump_taken(ins) {
                            pc = ins.jump_target() as usize;
                            if pc <= instruction_pc {
                                self.note_back_edge(&mut cursor, instruction_pc + 1 - pc);
                            }
                        }
                        continue;
                    }
                    FrameArm::CompareJump => {
                        let operator = ins.binary_operator_field();
                        if let (Some(left), Some(right)) = (
                            self.inert_operand(frame, ins.operand_b()),
                            self.inert_operand(frame, ins.operand_c()),
                        ) && let Some(truthy) = self
                            .number_comparison_truthy(operator, left, right)
                            .or_else(|| self.identity_equality(operator, left, right))
                            .or_else(|| self.instanceof_truthy(operator, left, right))
                        {
                            self.profile.binary(
                                operator as usize,
                                ins.operand_b().0,
                                ins.operand_c().0,
                            );
                            if !truthy {
                                pc = ins.jump_target() as usize;
                                if pc <= instruction_pc {
                                    self.note_back_edge(&mut cursor, instruction_pc + 1 - pc);
                                }
                            }
                            continue;
                        }
                    }
                    // A cached own-data store writes a slot in place: it neither allocates nor throws.
                    // `this.x = v` is the same cached write with an authoritative `this`.
                    FrameArm::FieldStore
                        if let Some(receiver) = ins
                            .field_store_register()
                            .map(|register| self.read(frame, register))
                            .or_else(|| {
                                self.frames[frame]
                                    .fixed_this
                                    .then(|| self.frames[frame].this)
                            }) =>
                    {
                        if self.cached_field_write_hit(
                            p,
                            receiver,
                            ins.atom_index(),
                            self.read(frame, ins.register_a()),
                            ins.cache_site_index(),
                        ) {
                            continue;
                        }
                    }
                    // Number arithmetic on register or constant operands runs no guest code,
                    // allocates nothing and cannot throw.
                    FrameArm::Binary | FrameArm::NumericArith
                        if !ins.returns_from_frame()
                            && let (Some(left), Some(right)) = (
                                self.inert_operand(frame, ins.operand_b()),
                                self.inert_operand(frame, ins.operand_c()),
                            )
                            && let Some(value) =
                                self.number_binary(ins.binary_operator(), left, right) =>
                    {
                        self.profile.binary(
                            ins.binary_operator() as usize,
                            ins.operand_b().0,
                            ins.operand_c().0,
                        );
                        if let Some(local) = ins.numeric_local_target() {
                            self.frames[frame].locals[usize::from(local)] = value;
                            self.profile.virtual_opcode(
                                self.frames[frame].program.raw(),
                                crate::staged::STORE_LOCAL_PLAIN_ROW as usize,
                            );
                        } else {
                            self.write(frame, ins.result_register(), value);
                        }
                        continue;
                    }
                    // Equality decided without conversion, and instanceof reduced to a prototype
                    // walk, run no guest code either.
                    FrameArm::Binary
                        if !ins.returns_from_frame()
                            && ins.numeric_local_target().is_none()
                            && let (Some(left), Some(right)) = (
                                self.inert_operand(frame, ins.operand_b()),
                                self.inert_operand(frame, ins.operand_c()),
                            )
                            && let Some(equal) = self
                                .identity_equality(ins.binary_operator(), left, right)
                                .or_else(|| {
                                    self.instanceof_truthy(ins.binary_operator(), left, right)
                                }) =>
                    {
                        self.write(
                            frame,
                            ins.result_register(),
                            if equal { Value::TRUE } else { Value::FALSE },
                        );
                        continue;
                    }
                    // A field cache hit reads a data slot, and an array's length is an own data
                    // property: neither allocates nor throws. Anything else takes the general path.
                    // `this` is a base once the activation fixed it, as for `SetThisField`.
                    FrameArm::GetField
                        if ins.result_flags() == 0
                            && let Some(crate::bytecode::FieldLookup::Atom {
                                atom,
                                base,
                                cache_site,
                            }) = ins.field_lookup()
                            && let Some(object) = match base.register_index() {
                                Some(register) => Some(self.read(frame, register)),
                                // A local base (`FieldBase::local`) is the general path's read.
                                None if base.local_index().is_some() => None,
                                None => self.frames[frame]
                                    .fixed_this
                                    .then(|| self.frames[frame].this),
                            } =>
                    {
                        let value = match self.cached_field_hit(p, object, cache_site) {
                            super::object::FieldCacheProbe::Hit(value) => Some(value),
                            super::object::FieldCacheProbe::Ineligible => {
                                self.array_length_field(object, atom)
                            }
                            super::object::FieldCacheProbe::OrdinaryMiss => None,
                        };
                        if let Some(value) = value {
                            self.write(frame, ins.result_register(), value);
                            continue;
                        }
                    }
                    // A present dense array element is a data property (accessor indices are
                    // stored as holes): reading it, or replacing it in an array without indexed
                    // descriptors or frozen state, runs no guest code and cannot throw.
                    FrameArm::GetIndex
                        if let (Some(base), Some(key)) = (
                            self.inert_operand(frame, ins.operand_b()),
                            self.inert_operand(frame, ins.operand_c()),
                        ) && let Some(value) = self.dense_array_element(base, key) =>
                    {
                        self.write(frame, ins.result_register(), value);
                        continue;
                    }
                    FrameArm::SetIndex => {
                        let (object, key) = (
                            self.read(frame, ins.register_b()),
                            self.read(frame, ins.register_c()),
                        );
                        if self.try_replace_dense_element(
                            object,
                            key,
                            self.read(frame, ins.register_a()),
                        ) {
                            continue;
                        }
                    }
                    // Number increments and conversions of Numbers run no guest code, allocate
                    // nothing and cannot throw.
                    FrameArm::IncDec
                        if let Some(value) = super::dispatch::number_increment(
                            self.read(frame, ins.register_b()),
                            ins.boolean_flag().expect("validated boolean immediate"),
                        ) =>
                    {
                        self.note_int_update(self.read(frame, ins.register_b()), value);
                        self.write(frame, ins.result_register(), value);
                        continue;
                    }
                    FrameArm::ToNumeric
                        if self.read(frame, ins.register_b()).as_number().is_some() =>
                    {
                        self.write(
                            frame,
                            ins.result_register(),
                            self.read(frame, ins.register_b()),
                        );
                        continue;
                    }
                    // A back edge collects only once the allocation threshold is reached.
                    FrameArm::Jump if !self.heap.should_collect() => {
                        pc = ins.jump_target() as usize;
                        if pc <= instruction_pc {
                            self.note_back_edge(&mut cursor, instruction_pc + 1 - pc);
                        }
                        continue;
                    }
                    _ => {}
                }
                // GC inside a getter or native operation needs this instruction's root map.
                // SAFETY: `frame` names the active activation, which stays on the frame stack
                // for every iteration that dispatches it.
                debug_assert!(std::ptr::eq(published_pc, &self.frames[frame].pc));
                unsafe { *published_pc = instruction_pc };
                self.frames[frame].pc_is_resume = false;
                // Returns and inline calls produce their step result here rather than through the
                // general `step` dispatch.
                match crate::staged::frame_arm::arm(ins.op()) {
                    // A call the lane made returned its callee's completion from this frame.
                    _ if let Some(value) = returned_in_lane.take() => Ok(StepResult::Return(value)),
                    FrameArm::Return => Ok(StepResult::Return(self.read(frame, ins.register_a()))),
                    FrameArm::Call if allow_inline_calls => {
                        match self.try_inline_reflect_apply(p, frame, ins, pc) {
                            Some(result) => result,
                            None => match self.try_inline_user_call(p, frame, ins, pc) {
                                Some(result) => result,
                                None => self.step(p, frame, ins, &mut pc, allow_inline_calls),
                            },
                        }
                    }
                    _ => self.step(p, frame, ins, &mut pc, allow_inline_calls),
                }
            };
            // The frame a generator's activation became yields (or an in-place request's awaits)
            // to its caller, as its return completes the call (`materialized_stop`).
            let (step, mut yielded) = self.materialized_stop(pending_calls.last(), frame, pc, step);
            match step {
                Ok(StepResult::Return(mut value)) => {
                    let completion = {
                        let completed = &mut self.frames[frame];
                        completed.js_jit_interpreter_started.take().map(|started| {
                            (
                                completed.program,
                                completed.function,
                                u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX),
                            )
                        })
                    };
                    if let Some((program, function, elapsed_ns)) = completion {
                        self.programs
                            .record_js_jit_interpreter_completion(program, function, elapsed_ns);
                    }
                    let mut settle_error;
                    loop {
                        if let Some(mut pending) = pending_calls.pop() {
                            debug_assert_eq!(frame, pending.caller + 1);
                            let (completed_frame, mut request_error) =
                                (self.frames.pop().unwrap(), None);
                            // JavaScript in-loop pushes exclude the script root. Wasm calls
                            // share this return path and may enter defined function zero.
                            debug_assert!(
                                completed_frame.function != super::ROOT_FUNCTION_ID
                                    || self
                                        .programs
                                        .wasm_function_signature(
                                            completed_frame.program,
                                            completed_frame.function,
                                        )
                                        .is_some()
                            );
                            // A derived constructor's construction yields from its `this` binding,
                            // which its frame holds as it retires (`complete_user_frame` reads the same).
                            let derived_this =
                                matches!(pending.completion, CallCompletion::DerivedConstructor)
                                    .then_some(completed_frame.this);
                            match pending.completion.take_async_request() {
                                // SAFETY: as for `p` at the top of the loop; the frame's program.
                                Some(root) => match self.settle_materialized_request(
                                    unsafe { &*executing_residual },
                                    completed_frame,
                                    root,
                                    value,
                                    yielded.take(),
                                ) {
                                    Ok(promise) => value = promise,
                                    Err(error) => request_error = Some((pending.call_pc, error)),
                                },
                                None => {
                                    let stop = if pending.completion.is_generator() {
                                        yielded.take()
                                    } else {
                                        None
                                    };
                                    value = self
                                        .retire_returned_frame(
                                            completed_frame,
                                            &mut pending.completion,
                                            value,
                                            stop,
                                        )
                                        .0;
                                }
                            }
                            frame = pending.caller;
                            if let Some(saved) = pending.caller_program.take() {
                                executing_program = saved.id;
                                current_program = saved.retained;
                                executing_residual =
                                    current_program.as_deref().unwrap_or(entry_program);
                                self.set_active_program(executing_program);
                            }
                            self.active_registers = self.frames[frame].registers.as_mut_ptr();
                            // SAFETY: as for `p` at the top of the loop.
                            settle_error = request_error.take().or_else(|| {
                                self.trap_result_error(
                                    unsafe { &*executing_residual },
                                    &pending,
                                    frame,
                                    value,
                                )
                            });
                            value = self.completed_call_value(
                                &pending.completion,
                                frame,
                                pending.destination,
                                value,
                            );
                            if let Some(this) = derived_this {
                                // SAFETY: as for `p` at the top of the loop.
                                match self.derived_construct_value(
                                    unsafe { &*executing_residual },
                                    value,
                                    this,
                                ) {
                                    Ok(constructed) => value = constructed,
                                    Err(error) => settle_error = Some((pending.call_pc, error)),
                                }
                            }
                            if let CallCompletion::ToWasm(result) = pending.completion {
                                // SAFETY: as for `p` at the top of the loop.
                                #[cfg(feature = "wasm")]
                                match self.wasm_import_result(
                                    unsafe { &*executing_residual },
                                    value,
                                    result,
                                ) {
                                    Ok(converted) => value = converted,
                                    Err(error) => settle_error = Some((pending.call_pc, error)),
                                }
                                #[cfg(not(feature = "wasm"))]
                                let _ = result;
                            }
                            if let Some(root) = pending.completion.take_promise() {
                                let promise = self.release_settled_call_root(root);
                                // SAFETY: as for `p` at the top of the loop.
                                let caller_code = unsafe { &*executing_residual };
                                if let Err(error) =
                                    self.promise_resolve_value(caller_code, promise, value)
                                {
                                    settle_error = Some((pending.call_pc, error));
                                }
                                value = promise;
                            }
                            // A lane's array iteration whose callback this frame ran steps and
                            // finishes on the native's path, from the caller's frame.
                            if let Some(step) = pending.completion.take_array_step() {
                                // SAFETY: as for `p` at the top of the loop.
                                let caller_code = unsafe { &*executing_residual };
                                match self.finish_array_step(caller_code, *step, value) {
                                    Ok(result) => value = result,
                                    Err(error) => settle_error = Some((pending.call_pc, error)),
                                }
                                self.active_registers = self.frames[frame].registers.as_mut_ptr();
                                if self.active_program != executing_program {
                                    self.set_active_program(executing_program);
                                }
                            }
                            pc = self.frames[frame].pc;
                            cursor = pending.caller_cursor.unwrap_or_else(|| {
                                self.general_cursor(
                                    executing_program,
                                    // SAFETY: as for `p` at the top of the loop.
                                    unsafe { &*executing_residual },
                                    self.frames[frame].function,
                                    fast_lane,
                                )
                            });
                            published_pc = &mut self.frames[frame].pc;
                            drop(pending.call_guard);
                            if let Some((call_pc, error)) = settle_error.take() {
                                unwind_at!(call_pc, error);
                                break;
                            }
                            if pending.returns {
                                continue;
                            }
                            self.write(frame, pending.destination, value);
                            break;
                        }
                        self.frames[frame].pc = pc;
                        self.frames[frame].pc_is_resume = true;
                        return Ok(FrameOutcome::Complete(value));
                    }
                }
                Ok(StepResult::Continue) => {}
                Ok(StepResult::PushFrame {
                    destination,
                    call_guard,
                    completion,
                }) => {
                    // A callee of another program became active; the loop runs it until it returns.
                    let callee_program = self.frames[frame + 1].program;
                    let caller_program = if callee_program == executing_program {
                        None
                    } else {
                        let retained = self
                            .programs
                            .get(callee_program)
                            .ok_or_else(Self::missing_callee_program)?;
                        let saved = SavedProgram {
                            id: executing_program,
                            retained: current_program.replace(retained),
                        };
                        executing_program = callee_program;
                        executing_residual = current_program.as_deref().unwrap_or(entry_program);
                        Some(saved)
                    };
                    pending_calls.push(PendingGeneralCall {
                        caller: frame,
                        caller_cursor: Some(cursor),
                        call_pc: instruction_pc as u32,
                        destination,
                        completion,
                        returns: ins.returns_from_frame(),
                        call_guard: Some(call_guard),
                        caller_program,
                    });
                    frame += 1;
                    pc = self.frames[frame].pc;
                    cursor = self.general_cursor(
                        callee_program,
                        // SAFETY: as for `p` at the top of the loop.
                        unsafe { &*executing_residual },
                        self.frames[frame].function,
                        fast_lane,
                    );
                    published_pc = &mut self.frames[frame].pc;
                    self.active_registers = self.frames[frame].registers.as_mut_ptr();
                    // An entry is a safepoint: else a due collection waits for a loop, every call a frame.
                    self.maybe_collect(unsafe { &*executing_residual });
                }
                Ok(StepResult::ResumeFrames(recovered)) => {
                    pending_calls.extend(recovered.calls);
                    frame = self.frames.len() - 1;
                    pc = self.frames[frame].pc;
                    // Static inline bindings admit only this program's plain functions.
                    debug_assert_eq!(self.frames[frame].program, executing_program);
                    cursor = self.general_cursor(
                        executing_program,
                        unsafe { &*executing_residual },
                        self.frames[frame].function,
                        fast_lane,
                    );
                    published_pc = &mut self.frames[frame].pc;
                    self.active_registers = self.frames[frame].registers.as_mut_ptr();
                    if let Some((call_pc, error)) = recovered.failure {
                        unwind_at!(call_pc, error);
                    }
                }
                Ok(StepResult::TailCall) => {
                    let replacement_program = self.frames[frame].program;
                    if replacement_program != executing_program {
                        self.set_active_program(replacement_program);
                        current_program = Some(
                            self.programs
                                .get(replacement_program)
                                .ok_or_else(Self::missing_tail_call_program)?,
                        );
                    }
                    executing_program = replacement_program;
                    executing_residual = current_program.as_deref().unwrap_or(entry_program);
                    pc = self.frames[frame].pc;
                    cursor = self.general_cursor(
                        replacement_program,
                        current_program.as_deref().unwrap_or(entry_program),
                        self.frames[frame].function,
                        fast_lane,
                    );
                    published_pc = &mut self.frames[frame].pc;
                    self.active_registers = self.frames[frame].registers.as_mut_ptr();
                    // The replacement frame publishes all callee roots before this back edge.
                    self.maybe_collect(current_program.as_deref().unwrap_or(entry_program));
                }
                Ok(StepResult::Suspend(Suspended::Await { value, destination })) => {
                    // An async call the loop pushed in place (`Vm::try_settling_call`) suspends
                    // here: its frame becomes the continuation its promise's reaction resumes,
                    // and its caller continues with the promise, as `call_user_maybe_async`
                    // makes both for a call it runs apart.
                    if let Some(mut pending) = pending_calls.pop_if(|pending| {
                        pending.completion.is_settling()
                            && !pending.returns
                            && pending.caller + 1 == frame
                    }) {
                        self.frames[frame].pc = pc;
                        self.frames[frame].pc_is_resume = true;
                        let mut suspended = self
                            .frames
                            .pop()
                            .expect("the awaiting frame is the innermost");
                        suspended.with_objects = self.with_stack.split_off(suspended.with_base);
                        let promise = self.release_settled_call_root(
                            pending.completion.take_promise().expect("a settling call"),
                        );
                        // SAFETY: as for `p` at the top of the loop.
                        let callee_code = unsafe { &*executing_residual };
                        let continuation = self.suspend_activation(
                            suspended,
                            super::activation::Completion::Await(value),
                            Some(destination),
                            promise,
                        );
                        let enqueued = self.enqueue_async_resume(
                            callee_code,
                            crate::heap::AwaitKind::function(continuation),
                            promise,
                            value,
                        );
                        frame = pending.caller;
                        if let Some(saved) = pending.caller_program.take() {
                            executing_program = saved.id;
                            current_program = saved.retained;
                            executing_residual =
                                current_program.as_deref().unwrap_or(entry_program);
                            self.set_active_program(executing_program);
                        }
                        self.active_registers = self.frames[frame].registers.as_mut_ptr();
                        pc = self.frames[frame].pc;
                        cursor = pending.caller_cursor.unwrap_or_else(|| {
                            self.general_cursor(
                                executing_program,
                                // SAFETY: as for `p` at the top of the loop.
                                unsafe { &*executing_residual },
                                self.frames[frame].function,
                                fast_lane,
                            )
                        });
                        published_pc = &mut self.frames[frame].pc;
                        drop(pending.call_guard);
                        match enqueued {
                            Ok(()) => self.write(frame, pending.destination, promise),
                            Err(error) => unwind_at!(pending.call_pc, error),
                        }
                        continue;
                    }
                    debug_assert!(pending_calls.is_empty());
                    self.frames[frame].pc = pc;
                    self.frames[frame].pc_is_resume = true;
                    return Ok(FrameOutcome::Suspend(
                        Suspended::Await { value, destination },
                        None,
                    ));
                }
                Ok(StepResult::Suspend(suspended @ Suspended::Yield { .. })) => {
                    debug_assert!(pending_calls.is_empty());
                    self.frames[frame].pc = pc;
                    self.frames[frame].pc_is_resume = true;
                    return Ok(FrameOutcome::Suspend(suspended, None));
                }
                Err(error) => unwind_at!(instruction_pc as u32, error),
            }
        }
    }
}

/// Whether a lane-exit diagnostic reads an element of `instruction`: its decoded element read,
/// of a register base or of a frame local.
#[cfg(feature = "profile-lane-exits")]
fn is_element_read(instruction: WideInstruction) -> bool {
    matches!(
        crate::vm::compiled::decoded_completed(instruction),
        Some(
            crate::staged::Operation::ElementRead { .. }
                | crate::staged::Operation::ElementReadOperand { .. }
        )
    )
}

/// The slots of the environment a promotion makes of `locals`: those the `selective` capture list
/// names, moved out and left deleted behind, or, with no list, all of them, which leave the locals
/// empty.
fn captured_slots(
    locals: &mut Vec<Value>,
    selective: Option<&[u16]>,
) -> crate::heap::EnvironmentSlots {
    let Some(captured) = selective else {
        let slots = crate::heap::EnvironmentSlots::from_values(locals.iter().copied());
        locals.clear();
        return slots;
    };
    // `captured` is sorted, so one merge pass over the locals finds its slots.
    let mut pending = captured.iter().copied().peekable();
    crate::heap::EnvironmentSlots::from_values(locals.iter_mut().enumerate().map(
        |(slot, value)| {
            while pending
                .next_if(|captured| usize::from(*captured) < slot)
                .is_some()
            {}
            if pending
                .next_if(|captured| usize::from(*captured) == slot)
                .is_some()
            {
                std::mem::replace(value, Value::DELETED)
            } else {
                Value::DELETED
            }
        },
    ))
}
