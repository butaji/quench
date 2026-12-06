//! Which residual functions own the objects they allocate (`mark_regions`): a function whose objects none
//! outlives its return marks the arena at entry and releases back to the mark at each return
//! (`replay_support::arena`), or keeps an object it builds once in its frame (`Emitter::allocate`).
use super::heap::{Facts, written_object};
use super::kinds::{FunctionKinds, Val};
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::{ControlFlowLayout, ImmediateRole, Traits, WideInstruction};

/// Marks each function that owns the objects it and its callees allocate: one that constructs,
/// whose parameters, `this` and return carry no object, so nothing it allocates is reachable
/// once it returns.
// Why: scans for the Construct opcode to mark a function region, deciding the region shape by hand.
// Delete by: a constructs query on the staged row (staged/call_construct.rs) should answer, and the region mark follows from it.
pub(super) fn mark_regions(
    bodies: &super::bodies::Bodies,
    functions: &mut [Option<FunctionKinds>],
    facts: &Facts,
) {
    for (index, kinds) in functions.iter_mut().enumerate() {
        let Some(kinds) = kinds else { continue };
        let constructs = bodies.code(index as u32).iter().any(|instruction| {
            quench_runtime::staged::meaning_residual::is_construct_opcode(*instruction)
        });
        let carries = kinds
            .params
            .iter()
            .chain([&kinds.this, &kinds.returns])
            .any(|kind| kind.is_pointer() || kind.held_bytes());
        kinds.region = constructs && !carries;
    }
    // A function that pushes, formats a Number or keeps an environment record, or calls one that may, owns nothing:
    // the push edge allocates the values of an array that outlives the function, a format edge its text, and a record outlives it in its closures (an
    // arena release at its return would free them).
    let pushes = pushing(bodies, functions, facts);
    for (at, kinds) in functions.iter_mut().enumerate() {
        if let Some(kinds) = kinds {
            kinds.region &= !pushes.contains(at);
        }
    }
}

/// Whether `instruction` makes arena memory that outlives the activation, which an arena release at the return
/// would free under it: an error's text in a concatenation (`Emitter::error_text`), an object stored where it
/// outlives the activation (`stored_outside`), or an object read from there (`reaches_outside`).
fn outlives(
    instruction: WideInstruction,
    state: &[Val],
    after: Option<&Option<Vec<Val>>>,
    facts: &Facts,
) -> bool {
    let failure_text = instruction.op().immediate_role() == ImmediateRole::BinaryOperator
        && [instruction.operand_b(), instruction.operand_c()]
            .iter()
            .any(|operand| {
                operand
                    .register_index()
                    .is_some_and(|register| state.get(usize::from(register)) == Some(&Val::Failure))
            });
    failure_text
        || stored_outside(instruction, state, facts)
        || reaches_outside(instruction, state, after, facts)
}

/// Whether `instruction` stores an object where it outlives the activation: an environment a capture writes, a
/// closure's or an intrinsic's own field.
fn stored_outside(instruction: WideInstruction, state: &[Val], facts: &Facts) -> bool {
    let stores_outside = instruction.op().traits().has(Traits::CAPTURE_STORE)
        || (instruction.op().field_store().is_some()
            && written_object(instruction)
                .and_then(|object| state.get(usize::from(object)))
                .is_some_and(|target| facts.record(target).is_some()));
    stores_outside
        && state
            .get(usize::from(instruction.register_a()))
            .is_some_and(holds_object)
}

/// Whether `instruction` reads an object that outlives the activation: one a global binding or a capture holds, or
/// a static record's field (`Facts::record`). An object the function allocates and stores into it stays reachable
/// after the return, so a function that reads one owns nothing.
fn reaches_outside(
    instruction: WideInstruction,
    state: &[Val],
    after: Option<&Option<Vec<Val>>>,
    facts: &Facts,
) -> bool {
    let reads_record = matches!(
        super::heap::field_lookup_if_role(instruction),
        Some(quench_runtime::bytecode::FieldLookup::Atom { base, .. })
            if base
                .register_index()
                .and_then(|register| state.get(usize::from(register)))
                .is_some_and(|target| facts.record(target).is_some())
    );
    let loads_outside = instruction.op().loads_name()
        || instruction.op().traits().has(Traits::CAPTURE_LOAD)
        || reads_record;
    loads_outside
        && instruction
            .defined_register()
            .and_then(|reg| after.and_then(Option::as_ref)?.get(usize::from(reg)))
            .is_some_and(holds_object)
}

/// Whether a value is arena memory: an object's pointer or a string's bytes.
fn holds_object(value: &Val) -> bool {
    value.is_pointer() || value.held_bytes()
}

/// Per function, whether a call it makes may push onto a growing array: it calls a push, or a closure that may,
/// or a union's method (any function, as far as this knows).
fn pushing(
    bodies: &super::bodies::Bodies,
    functions: &[Option<FunctionKinds>],
    facts: &Facts,
) -> BitSet {
    let calls: Vec<CallEffects> = functions
        .iter()
        .enumerate()
        .map(|(index, kinds)| call_effects(bodies, index as u32, kinds.as_ref(), facts))
        .collect();
    close_pushes(&calls)
}

/// What a function's own code tells of its pushes (`pushing`): whether it makes arena memory that outlives it, the
/// callees its calls name, and whether a call may run a function the build cannot name.
struct CallEffects {
    push: bool,
    callees: Vec<u32>,
    any: bool,
}

/// The `CallEffects` of `function`, whose kinds are `kinds` (none for a function no round reaches).
fn call_effects(
    bodies: &super::bodies::Bodies,
    function: u32,
    kinds: Option<&FunctionKinds>,
    facts: &Facts,
) -> CallEffects {
    let mut effects = CallEffects {
        push: facts.records(function),
        callees: Vec::new(),
        any: false,
    };
    let Some(kinds) = kinds else {
        return effects;
    };
    for (pc, instruction) in bodies.code(function).iter().enumerate() {
        let Some(Some(state)) = kinds.states.get(pc) else {
            continue;
        };
        effects.push |= outlives(*instruction, state, kinds.states.get(pc + 1), facts);
        if instruction.op().control_flow_layout() == ControlFlowLayout::Call {
            effects.note_call(*instruction, state, facts);
        }
    }
    effects
}

impl CallEffects {
    /// Notes the call `instruction` makes, its callee as `state` holds it.
    fn note_call(&mut self, instruction: WideInstruction, state: &[Val], facts: &Facts) {
        match state.get(usize::from(instruction.register_b())) {
            // A push's values and a Number method's text are arena memory that outlives the call.
            Some(Val::Push(_) | Val::Join(_) | Val::NumberMethod(_)) => self.push = true,
            Some(
                Val::Closure(function)
                | Val::Bound(function)
                | Val::Invoke(function)
                | Val::Apply(function),
            ) => self.callees.push(*function),
            Some(Val::Closures(functions, _)) => self.callees.extend_from_slice(&functions.get()),
            Some(Val::Method(atom)) => {
                self.note_method(
                    state.get(usize::from(instruction.register_c())),
                    *atom,
                    facts,
                );
            }
            _ => {}
        }
    }

    /// Notes a method call of `atom` on `receiver`: a union's method calls its receiver's class's closure, each a
    /// callee (`union::targets`); a receiver the build cannot name may call anything.
    fn note_method(&mut self, receiver: Option<&Val>, atom: u32, facts: &Facts) {
        let Some(Val::Union(classes, _)) = receiver else {
            self.any = true;
            return;
        };
        for method in classes
            .get()
            .iter()
            .filter_map(|class| facts.method(*class, atom))
        {
            match method {
                Val::Closure(function) => self.callees.push(*function),
                _ => self.any = true,
            }
        }
    }
}

/// The functions that may push, closed over `calls`: one that pushes itself, calls one that may, or calls an unnamed
/// function while any function pushes.
fn close_pushes(calls: &[CallEffects]) -> BitSet {
    let mut pushes = BitSet::from_fn(calls.len(), |at| calls[at].push);
    loop {
        let anyone = pushes.iter().next().is_some();
        let next = BitSet::from_fn(calls.len(), |at| {
            let call = &calls[at];
            pushes.contains(at)
                || (call.any && anyone)
                || call
                    .callees
                    .iter()
                    .any(|callee| pushes.contains(*callee as usize))
        });
        if next == pushes {
            return pushes;
        }
        pushes = next;
    }
}
