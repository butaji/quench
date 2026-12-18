use super::super::{WasmCallableType, WasmSignatures};
use super::*;
use crate::WasmType;
use wasmparser::{FuncType, ValType};

fn embedded(params: &[WasmType], results: &[WasmType]) -> WasmCallableType {
    WasmCallableType::Embedded(WasmSignature {
        params: params.to_vec(),
        results: results.to_vec(),
    })
}

fn declared(params: &[ValType], results: &[ValType]) -> (WasmTypes, WasmCallableType) {
    let types = WasmTypes::from_functions([FuncType::new(params.to_vec(), results.to_vec())]);
    (types, WasmCallableType::Declared(0))
}

fn pool(types: &WasmTypes, function: WasmCallableType) -> WasmSignatures {
    WasmSignatures::with_imports("canonical", &[], [function], types).unwrap()
}

#[test]
fn an_embedded_signature_has_one_id_across_pools() {
    let types = WasmTypes::default();
    let first = pool(&types, embedded(&[WasmType::I32], &[WasmType::I64]));
    let second = pool(&types, embedded(&[WasmType::I32], &[WasmType::I64]));
    let other = pool(&types, embedded(&[WasmType::I64], &[WasmType::I64]));
    assert_eq!(first.defined_canonical(0), second.defined_canonical(0));
    assert_ne!(first.defined_canonical(0), other.defined_canonical(0));
    assert_eq!(first.type_canonical(0), first.defined_canonical(0));
}

#[test]
fn a_declared_function_type_has_one_id_across_modules() {
    let (first_types, first_type) = declared(&[ValType::I32], &[ValType::I32]);
    let (second_types, second_type) = declared(&[ValType::I32], &[ValType::I32]);
    let (other_types, other_type) = declared(&[ValType::I64], &[ValType::I32]);
    let first = pool(&first_types, first_type);
    let second = pool(&second_types, second_type);
    let other = pool(&other_types, other_type);
    assert_eq!(first.defined_canonical(0), second.defined_canonical(0));
    assert_ne!(first.defined_canonical(0), other.defined_canonical(0));
    assert!(first.accepts(0, &second, 0, true));
    assert!(!first.accepts(0, &other, 0, false));
}

#[test]
fn an_implicit_type_is_its_declared_namesake() {
    // An embedder's signature is the final function type alone in its group: one type, so
    // one id, which native code compares as one word (TOD-1790 follow-up: the eight
    // compiled indirect-call tests fell back to the VM on the two ids).
    let (types, declaration) = declared(&[ValType::I32], &[ValType::I32]);
    let from_module = pool(&types, declaration);
    let implicit = embedded(&[WasmType::I32], &[WasmType::I32]);
    let from_embedder = pool(&WasmTypes::default(), implicit);
    assert_eq!(
        from_module.defined_canonical(0),
        from_embedder.defined_canonical(0)
    );
    assert!(from_module.accepts(0, &from_embedder, 0, false));
    assert!(from_embedder.accepts(0, &from_module, 0, false));
}

#[test]
fn no_type_has_the_id_of_a_null_or_foreign_element() {
    let types = WasmTypes::default();
    let signatures = pool(&types, embedded(&[], &[]));
    let id = signatures.defined_canonical(0).unwrap();
    assert_ne!(id, CanonicalSignature::NULL);
    assert_ne!(id, CanonicalSignature::FOREIGN);
    assert_ne!(CanonicalSignature::NULL, CanonicalSignature::FOREIGN);
}
