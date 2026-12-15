use crate::{Engine, bytecode::Op};

#[test]
fn a_rejected_construct_in_a_lazily_parsed_body_fails_at_load() {
    // A decorator admission leaves (an anonymous class's, a private key's) inside a function's
    // body is released with that body; its check finds it, so the program's load reports it
    // rather than the first call. A named class's decorators lower (`admit::decorated_class`).
    assert!(
        Engine::specialize_typescript(
            "function f() { const C = @dec class {}; return C; }\nf();",
            "lazy-decorator.cts"
        )
        .is_err()
    );
    assert!(
        Engine::specialize_typescript(
            "function f() { const g = () => { class Box { @log #hidden() {} } }; }",
            "lazy-arrow.cts"
        )
        .is_err()
    );
}

#[test]
fn declared_parameters_of_a_lazily_parsed_function_are_kept() {
    // `inner` is in a released body: its formals resolve against the program's top-level interface,
    // alias and `Map`, as the eager compile (forced by an enum in a body) resolves them.
    let body = "interface Shape { x: number }\ntype N = number;\nfunction outer() {\n  function inner(a: number, s: Shape, n: N, m: Map<string, number>) { return a; }\n  return inner;\n}\nouter();";
    let eager_source = format!("{body}\nfunction eager() {{ enum E {{ A }} return E.A; }}");
    let declared_of = |program: &crate::ResidualProgram| {
        (0..program.functions.len())
            .filter_map(|index| program.function_get(index))
            .find(|function| {
                function
                    .name
                    .is_some_and(|atom| program.atoms.get(atom.index()) == Some("inner"))
            })
            .map(|function| function.declared_parameters().to_vec())
    };
    let before = crate::compile::REPARSED_BODIES.with(std::cell::Cell::get);
    let lazy = Engine::specialize_typescript(body, "lazy-declared.cts").unwrap();
    let reparsed = crate::compile::REPARSED_BODIES.with(std::cell::Cell::get) - before;
    assert!(
        reparsed >= 2,
        "the program's bodies compile from their text parsed again"
    );
    let eager = Engine::specialize_typescript(&eager_source, "eager-declared.cts").unwrap();
    use crate::ValueType as V;
    let bit = |kind: V| crate::typed_ir::Languages::of(kind).bits();
    let expected = vec![
        bit(V::Number),
        bit(V::Object) | bit(V::Function),
        bit(V::Number),
        bit(V::Object),
    ];
    assert_eq!(declared_of(&lazy).unwrap(), expected);
    assert_eq!(declared_of(&eager).unwrap(), expected);
}

fn check_the_declared_environment_is_kept_with_the_program() {
    assert!(
        Engine::specialize("const plain = 1;", "plain.cjs")
            .unwrap()
            .declared_types
            .is_none()
    );
}

fn assert_point_source(declared: &crate::bytecode::DeclaredTypes, source: &str) {
    let point = &declared.declared[0];
    assert_eq!(
        &source[point.start as usize..point.end as usize],
        "interface Point { x: number }"
    );
}

#[test]
fn the_declared_environment_is_kept_with_the_program() {
    use crate::bytecode::{DeclaredKind, EnumConstant};
    let source = "interface Point { x: number }\ntype Id = string;\nfunction f(a: string): void;\nfunction f(a: any) {}\nenum E { A = 2, B, C = \"c\" }\nabstract class K { abstract m(): void; }";
    let program = Engine::specialize_typescript(source, "declared.cts").unwrap();
    let bytes: crate::KeptBytes = std::rc::Rc::new(program.encode_trusted());
    let program = crate::ResidualProgram::decode_trusted(bytes).unwrap();
    let declared = program
        .declared_types
        .as_deref()
        .expect("a typed program keeps its declarations");
    let kinds: Vec<(DeclaredKind, Option<&str>)> = declared
        .declared
        .iter()
        .map(|entry| (entry.kind, entry.name.as_deref()))
        .collect();
    assert_eq!(
        kinds,
        [
            (DeclaredKind::Interface, Some("Point")),
            (DeclaredKind::TypeAlias, Some("Id")),
            (DeclaredKind::FunctionSignature, Some("f")),
            (DeclaredKind::Enum, Some("E")),
            (DeclaredKind::ClassMember, Some("m")),
        ]
    );
    assert_point_source(declared, source);
    assert_eq!(
        declared.enum_constant("E", "B"),
        Some(&EnumConstant::Number(3.0))
    );
    assert_eq!(
        declared.enum_constant("E", "C"),
        Some(&EnumConstant::String("c".into()))
    );
    check_the_declared_environment_is_kept_with_the_program();
}

/// The opcodes of the function named `name` in a compiled program.
fn function_ops(program: &crate::ResidualProgram, name: &str) -> Vec<Op> {
    let function = (0..program.functions.len())
        .filter_map(|index| program.function_get(index))
        .find(|function| {
            function
                .name
                .is_some_and(|atom| program.atoms.get(atom.index()) == Some(name))
        })
        .unwrap();
    function
        .instructions()
        .map(|instruction| instruction.op())
        .collect()
}

#[test]
fn plain_enum_reads_fold_to_their_constants() {
    let source = include_str!("../../../fixtures/output/plain_enum_reads_fold_to_their_constants.ts");
    let program = Engine::specialize_typescript(source, "plain-enum.cts").unwrap();
    assert!(!function_ops(&program, "run").contains(&Op::GetField));
}

#[test]
fn plain_enum_reads_stay_live_when_something_can_change_them() {
    let control =
        "function w() { enum Color { Green = 5 } (Color as any).Green = 7; return Color.Green; }";
    let program = Engine::specialize_typescript(control, "written.cts").unwrap();
    assert!(function_ops(&program, "w").contains(&Op::GetField));
}

#[test]
fn anonymous_or_private_decorated_classes_still_need_a_runtime_meaning() {
    for source in [
        "const Box = @sealed class {}",
        "class Box { @log #hidden() {} }",
    ] {
        assert!(
            Engine::specialize_typescript(source, "decorated.cts").is_err(),
            "{source}"
        );
    }
}

#[test]
fn an_import_read_only_inside_a_function_is_a_value_import() {
    let source = r#"
import { read } from "./side.mjs";
import type { Shape } from "./shapes.mts";
function main(): Shape { return read(); }
main();
"#;
    let program = Engine::specialize_typescript_module(source, "nested-read.mts").unwrap();
    let locals: Vec<_> = program
        .module_imports()
        .iter()
        .map(|binding| binding.local.as_str())
        .collect();
    assert_eq!(locals, ["read"]);
}
