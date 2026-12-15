//! Compile tests: promotion.

use super::*;

#[test]
fn regression_global_var_lowering_checks_instruction_roles_before_slots() {
    let wide_count = (1..=u16::MAX)
        .find(|&count| {
            Instr::try_new(
                Op::MakeConstArray,
                Register::from_raw(0),
                count,
                Register::from_raw(0),
                0,
            )
            .is_none()
        })
        .unwrap();
    let wide_array = format!("[{}];", "0,".repeat(usize::from(wide_count)));
    for suffix in ["", wide_array.as_str()] {
        let source = format!(
            "var global = 1; let lexical = 2; global = global + lexical; \
             function read() {{ return global; }} read(); {suffix}"
        );
        for specialize in [false, true] {
            let program = if specialize {
                Engine::specialize(&source, "global-lowering.js")
            } else {
                Engine::specialize_unspecialized(&source, "global-lowering.js")
            }
            .unwrap();
            let root = &program.functions[0];
            assert!(
                root.code
                    .iter()
                    .any(|instruction| instruction.op() == Op::StoreGlobalLexical)
            );
            assert!(!root.global_lexical_atoms().is_empty());
            assert!(
                root.global_lexical_atoms()
                    .iter()
                    .all(|atom| !root.global_var_atoms().contains(atom))
            );
            assert_eq!(!root.wide.is_empty(), !suffix.is_empty());
            program.validate().unwrap();
        }
    }
}

#[test]
fn register_promotion_admits_statement_level_and_nested_writes() {
    // A nested write keeps the binding in its register too: reads an enclosing operation
    // holds across it take a copy (`clobbered_locals`).
    for body in [
        "value = 2;",
        "value += 2;",
        "value++;",
        "value = other = 2;",
        "for (value of [2]) {}",
        "({ field: value } = { field: 2 });",
        "other = (value = 2);",
        "other = value++;",
    ] {
        let source = format!("function update(value) {{ var other; {body} return value; }}");
        let program = Engine::specialize(&source, "write.js").unwrap();
        program.compile_released();
        assert_eq!(
            program.functions[1].local_registers.len(),
            2,
            "the parameter stays in a register: {body}"
        );
        program.validate().unwrap();
    }
    let program = Engine::specialize(
        "function erase(value) { delete value; return value; }",
        "delete.js",
    )
    .unwrap();
    program.compile_released();
    assert!(program.functions[1].local_registers.is_empty());
    program.validate().unwrap();
}

#[test]
fn statement_level_compound_writes_compile_like_statements() {
    // Each part of a statement-level comma sequence, conditional or logical expression runs
    // after the earlier parts' reads are consumed, so its writes make no other read of the
    // local take a copy (`clobbered_locals`), as separate statements' do not: a minified
    // loop body copies no more locals than its statements would.
    let copies = |body: &str| {
        let source = format!(
            "function f(p) {{ var i, d = 1, q = 3, r = 4; for (i = 0; i < 4; i++) {body} return d + q + r + p; }}"
        );
        let program = Engine::specialize(&source, "sequence-writes.js").unwrap();
        program.compile_released();
        program.validate().unwrap();
        let function = &program.functions[1];
        let promoted: Vec<_> = function
            .local_registers
            .iter()
            .map(|local| local.register)
            .collect();
        function
            .code
            .iter()
            .filter(|instruction| {
                instruction.op() == Op::Move
                    && promoted.contains(&Register::from_raw(instruction.b()))
            })
            .count()
    };
    let statements = copies("{ d = d + (q >>> 3 ^ q << 2); q = r; r = d | 0; }");
    for folded in [
        "d = d + (q >>> 3 ^ q << 2), q = r, r = d | 0;",
        "(d = d + (q >>> 3 ^ q << 2), q = r), r = d | 0;",
        "i < 9 ? (d = d + (q >>> 3 ^ q << 2), q = r, r = d | 0) : 0;",
        "i < 9 && (d = d + (q >>> 3 ^ q << 2), q = r, r = d | 0);",
    ] {
        assert_eq!(copies(folded), statements, "{folded}");
    }
    // A write nested in an operand still makes the held read copy.
    assert!(copies("d = d + (q ^ (q = r) << 2), r = d | 0;") > statements);
}

#[test]
fn validator_rejects_a_promoted_binding_read_through_its_local_slot() {
    let mut program = Engine::specialize(
        "function read(value) { return value + 1; }",
        "promoted-register-validation.js",
    )
    .unwrap();
    program.compile_released();
    let function = &mut program.functions[1];
    assert_eq!(function.local_registers.len(), 1);
    let local = function.local_registers[0].local;
    let binary = function
        .code
        .iter_mut()
        .find(|instruction| instruction.op() == Op::Binary)
        .unwrap();
    *binary = crate::bytecode::Instr::new(
        Op::LoadLocal,
        Register::from_raw(1),
        Register::from_raw(0),
        Register::from_raw(0),
        u32::from(local),
    );
    assert!(program.validate().is_err());
}

#[test]
fn constructor_source_anchor_survives_argument_move_coalescing() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        let program = compile(
            "\nthrow new Error('source snapshot');",
            "constructor-position.js",
        )
        .unwrap();
        let (pc, _) = program.functions[0]
            .instructions()
            .enumerate()
            .find(|(_, instruction)| instruction.op() == Op::Construct)
            .unwrap();
        let position = program.source_position(0, pc as u32).unwrap();
        assert_eq!((position.line, position.column), (2, 7));
        program.validate().unwrap();
    }
}

#[test]
fn discarded_sequence_elements_and_branches_release_their_temporaries() {
    // A comma chain's discarded elements, a conditional's test and branches and a logical
    // operator's right operand reuse the registers they freed, so a minified body's long
    // chain stays within what liveness and frame registers cover (`ROOT_MAP_REGISTERS`).
    let chain = (0..80).map(|_| "g(e.a, e.b)").collect::<Vec<_>>().join(",");
    let source = format!(
        "function f(e) {{ {chain}; return e.x ? g(e.y, e.z) : g(e.w, e.v) && g(e.u, e.t) }}"
    );
    let program = Engine::specialize(&source, "sequence-registers.js").unwrap();
    program.compile_released();
    let registers = program.functions[1].registers;
    assert!(registers < 32, "{registers} registers");
    program.validate().unwrap();
}

/// A strict eval's vars are its own bindings: plain registers, neither environment slots nor
/// stores to the global object.
#[test]
fn a_strict_eval_var_is_a_register() {
    let eval = Engine::specialize_eval_with_context(
        "\"use strict\"; var s = 0; for (let i = 0; i < 3; i++) { s++; }",
        "eval.js",
        &NoAtomPrefix,
        false,
        EvalContext::default(),
        &[],
        &[],
        None,
    )
    .unwrap();
    let listing = eval.disassemble();
    for op in ["StoreName", "LoadName", "EnvLocal", "CloneEnv"] {
        assert!(!listing.contains(op), "{listing}");
    }
}
