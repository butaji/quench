//! Lane unit tests: liveness and bindings.

use super::*;

/// Bodies whose call is not restartable, and the recovery each must take.
const BINDING_PREFIX_CASES: [(&str, CallRecovery); 4] = [
    (
        "this.state=1;return this.next+1;",
        CallRecovery::Materialize,
    ),
    ("let x=0;while(x<4)x++;return x;", CallRecovery::RestartCall),
    (
        "let x=0;while(x<4)x++;this.state=x;return this.next+1;",
        CallRecovery::Materialize,
    ),
    (
        "this.next.value=1;return this.other+1;",
        CallRecovery::Materialize,
    ),
];

#[test]
fn function_binding_distinguishes_effectful_prefixes_from_pure_numeric_loops() {
    for (body, recovery) in BINDING_PREFIX_CASES {
        check_binding_prefix(body, recovery);
    }
}

/// Checks one non-restartable body: its call stays a single frame and takes `recovery`.
fn check_binding_prefix(body: &str, recovery: CallRecovery) {
    let source = format!(
        "let o={{}};o.unsafeProbe=function(){{{body}}};function run(o){{let r=o.unsafeProbe();if(r)return 11;return 12;}}"
    );
    let program = quench_runtime::Engine::specialize(&source, "non-restartable.js").unwrap();
    let caller = binding_prefix_caller(&program);
    let targets = static_call_targets(&program);
    assert!(
        targets[caller].iter().any(|site| !site.is_empty()),
        "the hint must reach admission"
    );
    let unit = unit(
        &program,
        caller as u32,
        program.function(caller),
        &|function, pc| {
            targets[function as usize]
                .get(pc as usize)
                .into_iter()
                .flatten()
                .copied()
                .next()
                .map(|function| CallTarget {
                    function,
                    callee: CalleeBinding::Function,
                })
                .into_iter()
                .collect()
        },
        &|id| program.function_get(id as usize),
    )
    .unwrap();
    assert_eq!(unit.frames.len(), 1, "exact recovery admits {body}");
    assert_eq!(unit.frames[0].recovery, recovery, "{body}");
}

fn binding_prefix_caller(program: &quench_runtime::ResidualProgram) -> usize {
    let caller = program
        .functions
        .iter()
        .position(|body| {
            body.header()
                .name
                .is_some_and(|name| &program.atoms[name as usize] == "run")
        })
        .unwrap();
    caller
}

#[test]
fn remapped_liveness_covers_synthesized_reads_without_loading_callee_registers_at_entry() {
    let program = quench_runtime::Engine::specialize(
        "function leaf(x) { return x + 1; } function caller(x) { return this.leaf(x) + 2; }",
        "inline-liveness.js",
    )
    .unwrap();
    let caller = function_named_id(&program, "caller");
    let leaf = function_named_id(&program, "leaf");
    let mut unit = remapped_unit(&program, caller, leaf);
    assert_eq!(unit.frames.len(), 1);
    let masks = unit
        .register_masks(&program, caller)
        .expect("covered remapped graph");
    for register in unit.caller_registers..unit.registers {
        assert!(
            !masks.is_live(0, register),
            "callee register {register} is defined by call admission"
        );
    }
    let (pc, instruction) = unit
        .instructions
        .iter()
        .enumerate()
        .find(|(pc, instruction)| {
            instruction.op().class().eq(&Class::Move)
                && matches!(unit.origins[*pc], Origin::Inlined { .. })
                && instruction.result_register() < unit.caller_registers
        })
        .expect("synthesized result move");
    assert!(
        masks.is_live(pc, instruction.register_b()),
        "return projection must retain its produced result"
    );
    drop(masks);
    assert_uncovered_widths_decline(&mut unit, &program, caller);
}

/// The id of the function named `name` in `program`.
fn function_named_id(program: &quench_runtime::ResidualProgram, name: &str) -> u32 {
    program
        .functions
        .iter()
        .position(|function| {
            function
                .header()
                .name
                .is_some_and(|atom| &program.atoms[atom as usize] == name)
        })
        .unwrap() as u32
}

/// The unit of `caller` with its call to `leaf` inlined, as the remapped liveness tests build it.
fn remapped_unit(
    program: &quench_runtime::ResidualProgram,
    caller: u32,
    leaf: u32,
) -> crate::compiled::lane_unit::Unit {
    let body = program.function(caller as usize);
    let call = body
        .instructions()
        .position(|instruction| instruction.op().class().eq(&Class::Call))
        .unwrap();
    let mut targets = vec![None; body.code.len()];
    targets[call] = Some(CallTarget {
        callee: CalleeBinding::Identity(Value::UNDEFINED),
        function: leaf,
    });
    let unit = unit(
        &program,
        caller,
        body,
        &|function, pc| {
            if function == caller {
                targets
                    .get(pc as usize)
                    .into_iter()
                    .flatten()
                    .copied()
                    .next()
                    .into_iter()
                    .collect()
            } else {
                Vec::new()
            }
        },
        &|function| program.function_get(function as usize),
    )
    .unwrap();
    unit
}

/// Uncovered register widths decline the remapped graph and keep the conservative recovery.
fn assert_uncovered_widths_decline(
    unit: &mut crate::compiled::lane_unit::Unit,
    program: &quench_runtime::ResidualProgram,
    caller: u32,
) {
    unit.registers = quench_runtime::compile::liveness::ROOT_MAP_REGISTERS + 1;
    assert!(
        unit.register_masks(&program, caller).is_none(),
        "uncovered widths retain conservative recovery"
    );
}

#[test]
fn a_callee_the_plan_declines_for_the_budget_stays_a_call() {
    let program = quench_runtime::Engine::specialize(
        "function leaf(x){return x+1;} function run(n){let r=leaf(n);return r;}",
        "budget.js",
    )
    .unwrap();
    let (caller, leaf) = (named(&program, "run"), named(&program, "leaf"));
    let targets = |function: u32, pc: u32| call_targets(&program, caller, leaf, function, pc);
    let body = |id: u32| program.function_get(id as usize);
    let inlined = unit(
        &program,
        caller,
        program.function(caller as usize),
        &targets,
        &body,
    )
    .unwrap();
    assert_eq!(inlined.frames.len(), 1, "the callee fits the budget");
    let declined = with_budget(
        &program,
        caller,
        program.function(caller as usize),
        0,
        &targets,
        &body,
    )
    .unwrap();
    assert!(
        declined.frames.is_empty() && declined.markers.is_empty(),
        "no budget, no inlined frame"
    );
    assert_eq!(
        declined.instructions.len(),
        program.function(caller as usize).code.len(),
        "the call stays the caller's own instruction"
    );
}

/// The call targets of a call site: the leaf at the caller's call, nothing anywhere else.
fn call_targets(
    program: &quench_runtime::ResidualProgram,
    caller: u32,
    leaf: u32,
    function: u32,
    pc: u32,
) -> Vec<CallTarget> {
    if function == caller
        && program
            .function(caller as usize)
            .instructions()
            .nth(pc as usize)
            .is_some_and(|call| call.op().is_call())
    {
        vec![CallTarget {
            function: leaf,
            callee: CalleeBinding::Identity(Value::integer(0)),
        }]
    } else {
        Vec::new()
    }
}
