use super::*;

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
        super::super::DECLARED_ANY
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
    let any = super::super::DECLARED_ANY;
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
    let any = super::super::DECLARED_ANY;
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
    let any = super::super::DECLARED_ANY;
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
    let any = super::super::DECLARED_ANY;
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
    let any = super::super::DECLARED_ANY;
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
    let any = super::super::DECLARED_ANY;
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
    assert_unknown_tuple_elements_are_any();
}

fn assert_unknown_tuple_elements_are_any() {
    assert_eq!(
        tuple_element_languages("type T = [];"),
        super::super::DECLARED_ANY
    );
    assert_eq!(
        tuple_element_languages("type T = Foo[];"),
        super::super::DECLARED_ANY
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
    super::super::element_languages(&alias.type_annotation, &super::super::TypeNames::default())
}
