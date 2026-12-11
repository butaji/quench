//! The per-function fixpoint: the worklist over each pc's state and the propagation of its edges.
use super::*;

pub(in crate::aot::residual) struct Context<'a> {
    pub(in crate::aot::residual) program: &'a ResidualProgram,
    pub(in crate::aot::residual) bodies: &'a crate::aot::residual::bodies::Bodies,
    pub(in crate::aot::residual) functions: &'a [Option<FunctionKinds>],
    pub(in crate::aot::residual) registers: usize,
    /// The function the instruction is in, and its `this`.
    pub(in crate::aot::residual) function: u32,
    pub(in crate::aot::residual) this: &'a Val,
    /// The heap's facts as the last round left them.
    pub(in crate::aot::residual) facts: &'a crate::aot::residual::heap::Facts,
}

/// The instructions waiting to be transferred: a stack, and a bitset with one bit per pc that
/// is set while the pc is on the stack.
pub(super) struct Worklist {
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
pub(super) const BITS: usize = u64::BITS as usize;

/// The word and mask of `pc`'s bit in a worklist's bitset.
pub(super) fn bit(pc: usize) -> (usize, u64) {
    (pc / BITS, 1 << (pc % BITS))
}

/// Function `index`'s kinds for its parameters and `this` in `current`, solved forward from its entry.
pub(super) fn solve(
    (program, bodies): (&ResidualProgram, &crate::aot::residual::bodies::Bodies),
    index: usize,
    current: &FunctionKinds,
    functions: &[Option<FunctionKinds>],
    facts: &crate::aot::residual::heap::Facts,
    out: &mut Out,
) -> Result<FunctionKinds, String> {
    let params = &current.params;
    let function = program.function(bodies.origin(index as u32));
    // A `catch` is reached from what its range may raise (`raised`). A `finally` runs on the normal exit too,
    // through its return routing, which no row states, so it declines.
    let finally = function
        .handlers
        .iter()
        .any(|handler| handler.return_target.is_some());
    let resumable = crate::aot::residual::stdin_lines::plain_async(function);
    if function.is_async && !resumable {
        return Err(format!(
            "function {index} is async, and no build-time run proved standard input its sole pending source"
        ));
    }
    if function.rest || function.is_generator || (finally && !resumable) {
        return Err(format!("function {index} is not a plain function"));
    }
    let code = bodies.code(index as u32);
    let registers = bodies.registers(index as u32);
    let cx = Context {
        program,
        bodies,
        functions,
        registers,
        function: index as u32,
        this: &current.this,
        facts,
    };
    let mut entry = vec![Val::Undefined; registers + usize::from(function.locals)];
    // Past the locals, what each capture last read or wrote (`heap::capture_home`): nothing known at entry.
    entry.resize(
        entry.len() + cx.bodies.captures(cx.function).len(),
        Val::Top,
    );
    // Past the captures, what each field of `this` holds and whether this activation stored it (`heap::this_home`).
    entry.extend(crate::aot::residual::heap::entry_fields(
        facts,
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
                .store_env(index as u32, usize::from(argument), param);
        }
    }
    let held = crate::aot::residual::states::States::estimate(code.len(), entry.len());
    if held > STATE_LIMIT.with(std::cell::Cell::get) {
        WORK_LEFT.with(|left| left.set(0));
        return Err(format!(
            "function {index}'s states would hold {held} values ({} pcs of {registers} registers, {} locals, {} captures, \
             {} slots in all), past the program's budget",
            code.len(),
            function.locals,
            cx.bodies.captures(cx.function).len(),
            entry.len(),
        ));
    }
    let mut states = crate::aot::residual::states::States::new(code.len(), entry.len());
    let mut tables = vec![LeTable::default(); code.len()];
    let handlers = function.handlers.iter().map(|handler| handler.target as usize);
    let mut heads = crate::aot::residual::heads::Heads::new(code, handlers, trails::indexed_keys(&cx, code));
    let mut returns = Val::Unset;
    let mut throws = Val::Unset;
    let mut work = Worklist::starting(code.len());
    let mut refusals = Vec::new();
    states.set(0, &entry);
    // The point's state the instruction steps, and the one it started from: buffers each step refills.
    let (mut state, mut before) = (Vec::new(), Vec::new());
    // The successor the last step left `state` as the kinds of (`propagate`): popped next, it needs no reload.
    let mut held = None;
    while let Some(pc) = work.pop() {
        if held.take() != Some(pc) && !states.load(pc, &mut state) {
            return Err("an unreached instruction was queued".into());
        }
        spend(state.len())?;
        // What the instruction may raise goes to the handler that protects it, with the state before it, or leaves
        // the function.
        // The staged operation the record performs, decoded once for the step (`Operation::of`).
        let operation = Operation::<u64, ()>::of(code[pc].split_return().0);
        let thrown = match raised(&cx, &state, pc, (code[pc], operation.as_ref())) {
            Ok(thrown) => thrown,
            Err(reason) => {
                refusals.push(format!("{reason} (function {index} pc {pc})"));
                continue;
            }
        };
        if let Some(thrown) = thrown {
            match handler(function, pc) {
                Some(handler) => {
                    let mut caught = state.clone();
                    // A call's throw comes back after the callee ran: what it may have written is the heap's.
                    if code[pc].op().control_flow_layout()
                        == quench_runtime::bytecode::ControlFlowLayout::Call
                    {
                        crate::aot::residual::heap::called_out(&cx, &mut caught, &mut out.facts);
                    }
                    let slot = match handler.slot {
                        Some(quench_runtime::bytecode::ThrownValueSlot::Register(register)) => {
                            Some(usize::from(register))
                        }
                        Some(quench_runtime::bytecode::ThrownValueSlot::Local(local)) => {
                            Some(registers + usize::from(local))
                        }
                        None => None,
                    };
                    if let Some(slot) = slot {
                        unbind(&mut caught, slot);
                        *caught
                            .get_mut(slot)
                            .ok_or("a thrown value past the frame")? = thrown;
                    }
                    let target = handler.target as usize;
                    if target >= states.len() {
                        return Err("a handler past the function".into());
                    }
                    let (changed, _) = states.join(target, &caught, Val::join);
                    // A handler is entered from any point its range raises at, so it holds no relation.
                    if changed || !tables[target].is_empty() {
                        tables[target] = LeTable::default();
                        work.push(target);
                    }
                }
                // A throw leaves the activation as a return does: its stores are published (`heap::publish`).
                None => {
                    let mut leaving = state.clone();
                    crate::aot::residual::heap::publish(&cx, &mut leaving, &mut out.facts);
                    throws = throws.join(&thrown);
                }
            }
        }
        // A read of an unbound name raises, a field read of `null` or `undefined` faults, and a trap restarts the run as
        // the engine's: nothing runs past any.
        if raises_unbound(code[pc])
            || crate::aot::residual::ops::faults(&state, code[pc])
            || crate::aot::residual::ops::traps(&cx, &state, code[pc])
        {
            continue;
        }
        let mut rels = tables[pc].clone();
        // Only a point that holds rows settles them, so only it keeps the state it started from.
        if rels.is_empty() {
            before.clear();
        } else {
            before.clone_from(&state);
        }
        let returned = match transfer(
            &cx,
            pc,
            (code[pc], operation.as_ref()),
            &mut state,
            &rels,
            out,
        ) {
            Ok(returned) => returned,
            Err(reason) => {
                let name = function
                    .name
                    .and_then(|atom| cx.program.atoms.get(atom as usize))
                    .map_or("<anonymous>", |name| name.as_ref());
                refusals.push(format!(
                    "{reason} (function {index} {name} pc {pc} {:?})",
                    code[pc].op()
                ));
                // The refusal fails the solve, which goes on only to find what the code past it calls: a store writes
                // no register, so the state it started from flows on, and the copies those calls take join this retry
                // rather than one retry each.
                if code[pc].written_registers().next().is_none() && !code[pc].split_return().1 {
                    states.load(pc, &mut state);
                    held = propagate(
                        &cx,
                        (&mut work, &mut states, &mut tables, &mut heads),
                        (pc, code[pc]),
                        (&state, &rels),
                    )?;
                }
                continue;
            }
        };
        trails::settle(&cx, pc, code[pc], (&before, &state), &mut rels);
        // Whatever leaves the activation by a return, a value's or a store's that returns, publishes its stores.
        if returned.is_some() || code[pc].split_return().1 {
            crate::aot::residual::heap::publish(&cx, &mut state, &mut out.facts);
        }
        match returned {
            Some(value) => returns = returns.join(&value),
            None => {
                held = propagate(
                    &cx,
                    (&mut work, &mut states, &mut tables, &mut heads),
                    (pc, code[pc]),
                    (&state, &rels),
                )?;
            }
        }
    }
    if resumable {
        crate::aot::residual::stdin_lines::unrouted(function, code, &states)
            .map_err(|reason| format!("{reason} (function {index})"))?;
    }
    let state_unions = crate::aot::residual::union::last_distinct(
        states
            .values()
            .filter_map(crate::aot::residual::union::array_union)
            .collect(),
    );
    Ok(FunctionKinds {
        params: params.to_vec(),
        this: current.this.clone(),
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

/// Joins `state`, the kinds after the instruction at `pc`, into each successor's kinds, queueing
/// every successor whose kinds changed. The last successor queued whose kinds are now `state` itself, unnarrowed, which
/// `state` already holds when it is popped next.
pub(super) fn propagate(
    cx: &Context<'_>,
    (work, states, tables, heads): Points<'_>,
    (pc, instruction): (usize, WideInstruction),
    (state, rels): (&[Val], &LeTable),
) -> Result<Option<usize>, String> {
    let (after, mut held) = (state, None);
    let mut targets = smallvec::SmallVec::<[usize; 2]>::new();
    quench_runtime::bytecode::for_each_instruction_successor(pc, instruction, |next| {
        targets.push(next)
    });
    for next in targets {
        let jumps = next != pc + 1;
        let Some(narrowed) = crate::aot::residual::heap::narrowed(cx, state, (pc, instruction), jumps) else {
            continue;
        };
        // A branch the comparison's int32 ranges leave no value for is never taken: it carries no state to `next`.
        let Some(bounded) = crate::aot::residual::ops::bounded(cx, &narrowed, (pc, instruction), jumps) else {
            continue;
        };
        let state = &*trails::narrowed(&bounded, rels);
        // Only a back edge widens (a loop's head); a forward one keeps the hull, so a comparison's narrowing holds.
        let combine: fn(&Val, &Val) -> Val = if next <= pc { Val::head_join } else { Val::hull };
        if next >= states.len() {
            return Err("a jump past the function".into());
        }
        let table = heads.arriving(
            rels,
            state,
            (pc, next),
            states.reached(next).then(|| &tables[next]),
        );
        // A pc one edge enters holds the state that edge brings: the edge's state only grows, so the join is the state.
        let (changed, exact) = match heads.entered_once(next) {
            true => (states.set(next, state), (true, true)).1,
            false => states.join(next, state, combine),
        };
        if changed | table.is_some() {
            work.push(next);
            held = (exact && std::ptr::eq(state, after)).then_some(next);
        }
        if let Some(table) = table {
            tables[next] = table;
        }
    }
    Ok(held)
}

/// What a solve keeps per point: the worklist, each pc's register values and relations, and the loop heads.
pub(super) type Points<'a> = (
    &'a mut Worklist,
    &'a mut crate::aot::residual::states::States,
    &'a mut [LeTable],
    &'a crate::aot::residual::heads::Heads,
);
