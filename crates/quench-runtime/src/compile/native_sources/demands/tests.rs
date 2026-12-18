use super::*;
use crate::SourceKind;

fn requires(source: &str) -> bool {
    Engine::source_requires_dynamic_source(source, SourceKind::Script)
}

#[test]
fn dynamic_source_forms_require_the_interpreter_and_jit() {
    for source in [
        "eval('1')",
        "const e = eval; e('1')",
        "globalThis.eval('1')",
        "globalThis['eval']('1')",
        "({ eval } = globalThis)",
        "new Function('a', 'return a')",
        "Function(s)",
        "const F = Function; new F(s)",
        "(function () {}).constructor('return 1')",
        "(async () => {}).constructor(s)",
        "x.constructor(s)",
        "x?.constructor",
        "o[k]()",
        "new o[k]()",
        "o['constructor']",
        "const { constructor: C } = f",
        "const { [k]: v } = o",
        "Reflect.construct(Function, [s])",
        "Reflect.apply(f, null, [])",
        "let i = 0; i = 'constructor'; o[i]()",
        "let i = 0; i += 'x'; o[i]()",
        "var i = 0; var i = s; o[i]()",
        "let i = 0; [i] = a; o[i]()",
        "let i = 0; ({ i } = a); o[i]()",
        "let i = 0; i ||= s; o[i]()",
        "let i; o[i]()",
        "function f(i) { return o[i](); }",
        "var i = 0; with (o) { o[i](); }",
        "for (let k in o) o[k]()",
        "o[`eval`]",
    ] {
        assert!(requires(source), "{source}");
    }
}

#[test]
fn computed_reads_alone_are_not_dynamic_sources() {
    // A computed read alone is an index, not a name the program proves dynamic.
    for source in ["o[k]", "o[`${k}`]", "a[i + 1]", "shapes[n].position"] {
        assert!(!requires(source), "{source}");
    }
}

#[test]
fn closed_programs_stay_execution_only() {
    for source in [
        "const o = { a: 1 }; o.a + o['b'] + [1, 2][0] + o[1];",
        "function f(eval, Function) { return eval(Function); }",
        "x instanceof Function",
        "'use strict'; const { a, b: c } = o; let g = 'eval';",
        "for (let i = 1; i < a.length; i++) s += Number(a[i]);",
        "let i = 0; i += 2; i *= s; i = 3; i <<= 1; o[i]",
        "const n = 4; o[n](); let j = 0; function f() { j--; return new o[j](); }",
        "o['f']()",
    ] {
        assert!(!requires(source), "{source}");
    }
    assert!(requires("function broken("));
}

#[test]
fn demands_separate_literal_sources_from_dynamic_sites() {
    let allocator = oxc_allocator::Allocator::default();
    let parsed = oxc_parser::Parser::new(
        &allocator,
        "Function('return 1'); Function(s); eval(t);",
        oxc_span::SourceType::script(),
    )
    .parse();
    let semantic = oxc_semantic::SemanticBuilder::new().build(&parsed.program);
    let demands = Engine::source_demands(&parsed.program, semantic.semantic.scoping(), true);
    assert_eq!(
        (
            demands.keys.len(),
            demands.function.len(),
            demands.eval.len()
        ),
        (1, 1, 1)
    );
    assert!(demands.requires_dynamic_source());
}
