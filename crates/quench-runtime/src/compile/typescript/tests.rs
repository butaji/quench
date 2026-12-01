use crate::{Engine, ExecutionMode, Runtime, bytecode::Op, test_host::TestHost};

#[test]
fn typescript_annotations_and_assertions_do_not_override_runtime_values() {
    let source = r#"
            type Box<T> = { value: T };
            interface Item { readonly value: number }
            function identity<T>(value: T): T { return value; }
            function add(value: number): number { return value + 1; }
            const item: Item = { value: 7 };
            (item as any).value = 'changed';
            for (let i = 0; i < 256; i++) add(i);
            console.log(item.value + 1);
            console.log(add(('text' as unknown) as number));
            console.log(identity<string>('typed'));
            console.log((5 satisfies number) + 1);
        "#;
    for mode in [ExecutionMode::Interpreted, ExecutionMode::Compiled] {
        let program = Engine::specialize_typescript(source, "typed.cts").unwrap();
        let bytes: crate::KeptBytes = std::rc::Rc::new(program.encode_trusted());
        let program = crate::ResidualProgram::decode_trusted(bytes).unwrap();
        let host = TestHost::default();
        let view = host.clone();
        let mut runtime = Runtime::new(host);
        runtime.set_execution_mode(mode);
        runtime.execute(&program).unwrap();
        assert_eq!(&*view.lines(), &["changed1", "text1", "typed", "6"]);
    }
}

#[test]
fn type_only_wrappers_keep_references_and_names() {
    // TypeScript erases `!`, `as`, `satisfies` and `<T>` at run time: a call through one
    // keeps `this`, `typeof` through one tolerates a missing name, and an anonymous
    // function under one takes its binding's name.
    let source = r#"
            const obj = { v: 7, m() { return this?.v; } };
            console.log(obj.m!(), (obj.m as any)(), (<any>obj.m)(), (obj.m satisfies Function)(), obj['m']!());
            console.log(typeof (missingName as any), typeof missingName!, typeof (<any>missingName));
            const f = (() => 1) as () => number;
            const g = (function () {}) satisfies Function;
            console.log(f.name, g.name);
        "#;
    for mode in [ExecutionMode::Interpreted, ExecutionMode::Compiled] {
        let program = Engine::specialize_typescript(source, "wrappers.cts").unwrap();
        let host = TestHost::default();
        let view = host.clone();
        let mut runtime = Runtime::new(host);
        runtime.set_execution_mode(mode);
        runtime.execute(&program).unwrap();
        assert_eq!(
            &*view.lines(),
            &["7 7 7 7 7", "undefined undefined undefined", "f g"]
        );
    }
}

#[test]
fn enums_run_as_typescript_defines_them() {
    let source = r#"
            enum Color { Red, Green = 5, Blue }
            enum S { A = "a", C = A }
            enum Bits { R = 1 << 0, W = 1 << 1, RW = R | W, Not = ~W }
            const base = 10;
            enum Dyn { X = base * 2, Y = X + 1 }
            enum Color { Black = 100 }
            declare enum Gone { Q }
            const enum K { One = 1, Two }
            function f() { enum Local { P, Q } return Local.Q + Local[0]; }
            console.log(JSON.stringify(Color), JSON.stringify(S), JSON.stringify(Bits));
            console.log(JSON.stringify(Dyn), K.Two, f(), typeof Gone);
        "#;
    for mode in [ExecutionMode::Interpreted, ExecutionMode::Compiled] {
        let program = Engine::specialize_typescript(source, "enums.cts").unwrap();
        let host = TestHost::default();
        let view = host.clone();
        let mut runtime = Runtime::new(host);
        runtime.set_execution_mode(mode);
        runtime.execute(&program).unwrap();
        assert_eq!(
            &*view.lines(),
            &[
                r#"{"0":"Red","5":"Green","6":"Blue","100":"Black","Red":0,"Green":5,"Blue":6,"Black":100} {"A":"a","C":"a"} {"1":"R","2":"W","3":"RW","R":1,"W":2,"RW":3,"Not":-3,"-3":"Not"}"#,
                r#"{"20":"X","21":"Y","X":20,"Y":21} 2 1P undefined"#,
            ]
        );
    }
    // TypeScript rejects a member without initializer after a computed one.
    assert!(
        Engine::specialize_typescript("const b = 1; enum E { A = b, B }", "enum-error.cts")
            .is_err()
    );
}

#[test]
fn declared_parameter_types_are_kept_as_facts() {
    let source = "function add(a: number, c: Shape, d: number | bigint, e, b?: string) { return a; }\nconst f = (x: boolean) => x;\nfunction g(p, q) { return p; }";
    let program = Engine::specialize_typescript(source, "declared.cts").unwrap();
    let declared = |name: &str| {
        (0..program.functions.len())
            .filter_map(|index| program.function_get(index))
            .find(|function| {
                function
                    .name
                    .is_some_and(|atom| program.atoms.get(atom as usize) == Some(name))
            })
            .map(|function| function.declared_parameters().to_vec())
    };
    use crate::ValueType as V;
    let bit = |kind: V| crate::typed_ir::Languages::of(kind).bits();
    assert_eq!(
        declared("add").unwrap(),
        vec![
            bit(V::Number),
            super::DECLARED_ANY,
            bit(V::Number) | bit(V::BigInt),
            super::DECLARED_ANY,
            bit(V::String) | bit(V::Undefined)
        ]
    );
    assert_eq!(declared("g").unwrap(), Vec::<u16>::new());
}

#[test]
fn checked_parameter_types_narrow_the_declared_facts() {
    let source = "type Meters = number;\nfunction move(by: Meters, label: string, extra) { return by; }\nconst twice = [1, 2].map(x => x * 2);\nfunction plain(p) { return p; }";
    let sites = Engine::typescript_parameter_sites(source).unwrap();
    let start = |needle: &str| source.find(needle).unwrap() as u32;
    assert_eq!(
        sites,
        vec![
            super::ParameterSite {
                formals_start: start("(by"),
                parameters: vec![start("by"), start("label"), start("extra")]
            },
            super::ParameterSite {
                formals_start: start("x =>"),
                parameters: vec![start("x =>")]
            },
            super::ParameterSite {
                formals_start: start("(p)"),
                parameters: vec![start("p)")]
            },
        ]
    );
    use crate::ValueType as V;
    let bit = |kind: V| crate::typed_ir::Languages::of(kind).bits();
    // What a checker answers: the alias is a number, the callback parameter is a number,
    // and its `string` answer for `label` agrees with the annotation.
    let mut checked = super::CheckedParameters::default();
    checked.insert(
        start("(by"),
        vec![bit(V::Number), bit(V::String), super::DECLARED_ANY].into(),
    );
    checked.insert(start("x =>"), vec![bit(V::Number)].into());
    checked.insert(start("(p)"), vec![bit(V::Object) | bit(V::Function)].into());
    Engine::register_checked_typescript_parameters(source, checked);
    let program = Engine::specialize_typescript(source, "checked.cts").unwrap();
    assert_checked_declared_parameters(source, &program);
}

fn assert_checked_declared_parameters(source: &str, program: &crate::bytecode::ResidualProgram) {
    use crate::ValueType as V;
    let bit = |kind: V| crate::typed_ir::Languages::of(kind).bits();
    let declared = |name: Option<&str>| {
        (0..program.functions.len())
            .filter_map(|index| program.function_get(index))
            .find(|function| {
                function
                    .name
                    .map(|atom| program.atoms.get(atom as usize).map(|text| &*text))
                    == name.map(Some)
                    && (name.is_some() || function.is_arrow)
            })
            .map(|function| function.declared_parameters().to_vec())
    };
    assert_eq!(
        declared(Some("move")).unwrap(),
        vec![bit(V::Number), bit(V::String), super::DECLARED_ANY]
    );
    assert_eq!(
        declared(Some("plain")).unwrap(),
        vec![bit(V::Object) | bit(V::Function)]
    );
    assert_eq!(declared(None).unwrap(), vec![bit(V::Number)]);
    // Another text compiles without them.
    let other = Engine::specialize_typescript(&format!("{source}\n"), "checked.cts").unwrap();
    assert!(
        other
            .functions
            .iter()
            .enumerate()
            .filter_map(|(index, _)| other.function_get(index))
            .filter(|function| function.is_arrow)
            .all(|function| function.declared_parameters().is_empty())
    );
}

/// The declared return languages of the function `f` in `source` (`DECLARED_ANY` if undeclared).
fn declared_return(source: &str) -> u16 {
    let program = Engine::specialize_typescript(source, "names.cts").unwrap();
    let declared = program
        .declared_types
        .as_deref()
        .expect("a typed program keeps its declarations");
    let start = source.find("function f").unwrap() as u32;
    declared
        .declared_signature(start)
        .map_or(super::DECLARED_ANY, |signature| signature.returns)
}

#[test]
fn named_types_declare_their_language_sets() {
    use crate::ValueType as V;
    let bit = |kind: V| crate::typed_ir::Languages::of(kind).bits();
    assert_eq!(
        declared_return("type N = number;\nfunction f(): N { return 1; }"),
        bit(V::Number)
    );
    assert_eq!(
        declared_return("type N = number;\ntype M = N;\nfunction f(): M { return 1; }"),
        bit(V::Number)
    );
    assert_named_return_languages();
}

fn assert_named_return_languages() {
    use crate::ValueType as V;
    let bit = |kind: V| crate::typed_ir::Languages::of(kind).bits();
    assert_eq!(
        declared_return("interface I { x: number }\nfunction f(): I { return { x: 1 }; }"),
        bit(V::Object) | bit(V::Function)
    );
    assert_eq!(
        declared_return(
            "interface I { x: number }\ninterface I { y: string }\nfunction f(): I { return { x: 1, y: '' }; }"
        ),
        bit(V::Object) | bit(V::Function)
    );
    assert_eq!(
        declared_return("enum E { A, B }\nfunction f(): E { return E.A; }"),
        bit(V::Number)
    );
    assert_eq!(
        declared_return("enum E { A = 'a', B = 'b' }\nfunction f(): E { return E.A; }"),
        bit(V::String)
    );
    assert_eq!(
        declared_return("enum E { A = 'a', B = 2 }\nfunction f(): E { return E.B; }"),
        bit(V::Number) | bit(V::String)
    );
    assert_eq!(
        declared_return("function f(): Map<string, number> { return new Map(); }"),
        bit(V::Object)
    );
    assert_eq!(
        declared_return("function f(): Function { return () => 1; }"),
        bit(V::Function)
    );
    assert_eq!(
        declared_return("function f(): String { return 'x'; }"),
        super::DECLARED_ANY
    );
}

#[test]
fn literal_and_operator_forms_declare_their_language_sets() {
    use crate::ValueType as V;
    let bit = |kind: V| crate::typed_ir::Languages::of(kind).bits();
    // Literal types and the type operators.
    assert_eq!(
        declared_return("function f(): 1.5 { return 1.5; }"),
        bit(V::Number)
    );
    assert_eq!(
        declared_return("function f(): true { return true; }"),
        bit(V::Boolean)
    );
    assert_eq!(
        declared_return("function f(): 'a' { return 'a'; }"),
        bit(V::String)
    );
    assert_operator_return_languages();
}

fn assert_operator_return_languages() {
    use crate::ValueType as V;
    let bit = |kind: V| crate::typed_ir::Languages::of(kind).bits();
    let array = crate::staged::value::language::ARRAY;
    assert_eq!(
        declared_return("function f(): `a${string}` { return 'ab'; }"),
        bit(V::String)
    );
    assert_eq!(
        declared_return("function f(): 10n { return 10n; }"),
        bit(V::BigInt)
    );
    assert_eq!(
        declared_return("function f(): keyof { a: 1 } { return 'a'; }"),
        bit(V::String) | bit(V::Number) | bit(V::Symbol)
    );
    assert_eq!(
        declared_return("function f(): unique symbol { return null as any; }"),
        bit(V::Symbol)
    );
    assert_eq!(
        declared_return("function f(): readonly string[] { return []; }"),
        array
    );
    assert_eq!(
        declared_return("function f(): (number | string) { return 1; }"),
        bit(V::Number) | bit(V::String)
    );
}

#[test]
fn intersection_conditional_and_mapped_forms_declare_their_language_sets() {
    use crate::ValueType as V;
    let bit = |kind: V| crate::typed_ir::Languages::of(kind).bits();
    let plain = crate::staged::value::language::OBJECT_PLAIN;
    let any = super::DECLARED_ANY;
    // Intersections: all members known, a common set that is not empty.
    assert_eq!(
        declared_return("function f(): string & 'a' { return 'a'; }"),
        bit(V::String)
    );
    assert_eq!(
        declared_return("function f(): number & string { return null as any; }"),
        any
    );
    assert_eq!(
        declared_return("function f(): string & { __brand: 'id' } { return null as any; }"),
        any
    );
    assert_eq!(
        declared_return("function f(): number & Unknown { return null as any; }"),
        any
    );
    assert_eq!(
        declared_return(
            "type P = { a: number } & { b: string };\nfunction f(): P { return null as any; }"
        ),
        plain | bit(V::Object)
    );
    assert_eq!(
        declared_return(
            "interface I { x: number }\nfunction f(): I & { y: string } { return null as any; }"
        ),
        bit(V::Object)
    );
    // Conditional types are the union of their branches; `infer` names stay open.
    assert_conditional_and_mapped_languages();
}

fn assert_conditional_and_mapped_languages() {
    use crate::ValueType as V;
    let bit = |kind: V| crate::typed_ir::Languages::of(kind).bits();
    let any = super::DECLARED_ANY;
    assert_eq!(
        declared_return("type C = 1 extends 1 ? number : boolean;\nfunction f(): C { return 1; }"),
        bit(V::Number) | bit(V::Boolean)
    );
    assert_eq!(
        declared_return(
            "type U = string;\ntype C = number[] extends (infer U)[] ? U : boolean;\nfunction f(): C { return 1; }"
        ),
        any
    );
    // Mapped types are objects, unless they map over `keyof`.
    assert_eq!(
        declared_return("function f(): { [K in 'a']: number } { return null as any; }"),
        bit(V::Object)
    );
    assert_eq!(
        declared_return("function f(): { [K in keyof string]: number } { return null as any; }"),
        any
    );
}

#[test]
fn library_and_named_forms_declare_their_language_sets() {
    use crate::ValueType as V;
    let bit = |kind: V| crate::typed_ir::Languages::of(kind).bits();
    let plain = crate::staged::value::language::OBJECT_PLAIN;
    let any = super::DECLARED_ANY;
    // Library generics by their arguments.
    assert_eq!(
        declared_return("function f(): Partial<{ a: number }> { return {}; }"),
        plain | bit(V::Object)
    );
    assert_eq!(
        declared_return("function f(): Readonly<{ a: number }> { return { a: 1 }; }"),
        plain | bit(V::Object)
    );
    assert_eq!(
        declared_return("function f<T>(): Partial<T> { return null as any; }"),
        any
    );
    assert_eq!(
        declared_return("function f(): Partial<number> { return 1; }"),
        bit(V::Number) | bit(V::Object)
    );
    assert_library_form_languages();
    // Qualified names and import types are not resolved here.
    assert_qualified_name_languages();
}

fn assert_library_form_languages() {
    use crate::ValueType as V;
    let bit = |kind: V| crate::typed_ir::Languages::of(kind).bits();
    let plain = crate::staged::value::language::OBJECT_PLAIN;
    let any = super::DECLARED_ANY;
    assert_eq!(
        declared_return("function f(): NonNullable<string | null | undefined> { return 'x'; }"),
        bit(V::String)
    );
    assert_eq!(
        declared_return("function f(): NonNullable<null> { return null as any; }"),
        any
    );
    assert_eq!(
        declared_return(
            "function f(): Pick<{ a: number; b: string }, 'a'> { return null as any; }"
        ),
        plain | bit(V::Object)
    );
    assert_eq!(
        declared_return("function f(): Pick<{ a: number }, string> { return null as any; }"),
        any
    );
    assert_eq!(
        declared_return("function f(): Omit<{ a: number }, 'a'> { return null as any; }"),
        any
    );
    assert_record_and_promise_languages();
}

fn assert_record_and_promise_languages() {
    use crate::ValueType as V;
    let bit = |kind: V| crate::typed_ir::Languages::of(kind).bits();
    let any = super::DECLARED_ANY;
    assert_eq!(
        declared_return("function f(): Record<string, number> { return null as any; }"),
        bit(V::Object)
    );
    assert_eq!(
        declared_return("function f(): Record<string, any> { return null as any; }"),
        any
    );
    assert_eq!(
        declared_return("function f(): Promise<number> { return null as any; }"),
        bit(V::Object)
    );
    assert_eq!(
        declared_return("function f(): ReturnType<typeof g> { return null as any; }"),
        any
    );
}

fn assert_qualified_name_languages() {
    let any = super::DECLARED_ANY;
    assert_eq!(
        declared_return("function f(): NS.T { return null as any; }"),
        any
    );
    assert_eq!(
        declared_return("function f(): import('./m').T { return null as any; }"),
        any
    );
}

/// The language sets of the elements an array or tuple type holds, parsed from `source`.
#[test]
fn array_and_tuple_elements_declare_their_language_sets() {
    use crate::ValueType as V;
    let bit = |kind: V| crate::typed_ir::Languages::of(kind).bits();
    assert_eq!(
        tuple_element_languages("type T = number[];"),
        bit(V::Number)
    );
    assert_eq!(
        tuple_element_languages("type T = Array<string>;"),
        bit(V::String)
    );
    assert_eq!(
        tuple_element_languages("type T = readonly (number | string)[];"),
        bit(V::Number) | bit(V::String)
    );
    assert_eq!(
        tuple_element_languages("type T = [number, string];"),
        bit(V::Number) | bit(V::String)
    );
    assert_eq!(
        tuple_element_languages("type T = [number, ...string[]];"),
        bit(V::Number) | bit(V::String)
    );
    assert_eq!(
        tuple_element_languages("type T = [number, boolean?];"),
        bit(V::Number) | bit(V::Boolean) | bit(V::Undefined)
    );
    assert_eq!(
        tuple_element_languages("type T = [head: number, ...tail: string[]];"),
        bit(V::Number) | bit(V::String)
    );
    assert_eq!(tuple_element_languages("type T = [];"), super::DECLARED_ANY);
    assert_eq!(
        tuple_element_languages("type T = Foo[];"),
        super::DECLARED_ANY
    );
}

/// The language set of the element type a tuple or array type alias declares.
fn tuple_element_languages(source: &str) -> u16 {
    let allocator = oxc_allocator::Allocator::default();
    let parsed = oxc_parser::Parser::new(
        &allocator,
        source,
        oxc_span::SourceType::mjs().with_typescript(true),
    )
    .parse();
    let oxc_ast::ast::Statement::TSTypeAliasDeclaration(alias) = &parsed.program.body[0] else {
        panic!("a type alias: {source}");
    };
    super::element_languages(&alias.type_annotation, &super::TypeNames::default())
}

#[test]
fn duplicate_and_shadowed_type_names_stay_open() {
    let open = super::DECLARED_ANY;
    assert_eq!(
        declared_return("class D {}\ninterface D {}\nfunction f(): D { return null as any; }"),
        open
    );
    assert_eq!(
        declared_return("type N = number;\nfunction f<N>(x: N): N { return x; }"),
        open
    );
    assert_eq!(
        declared_return("type Box<T> = T;\nfunction f(): Box<number> { return 1; }"),
        open
    );
    assert_eq!(
        declared_return("type A = B;\ntype B = A;\nfunction f(): A { return 1 as any; }"),
        open
    );
    assert_eq!(
        declared_return("type Map = number;\nfunction f(): Map { return 1; }"),
        crate::typed_ir::Languages::of(crate::ValueType::Number).bits()
    );
}

#[test]
fn javascript_parse_goal_still_rejects_type_annotations() {
    assert!(Engine::specialize("const value: number = 1;", "named.cts").is_err());
}
