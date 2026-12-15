use crate::bytecode::{DeclaredSignature, DeclaredTypes};
use crate::compile::typescript::DECLARED_ANY;
use crate::{Engine, ValueType as V};

fn bit(kind: V) -> u16 {
    crate::typed_ir::Languages::of(kind).bits()
}

fn declared_of(source: &str, name: &str) -> DeclaredTypes {
    let program = Engine::specialize_typescript(source, name).unwrap();
    program
        .declared_types
        .as_deref()
        .expect("a typed program keeps its declarations")
        .clone()
}

#[test]
fn function_signature_and_locals_are_declared() {
    let source = "function f(this: Window, a: number, ...r: string[]): boolean { let x: number = 1; const s: string = \"\"; return true }";
    let declared = declared_of(source, "signature.cts");
    let f = source.find("function f").unwrap() as u32;
    assert_eq!(
        declared.declared_signature(f),
        Some(&DeclaredSignature {
            start: f,
            returns: bit(V::Boolean),
            rest: bit(V::String),
            this: DECLARED_ANY,
        })
    );
    assert_eq!(declared.declared_local(f, "x"), Some(bit(V::Number)));
    assert_eq!(declared.declared_local(f, "s"), Some(bit(V::String)));
    assert_eq!(declared.declared_local(f, "a"), None);
    assert_eq!(declared.declared_local(u32::MAX, "x"), None);
}

#[test]
fn asserted_initializers_declare_their_locals_like_annotations() {
    let source = "function f() { const x = foo() as number; const y: number = foo(); const z = <string>bar(); \
            const w = baz() satisfies string; const v = qux()!; const u = quux() as const; }";
    let declared = declared_of(source, "asserted.cts");
    let f = source.find("function f").unwrap() as u32;
    assert_eq!(declared.declared_local(f, "x"), Some(bit(V::Number)));
    assert_eq!(
        declared.declared_local(f, "x"),
        declared.declared_local(f, "y")
    );
    assert_eq!(declared.declared_local(f, "z"), Some(bit(V::String)));
    assert_eq!(declared.declared_local(f, "w"), None);
    assert_eq!(declared.declared_local(f, "v"), None);
    assert_eq!(declared.declared_local(f, "u"), None);
}

#[test]
fn array_annotations_record_element_types() {
    let source = "let xs: number[] = []; function f() { const ys: readonly string[] = []; let zs: Array<boolean> = []; }";
    let declared = declared_of(source, "arrays.cts");
    let f = source.find("function f").unwrap() as u32;
    assert_eq!(
        declared.declared_local_elements(u32::MAX, "xs"),
        Some(bit(V::Number))
    );
    // An array annotation declares the exact array language, not the object family.
    let array = Some(crate::staged::value::language::ARRAY);
    assert_eq!(declared.declared_local(u32::MAX, "xs"), array);
    assert_eq!(
        declared.declared_local_elements(f, "ys"),
        Some(bit(V::String))
    );
    assert_eq!(
        declared.declared_local_elements(f, "zs"),
        Some(bit(V::Boolean))
    );
    assert_eq!(declared.declared_local(f, "zs"), array);
    assert_eq!(declared.declared_local_elements(f, "missing"), None);
}

#[test]
fn arrow_return_type_is_declared() {
    let source = "const g = (n: number): number => n;";
    let declared = declared_of(source, "arrow.cts");
    let g = source.find("(n").unwrap() as u32;
    assert_eq!(
        declared
            .declared_signature(g)
            .map(|signature| signature.returns),
        Some(bit(V::Number))
    );
}

#[test]
fn top_level_locals_and_unannotated_functions() {
    let source = "let top: string = \"\"; function plain(a) { return a }";
    let declared = declared_of(source, "top.cts");
    assert_eq!(
        declared.declared_local(u32::MAX, "top"),
        Some(bit(V::String))
    );
    assert_eq!(
        declared.declared_signature(source.find("function plain").unwrap() as u32),
        None
    );
}

#[test]
fn method_and_constructor_signatures_are_keyed_by_their_headers() {
    let source = "class C { m(...xs: number[]): void {} static s(): number { return 1 } }\nclass K { constructor(...r: boolean[]) {} }";
    let declared = declared_of(source, "members.cts");
    let m = source.find("m(...xs").unwrap() as u32;
    let s = source.find("s(): number").unwrap() as u32;
    let k = source.find("class K").unwrap() as u32;
    assert_eq!(
        declared
            .declared_signature(m)
            .map(|signature| (signature.returns, signature.rest)),
        Some((bit(V::Undefined), bit(V::Number)))
    );
    assert_eq!(
        declared
            .declared_signature(s)
            .map(|signature| signature.returns),
        Some(bit(V::Number))
    );
    assert_eq!(
        declared
            .declared_signature(k)
            .map(|signature| signature.rest),
        Some(bit(V::Boolean))
    );
}

#[test]
fn parameter_type_literals_and_classes_are_declared() {
    let source = "class P { x: number }\nfunction f(p: {x: number, s: string, o?: boolean}) {}\nfunction g(p: P) {}\nfunction h<T>(p: T) {}\nclass Q {}\ninterface Q {}\nfunction k(q: Q) {}";
    let declared = declared_of(source, "parameters.cts");
    let f = source.find("function f").unwrap() as u32;
    let g = source.find("function g").unwrap() as u32;
    let h = source.find("function h").unwrap() as u32;
    let k = source.find("function k").unwrap() as u32;
    let p = source.find("class P").unwrap() as u32;
    assert_eq!(declared.declared_member(f, 0, "x"), Some(bit(V::Number)));
    assert_eq!(declared.declared_member(f, 0, "s"), Some(bit(V::String)));
    assert_eq!(
        declared.declared_member(f, 0, "o"),
        Some(bit(V::Boolean) | bit(V::Undefined))
    );
    assert_eq!(declared.declared_member(f, 0, "missing"), None);
    assert_eq!(declared.declared_member(f, 1, "x"), None);
    assert_eq!(declared.declared_parameter_class(g, 0), Some(p));
    assert_eq!(declared.declared_parameter_class(h, 0), None);
    assert_eq!(declared.declared_parameter_class(k, 0), None);
    assert_eq!(declared.declared_parameter_class(f, 0), None);
}

#[test]
fn parameter_interfaces_and_aliases_have_the_members_of_their_type_literal() {
    let source = "interface I { x: number; s: string; o?: boolean }\ntype A = { x: number; s: string; o?: boolean };\n\
            interface E extends I { y: number }\n\
            function lit(p: {x: number, s: string, o?: boolean}) {}\n\
            function fi(p: I) {}\nfunction fa(p: A) {}\nfunction fe(p: E) {}";
    let declared = declared_of(source, "interfaces.cts");
    let member_facts =
        |start: u32| ["x", "s", "o"].map(|name| declared.declared_member(start, 0, name));
    let lit = source.find("function lit").unwrap() as u32;
    let expected = [
        Some(bit(V::Number)),
        Some(bit(V::String)),
        Some(bit(V::Boolean) | bit(V::Undefined)),
    ];
    assert_eq!(member_facts(lit), expected);
    assert_eq!(
        member_facts(source.find("function fi").unwrap() as u32),
        expected
    );
    assert_eq!(
        member_facts(source.find("function fa").unwrap() as u32),
        expected
    );
    assert_eq!(
        member_facts(source.find("function fe").unwrap() as u32),
        expected
    );
    assert_eq!(
        declared.declared_member(source.find("function fe").unwrap() as u32, 0, "y"),
        Some(bit(V::Number))
    );
}

#[test]
fn parameter_names_without_local_member_facts_record_nothing() {
    let source = "interface G<T> { x: T }\ntype P<T> = { x: T };\ninterface Open extends Unknown { x: number }\n\
            interface Twice { x: number }\ninterface Twice { s: string }\n\
            function fg(p: G<number>) {}\nfunction fp(p: P<number>) {}\nfunction fo(p: Open) {}\n\
            function fm(p: Missing) {}\nfunction ft(p: Twice) {}\nfunction fu(p: Missing<number>) {}";
    let declared = declared_of(source, "nothing.cts");
    for function in ["fg", "fp", "fm", "fu"] {
        let start = source.find(&format!("function {function}")).unwrap() as u32;
        assert_eq!(declared.declared_member(start, 0, "x"), None, "{function}");
    }
    // A parent the program does not declare contributes nothing; the interface's own member stands.
    let open = source.find("function fo").unwrap() as u32;
    assert_eq!(declared.declared_member(open, 0, "x"), Some(bit(V::Number)));
    let twice = source.find("function ft").unwrap() as u32;
    assert_eq!(
        declared.declared_member(twice, 0, "x"),
        Some(bit(V::Number))
    );
    assert_eq!(
        declared.declared_member(twice, 0, "s"),
        Some(bit(V::String))
    );
}

#[test]
fn signatures_and_locals_survive_the_binary_round_trip() {
    let source = "function f(this: Window, ...r: string[]): boolean { let x: number = 1; return true }\nlet top: string = \"\";\nclass P { x: number }\nfunction m(p: {x: number}, q: P) {}";
    let program = Engine::specialize_typescript(source, "round.cts").unwrap();
    let bytes: crate::KeptBytes = std::rc::Rc::new(program.encode_trusted());
    let decoded = crate::ResidualProgram::decode_trusted(bytes).unwrap();
    assert_eq!(decoded.declared_types, program.declared_types);
    let declared = decoded
        .declared_types
        .as_deref()
        .expect("a typed program keeps its declarations");
    assert_eq!(declared.signatures.len(), 1);
    assert_eq!(declared.locals.len(), 2);
    assert_eq!(declared.members.len(), 1);
    assert_eq!(declared.parameter_classes.len(), 1);
}

#[test]
fn named_parameter_types_reach_the_compiled_functions() {
    let source = "type N = number;\ninterface Point { x: number }\nfunction f(a: N) {}\nfunction g(p: Point) {}";
    let program = Engine::specialize_typescript(source, "named.cts").unwrap();
    let f = source.find("function f").unwrap() as u32;
    let g = source.find("function g").unwrap() as u32;
    assert_eq!(compiled_parameters(&program, f), vec![bit(V::Number)]);
    assert_eq!(
        compiled_parameters(&program, g),
        vec![bit(V::Object) | bit(V::Function)]
    );
}

/// The declared language sets of the compiled function whose source span starts at `start`.
fn compiled_parameters(program: &crate::ResidualProgram, start: u32) -> Vec<u16> {
    (0..program.function_count())
        .filter_map(|index| program.function_get(index))
        .find(|function| function.source_span.map(|span| span.start) == Some(start))
        .map(|function| function.declared_parameters().to_vec())
        .expect("the function is compiled")
}

#[test]
fn interface_and_alias_parameters_declare_their_members() {
    let source = "interface Point { x: number; y?: string }\ntype Named = { name: boolean };\nfunction f(p: Point, n: Named, z: Missing) {}";
    let declared = declared_of(source, "interfaces.cts");
    let f = source.find("function f").unwrap() as u32;
    assert_eq!(declared.declared_member(f, 0, "x"), Some(bit(V::Number)));
    assert_eq!(
        declared.declared_member(f, 0, "y"),
        Some(bit(V::String) | bit(V::Undefined))
    );
    assert_eq!(declared.declared_member(f, 0, "missing"), None);
    assert_eq!(
        declared.declared_member(f, 1, "name"),
        Some(bit(V::Boolean))
    );
    assert_eq!(declared.declared_member(f, 2, "anything"), None);
    // The language sets of the parameters: an interface admits objects and functions, an alias a plain object.
    let program = Engine::specialize_typescript(source, "interfaces.cts").unwrap();
    let parameters = compiled_parameters(&program, f);
    assert_eq!(parameters[0], bit(V::Object) | bit(V::Function));
    assert_eq!(
        parameters[1],
        crate::staged::value::language::OBJECT_PLAIN
    );
}

#[test]
fn interface_extends_and_merging_build_one_member_set() {
    let source = "interface A { x: number; z: string }\ninterface B extends A { x: boolean; w: number }\n\
            interface C { m: number }\ninterface C { n: string }\nfunction g(b: B, c: C) {}";
    let declared = declared_of(source, "extends.cts");
    let g = source.find("function g").unwrap() as u32;
    // The child's `x` overrides the parent's; the parent's `z` is inherited.
    assert_eq!(declared.declared_member(g, 0, "x"), Some(bit(V::Boolean)));
    assert_eq!(declared.declared_member(g, 0, "z"), Some(bit(V::String)));
    assert_eq!(declared.declared_member(g, 0, "w"), Some(bit(V::Number)));
    // Two blocks of one interface merge.
    assert_eq!(declared.declared_member(g, 1, "m"), Some(bit(V::Number)));
    assert_eq!(declared.declared_member(g, 1, "n"), Some(bit(V::String)));
}

#[test]
fn generic_members_typed_by_a_parameter_are_open() {
    let source = "interface Box<T> { value: T; count: number }\ntype Pair<K> = { key: K; size: string };\nfunction h(b: Box<number>, p: Pair<string>) {}";
    let declared = declared_of(source, "generic.cts");
    let h = source.find("function h").unwrap() as u32;
    assert_eq!(declared.declared_member(h, 0, "value"), None);
    assert_eq!(
        declared.declared_member(h, 0, "count"),
        Some(bit(V::Number))
    );
    assert_eq!(declared.declared_member(h, 1, "key"), None);
    assert_eq!(declared.declared_member(h, 1, "size"), Some(bit(V::String)));
}

#[test]
fn alias_and_heritage_cycles_terminate() {
    let source = "type Loop = Loop2;\ntype Loop2 = Loop;\ninterface Ring extends Ring { r: number }\n\
            type Both = Both & { k: string };\nfunction c(v: Loop, r: Ring, b: Both) {}";
    let declared = declared_of(source, "cycles.cts");
    let c = source.find("function c").unwrap() as u32;
    assert_eq!(declared.declared_member(c, 0, "anything"), None);
    assert_eq!(declared.declared_member(c, 1, "r"), Some(bit(V::Number)));
    assert_eq!(declared.declared_member(c, 2, "k"), Some(bit(V::String)));
}

#[test]
fn local_object_annotations_declare_their_members() {
    let source = "interface Point { x: number }\nfunction f() { const p: Point = { x: 1 }; let q: {y: string} = { y: '' }; }\nconst top: Point = { x: 2 };";
    let program = Engine::specialize_typescript(source, "locals.cts").unwrap();
    let declared = program
        .declared_types
        .as_deref()
        .expect("a typed program keeps its declarations");
    let f = source.find("function f").unwrap() as u32;
    assert_eq!(
        declared.declared_local_member(f, "p", "x"),
        Some(bit(V::Number))
    );
    assert_eq!(
        declared.declared_local_member(f, "q", "y"),
        Some(bit(V::String))
    );
    assert_eq!(declared.declared_local_member(f, "p", "y"), None);
    assert_eq!(
        declared.declared_local_member(u32::MAX, "top", "x"),
        Some(bit(V::Number))
    );
    // The members survive the binary round trip.
    let bytes: crate::KeptBytes = std::rc::Rc::new(program.encode_trusted());
    let decoded = crate::ResidualProgram::decode_trusted(bytes).unwrap();
    assert_eq!(decoded.declared_types, program.declared_types);
    assert_eq!(
        decoded
            .declared_types
            .as_deref()
            .map(|declared| declared.local_members.len()),
        Some(3)
    );
}
