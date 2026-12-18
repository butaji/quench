use crate::bytecode::DeclaredTypes;
use crate::{Engine, ValueType as V};

fn fields_of(source: &str) -> Vec<(String, u16, bool)> {
    let program = Engine::specialize_typescript(source, "fields.cts").unwrap();
    let bytes: crate::KeptBytes = std::rc::Rc::new(program.encode_trusted());
    let program = crate::ResidualProgram::decode_trusted(bytes).unwrap();
    let declared = program
        .declared_types
        .as_deref()
        .expect("a typed program keeps its declarations");
    declared
        .fields
        .iter()
        .map(|field| (field.name.to_string(), field.languages, field.is_static))
        .collect()
}

#[test]
fn class_fields_and_parameter_properties_are_declared_types() {
    let source =
        "class P { x: number; y: string | undefined; constructor(public z: boolean) {} }";
    let bit = |kind: V| crate::typed_ir::Languages::of(kind).bits();
    assert_eq!(
        fields_of(source),
        [
            ("x".to_string(), bit(V::Number), false),
            ("y".to_string(), bit(V::String) | bit(V::Undefined), false),
            ("z".to_string(), bit(V::Boolean), false),
        ]
    );
}

#[test]
fn array_field_element_types_are_declared() {
    let source = "class P { v: Array<number> = []; w: readonly string[] = []; }";
    let program = Engine::specialize_typescript(source, "elements.cts").unwrap();
    let declared: &DeclaredTypes = program.declared_types.as_deref().unwrap();
    let p = source.find("class P").unwrap() as u32;
    assert_eq!(
        declared.declared_field_elements(p, "v"),
        Some(crate::typed_ir::Languages::of(V::Number).bits())
    );
    assert_eq!(
        declared.declared_field_elements(p, "w"),
        Some(crate::typed_ir::Languages::of(V::String).bits())
    );
    assert_eq!(
        declared.declared_field(p, "v"),
        Some(crate::staged::value::language::ARRAY)
    );
}

#[test]
fn declared_field_lookup_reads_instance_fields_of_one_class() {
    let source = "class P { static s: number; x: number; }\nclass Q { x: string; }";
    let program = Engine::specialize_typescript(source, "lookup.cts").unwrap();
    let declared: &DeclaredTypes = program.declared_types.as_deref().unwrap();
    let p = source.find("class P").unwrap() as u32;
    let q = source.find("class Q").unwrap() as u32;
    assert_eq!(
        declared.declared_field(p, "x"),
        Some(crate::typed_ir::Languages::of(V::Number).bits())
    );
    assert_eq!(
        declared.declared_field(q, "x"),
        Some(crate::typed_ir::Languages::of(V::String).bits())
    );
    assert_eq!(declared.declared_field(p, "s"), None);
    assert_eq!(declared.declared_field(p, "missing"), None);
}
