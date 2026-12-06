//! The solve of one function (`solve`): its kinds forward from the entry over a worklist of points, each point's state
//! transferred by `transfer` and joined into its successors (`propagate`), and what it may raise routed to its handler.
use super::*;
use crate::aot::residual::{bodies::Bodies, heap, stdin_lines, trails, union};
use quench_runtime::bytecode::{ControlFlowLayout, Function, Handler, ThrownValueSlot};

/// One function's solve in progress: its context, the state each point holds and its relations, the points still to
/// transfer, and what its returns, throws and refusals come to.
struct Solve<'a> {
    cx: Context<'a>,
    index: usize,
    function: &'a Function,
    code: &'a [WideInstruction],
    states: Vec<Option<Vec<Val>>>,
    tables: Vec<LeTable>,
    heads: trails::Heads,
    work: Worklist,
    returns: Val,
    throws: Val,
    refusals: Vec<String>,
    /// The point's state the instruction steps, and the one it started from: buffers each step refills.
    state: Vec<Val>,
    before: Vec<Val>,
}

impl<'a> Solve<'a> {
    /// The solve of `code` from its entry state, which the entry point (instruction 0) holds.
    fn new(
        cx: Context<'a>,
        index: usize,
        function: &'a Function,
        code: &'a [WideInstruction],
        entry: Vec<Val>,
    ) -> Self {
        let mut states: Vec<Option<Vec<Val>>> = vec![None; code.len()];
        states[0] = Some(entry);
        let heads = trails::Heads::new(code, trails::indexed_keys(&cx, code));
        Self {
            cx,
            index,
            function,
            code,
            states,
            tables: vec![LeTable::default(); code.len()],
            heads,
            work: Worklist::starting(code.len()),
            returns: Val::Unset,
            throws: Val::Unset,
            refusals: Vec::new(),
            state: Vec::new(),
            before: Vec::new(),
        }
    }

    /// Transfers the point `pc`: what it may raise goes to its handler or leaves the function, then the instruction steps
    /// the state the point holds, and the state after it joins into the successors.
    fn step(&mut self, pc: usize, out: &mut Out) -> Result<(), String> {
        self.state
            .clone_from(self.states[pc].as_ref().ok_or("an unreached instruction was queued")?);
        spend(self.state.len())?;
        let instruction = self.code[pc];
        // The staged operation the record performs, decoded once for the step (`Operation::of`).
        let operation = Operation::<u64, ()>::of(instruction.split_return().0);
        let site = (instruction, operation.as_ref());
        match raised(&self.cx, &self.state, pc, site) {
            Ok(Some(thrown)) => self.throw(pc, thrown, out)?,
            Ok(None) => {}
            Err(reason) => {
                self.refusals
                    .push(format!("{reason} (function {} pc {pc})", self.index));
                return Ok(());
            }
        }
        // A read of an unbound name raises: nothing runs past it.
        if raises_unbound(instruction) {
            return Ok(());
        }
        self.transfer_point(pc, site, out)
    }

    /// Applies the instruction at `pc` to the state the point holds (`transfer`), refusing it where the transfer declines,
    /// then joins the state after it into the successors (`propagate`), or returns the value it returns.
    fn transfer_point(
        &mut self,
        pc: usize,
        (instruction, operation): (WideInstruction, Option<&Operation<u64, ()>>),
        out: &mut Out,
    ) -> Result<(), String> {
        let mut rels = self.tables[pc].clone();
        // Only a point that holds rows settles them, so only it keeps the state it started from.
        if rels.is_empty() {
            self.before.clear();
        } else {
            self.before.clone_from(&self.state);
        }
        let returned = match transfer(&self.cx, pc, (instruction, operation), &mut self.state, &rels, out) {
            Ok(returned) => returned,
            Err(reason) => {
                self.refuse_transfer(pc, reason);
                return Ok(());
            }
        };
        trails::settle(&self.cx, pc, instruction, (&self.before, &self.state), &mut rels);
        self.advance(pc, instruction, returned, &rels, out)
    }

    /// Publishes the stores of an activation that leaves by a return (`heap::publish`), then either joins the returned value
    /// into the function's returns, or joins the state after `pc` into its successors (`propagate`).
    fn advance(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        returned: Option<Val>,
        rels: &LeTable,
        out: &mut Out,
    ) -> Result<(), String> {
        // Whatever leaves the activation by a return, a value's or a store's that returns, publishes its stores.
        if returned.is_some() || instruction.split_return().1 {
            heap::publish(&self.cx, &mut self.state, &mut out.facts);
        }
        match returned {
            Some(value) => self.returns = self.returns.join(&value),
            None => propagate(
                &self.cx,
                (&mut self.work, &mut self.states, &mut self.tables, &self.heads),
                (pc, instruction),
                (&self.state, rels),
            )?,
        }
        Ok(())
    }

    /// Refuses the instruction at `pc`, whose transfer declined with `reason`, naming its function, name and op.
    fn refuse_transfer(&mut self, pc: usize, reason: String) {
        let program = self.cx.program;
        let name = self
            .function
            .name
            .and_then(|atom| program.atoms.get(atom as usize))
            .map_or("<anonymous>", |name| name.as_ref());
        let refusal = format!(
            "{reason} (function {} {name} pc {pc} {:?})",
            self.index,
            self.code[pc].op()
        );
        self.refusals.push(refusal);
    }

    /// Routes a value thrown at `pc`: to the handler that protects it, else out of the function, whose stores publish.
    fn throw(&mut self, pc: usize, thrown: Val, out: &mut Out) -> Result<(), String> {
        match handler(self.function, pc) {
            Some(handler) => self.catch(pc, handler, thrown, out),
            // A throw leaves the activation as a return does: its stores are published (`heap::publish`).
            None => {
                let mut leaving = self.state.clone();
                heap::publish(&self.cx, &mut leaving, &mut out.facts);
                self.throws = self.throws.join(&thrown);
                Ok(())
            }
        }
    }

    /// Joins the state the throw at `pc` hands its handler into the handler's point: the state before the instruction, with
    /// the thrown value in the handler's slot, and the heap as a call's callees left it.
    fn catch(&mut self, pc: usize, handler: &Handler, thrown: Val, out: &mut Out) -> Result<(), String> {
        let mut caught = self.state.clone();
        // A call's throw comes back after the callee ran: what it may have written is the heap's.
        if self.code[pc].op().control_flow_layout() == ControlFlowLayout::Call {
            heap::called_out(&self.cx, &mut caught, &mut out.facts);
        }
        if let Some(slot) = self.thrown_slot(handler) {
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

    /// The frame slot a handler's thrown value is stored in: a register, or a local past the registers.
    fn thrown_slot(&self, handler: &Handler) -> Option<usize> {
        match handler.slot {
            Some(ThrownValueSlot::Register(register)) => Some(usize::from(register)),
            Some(ThrownValueSlot::Local(local)) => Some(self.cx.registers + usize::from(local)),
            None => None,
        }
    }

    /// The kinds the solve answers: its returns and throws, the state and relations of each point, and its refusals, with
    /// the standard input proof of a resumable function (`stdin_lines::unrouted`).
    fn finish(self, current: &FunctionKinds, resumable: bool) -> Result<FunctionKinds, String> {
        if resumable {
            stdin_lines::unrouted(self.function, self.code, &self.states)
                .map_err(|reason| format!("{reason} (function {})", self.index))?;
        }
        let state_unions = union::last_distinct(
            self.states
                .iter()
                .flatten()
                .flatten()
                .filter_map(|kind| match kind {
                    Val::Arrays(sites) => Some(sites.get()),
                    _ => None,
                })
                .collect(),
        );
        Ok(FunctionKinds {
            params: current.params.to_vec(),
            this: current.this.clone(),
            argc: current.argc,
            plain: current.plain,
            returns: self.returns,
            throws: self.throws,
            states: self.states,
            relations: self.tables,
            region: false,
            loops: Vec::new(),
            refusals: self.refusals,
            state_unions,
        })
    }
}

/// Function `index`'s kinds for its parameters and `this` in `current`, solved forward from its entry.
pub(super) fn solve(
    (program, bodies): (&ResidualProgram, &Bodies),
    index: usize,
    current: &FunctionKinds,
    functions: &[Option<FunctionKinds>],
    facts: &Facts,
    out: &mut Out,
) -> Result<FunctionKinds, String> {
    let function = program.function(bodies.origin(index as u32));
    let resumable = solvable(index, function)?;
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
    let entry = entry_state(&cx, index, code, current, function, out)?;
    let mut run = Solve::new(cx, index, function, code, entry);
    while let Some(pc) = run.work.pop() {
        run.step(pc, out)?;
    }
    run.finish(current, resumable)
}

/// Whether function `index` is one a solve takes, and whether it is resumable: an async function is, where standard
/// input proves it has no other pending source (`stdin_lines::plain_async`); a generator, a rest function, or a `finally`
/// that standard input does not resume is refused.
fn solvable(index: usize, function: &Function) -> Result<bool, String> {
    // A `catch` is reached from what its range may raise (`raised`). A `finally` runs on the normal exit too,
    // through its return routing, which no row states, so it declines.
    let finally = function
        .handlers
        .iter()
        .any(|handler| handler.return_target.is_some());
    let resumable = stdin_lines::plain_async(function);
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

/// The frame a solve starts from: `undefined` locals, `Top` captures, and `this`'s fields as the heap holds them.
fn entry_frame(cx: &Context<'_>, current: &FunctionKinds, function: &Function) -> Vec<Val> {
    let mut entry = vec![Val::Undefined; cx.registers + usize::from(function.locals)];
    // Past the locals, what each capture last read or wrote (`heap::capture_home`): nothing known at entry.
    entry.resize(
        entry.len() + cx.bodies.captures(cx.function).len(),
        Val::Top,
    );
    // Past the captures, what each field of `this` holds and whether this activation stored it (`heap::this_home`).
    entry.extend(heap::entry_fields(
        cx.facts,
        &current.this,
        cx.bodies.this_fields(cx.function),
    ));
    entry
}

/// Binds the declared parameters to the entry frame's registers, and each parameter no register homes to its local slot
/// and the environment its closures capture (`unhomed`). The arguments past the declared ones are read by `ArgumentGet`
/// alone, so they never overwrite the locals and captures past the registers.
fn bind_parameters(
    entry: &mut [Val],
    (index, registers): (usize, usize),
    current: &FunctionKinds,
    function: &Function,
    out: &mut Out,
) {
    let declared = usize::from(function.params);
    for (slot, param) in entry.iter_mut().zip(current.params.iter().take(declared)) {
        *slot = param.clone();
    }
    for argument in unhomed(function) {
        if let Some(param) = current.params.get(usize::from(argument)) {
            if let Some(local) = entry.get_mut(registers + usize::from(argument)) {
                *local = param.clone();
            }
            out.facts
                .store_env(index as u32, usize::from(argument), param);
        }
    }
}

/// The frame a solve starts from: the frame's kinds with the parameters bound (`bind_parameters`). Declines a frame whose
/// states would pass the program's budget (`STATE_LIMIT`).
fn entry_state(
    cx: &Context<'_>,
    index: usize,
    code: &[WideInstruction],
    current: &FunctionKinds,
    function: &Function,
    out: &mut Out,
) -> Result<Vec<Val>, String> {
    let mut entry = entry_frame(cx, current, function);
    bind_parameters(&mut entry, (index, cx.registers), current, function, out);
    let held = (code.len() * entry.len()) as u64;
    if held > STATE_LIMIT.with(std::cell::Cell::get) {
        WORK_LEFT.with(|left| left.set(0));
        return Err(format!(
            "function {index}'s states would hold {held} values, past the program's budget"
        ));
    }
    Ok(entry)
}

/// The parameters of `function` no register homes (`unfold::parameter_homes`): each is the local slot of its index.
pub(in crate::aot::residual) fn unhomed(function: &quench_runtime::bytecode::Function) -> Vec<u16> {
    let homes = quench_runtime::bytecode::unfold::parameter_homes(function);
    (0..function.params)
        .filter(|argument| !homes.iter().any(|(homed, _)| homed == argument))
        .collect()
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

/// Joins `state`, the kinds after the instruction at `pc`, into each successor's kinds, queueing
/// every successor whose kinds changed.
fn propagate(
    cx: &Context<'_>,
    (work, states, tables, heads): Points<'_>,
    (pc, instruction): (usize, WideInstruction),
    (state, rels): (&[Val], &LeTable),
) -> Result<(), String> {
    let mut targets = smallvec::SmallVec::<[usize; 2]>::new();
    quench_runtime::bytecode::for_each_instruction_successor(pc, instruction, |next| {
        targets.push(next)
    });
    for next in targets {
        let jumps = next != pc + 1;
        let Some(narrowed) = heap::narrowed(cx, state, (pc, instruction), jumps) else {
            continue;
        };
        // A branch the comparison's int32 ranges leave no value for is never taken: it carries no state to `next`.
        let Some(bounded) = ops::bounded(cx, &narrowed, (pc, instruction), jumps) else {
            continue;
        };
        let state = &*trails::narrowed(&bounded, rels);
        join_successor((work, states, tables, heads), (pc, next), rels, state)?;
    }
    Ok(())
}

/// Joins the state a jump from `pc` carries into the point `next`, and the relations it arrives with, queueing the point if
/// either changed. Only a back edge widens (a loop's head); a forward one keeps the hull, so a comparison's narrowing holds.
fn join_successor(
    (work, states, tables, heads): Points<'_>,
    (pc, next): (usize, usize),
    rels: &LeTable,
    state: &[Val],
) -> Result<(), String> {
    let combine: fn(&Val, &Val) -> Val = if next <= pc { Val::join } else { Val::hull };
    let previous = states.get(next).ok_or("a jump past the function")?;
    let table = heads.arriving(
        rels,
        state,
        (pc, next),
        previous.as_ref().map(|_| &tables[next]),
    );
    if join_into(&mut states[next], state, combine) | table.is_some() {
        work.push(next);
    }
    if let Some(table) = table {
        tables[next] = table;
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
