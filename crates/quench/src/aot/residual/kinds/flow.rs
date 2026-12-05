//! The forward solve of one function: its worklist, the handlers its throws reach, and the joins along its edges.
use super::*;

/// What `transfer` reads beside the instruction: the program and the functions solved so far.
pub(in crate::aot::residual) struct Context<'a> {
    pub(in crate::aot::residual) program: &'a ResidualProgram,
    pub(in crate::aot::residual) bodies: &'a super::super::bodies::Bodies,
    pub(in crate::aot::residual) functions: &'a [Option<FunctionKinds>],
    pub(in crate::aot::residual) registers: usize,
    /// The function the instruction is in, and its `this`.
    pub(in crate::aot::residual) function: u32,
    pub(in crate::aot::residual) this: &'a Val,
    /// The heap's facts as the last round left them.
    pub(in crate::aot::residual) facts: &'a super::super::heap::Facts,
}

/// The instructions waiting to be transferred: a stack, and a bitset with one bit per pc that
/// is set while the pc is on the stack.
struct Worklist {
    pending: Vec<usize>,
    queued: Vec<u64>,
}

impl Worklist {
    /// A worklist for `len` instructions that starts with the entry, instruction 0.
    fn starting(len: usize) -> Self {
        Self {
            pending: vec![0],
            queued: vec![0; len.div_ceil(BITS)],
        }
    }

    /// Queues `pc` unless it already waits.
    fn push(&mut self, pc: usize) {
        let (word, mask) = bit(pc);
        if self.queued[word] & mask == 0 {
            self.queued[word] |= mask;
            self.pending.push(pc);
        }
    }

    /// The instruction to transfer next, now no longer queued.
    fn pop(&mut self) -> Option<usize> {
        let pc = self.pending.pop()?;
        let (word, mask) = bit(pc);
        self.queued[word] &= !mask;
        Some(pc)
    }
}

/// The bits of a queued-pc word.
const BITS: usize = u64::BITS as usize;

/// The word and mask of `pc`'s bit in a worklist's bitset.
fn bit(pc: usize) -> (usize, u64) {
    (pc / BITS, 1 << (pc % BITS))
}

/// Function `index`'s kinds for its parameters and `this` in `current`, solved forward from its entry.
pub(in crate::aot::residual) fn solve(
    (program, bodies): (&ResidualProgram, &super::super::bodies::Bodies),
    index: usize,
    current: &FunctionKinds,
    functions: &[Option<FunctionKinds>],
    facts: &super::super::heap::Facts,
    out: &mut Out,
) -> Result<FunctionKinds, String> {
    let function = program.function(bodies.origin(index as u32));
    let resumable = plain_function(index, function)?;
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
    let mut walk = Walk::new(code, &cx, entry_kinds(&cx, function, current, out));
    walk.run(&cx, function, code, out)?;
    if resumable {
        check_routed(index, function, code, &walk)?;
    }
    let loops = super::super::loop_access::summarize(&cx, function, code, &walk.states);
    Ok(FunctionKinds {
        params: current.params.to_vec(),
        this: current.this.clone(),
        argc: current.argc,
        returns: walk.returns,
        throws: walk.throws,
        states: walk.states,
        relations: walk.tables,
        region: false,
        loops,
        refusals: walk.refusals,
    })
}

/// Checks that the states `walk` reached route the standard input of the resuming function `index`.
fn check_routed(
    index: usize,
    function: &quench_runtime::bytecode::Function,
    code: &[WideInstruction],
    walk: &Walk,
) -> Result<(), String> {
    super::super::stdin_lines::unrouted(function, code, &walk.states)
        .map_err(|reason| format!("{reason} (function {index})"))
}

/// Checks that `function` (`index`) is one the solve handles: a plain function, or an async one whose standard input is
/// proved its sole pending source (`super::super::stdin_lines::plain_async`), which resumes. Returns whether it resumes.
fn plain_function(
    index: usize,
    function: &quench_runtime::bytecode::Function,
) -> Result<bool, String> {
    // A `catch` is reached from what its range may raise (`raised`). A `finally` runs on the normal exit too,
    // through its return routing, which no row states, so it declines.
    let finally = function
        .handlers
        .iter()
        .any(|handler| handler.return_target.is_some());
    let resumable = super::super::stdin_lines::plain_async(function);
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

/// The kinds of a function's frame at its entry: its locals (`undefined`), its captures (`Top`) and the fields of `this`
/// (`super::super::heap::entry_fields`), then its parameters in the registers they home to, and in their locals where none does.
fn entry_kinds(
    cx: &Context<'_>,
    function: &quench_runtime::bytecode::Function,
    current: &FunctionKinds,
    out: &mut Out,
) -> Vec<Val> {
    let (params, registers) = (&current.params, cx.registers);
    let mut entry = vec![Val::Undefined; registers + usize::from(function.locals)];
    // Past the locals, what each capture last read or wrote (`super::super::heap::capture_home`): nothing known at entry.
    entry.resize(
        entry.len() + cx.bodies.captures(cx.function).len(),
        Val::Top,
    );
    // Past the captures, what each field of `this` holds and whether this activation stored it (`super::super::heap::this_home`).
    entry.extend(super::super::heap::entry_fields(
        cx.facts,
        &current.this,
        cx.bodies.this_fields(cx.function),
    ));
    // Only the declared parameters take a register: the arguments past them (a function that reads `arguments`) are
    // read by `ArgumentGet` alone, and must not overwrite the locals and captures past the registers.
    let declared = usize::from(function.params);
    for (slot, param) in entry.iter_mut().zip(params.iter().take(declared)) {
        *slot = param.clone();
    }
    // A parameter no register homes is its local slot's, in the frame or the environment its closures capture.
    for argument in unhomed(function) {
        if let Some(param) = params.get(usize::from(argument)) {
            if let Some(local) = entry.get_mut(registers + usize::from(argument)) {
                *local = param.clone();
            }
            out.facts
                .store_env(cx.function, usize::from(argument), param);
        }
    }
    entry
}

/// What a solve keeps as it walks a function: each pc's kinds and relations, the worklist, the loop heads, and what the
/// function returns, throws and refuses.
struct Walk {
    states: Vec<Option<Vec<Val>>>,
    tables: Vec<LeTable>,
    heads: trails::Heads,
    work: Worklist,
    returns: Val,
    throws: Val,
    refusals: Vec<String>,
}

impl Walk {
    /// The walk of `code` from its entry state, instruction 0.
    fn new(code: &[WideInstruction], cx: &Context<'_>, entry: Vec<Val>) -> Self {
        let mut states = vec![None; code.len()];
        states[0] = Some(entry);
        Self {
            states,
            tables: vec![LeTable::default(); code.len()],
            heads: trails::Heads::new(code, trails::indexed_keys(cx, code)),
            work: Worklist::starting(code.len()),
            returns: Val::Unset,
            throws: Val::Unset,
            refusals: Vec::new(),
        }
    }

    /// Transfers each queued instruction until no kinds change.
    fn run(
        &mut self,
        cx: &Context<'_>,
        function: &quench_runtime::bytecode::Function,
        code: &[WideInstruction],
        out: &mut Out,
    ) -> Result<(), String> {
        while let Some(pc) = self.work.pop() {
            self.step(cx, function, code, pc, out)?;
        }
        Ok(())
    }

    /// Transfers the instruction at `pc` over its state: what it may raise is routed first (`route_raise`), then its
    /// transfer is applied, and the result arrives at the successors (`arrive`).
    fn step(
        &mut self,
        cx: &Context<'_>,
        function: &quench_runtime::bytecode::Function,
        code: &[WideInstruction],
        pc: usize,
        out: &mut Out,
    ) -> Result<(), String> {
        let mut state = self.states[pc]
            .clone()
            .ok_or("an unreached instruction was queued")?;
        let instruction = code[pc];
        // A read of an unbound name raises: nothing runs past it.
        if !self.route_raise(cx, function, (pc, instruction), &state, out)?
            || raises_unbound(instruction)
        {
            return Ok(());
        }
        let mut rels = self.tables[pc].clone();
        // Only a point that holds rows settles them, so only it keeps the state it started from.
        let before = if rels.is_empty() {
            Vec::new()
        } else {
            state.clone()
        };
        let returned = match transfer(cx, pc, instruction, &mut state, &rels, out) {
            Ok(returned) => returned,
            Err(reason) => {
                self.refusals
                    .push(transfer_refusal(cx, function, pc, instruction, &reason));
                return Ok(());
            }
        };
        trails::settle(cx, pc, instruction, (&before, &state), &mut rels);
        self.arrive(cx, (pc, instruction), state, rels, returned, out)
    }

    /// Routes what the instruction at `pc` may raise (`raised`) to its handler or out of the function. `false` where its
    /// raise is refused, which is noted.
    fn route_raise(
        &mut self,
        cx: &Context<'_>,
        function: &quench_runtime::bytecode::Function,
        (pc, instruction): (usize, WideInstruction),
        state: &[Val],
        out: &mut Out,
    ) -> Result<bool, String> {
        match raised(cx, state, pc, instruction) {
            Ok(Some(thrown)) => self
                .raise(cx, function, (pc, instruction), state, thrown, out)
                .map(|()| true),
            Ok(None) => Ok(true),
            Err(reason) => {
                self.refusals
                    .push(format!("{reason} (function {} pc {pc})", cx.function));
                Ok(false)
            }
        }
    }

    /// Hands a thrown value to the handler that protects `pc` (`catch`), or leaves the function: the stores are published
    /// and the throw joins the function's throws.
    fn raise(
        &mut self,
        cx: &Context<'_>,
        function: &quench_runtime::bytecode::Function,
        (pc, instruction): (usize, WideInstruction),
        state: &[Val],
        thrown: Val,
        out: &mut Out,
    ) -> Result<(), String> {
        let Some(found) = handler(function, pc) else {
            let mut leaving = state.to_vec();
            super::super::heap::publish(cx, &mut leaving, &mut out.facts);
            self.throws = self.throws.join(&thrown);
            return Ok(());
        };
        self.catch(cx, instruction, state, thrown, found, out)
    }

    /// Joins the state a handler catches, the state before the instruction with the thrown value in its slot, into the
    /// handler's state, queueing the handler where that changes it.
    fn catch(
        &mut self,
        cx: &Context<'_>,
        instruction: WideInstruction,
        state: &[Val],
        thrown: Val,
        handler: &quench_runtime::bytecode::Handler,
        out: &mut Out,
    ) -> Result<(), String> {
        let mut caught = state.to_vec();
        // A call's throw comes back after the callee ran: what it may have written is the heap's.
        if instruction.op().control_flow_layout()
            == quench_runtime::bytecode::ControlFlowLayout::Call
        {
            super::super::heap::called_out(cx, &mut caught, &mut out.facts);
        }
        if let Some(slot) = thrown_slot(cx, &handler.slot) {
            unbind(&mut caught, slot);
            *caught
                .get_mut(slot)
                .ok_or("a thrown value past the frame")? = thrown;
        }
        let target = handler.target as usize;
        let changed = join_into(
            self.states
                .get_mut(target)
                .ok_or("a handler past the function")?,
            &caught,
            Val::join,
        );
        // A handler is entered from any point its range raises at, so it holds no relation.
        if changed || !self.tables[target].is_empty() {
            self.tables[target] = LeTable::default();
            self.work.push(target);
        }
        Ok(())
    }

    /// Publishes a state that leaves the activation by a return or a store that returns, then joins a returned value into
    /// the function's returns, or else propagates the state to the instruction's successors (`propagate`).
    fn arrive(
        &mut self,
        cx: &Context<'_>,
        (pc, instruction): (usize, WideInstruction),
        mut state: Vec<Val>,
        rels: LeTable,
        returned: Option<Val>,
        out: &mut Out,
    ) -> Result<(), String> {
        // Whatever leaves the activation by a return, a value's or a store's that returns, publishes its stores.
        if returned.is_some() || instruction.split_return().1 {
            super::super::heap::publish(cx, &mut state, &mut out.facts);
        }
        match returned {
            Some(value) => {
                self.returns = self.returns.join(&value);
                Ok(())
            }
            None => propagate(
                cx,
                (
                    &mut self.work,
                    &mut self.states,
                    &mut self.tables,
                    &self.heads,
                ),
                (pc, instruction),
                (&state, &rels),
            ),
        }
    }
}

/// The frame slot a handler stores its thrown value in, where it keeps one.
fn thrown_slot(
    cx: &Context<'_>,
    slot: &Option<quench_runtime::bytecode::ThrownValueSlot>,
) -> Option<usize> {
    match slot {
        Some(quench_runtime::bytecode::ThrownValueSlot::Register(register)) => {
            Some(usize::from(*register))
        }
        Some(quench_runtime::bytecode::ThrownValueSlot::Local(local)) => {
            Some(cx.registers + usize::from(*local))
        }
        None => None,
    }
}

/// The refusal a transfer that declines names: its reason, the function and its name, the pc and the opcode.
fn transfer_refusal(
    cx: &Context<'_>,
    function: &quench_runtime::bytecode::Function,
    pc: usize,
    instruction: WideInstruction,
    reason: &str,
) -> String {
    let name = function
        .name
        .and_then(|atom| cx.program.atoms.get(atom as usize))
        .map_or("<anonymous>", |name| name.as_ref());
    format!(
        "{reason} (function {} {name} pc {pc} {:?})",
        cx.function,
        instruction.op()
    )
}

/// Joins `state`, the kinds after the instruction at `pc`, into each successor's kinds, queueing
/// every successor whose kinds changed.
fn propagate(
    cx: &Context<'_>,
    (work, states, tables, heads): Points<'_>,
    (pc, instruction): (usize, WideInstruction),
    (state, rels): (&[Val], &LeTable),
) -> Result<(), String> {
    for next in super::super::loop_forms::successors(pc, instruction) {
        let Some(narrowed) =
            super::super::heap::narrowed(cx, state, (pc, instruction), next != pc + 1)
        else {
            continue;
        };
        // A branch the comparison's int32 ranges leave no value for is never taken: it carries no state to `next`.
        let Some(bounded) =
            super::super::ops::bounded(cx, &narrowed, (pc, instruction), next != pc + 1)
        else {
            continue;
        };
        let state = &*trails::narrowed(&bounded, rels);
        // Only a back edge widens (a loop's head); a forward one keeps the hull, so a comparison's narrowing holds.
        let combine: fn(&Val, &Val) -> Val = if next <= pc { Val::join } else { Val::hull };
        let previous = states.get(next).ok_or("a jump past the function")?;
        let table = heads.arriving(
            rels,
            state,
            (pc, next),
            previous.as_ref().map(|_| &tables[next]),
        );
        let changed = join_into(&mut states[next], state, combine);
        if changed || tables[next] != table {
            tables[next] = table;
            work.push(next);
        }
    }
    Ok(())
}

/// What a solve keeps per point: the worklist, each pc's register values and relations, and the loop heads.
type Points<'a> = (
    &'a mut Worklist,
    &'a mut [Option<Vec<Val>>],
    &'a mut [LeTable],
    &'a trails::Heads,
);

/// Joins `state` into the values a point holds (`slot`) in place, each register by `combine` (`Val::join` widens a
/// back edge, `Val::hull` keeps a forward one). An empty point takes `state`. Returns whether the point changed.
fn join_into(slot: &mut Option<Vec<Val>>, state: &[Val], combine: fn(&Val, &Val) -> Val) -> bool {
    let Some(old) = slot else {
        *slot = Some(state.to_vec());
        return true;
    };
    let mut changed = false;
    for (kept, incoming) in old.iter_mut().zip(state) {
        // Both joins are idempotent: a register that arrives as it is kept stays.
        if kept == incoming {
            continue;
        }
        let joined = combine(kept, incoming);
        if joined != *kept {
            *kept = joined;
            changed = true;
        }
    }
    changed
}
