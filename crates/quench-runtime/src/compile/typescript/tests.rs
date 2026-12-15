use crate::Engine;

mod language_sets;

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
                    .is_some_and(|atom| program.atoms.get(atom.index()) == Some(name))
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
                function.name.map(|atom| program.atoms.get(atom.index())) == name.map(Some)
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
