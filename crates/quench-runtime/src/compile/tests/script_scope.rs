//! Compile tests: script scope.

use super::*;

#[test]
fn completion_capturing_host_scripts_keep_script_declarations() {
    // A strict host script (vm.runInContext, $262.evalScript) declares global bindings; only
    // eval code keeps a strict body's declarations local.
    let source = "'use strict'; function f() {} var v = 1;";
    let script = Engine::specialize_script_with_atom_prefix(
        source,
        "host.js",
        &NoAtomPrefix,
        super::ReleasedRecords::Dropped,
    )
    .unwrap();
    assert_eq!(script.kind, crate::bytecode::ProgramKind::Script);
    assert!(!script.root_variables_are_local());
    let eval = Engine::specialize_eval_with_context(
        source,
        "eval.js",
        &NoAtomPrefix,
        false,
        EvalContext::default(),
        &[],
        &[],
        None,
    )
    .unwrap();
    assert_eq!(eval.kind, crate::bytecode::ProgramKind::Eval);
    assert!(eval.root_variables_are_local());
}

#[test]
fn provided_eval_text_is_kept_without_a_copy() {
    use crate::bytecode::SourceText;
    let source: std::rc::Rc<str> = std::rc::Rc::from("var kept = 1; kept + 1;");
    let text_of =
        |program: &crate::bytecode::ResidualProgram| match &program.source.as_ref().unwrap().text {
            SourceText::Local(kept) => kept.clone(),
            other => panic!("expected local eval text, got {other:?}"),
        };
    // The text the caller holds is the one the program keeps.
    let shared = Engine::specialize_eval_with_context(
        &source,
        "eval-provided.js",
        &NoAtomPrefix,
        false,
        EvalContext::default(),
        &[],
        &[],
        Some(SourceText::Local(source.clone())),
    )
    .unwrap();
    assert!(std::rc::Rc::ptr_eq(&text_of(&shared), &source));
    // Other text is copied as it was without one.
    let other: std::rc::Rc<str> = std::rc::Rc::from("var kept = 2;");
    let copied = Engine::specialize_eval_with_context(
        &source,
        "eval-provided.js",
        &NoAtomPrefix,
        false,
        EvalContext::default(),
        &[],
        &[],
        Some(SourceText::Local(other)),
    )
    .unwrap();
    assert!(!std::rc::Rc::ptr_eq(&text_of(&copied), &source));
    assert_eq!(&*text_of(&copied), &*source);
}

#[test]
fn parenthesized_function_expressions_keep_their_records() {
    // A bundle's module functions and a UMD factory are marked as about to run by
    // parentheses; the load keeps their records instead of releasing them to a replay.
    let source = "var modules = { a: (function marked(exports) { return exports; }) };\n\
                  (function (global, factory) { factory(global); })(this, (function factory(exports) {}));\n\
                  var later = function released() { return 1; };\n\
                  function declared() { return 2; }";
    let program = Engine::specialize(source, "parenthesized-functions.js").unwrap();
    let kept = |name: &str| {
        !program
            .functions
            .iter()
            .find(|slot| {
                slot.header()
                    .name
                    .is_some_and(|atom| program.atoms[atom as usize] == *name)
            })
            .unwrap_or_else(|| panic!("{name} is compiled"))
            .is_released()
    };
    assert!(kept("marked"));
    assert!(kept("factory"));
    assert!(!kept("released"));
    assert!(!kept("declared"));
}

/// The sources whose records lower on first read: each reaches one lowering pass.
fn lowering_sources() -> [&'static str; 9] {
    [
        // Each source reaches a lowering pass: numeric dispatch, plain locals promoted to frame
        // registers, plain-local stores, `with`, handlers, generators, `arguments` and captures.
        "function numeric(n) { let a = 0, b = 1, c = 2, d = 3; for (let i = 0; i < n; i++) { a = a + b * c - d; b = b + a * 2 - c; c = c * d + a - b; d = d - a + b * c; a = a ^ b; b = b | c; } return a + b + c + d; } numeric(10);",
        "function plain(x) { var total = 0; for (var i = 0; i < x.length; i++) { total += x[i]; } return total; } plain([1, 2, 3]);",
        "function scoped(o) { with (o) { return value + 1; } } scoped({ value: 1 });",
        "function guarded(f) { try { return f(); } catch (error) { return error; } finally { f = null; } } guarded(() => 1);",
        "function* counter(n) { for (let i = 0; i < n; i++) yield i; } [...counter(3)];",
        "async function waits(p) { const value = await p; return value + 1; } waits(Promise.resolve(1));",
        "function legacy() { return arguments.length + arguments[0]; } legacy(1, 2);",
        "function outer() { let count = 0; function inner() { return ++count; } return [inner(), inner()]; } outer();",
        "class Point { constructor(x) { this.x = x; } get double() { return this.x * 2; } static of(x) { return new Point(x); } } Point.of(2).double;",
    ]
}

#[test]
fn records_lowered_on_first_read_match_records_lowered_at_load() {
    for source in lowering_sources() {
        let lazy = Engine::specialize(source, "lowering.js").unwrap();
        crate::compile::LOWER_AT_LOAD.with(|flag| flag.set(true));
        let eager = Engine::specialize(source, "lowering.js");
        crate::compile::LOWER_AT_LOAD.with(|flag| flag.set(false));
        let eager = eager.unwrap();
        assert_eq!(lazy.functions.len(), eager.functions.len(), "{source}");
        eager.prime_loop_decoding();
        let mut compared = 0;
        for index in 0..lazy.functions.len() {
            if eager.functions[index].is_released() {
                assert!(
                    lazy.functions[index].is_released(),
                    "function {index} of {source}"
                );
                continue;
            }
            // The root lowers at load; every other record waits for its first read.
            assert_eq!(
                lazy.functions[index].record().is_some(),
                index == 0,
                "function {index} of {source}"
            );
            assert_eq!(
                format!("{:?}", lazy.lowered_function(index)),
                format!("{:?}", eager.function(index)),
                "function {index} of {source}"
            );
            compared += 1;
        }
        assert!(compared > 0, "{source}");
    }
}

#[test]
fn syntax_diagnostics_are_distinct_from_backend_and_resource_rejections() {
    let errors = super::Engine::specialize("var = ;", "invalid.js").unwrap_err();
    assert!(!errors.is_empty());
    assert!(errors.iter().all(super::Diagnostic::is_syntax_error));
    assert!(
        !super::Diagnostic::unsupported("backend.js", "unsupported lowering").is_syntax_error()
    );
    assert!(!super::Diagnostic::stack_exhausted("deep.js").is_syntax_error());
}

#[test]
fn global_declarations_include_bindings_whose_initializers_never_execute() {
    let source = "'use strict'; throw 1; let laterLet; const laterConst = 1; class LaterClass {} var laterVar; function laterFunction() {}";
    let program = Engine::specialize_script_with_atom_prefix(
        source,
        "declarations.js",
        &NoAtomPrefix,
        super::ReleasedRecords::Dropped,
    )
    .unwrap();
    let root = &program.functions[0];
    for (names, expected) in [
        (
            root.global_lexical_atoms(),
            &["laterLet", "laterConst", "LaterClass"][..],
        ),
        (root.global_var_atoms(), &["laterVar", "laterFunction"][..]),
        (root.global_immutable_atoms(), &["laterConst"][..]),
        (root.global_function_atoms(), &["laterFunction"][..]),
    ] {
        for name in expected {
            assert!(
                names
                    .iter()
                    .any(|atom| &program.atoms[*atom as usize] == *name),
                "missing {name}"
            );
        }
    }
}

#[test]
fn strict_for_in_of_head_rejects_eval_and_arguments() {
    // A bare `eval` or `arguments` head is no assignment or update, which OXC's checker
    // judges; the parser rejects it in strict code (expected outcomes from Node).
    let rejects = |source: &str| Engine::specialize(source, "for-head.js").is_err();
    for head in [
        "for (eval in {});",
        "for (arguments of []);",
        "for ((eval) of []);",
    ] {
        assert!(rejects(&format!("'use strict'; {head}")), "{head}");
        assert!(
            rejects(&format!("function f() {{ 'use strict'; {head} }}")),
            "{head}"
        );
        assert!(
            rejects(&format!(
                "'use strict'; function f() {{ function g() {{ {head} }} }}"
            )),
            "{head}"
        );
        assert!(
            rejects(&format!("(class {{ m() {{ {head} }} }});")),
            "{head}"
        );
        assert!(!rejects(head), "{head}");
    }
    for head in [
        "for (eval.x in {});",
        "for (x of [eval]);",
        "for (let x in { eval: 1 });",
    ] {
        assert!(!rejects(&format!("'use strict'; var x; {head}")), "{head}");
    }
}

/// A Script's root splits like a function: a top-level loop's block bindings are registers and
/// its per-iteration copy is gone when no closure captures them, while its global declarations
/// stay in the root's environment.
#[test]
fn a_script_root_keeps_only_global_declarations_in_its_environment() {
    let script = Engine::specialize_script_with_atom_prefix(
        "\"use strict\"; let s = 0; const f = n => { s += n }; for (let i = 0; i < 9; i++) { f(i) }",
        "host.js",
        &NoAtomPrefix,
        super::ReleasedRecords::Dropped,
    )
    .unwrap();
    let listing = script.disassemble();
    let root = listing.split("function 1").next().unwrap();
    assert!(!root.contains("CloneEnv"), "{root}");
    // `s` and `f` are the realm's global lexicals, which the root reaches by declaration index
    // (`StoreGlobalLexical`), so its environment keeps no slot at all.
    assert_eq!(root.matches("EnvLocal").count(), 0, "{root}");
    assert_eq!(root.matches("StoreGlobalLexical").count(), 2, "{root}");
    // A loop whose closures capture its binding keeps its copy.
    let capturing = Engine::specialize_script_with_atom_prefix(
        "const fs = []; for (let i = 0; i < 3; i++) { fs.push(() => i) }",
        "host.js",
        &NoAtomPrefix,
        super::ReleasedRecords::Dropped,
    )
    .unwrap();
    assert!(
        capturing
            .disassemble()
            .split("function 1")
            .next()
            .unwrap()
            .contains("CloneEnv")
    );
}
