//! Lane unit tests: hints.

use super::*;

#[test]
fn static_hints_keep_numeric_local_indices_out_of_register_rows() {
    // Captured prefix bindings separate the local and register index spaces;
    // the loop closure keeps the caught-result local in its frame slot.
    let names: Vec<_> = (0..16).map(|index| format!("prefix{index}")).collect();
    let bindings = names
        .iter()
        .map(|name| format!("{name}=0"))
        .collect::<Vec<_>>()
        .join(",");
    let source = format!(
        "function check(marker){{let {bindings};function observe(){{return [{}];}}for(const item of [1]){{let capture=()=>item;let caught=false;try{{throw item;}}catch(error){{caught=error===marker;}}consume(caught,capture);}}return observe;}}",
        names.join(",")
    );
    for typescript in [false, true] {
        let program = if typescript {
            quench_runtime::Engine::specialize_typescript(&source, "local-hints.cts")
        } else {
            quench_runtime::Engine::specialize(&source, "local-hints.cjs")
        }
        .unwrap();
        program.validate().unwrap();
        assert_numeric_local_outside_registers(&program);
        let targets = static_call_targets(&program);
        assert_eq!(targets.len(), program.function_count());
        for (function, targets) in program.functions.iter().zip(targets) {
            assert_eq!(targets.len(), function.code.len());
        }
    }
}

#[test]
fn method_hints_follow_definition_records_and_bound_conflicting_bodies() {
    // Each case names how many bodies the call site is hinted with: every distinct
    // definition of the name, each guarded at the call, up to `tier_policy::POLYMORPHISM`.
    direct_probe_hints();
    accessor_probe_hints();
}

/// The hint counts of the first group of method definitions, probes and their rebindings.
fn direct_probe_hints() {
    for (definition, expected) in [
        ("class Thing { probe(){return 1;} }", 1),
        ("class Thing { static probe(){return 1;} }", 1),
        (
            "let mask=4;class Thing { probe(){return (this.bits&mask)!==0||this.bits===2;} }",
            1,
        ),
        // Computed keys travel through ToPropertyKey and environment
        // homes; this literal-register proof deliberately declines them.
        ("class Thing { ['probe'](){return 1;} }", 0),
        (
            "function make(mask){return class Thing { probe(){return mask|0;} };}",
            1,
        ),
        ("class Thing { probe(){return 1;} probe(){return 2;} }", 2),
        (
            "class First { probe(){return 1;} } class Second { probe(){return 2;} }",
            2,
        ),
        (
            "class Thing { probe(){return 1;} } Thing.prototype.probe=function replacement(){return 2;};",
            2,
        ),
    ] {
        check_method_hint(definition, expected);
    }
}

/// The hint counts of the second group: accessors, unknown keys and the polymorphism bound.
fn accessor_probe_hints() {
    for (definition, expected) in [
        (
            "class Thing { get probe(){return function(){return 1;};} }",
            0,
        ),
        ("class Thing { set probe(value){} }", 0),
        (
            "class Thing { get probe(){return 1;} set probe(value){} }",
            0,
        ),
        ("class Thing { [unknownName](){return 1;} }", 0),
        (
            &(0..=crate::compiled::tier_policy::POLYMORPHISM)
                .map(|n| format!("class C{n} {{ probe(){{return {n};}} }}"))
                .collect::<String>(),
            0,
        ),
    ] {
        check_method_hint(definition, expected);
    }
}

fn assert_captured_hint(binding: &str, expected: &[&str]) {
    let source = format!(
        "function outer(flag) {{{binding} function middle() {{function caller(x) {{return target(x);}} return caller;}} return middle();}}"
    );
    let program = quench_runtime::Engine::specialize(&source, "capture-depth.js").unwrap();
    let caller = program
        .functions
        .iter()
        .position(|body| {
            body.header()
                .name
                .is_some_and(|atom| &program.atoms[atom as usize] == "caller")
        })
        .unwrap();
    assert!(
        program
            .function(caller)
            .instructions()
            .any(|instruction| instruction.op().is_load_capture()
                && instruction.capture_depth() == 1)
    );
    let targets = static_call_targets(&program);
    let names: Vec<&str> = targets[caller]
        .iter()
        .flatten()
        .map(|target| &program.atoms[program.function(*target as usize).name.unwrap() as usize])
        .collect();
    assert_eq!(names, expected);
}

#[test]
fn captured_hints_resolve_lexical_depth_and_bound_conflicting_bodies() {
    for (binding, expected) in [
        (
            "let target = function leaf(x) {return x + 1;};",
            &["leaf"][..],
        ),
        (
            "let target; if (flag) target = function first(x) {return x + 1;}; else target = function second(x) {return x + 2;};",
            &["first", "second"][..],
        ),
    ] {
        assert_captured_hint(binding, expected);
    }
}

/// The program has a numeric local outside the register row of some function.
fn assert_numeric_local_outside_registers(program: &quench_runtime::ResidualProgram) {
    assert!(
        program
            .functions
            .iter()
            .any(
                |function| function.instructions().any(|instruction| instruction
                    .numeric_local_target()
                    .is_some_and(|local| local >= function.registers && local < function.locals))
            ),
        "the regression must exercise a valid local outside the register row:\n{}",
        program.disassemble()
    );
}
