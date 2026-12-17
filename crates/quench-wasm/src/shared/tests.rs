use super::*;
use quench_runtime::{ExecutionMode, ExecutionRequest, Runtime, SystemHost, WasmInstance};
use wasmparser::types::{CoreTypeId, TypesRef};

/// `wat`'s shared export `f`, lowered as a function of any signature.
pub(super) fn lower(wat: &str) -> WasmFunction {
    crate::Engine::new()
        .compile_wat(wat)
        .unwrap()
        .lower_shared("f")
        .unwrap()
}

/// `wat`'s shared export `f`, lowered as an `i32` function.
pub(super) fn lower_i32(wat: &str) -> WasmI32Function {
    crate::Engine::new()
        .compile_wat(wat)
        .unwrap()
        .lower_shared_i32("f")
        .unwrap()
}

/// Compiles `wat` and calls `check` once per execution mode, with a fresh runtime whose
/// module was lowered for that mode and its instance.
pub(super) fn for_each_mode(
    wat: &str,
    mut check: impl FnMut(ExecutionMode, &mut Runtime<SystemHost>, &WasmInstance),
) {
    let engine = crate::Engine::new().compile_wat(wat).unwrap();
    for mode in [ExecutionMode::Interpreted, ExecutionMode::Compiled] {
        let module = engine.lower_shared_module_for(mode).unwrap();
        let mut runtime = Runtime::new(SystemHost);
        runtime.set_execution_mode(mode);
        let instance = runtime.instantiate_wasm_module(&module).unwrap();
        check(mode, &mut runtime, &instance);
    }
}

/// Runs `check` on a thread with the worker stack size, for tests that recurse to a trap.
pub(super) fn on_worker_thread(check: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(quench_runtime::WORKER_STACK_SIZE)
        .spawn(check)
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn shared_void_result_and_argument_count_are_explicit() {
    let function =
        lower_i32("(module (func (export \"f\") (param i32) (local i32) local.get 0 local.set 1 nop))");
    let mut runtime = Runtime::new(SystemHost);
    assert!(runtime.execute_wasm_i32(&function, &[]).is_err());
    assert!(runtime.execute_wasm_i32(&function, &[1, 2]).is_err());
    assert_eq!(runtime.execute_wasm_i32(&function, &[1]).unwrap(), None);
}

#[test]
fn shared_wasm_and_javascript_use_the_same_runtime() {
    let mut runtime = Runtime::new(SystemHost);
    let function = lower_i32("(module (func (export \"f\") (result i32) i32.const -2147483648))");
    runtime
        .compile_and_execute(ExecutionRequest::script(
            "if (2147483647 + 1 !== 2147483648) throw 'JS overflow';",
            "arithmetic.js",
        ))
        .unwrap();
    assert_eq!(
        runtime.execute_wasm_i32(&function, &[]).unwrap(),
        Some(i32::MIN)
    );
    runtime
        .compile_and_execute(ExecutionRequest::script(
            "if (2 * 3 !== 6) throw 'JS multiply';",
            "arithmetic.js",
        ))
        .unwrap();
}

#[test]
fn shared_boundary_rejects_wrong_typed_entry_and_missing_export() {
    let module = crate::Engine::new()
        .compile_wat("(module (func (export \"f\") (result i64) i64.const 1))")
        .unwrap();
    assert!(matches!(
        module.lower_shared_i32("f"),
        Err(WasmError::Unsupported(_))
    ));
    let module = crate::Engine::new().compile_wat("(module)").unwrap();
    assert!(module.lower_shared_i32("missing").is_err());
}

/// Asserts the two-member recursive group, its subtype and the shared field types of the
/// declarations of `types`, in the order the shared lowering lays them out.
fn assert_recursive_declarations(types: &WasmTypes) {
    assert_eq!(types.groups().len(), 3);
    assert_eq!(types.groups()[0].len(), 2);
    assert!(!types.get(0).unwrap().is_final);
    assert_eq!(
        types.get(2).unwrap().supertype_idx.unwrap().unpack(),
        wasmparser::UnpackedIndex::Module(0)
    );
    assert_eq!(
        types.get(0).unwrap().unwrap_struct().fields[0].element_type,
        wasmparser::StorageType::Val(wasmparser::ValType::Ref(
            wasmparser::RefType::new(
                true,
                wasmparser::HeapType::Concrete(wasmparser::UnpackedIndex::Module(1)),
            )
            .unwrap(),
        ))
    );
    assert!(types.function("type-domain", 0).is_err());
    assert_eq!(
        types.function("type-domain", 3).unwrap().results(),
        &[ValType::I32]
    );
    assert!(types.get(4).is_none());
}

#[test]
fn type_declarations_preserve_recursive_indices_and_shared_ownership() {
    let module = crate::Engine::new()
        .compile_wat(
            "(module
                  (rec
                    (type $a (sub (struct (field (ref null $b)))))
                    (type $b (sub (struct (field (ref null $a))))))
                  (type $derived (sub $a (struct (field (ref null $b)))))
                  (type $plain (func (result i32)))
                  (func (type $plain) (i32.const 7)))",
        )
        .unwrap();
    let lowered = module.lower_shared_module().unwrap();
    let types = lowered.types();
    assert_recursive_declarations(types);
    let cloned = lowered.clone();
    assert!(std::ptr::eq(types.groups(), cloned.types().groups()));
    let entry = lowered.function(0).unwrap();
    assert_eq!(entry.signature().results, vec![WasmType::I32]);
}

/// One sampled module: its declarations, the validator's id of each declared type, and each
/// id's chain of supertypes starting with the type itself.
type Sample = (WasmTypes, Vec<CoreTypeId>, Vec<Vec<CoreTypeId>>);

/// Modules whose type declarations the recursive equivalence test samples.
const TYPE_SAMPLE_SOURCES: &[&str] = &[
    "(module (type (struct (field (ref null 0)))))",
    "(module (type (func)) (type (struct (field (ref null 1)))))",
    "(module (type (struct (field (ref null 0)))) (type (struct (field (ref null 0)))))",
    "(module (rec (type (struct (field (ref null 0)))) (type (struct (field (ref null 1))))))",
    "(module (rec (type (struct (field (ref null 1)))) (type (struct (field (ref null 0))))))",
    "(module (rec (type (struct (field (ref null 1)))) (type (struct (field i32)))))",
    "(module (type (struct (field (ref 0)))))",
    "(module (type (struct (field (mut (ref null 0))))))",
    "(module (type (array (mut i8))))",
    "(module (type (array (mut i16))))",
    "(module (type (array i8)))",
    "(module (type (sub (struct))) (type (sub 0 (struct))))",
    "(module (type (func)) (type (sub (struct))) (type (sub 1 (struct))))",
    "(module (type (sub (struct))) (type (sub final 0 (struct))))",
    "(module (type (struct)))",
    "(module (type (sub (func (param i32) (result i32)))))",
    "(module (type (func (param i32) (result i32))))",
    "(module (type (func (param i64) (result i32))))",
    "(module (type (struct)) (type (func (param (ref null 0)))))",
    "(module (type (func)) (type (struct)) (type (func (param (ref null 1)))))",
];

const TYPE_CHAIN_DEPTH: usize = 1024;

/// The type declarations of `module`, rebuilt from its type section.
fn declarations_of(module: &Module<'_>) -> WasmTypes {
    let mut groups = Vec::new();
    for payload in Parser::new(0).parse_all(module.bytes()) {
        if let Payload::TypeSection(reader) = payload.unwrap() {
            groups.extend(reader.into_iter().map(Result::unwrap));
        }
    }
    WasmTypes::from_groups(groups)
}

/// The chain of supertypes of each id in `ids`, each chain starting with the id itself.
fn ancestor_chains(validated: TypesRef<'_>, ids: &[CoreTypeId]) -> Vec<Vec<CoreTypeId>> {
    ids.iter()
        .map(|&id| {
            let mut chain = vec![id];
            let mut next = validated.supertype_of(id);
            while let Some(parent) = next {
                chain.push(parent);
                next = validated.supertype_of(parent);
            }
            chain
        })
        .collect()
}

fn sample_of(source: &str, validator: &mut wasmparser::Validator) -> Sample {
    let module = crate::Engine::new().compile_wat(source).unwrap();
    let declarations = declarations_of(&module);
    validator.reset();
    let validated = validator.validate_all(module.bytes()).unwrap();
    let validated = validated.as_ref();
    let count = declarations.groups().iter().map(Vec::len).sum::<usize>();
    let ids: Vec<_> = (0..count)
        .map(|index| validated.core_type_at_in_module(index as u32))
        .collect();
    let ancestors = ancestor_chains(validated, &ids);
    (declarations, ids, ancestors)
}

/// Checks every declared pair of `left` and `right` against the validator's identity and
/// declared ancestry.
fn assert_pairs_match(left: &Sample, right: &Sample) {
    let (left_types, left_ids, ancestors) = left;
    let (right_types, right_ids, _) = right;
    for (left_index, left_id) in left_ids.iter().enumerate() {
        for (right_index, right_id) in right_ids.iter().enumerate() {
            assert_eq!(
                left_types.equivalent(left_index, right_types, right_index),
                left_id == right_id,
                "canonical group/member identity: {left_index}, {right_index}"
            );
            assert_eq!(
                left_types.is_subtype(left_index, right_types, right_index),
                ancestors[left_index].contains(right_id),
                "declared ancestry: {left_index}, {right_index}"
            );
        }
    }
}

/// Indices past the declared types are never equivalent to or subtypes of anything in `left`.
fn assert_out_of_range(left: &Sample) {
    let (types, ids, _) = left;
    assert!(!types.equivalent(ids.len(), types, 0));
    assert!(!types.is_subtype(0, types, ids.len()));
}

/// The declarations, last index and validator id of a chain of `TYPE_CHAIN_DEPTH` structs, each
/// referring to its parent, with indices offset by `shift` after `prefix`.
fn deep_chain(
    validator: &mut wasmparser::Validator,
    prefix: &str,
    shift: usize,
) -> (WasmTypes, usize, CoreTypeId) {
    let mut source = format!("(module {prefix} (type (struct (field i32)))");
    for index in 1..TYPE_CHAIN_DEPTH {
        let parent = index - 1 + shift;
        source.push_str(&format!(
            "(type (struct (field (ref null {parent})) (field (ref null {parent}))))"
        ));
    }
    source.push(')');
    let module = crate::Engine::new().compile_wat(&source).unwrap();
    validator.reset();
    let validated = validator.validate_all(module.bytes()).unwrap();
    let index = TYPE_CHAIN_DEPTH - 1 + shift;
    (
        declarations_of(&module),
        index,
        validated.as_ref().core_type_at_in_module(index as u32),
    )
}

#[test]
fn recursive_type_equivalence_and_ancestry_match_validator_identity() {
    let mut validator = wasmparser::Validator::new_with_features(crate::core_features());
    let mut samples = Vec::new();
    for source in TYPE_SAMPLE_SOURCES {
        samples.push(sample_of(source, &mut validator));
    }
    for left in &samples {
        for right in &samples {
            assert_pairs_match(left, right);
        }
        assert_out_of_range(left);
    }
    let mut deep = Vec::new();
    for (prefix, shift) in [("", 0), ("(type (func))", 1)] {
        deep.push(deep_chain(&mut validator, prefix, shift));
    }
    assert_eq!(deep[0].2, deep[1].2);
    assert!(deep[0].0.equivalent(deep[0].1, &deep[1].0, deep[1].1));
    assert!(deep[0].0.is_subtype(deep[0].1, &deep[1].0, deep[1].1));
    let count = samples.iter().map(|(_, ids, _)| ids.len()).sum::<usize>();
    println!(
        "canonical identity/ancestry oracle: {} type-pair checks; depth={TYPE_CHAIN_DEPTH}",
        count * count * 2
    );
}

#[test]
fn shared_lowering_uses_wide_encoding_for_deep_stacks() {
    let wat = format!(
        "(module (func (export \"f\") (result i32) {} {}))",
        "i32.const 1 ".repeat(300),
        "i32.add ".repeat(299)
    );
    let function = lower_i32(&wat);
    let mut runtime = Runtime::new(SystemHost);
    assert_eq!(runtime.execute_wasm_i32(&function, &[]).unwrap(), Some(300));
}

#[test]
fn shared_integer_traps_are_typed_and_runtime_recovers() {
    use quench_runtime::WasmTrap;

    let divide = lower_i32(
        "(module (func (export \"f\") (param i32 i32) (result i32) local.get 0 local.get 1 i32.div_s))",
    );
    let remainder = lower_i32(
        "(module (func (export \"f\") (param i32 i32) (result i32) local.get 0 local.get 1 i32.rem_s))",
    );
    let mut runtime = Runtime::new(SystemHost);
    for (args, trap) in [
        ([i32::MIN, 0], WasmTrap::IntegerDivideByZero),
        ([i32::MIN, -1], WasmTrap::IntegerOverflow),
    ] {
        let error = runtime.execute_wasm_i32(&divide, &args).unwrap_err();
        assert_eq!(error.wasm_trap(), Some(trap));
        assert_eq!(error.to_string(), trap.to_string());
        runtime.collect(divide.residual()).unwrap();
        assert_eq!(runtime.execute_wasm_i32(&divide, &[7, 2]).unwrap(), Some(3));
    }
    assert_eq!(
        runtime
            .execute_wasm_i32(&remainder, &[i32::MIN, -1])
            .unwrap(),
        Some(0)
    );
    let error = runtime.execute_wasm_i32(&divide, &[]).unwrap_err();
    assert_eq!(error.wasm_trap(), None);

    let program =
        quench_runtime::Engine::specialize("throw new Error('guest');", "throw.js").unwrap();
    assert_eq!(runtime.execute(&program).unwrap_err().wasm_trap(), None);
}

#[test]
fn installing_a_module_keeps_unentered_loop_bodies_deferred() {
    use quench_runtime::{
        EntryRuntime, ExecutionMode, MemoryPolicy, SystemHost, Teardown, WasmValue,
    };
    let dormant = "(func (loop (br 0)))".repeat(LAZY_LOWERING_FUNCTIONS);
    let wat = format!(r#"(module (func (export "run") (result i32) i32.const 7) {dormant})"#);
    for mode in [ExecutionMode::Interpreted, ExecutionMode::Compiled] {
        let module = crate::Engine::new()
            .compile_wat(&wat)
            .unwrap()
            .lower_shared_module_for(mode)
            .unwrap();
        let cold = || {
            module
                .residual()
                .functions
                .iter()
                .skip(1)
                .filter(|slot| slot.record().is_none())
                .count()
        };
        assert_eq!(cold(), LAZY_LOWERING_FUNCTIONS, "mode={mode:?}");
        let result = EntryRuntime::with_wasm_module(
            SystemHost,
            &module,
            mode,
            MemoryPolicy::MemoryFirst,
            Teardown::Free,
            |runtime, instance| runtime.invoke_wasm(instance, 0, &[]),
        )
        .unwrap();
        assert!(matches!(result, Some(WasmValue::I32(7))), "mode={mode:?}");
        assert_eq!(cold(), LAZY_LOWERING_FUNCTIONS, "mode={mode:?}");
    }
}
