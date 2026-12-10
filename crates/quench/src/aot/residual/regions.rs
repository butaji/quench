//! Which residual functions own the objects they allocate (`mark_regions`): a function whose objects none
//! outlives its return marks the arena at entry and releases back to the mark at each return
//! (`replay_support::arena`), or keeps an object it builds once in its frame (`Emitter::allocate`).
use super::heap::{Facts, written_object};
use super::kinds::{FunctionKinds, Val};
use quench_runtime::bytecode::{ImmediateRole, Traits, WideInstruction};

/// Marks each function that owns the objects it and its callees allocate: one that constructs,
/// whose parameters, `this` and return carry no object, so nothing it allocates is reachable
/// once it returns; then the loops whose iterations own theirs (`iteration_regions`).
// Why: scans for the Construct opcode to mark a function region, deciding the region shape by hand.
// Delete by: a constructs query on the staged row (staged/call_construct.rs) should answer, and the region mark follows from it.
pub(super) fn mark_regions(
    program: &quench_runtime::ResidualProgram,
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
        kinds.regions.function = constructs && !carries;
    }
    // A function that pushes, formats a Number or keeps an environment record, or calls one that may, owns nothing:
    // the push edge allocates the values of an array that outlives the function, a format edge its text, and a record outlives it in its closures (an
    // arena release at its return would free them).
    let pushes = pushing(bodies, functions, facts);
    for (kinds, pushes) in functions.iter_mut().zip(pushes) {
        if let Some(kinds) = kinds {
            kinds.regions.function &= !pushes;
            kinds.regions.dies_at_return = kinds.regions.function;
        }
    }
    super::iteration_regions::mark_iterations(program, bodies, functions);
}

/// Whether `instruction` makes arena memory that outlives the activation, which an arena release at the return
/// would free under it: an error's text in a concatenation (`Emitter::error_text`), an object stored where it
/// outlives the activation (`stored_outside`), or an object read from there (`reaches_outside`).
fn outlives(
    instruction: WideInstruction,
    state: &[Val],
    after: Option<&[Val]>,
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
    after: Option<&[Val]>,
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
            .and_then(|reg| after?.get(usize::from(reg)))
            .is_some_and(holds_object)
}

/// Whether a value is arena memory: an object's pointer or a string's bytes.
pub(super) fn holds_object(value: &Val) -> bool {
    value.is_pointer() || value.held_bytes()
}

/// Per function, whether a call it makes may push onto a growing array: it calls a push, or a closure that may,
/// or a union's method (any function, as far as this knows).
fn pushing(
    bodies: &super::bodies::Bodies,
    functions: &[Option<FunctionKinds>],
    facts: &Facts,
) -> Vec<bool> {
    let calls: Vec<(bool, Vec<u32>, bool)> = functions
        .iter()
        .enumerate()
        .map(|(index, kinds)| function_calls(bodies, index as u32, kinds.as_ref(), facts))
        .collect();
    let pushes = calls.iter().map(|(push, ..)| *push).collect();
    settle_pushes(&calls, pushes)
}

/// Whether function `index` pushes itself, with the closures its calls name and whether a call reaches any function.
fn function_calls(
    bodies: &super::bodies::Bodies,
    index: u32,
    kinds: Option<&FunctionKinds>,
    facts: &Facts,
) -> (bool, Vec<u32>, bool) {
    let (mut push, mut callees, mut any) = (facts.records(index), Vec::new(), false);
    let Some(kinds) = kinds else {
        return (push, callees, any);
    };
    for (pc, instruction) in bodies.code(index).iter().enumerate() {
        let Some(state) = kinds.states.get(pc) else {
            continue;
        };
        push |= outlives(
            *instruction,
            &state,
            kinds.states.get(pc + 1).as_deref(),
            facts,
        );
        if instruction.op().control_flow_layout()
            == quench_runtime::bytecode::ControlFlowLayout::Call
        {
            push |= call_targets(&state, *instruction, facts, &mut callees, &mut any);
        }
    }
    (push, callees, any)
}

/// What a call of the instruction reaches: a push or a text that outlives it (`true`), or the closures it may call
/// (`callees`, `any` where it may reach any function).
fn call_targets(
    state: &[Val],
    instruction: WideInstruction,
    facts: &Facts,
    callees: &mut Vec<u32>,
    any: &mut bool,
) -> bool {
    match state.get(usize::from(instruction.register_b())) {
        // A push's values and a Number method's text are arena memory that outlives the call.
        Some(Val::Push(_) | Val::Join(_) | Val::NumberMethod(_)) => true,
        Some(Val::Closure(function) | Val::Bound(function)) => {
            callees.push(*function);
            false
        }
        // A union's method calls its receiver's class's closure, each a callee (`union::targets`); a receiver the
        // build cannot name may call anything.
        Some(Val::Method(atom)) => {
            union_method_targets(state, instruction, *atom, facts, callees, any);
            false
        }
        _ => false,
    }
}

/// The closures a union's method may call, per the classes of its receiver; `any` where the receiver is unnamed.
fn union_method_targets(
    state: &[Val],
    instruction: WideInstruction,
    atom: u32,
    facts: &Facts,
    callees: &mut Vec<u32>,
    any: &mut bool,
) {
    match state.get(usize::from(instruction.register_c())) {
        Some(Val::Union(classes, _)) => {
            for method in classes
                .get()
                .iter()
                .filter_map(|class| facts.method(*class, atom))
            {
                match method {
                    Val::Closure(function) => callees.push(*function),
                    _ => *any = true,
                }
            }
        }
        _ => *any = true,
    }
}

/// Settles which functions push: a function that calls a pushing one, or any function where a union's method may
/// reach one, pushes too, until no function changes.
fn settle_pushes(calls: &[(bool, Vec<u32>, bool)], mut pushes: Vec<bool>) -> Vec<bool> {
    loop {
        let anyone = pushes.iter().any(|push| *push);
        let next: Vec<bool> = calls
            .iter()
            .zip(&pushes)
            .map(|((_, callees, any), push)| {
                *push
                    || (*any && anyone)
                    || callees
                        .iter()
                        .any(|callee| pushes.get(*callee as usize) == Some(&true))
            })
            .collect();
        if next == pushes {
            return pushes;
        }
        pushes = next;
    }
}
