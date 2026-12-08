//! The calls of a residual function: its edge rows (`lower::EDGES`) and the known functions it calls, a direct call's
//! arguments, as each parameter of the callee holds them, and its value, as its return holds it.
use super::emit::{Emitter, Held};
use super::kinds::{self, Val};
use super::lower::{Edge, EDGES};
use quench_layers::engine::closed_code::{self as code, ir};
use quench_layers::engine::NATIVE_FUNCTION_NAMESPACE;
use quench_runtime::bytecode::RegisterWindow;

/// The values a call passes: the registers of its window, or the arguments its function was called with (a forwarding
/// call's, `f.apply(t, arguments)`), its saved parameters at its count.
#[derive(Clone, Copy)]
pub(super) enum Passed {
    Window(RegisterWindow),
    Forwarded(usize),
}

/// Bytes of the stack slot an argument's length is read from: the length is a 64-bit count.
const LENGTH_SLOT_BYTES: u32 = 8;
/// The alignment of that slot as a power of two: 2^3 bytes, a 64-bit word.
const LENGTH_SLOT_ALIGN_SHIFT: u8 = 3;

impl Emitter<'_, '_> {
    /// The entry's first calls: SIGPIPE ignored, then the site table, which a throw reads for the handler (`unwind`)
    /// and the collector for each frame's roots, with the image's root table (`collector`).
    pub(super) fn entry_edges(&mut self) {
        // An image that checks what the analysis assumed withholds its output until it ends (`fallback`).
        if self.module.analysis.facts.restarts {
            self.edge_call(Edge::Withhold, &[]);
        }
        self.edge_call(Edge::IgnoreSigpipe, &[]);
        let table = self.data.sites(self.b, self.module.pointer);
        let roots = self.data.roots(self.b, self.module.pointer);
        self.edge_call(Edge::Sites, &[table, roots]);
    }

    /// Goes on where `branch` takes its first block, else restarts the run as the engine's (`fallback`): a fact the
    /// analysis assumed failed its check.
    pub(super) fn restart_unless(
        &mut self,
        branch: impl FnOnce(&mut code::frontend::FunctionBuilder<'_>, ir::Block, ir::Block),
    ) {
        let (held, restart) = (self.b.create_block(), self.b.create_block());
        branch(self.b, held, restart);
        self.b.switch_to_block(restart);
        self.trap();
        self.b.switch_to_block(held);
    }

    /// Restarts the run as the engine's where control reaches here (`fallback`, `ops::traps`): an operation the image
    /// leaves to the engine. It ends the block: nothing runs past it.
    pub(super) fn trap(&mut self) {
        if quench_runtime::trace::Channel::AotRestart.on() {
            let op = self.code.get(self.at).map(|instruction| instruction.op());
            eprintln!(
                "QUENCH_TRACE aot-restart: a check at {} ({op:?})",
                self.site(self.at)
            );
        }
        let site = code::constant(self.b, ir::types::I64, restart_site(self.index, self.at));
        self.edge_call(Edge::Restart, &[site]);
        code::unreachable(self.b);
    }

    /// The block a row's failed check goes to (`closed::ClosedPlans::trap`): one per function, which restarts the run
    /// as the engine's (`trap`). `None` where the analysis assumed nothing, so no check restarts the run.
    pub(super) fn trap_block(&mut self) -> Option<ir::Block> {
        if !self.module.analysis.facts.restarts {
            return None;
        }
        // Traced, each row's check has its own block, which names the row's site (`trap`).
        if self.trap_block.is_none() || quench_runtime::trace::Channel::AotRestart.on() {
            let (block, current) = (self.b.create_block(), self.b.current_block());
            self.b.switch_to_block(block);
            self.trap();
            if let Some(current) = current {
                self.b.switch_to_block(current);
            }
            self.trap_block = Some(block);
        }
        self.trap_block
    }

    /// The int32 a binary64 `number` holds exactly, else a restart as the engine's run: past int32, a fraction, NaN
    /// and `-0` (whose IEEE bits differ from `+0`'s) all fail the check.
    pub(super) fn int32_or_restart(&mut self, number: ir::Value) -> ir::Value {
        let (int32, exact) =
            quench_runtime::staged::value::exact_int32(code::scalar_machine(self.b), number);
        self.restart_unless(|b, held, restart| code::branch(b, exact, held, restart));
        int32
    }

    /// The address of a frame slot an edge row writes a text's length into (an out parameter).
    pub(super) fn length_slot(&mut self) -> ir::Value {
        let slot = self.b.create_sized_stack_slot(ir::StackSlotData::new(
            ir::StackSlotKind::ExplicitSlot,
            LENGTH_SLOT_BYTES,
            LENGTH_SLOT_ALIGN_SHIFT,
        ));
        code::slot_address(self.b, self.module.pointer, slot)
    }

    /// Calls the edge row `edge` with `arguments`: its results, and the headers reload after the call.
    /// The time value the clock edge reads now (`Date.now()`, `new Date()`), a binary64.
    pub(super) fn time_value(&mut self) -> Held {
        let time = self.edge_call(Edge::TimeValue, &[])[0];
        Held::Number(time, kinds::RANK_NUMBER)
    }

    pub(super) fn edge_call(&mut self, edge: Edge, arguments: &[ir::Value]) -> Vec<ir::Value> {
        self.note_call();
        let callee = self.edge_callee(edge);
        let results = match edge.collects() {
            true => code::call(self.b, callee, arguments),
            false => code::quiet_call(self.b, callee, arguments),
        };
        if edge.returns() {
            self.reload_headers();
        }
        results
    }

    /// The function reference of the edge row `edge`, imported into this function on first use.
    pub(super) fn edge_callee(&mut self, edge: Edge) -> ir::FuncRef {
        let index = edge as usize;
        match self.edges[index] {
            Some(callee) => callee,
            None => {
                let (_, params, returns) = EDGES[index];
                let name = self
                    .b
                    .func
                    .declare_imported_user_function(ir::UserExternalName::new(
                        NATIVE_FUNCTION_NAMESPACE,
                        index as u32,
                    ));
                let signature = self
                    .b
                    .import_signature(self.module.signature(params, returns));
                let callee = self.b.import_function(ir::ExtFuncData {
                    name: ir::ExternalName::user(name),
                    signature,
                    colocated: true,
                    patchable: false,
                });
                self.edges[index] = Some(callee);
                callee
            }
        }
    }

    /// A call of a known function with the registers of `window` and, for a constructor, its object.
    pub(super) fn call_function(
        &mut self,
        state: &[Val],
        function: u32,
        environment: Option<ir::Value>,
        this: Option<ir::Value>,
        window: RegisterWindow,
    ) -> Result<Held, String> {
        self.call_passing(state, function, (environment, this), Passed::Window(window))
    }

    /// A call of a known function with the values `passed`, its record where it is bound and its object where it takes
    /// one (`call_function`).
    pub(super) fn call_passing(
        &mut self,
        state: &[Val],
        function: u32,
        (environment, this): (Option<ir::Value>, Option<ir::Value>),
        passed: Passed,
    ) -> Result<Held, String> {
        self.note_call();
        let (index, signature) = self.declaration_of(function)?;
        let arguments = self.passed_arguments(state, function, (environment, this), passed)?;
        let name = self
            .b
            .func
            .declare_imported_user_function(ir::UserExternalName::new(
                NATIVE_FUNCTION_NAMESPACE,
                index,
            ));
        let signature = self.b.import_signature(signature);
        let callee_ref = self.b.import_function(ir::ExtFuncData {
            name: ir::ExternalName::user(name),
            signature,
            colocated: true,
            patchable: false,
        });
        // A call whose callee raises nothing (`kinds::FunctionKinds::throws`) needs no handler record.
        let throws = self.callee(function)?.throws != Val::Unset;
        let handler = self.handler(self.at).filter(|_| throws);
        // A callee that never collects (`collects`) makes the call no safepoint: nothing is spilled around it.
        let collects = self.collects(function);
        let result = match handler {
            Some(handler) => self.protected_call(callee_ref, &arguments, handler)?,
            None if collects => code::call(self.b, callee_ref, &arguments),
            None => code::quiet_call(self.b, callee_ref, &arguments),
        };
        self.reload_headers();
        self.call_held(function, &result)
    }

    /// Whether a call of `function` may collect (`collects`): it is then a safepoint.
    pub(super) fn collects(&self, function: u32) -> bool {
        self.module
            .collects
            .borrow()
            .get(function as usize)
            .copied()
            .unwrap_or(true)
    }

    /// `function`'s index among the module's functions and its signature.
    pub(super) fn declaration_of(&self, function: u32) -> Result<(u32, ir::Signature), String> {
        self.module
            .declared
            .get(function as usize)
            .cloned()
            .flatten()
            .ok_or_else(|| "a call of an undeclared function".to_owned())
    }

    /// The arguments of a call of `function`: its record where it is bound, its object where it takes one, then the
    /// registers of `window` as its parameters hold them.
    pub(super) fn call_arguments(
        &mut self,
        state: &[Val],
        function: u32,
        environment: Option<ir::Value>,
        this: Option<ir::Value>,
        window: RegisterWindow,
    ) -> Result<Vec<ir::Value>, String> {
        self.passed_arguments(state, function, (environment, this), Passed::Window(window))
    }

    /// `call_arguments` of the values `passed`.
    fn passed_arguments(
        &mut self,
        state: &[Val],
        function: u32,
        (environment, this): (Option<ir::Value>, Option<ir::Value>),
        passed: Passed,
    ) -> Result<Vec<ir::Value>, String> {
        let callee = self.callee(function)?;
        if self.module.analysis.facts.bound(function) != environment.is_some() {
            return Err("a call of a bound closure without its record".into());
        }
        // A call with no receiver passes `undefined` to a callee whose `this` is a word (one that joins it with
        // objects): its word among objects, and a dynamic word's alike (`code::UNDEFINED_WORD`).
        let this = callee.this.is_pointer().then(|| {
            this.unwrap_or_else(|| code::constant(self.b, self.module.pointer, code::UNDEFINED_WORD))
        });
        let mut arguments: Vec<ir::Value> = environment.into_iter().chain(this).collect();
        for (at, param) in callee.params.iter().enumerate() {
            if param.held_rank().is_none()
                && !param.is_pointer()
                && *param != Val::Boolean
                && !param.held_pair()
            {
                continue;
            }
            let held = match self.passed(state, passed, at)? {
                Some((held, kind)) => self.conform(held, &kind, param)?,
                None => Held::Known,
            };
            self.push_argument(&mut arguments, held, param)?;
        }
        Ok(arguments)
    }

    /// The value `passed` holds at positional argument `at`, with its kind; `None` past its count (`undefined`).
    fn passed(
        &mut self,
        state: &[Val],
        passed: Passed,
        at: usize,
    ) -> Result<Option<(Held, Val)>, String> {
        match passed {
            Passed::Window(window) if window.count > at as u16 => {
                let kind = kinds::register(state, window.base + at as u16)?;
                Ok(Some((
                    self.read(usize::from(window.base) + at, &kind),
                    kind,
                )))
            }
            Passed::Forwarded(count) if at < count => {
                let kind = self
                    .kinds
                    .params
                    .get(at)
                    .cloned()
                    .ok_or("an argument past the parameters")?;
                Ok(Some((self.argument_held(at)?, kind)))
            }
            _ => Ok(None),
        }
    }

    /// Appends the words `held` passes a parameter of kind `param` in.
    fn push_argument(
        &mut self,
        arguments: &mut Vec<ir::Value>,
        held: Held,
        param: &Val,
    ) -> Result<(), String> {
        match (held, param.held_rank()) {
            (Held::Number(value, from), Some(rank)) => {
                arguments.push(self.widen(value, from, rank))
            }
            (Held::Pointer(value) | Held::Boolean(value), None) => arguments.push(value),
            (Held::Bytes(bytes, length), None) => arguments.extend([bytes, length]),
            // `undefined` (a missing argument) is the absent word of an int32-or-absent parameter (`optional_word`).
            (Held::Known, Some(kinds::RANK_OPTIONAL)) => {
                arguments.push(code::constant(self.b, ir::types::I64, code::ABSENT_INT32))
            }
            _ => return Err(format!("a parameter of {param:?} passed another kind")),
        }
        Ok(())
    }

    /// The value a call of `function` returned in the words `result`, as its return kind holds it.
    pub(super) fn call_held(&self, function: u32, result: &[ir::Value]) -> Result<Held, String> {
        let callee = self.callee(function)?;
        if let [bytes, length] = result[..] {
            return Ok(Held::Bytes(bytes, length));
        }
        let result = result.first().copied();
        Ok(match (callee.returns.held_rank(), result) {
            (Some(rank), Some(value)) => Held::Number(value, rank),
            (None, Some(value)) if callee.returns.is_pointer() => Held::Pointer(value),
            (None, Some(value)) if callee.returns == Val::Boolean => Held::Boolean(value),
            _ => Held::Known,
        })
    }
}

impl<'a> Emitter<'a, '_> {
    /// What the analysis knows of `function`, a reached one.
    pub(super) fn callee(&self, function: u32) -> Result<&'a kinds::FunctionKinds, String> {
        self.module
            .analysis
            .functions
            .get(function as usize)
            .and_then(Option::as_ref)
            .ok_or_else(|| "a call of an unreached function".to_owned())
    }
}

impl Emitter<'_, '_> {
    /// The function a construction of the class `body` runs as its constructor, where that is not `body` itself: a
    /// constructor that is `this.<method>.apply(this, arguments)` and returns `undefined`
    /// (`Function::forwarded_this_method`, Prototype's `Class.create`) whose solve names the one closure its
    /// forwarding call runs. That closure's call with the new object as `this` and the construction's own arguments
    /// is the constructor's whole effect, so the construction makes it in its place and returns the object as before.
    pub(super) fn forwarded_constructor(&self, body: u32) -> Option<u32> {
        let (program, analysis) = (self.module.program, self.module.analysis);
        let forwarded = program
            .function(analysis.bodies.origin(body))
            .forwarded_this_method(&program.constants)?;
        let pc = forwarded.call_pc as usize;
        let call = *analysis.bodies.code(body).get(pc)?;
        let kinds = analysis.functions.get(body as usize)?.as_ref()?;
        match kinds.states.slot(pc, usize::from(call.register_b()))? {
            Val::Apply(method) => Some(analysis.bodies.callee(body, pc, *method)),
            _ => None,
        }
    }
}

/// The site a restart names (`fallback::quench_restart`): the function's index above the pc's 32 bits.
fn restart_site(function: u32, pc: usize) -> i64 {
    (i64::from(function) << u32::BITS) | (pc as i64 & i64::from(u32::MAX))
}
