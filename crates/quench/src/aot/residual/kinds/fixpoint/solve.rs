//! The solve of one function's kinds: its entry state, its budget and the worklist over its points.
use super::*;

/// Function `index`'s kinds for its parameters and `this` in `current`, solved forward from its entry.
pub(in crate::aot::residual::kinds) fn solve(
    (program, bodies): (&ResidualProgram, &crate::aot::residual::bodies::Bodies),
    index: usize,
    current: &FunctionKinds,
    functions: &[Option<FunctionKinds>],
    facts: &crate::aot::residual::heap::Facts,
    out: &mut Out,
) -> Result<FunctionKinds, String> {
    let function = program.function(bodies.origin(index as u32));
    let resumable = plain_function(function, index, facts.run.host)?;
    let code = bodies.code(index as u32);
    let cx = Context {
        program,
        bodies,
        functions,
        registers: bodies.registers(index as u32),
        function: index as u32,
        this: &current.this,
        facts,
    };
    let entry = entry_state(&cx, current, function, out);
    check_budget(&cx, function, code.len(), entry.len())?;
    let mut solver = Solver::new(cx, function, code, &entry, out);
    solver.run()?;
    solver.finish(current, resumable)
}

/// Whether `function` is a plain function the kinds solve (`Ok(false)`), or one that resumes on standard input
/// (`Ok(true)`, `stdin_lines::plain_async`).
fn plain_function(
    function: &quench_runtime::bytecode::Function,
    index: usize,
    host: crate::aot::residual::kinds::Host,
) -> Result<bool, String> {
    // A `catch` is reached from what its range may raise (`raised`). A `finally` runs on the normal exit too,
    // through its return routing, which no row states, so it declines.
    let finally = function
        .handlers
        .iter()
        .any(|handler| handler.return_target.is_some());
    let resumable = crate::aot::residual::stdin_lines::plain_async(function, host);
    if function.is_async && !resumable {
        return Err(format!(
            "function {index} is async, and no build-time run proved standard input its sole pending source"
        ));
    }
    if function.rest || function.is_generator || (finally && !resumable) {
        return Err(format!("function {index} is not a plain function"));
    }
    Ok(resumable)
}

/// The entry state of `cx`'s function: its declared parameters, its unhomed parameters' local slots (and the
/// environment they are captured in), and the fields of `this`.
fn entry_state(
    cx: &Context<'_>,
    current: &FunctionKinds,
    function: &quench_runtime::bytecode::Function,
    out: &mut Out,
) -> Vec<Val> {
    let params = &current.params;
    let registers = cx.registers;
    let mut entry = vec![Val::Undefined; registers + usize::from(function.locals)];
    // Past the locals, what each capture last read or wrote (`heap::capture_home`): nothing known at entry.
    entry.resize(
        entry.len() + cx.bodies.captures(cx.function).len(),
        Val::Top,
    );
    // Past the captures, what each field of `this` holds and whether this activation stored it (`heap::this_home`).
    entry.extend(crate::aot::residual::heap::entry_fields(
        cx.facts,
        &current.this,
        cx.bodies.this_fields(cx.function),
    ));
    // Only the declared parameters take a register: the arguments past them (a function that reads `arguments`) are
    // read by `ArgumentGet` alone, and must not overwrite the locals and captures past the registers.
    let declared = usize::from(function.params);
    for (slot, param) in entry.iter_mut().zip(params.iter().take(declared)) {
        *slot = *param;
    }
    // A parameter no register homes is its local slot's, in the frame or the environment its closures capture.
    for argument in unhomed(function) {
        if let Some(param) = params.get(usize::from(argument)) {
            if let Some(local) = entry.get_mut(registers + usize::from(argument)) {
                *local = *param;
            }
            out.facts
                .store_env(cx.function, usize::from(argument), param);
        }
    }
    entry
}

/// Refuses a function whose states would hold more values than the program's budget allows.
fn check_budget(
    cx: &Context<'_>,
    function: &quench_runtime::bytecode::Function,
    code_len: usize,
    entry_len: usize,
) -> Result<(), String> {
    let held = crate::aot::residual::states::States::estimate(code_len, entry_len);
    if !cx.facts.run.holds(held) {
        return Err(format!(
            "function {}'s states would hold {held} values ({} pcs of {} registers, {} locals, {} captures, \
             {} slots in all), past the program's budget",
            cx.function,
            code_len,
            cx.registers,
            function.locals,
            cx.bodies.captures(cx.function).len(),
            entry_len,
        ));
    }
    Ok(())
}

/// The state of one function's solve: its points' states, relations and worklist, and what its returns and throws
/// join to.
struct Solver<'a, 'o> {
    cx: Context<'a>,
    function: &'a quench_runtime::bytecode::Function,
    code: &'a [WideInstruction],
    out: &'o mut Out,
    states: crate::aot::residual::states::States,
    tables: Vec<LeTable>,
    heads: crate::aot::residual::heads::Heads,
    work: Worklist,
    refusals: Vec<String>,
    returns: Val,
    throws: Val,
    /// The point's state the instruction steps, and the one it started from: buffers each step refills.
    state: Vec<Val>,
    before: Vec<Val>,
    /// The successor the last step left `state` as the kinds of (`propagate`): popped next, it needs no reload.
    held: Option<usize>,
}

impl<'a, 'o> Solver<'a, 'o> {
    /// The solve of `cx`'s function from `entry`, its worklist starting at instruction 0.
    fn new(
        cx: Context<'a>,
        function: &'a quench_runtime::bytecode::Function,
        code: &'a [WideInstruction],
        entry: &[Val],
        out: &'o mut Out,
    ) -> Self {
        let handlers = function
            .handlers
            .iter()
            .map(|handler| handler.target as usize);
        let heads = crate::aot::residual::heads::Heads::new(
            code,
            handlers,
            trails::indexed_keys(&cx, code),
        );
        let mut states = crate::aot::residual::states::States::new(code.len(), entry.len());
        states.set(0, entry);
        Self {
            cx,
            function,
            code,
            out,
            states,
            tables: vec![LeTable::default(); code.len()],
            heads,
            work: Worklist::starting(code.len()),
            refusals: Vec::new(),
            returns: Val::Unset,
            throws: Val::Unset,
            state: Vec::new(),
            before: Vec::new(),
            held: None,
        }
    }

    /// Transfers every queued instruction until none waits.
    fn run(&mut self) -> Result<(), String> {
        while let Some(pc) = self.work.pop() {
            self.load(pc)?;
            self.step(pc)?;
        }
        Ok(())
    }

    /// Loads the state of `pc` into the buffer, unless the last step left it there.
    fn load(&mut self, pc: usize) -> Result<(), String> {
        if self.held.take() != Some(pc) && !self.states.load(pc, &mut self.state) {
            return Err("an unreached instruction was queued".into());
        }
        self.cx.facts.run.spend(self.state.len())
    }

    /// Transfers the instruction at `pc` from the loaded state: what it may raise goes to its handler, then its
    /// effect on the state flows to its successors, or joins the function's returns.
    fn step(&mut self, pc: usize) -> Result<(), String> {
        let code = self.code;
        // The staged operation the record performs, decoded once for the step (`Operation::of`).
        let operation = Operation::<u64, ()>::of(code[pc].split_return().0);
        if !self.raise_checked(pc, operation.as_ref())? {
            return Ok(());
        }
        // A read of an unbound name raises, a field read of `null` or `undefined` faults, and a trap restarts the run as
        // the engine's: nothing runs past any.
        if self.cx.facts.run.raises_unbound(code[pc])
            || crate::aot::residual::ops::faults(&self.state, code[pc])
            || crate::aot::residual::ops::traps(&self.cx, &self.state, code[pc])
        {
            return Ok(());
        }
        self.transfer_at(pc, operation.as_ref())
    }

    /// Keeps the state the instruction starts from, but only where the point holds rows that settle against it.
    fn keep_before(&mut self, rels: &LeTable) {
        if rels.is_empty() {
            self.before.clear();
        } else {
            self.before.clone_from(&self.state);
        }
    }

    /// Sends what the instruction at `pc` may raise to its handler. `false` where the raise was refused, which ends
    /// the step.
    fn raise_checked(
        &mut self,
        pc: usize,
        operation: Option<&Operation<u64, ()>>,
    ) -> Result<bool, String> {
        match raised(&self.cx, &self.state, pc, (self.code[pc], operation)) {
            Ok(Some(thrown)) => self.raise(pc, thrown).map(|()| true),
            Ok(None) => Ok(true),
            Err(reason) => {
                self.refusals
                    .push(format!("{reason} (function {} pc {pc})", self.cx.function));
                Ok(false)
            }
        }
    }

    /// Applies the instruction at `pc` to the loaded state, then joins its result into its successors or returns.
    fn transfer_at(
        &mut self,
        pc: usize,
        operation: Option<&Operation<u64, ()>>,
    ) -> Result<(), String> {
        let code = self.code;
        let mut rels = self.tables[pc].clone();
        self.keep_before(&rels);
        let returned = match transfer(
            &self.cx,
            pc,
            (code[pc], operation),
            &mut self.state,
            &rels,
            self.out,
        ) {
            Ok(returned) => returned,
            Err(reason) => return self.refuse_transfer(pc, reason, &rels),
        };
        trails::settle(
            &self.cx,
            pc,
            code[pc],
            (&self.before, &self.state),
            &mut rels,
        );
        // Whatever leaves the activation by a return, a value's or a store's that returns, publishes its stores.
        if returned.is_some() || code[pc].split_return().1 {
            crate::aot::residual::heap::publish(&self.cx, &mut self.state, &mut self.out.facts);
        }
        match returned {
            Some(value) => self.returns = self.returns.join(&value, &self.cx.facts.run.lattice),
            None => self.held = self.advance(pc, &rels)?,
        }
        Ok(())
    }

    /// The refusal of the transfer at `pc`: it fails the solve, which goes on only to find what the code past it calls.
    fn refuse_transfer(&mut self, pc: usize, reason: String, rels: &LeTable) -> Result<(), String> {
        let code = self.code;
        let program = self.cx.program;
        let name = self
            .function
            .name
            .and_then(|atom| program.atoms.get(atom as usize))
            .map_or("<anonymous>", |name| name);
        self.refusals.push(format!(
            "{reason} (function {} {name} pc {pc} {:?})",
            self.cx.function,
            code[pc].op()
        ));
        // A store writes no register, so the state it started from flows on, and the copies those calls take join this
        // retry rather than one retry each.
        if code[pc].written_registers().next().is_none() && !code[pc].split_return().1 {
            self.states.load(pc, &mut self.state);
            self.held = self.advance(pc, rels)?;
        }
        Ok(())
    }

    /// Joins the state after `pc` into its successors (`propagate`).
    fn advance(&mut self, pc: usize, rels: &LeTable) -> Result<Option<usize>, String> {
        propagate(
            &self.cx,
            (
                &mut self.work,
                &mut self.states,
                &mut self.tables,
                &mut self.heads,
            ),
            (pc, self.code[pc]),
            (&self.state, rels),
        )
    }

    /// Sends what the instruction at `pc` may raise to the handler that protects it, or out of the function.
    fn raise(&mut self, pc: usize, thrown: Val) -> Result<(), String> {
        match handler(self.function, pc) {
            Some(handler) => self.enter_handler(pc, handler, thrown),
            // A throw leaves the activation as a return does: its stores are published (`heap::publish`).
            None => {
                let mut leaving = self.state.clone();
                crate::aot::residual::heap::publish(&self.cx, &mut leaving, &mut self.out.facts);
                self.throws = self.throws.join(&thrown, &self.cx.facts.run.lattice);
                Ok(())
            }
        }
    }

    /// Joins the state a handler is entered with, the state before the raising instruction with the thrown value in
    /// its slot, into the handler's target.
    fn enter_handler(
        &mut self,
        pc: usize,
        handler: &quench_runtime::bytecode::Handler,
        thrown: Val,
    ) -> Result<(), String> {
        let mut caught = self.state.clone();
        // A call's throw comes back after the callee ran: what it may have written is the heap's.
        if self.code[pc].op().control_flow_layout()
            == quench_runtime::bytecode::ControlFlowLayout::Call
        {
            crate::aot::residual::heap::called_out(&self.cx, &mut caught, &mut self.out.facts);
        }
        if let Some(slot) = thrown_slot(handler, self.cx.registers) {
            unbind(&self.cx.facts.run, &mut caught, slot);
            *caught
                .get_mut(slot)
                .ok_or("a thrown value past the frame")? = thrown;
        }
        let target = handler.target as usize;
        if target >= self.states.len() {
            return Err("a handler past the function".into());
        }
        let (changed, _) =
            self.states
                .join(target, &caught, Widen::widened(&self.cx.facts.run.lattice));
        // A handler is entered from any point its range raises at, so it holds no relation.
        if changed || !self.tables[target].is_empty() {
            self.tables[target] = LeTable::default();
            self.work.push(target);
        }
        Ok(())
    }

    /// The function's kinds once its worklist is empty.
    fn finish(self, current: &FunctionKinds, resumable: bool) -> Result<FunctionKinds, String> {
        let Self {
            cx,
            function,
            code,
            states,
            tables,
            returns,
            throws,
            refusals,
            ..
        } = self;
        if resumable {
            crate::aot::residual::stdin_lines::unrouted(function, code, &states)
                .map_err(|reason| format!("{reason} (function {})", cx.function))?;
        }
        let state_unions = live_unions(&cx, code, &states);
        Ok(FunctionKinds {
            params: current.params.clone(),
            this: current.this,
            argc: current.argc,
            plain: current.plain,
            returns,
            throws,
            states,
            relations: tables,
            regions: Default::default(),
            loops: Vec::new(),
            refusals,
            state_unions,
        })
    }
}

/// The unions of arrays the function's states hold where a later read may see them: a register no path reads before
/// writing it again (a temporary reused for two arrays, joined at a loop head) links no arrays (`union::link_arrays`).
fn live_unions(
    cx: &Context<'_>,
    code: &[WideInstruction],
    states: &crate::aot::residual::states::States,
) -> Vec<std::rc::Rc<[(u32, u32)]>> {
    let live = |pc: usize, slot: usize| match quench_runtime::bytecode::Register::try_from(slot) {
        Ok(register) if slot < cx.registers => {
            !crate::aot::residual::split_fold::dead_at(cx.program, code, pc, register)
        }
        _ => true,
    };
    let mut unions = Vec::new();
    for (pc, state) in states.iter().enumerate() {
        for (slot, kind) in state.iter().flat_map(|state| state.iter().enumerate()) {
            match crate::aot::residual::union::array_union(kind) {
                Some(sites) if live(pc, slot) => unions.push(sites),
                _ => {}
            }
        }
    }
    crate::aot::residual::union::last_distinct(unions)
}

/// The slot a handler stores the thrown value in: a register, or a local past the registers.
fn thrown_slot(handler: &quench_runtime::bytecode::Handler, registers: usize) -> Option<usize> {
    match handler.slot {
        Some(quench_runtime::bytecode::ThrownValueSlot::Register(register)) => {
            Some(usize::from(register))
        }
        Some(quench_runtime::bytecode::ThrownValueSlot::Local(local)) => {
            Some(registers + usize::from(local))
        }
        None => None,
    }
}
