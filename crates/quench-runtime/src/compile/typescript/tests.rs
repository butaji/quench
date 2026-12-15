use crate::{Engine, ExecutionMode, Runtime, test_host::TestHost};

#[path = "tests/language_sets.rs"]
mod language_sets;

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
}

#[test]
fn enum_member_after_a_non_folding_initializer_is_its_successor() {
    // A member without initializer after one that does not fold is its successor, as tsc numbers it
    // (tsc 6 accepts a constant variable's initializer here; TS1061 is a type error, which no strip reports).
    let program = Engine::specialize_typescript(
        "const b = 1; enum E { A = b, B }\nconsole.log(E.B);",
        "enum-successor.cts",
    )
    .unwrap();
    let host = TestHost::default();
    let view = host.clone();
    Runtime::new(host).execute(&program).unwrap();
    assert_eq!(&*view.lines(), &["2"]);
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
                function.name.map(|atom| program.atoms.get(atom as usize)) == name.map(Some)
                    && (name.is_some() || function.kind.is_arrow())
            })
            .map(|function| function.declared_parameters().to_vec())
    };
    assert_eq!(
        declared(Some("move")).unwrap(),
        vec![bit(V::Number), bit(V::String), super::DECLARED_ANY]
    );
    assert_eq!(
        declared(Some("plain")).unwrap(),
        vec![
            bit(V::Object)
                | bit(V::Function)
                | crate::staged::value::language::OBJECT_PLAIN
                | crate::staged::value::language::ARRAY
        ]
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
            .filter(|function| function.kind.is_arrow())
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
