//! Bytecode tests: runtime abi checks.

use super::*;

#[test]
fn decoder_rejects_runtime_abi_mismatch_before_tables() {
    let program = ResidualProgram {
        specialized: true,
        kind: crate::bytecode::ProgramKind::Script,
        module_requests: Vec::new(),
        module_imports: Vec::new(),
        module_link_plan: None,
        declared_types: None,
        source_name: String::new(),
        source: None,
        atoms: AtomTable::default(),
        constants: vec![].into(),
        functions: vec![
            Function {
                parent: None,
                name: None,
                inferred_name: None,
                is_arrow: false,
                self_binding_slot: None,
                source_span: None,
                params: 0,
                length: 0,
                parameter_end_pc: 0,
                parameter_atoms: vec![].into(),
                rare: None,
                rest: false,
                is_async: false,
                is_generator: false,
                is_class_constructor: false,
                derived_constructor: false,
                constant_fields: Default::default(),
                super_home_atom: None,
                constructible: true,
                class_initializer: false,
                parameter_eval_arguments_error: false,
                unaliased_arguments: false,
                rest_alias: false,
                prototype_unobservable: false,
                arguments_slot: None,
                simple_parameters: true,
                strict: false,
                locals: 0,
                local_atoms: vec![].into(),
                environment_atoms: vec![].into(),
                selective_capture_slots: None,
                declared_functions: Default::default(),
                declared_captures: Default::default(),
                local_registers: Vec::new().into(),
                inherited_with_scope: false,
                lexical_atoms: vec![].into(),
                name_bindings: Default::default(),
                binding_sites: vec![].into(),
                source_positions: Default::default(),
                environment_clones: vec![].into(),
                code: vec![Instr::new(Op::Return, 0, 0, 0, 0)],
                wide: vec![],
                registers: 1,
                dispatch: DispatchClass::General,
                decoded: Default::default(),
                plain_locals: Default::default(),
                caches: Default::default(),
                lazy_flags: Default::default(),
                call_plan: Default::default(),
                handlers: vec![].into(),
                register_roots: Default::default(),
                undefined_register: None,
                parameter_registers: None,
                initial_register: Default::default(),
            }
            .into(),
        ]
        .into(),
        cache_sites: Default::default(),
        method_sites: vec![].into(),
        method_arguments: vec![].into(),
        field_sites: vec![].into(),
        object_sites: vec![].into(),
        regexp_literal_sites: vec![].into(),
        literal_templates: Vec::new().into(),
        superinstructions: vec![].into(),
        rewrite_ranges: Default::default(),
        replay: None,
        template_sites: 0,
        first_call_scopes: Default::default(),
        encoded_records: None,
        validated: Default::default(),
        undefined_constant: Default::default(),
        load_encoding: Default::default(),
        closure_reads: None,
        wasm_lazy: None,
    };
    let path = std::env::temp_dir().join(format!("quench-invalid-abi-{}", std::process::id()));
    program.write_binary(&path).unwrap();
    let mut bytes = std::fs::read(&path).unwrap();
    let abi_bytes = ResidualProgram::RUNTIME_ABI_FINGERPRINT.to_le_bytes();
    let abi_offset = bytes
        .windows(abi_bytes.len())
        .position(|window| window == abi_bytes)
        .expect("serialized residual contains its runtime ABI fingerprint");
    bytes[abi_offset] ^= 1;
    std::fs::write(&path, bytes).unwrap();
    let result = ResidualProgram::read_binary(&path);
    std::fs::remove_file(path).unwrap();
    assert_eq!(result.unwrap_err(), "residual runtime ABI mismatch");
}

#[test]
fn decoder_rejects_runtime_abi_without_derived_fact_layout() {
    let program =
        crate::Engine::specialize("function check() { return 42; } check();", "fact-layout.js")
            .unwrap();
    let path = std::env::temp_dir().join(format!("quench-legacy-fact-abi-{}", std::process::id()));
    program.write_binary(&path).unwrap();
    let mut bytes = std::fs::read(&path).unwrap();
    let fingerprint = ResidualProgram::RUNTIME_ABI_FINGERPRINT;
    let abi = fingerprint.to_le_bytes();
    let offset = bytes
        .windows(abi.len())
        .position(|window| window == abi)
        .unwrap();
    // The previous signature omitted both one-byte derived-layout widths.
    const LEGACY_LAYOUT_MASK: u64 = u16::MAX as u64;
    let legacy = (fingerprint & !LEGACY_LAYOUT_MASK).to_le_bytes();
    bytes[offset..offset + legacy.len()].copy_from_slice(&legacy);
    std::fs::write(&path, bytes).unwrap();
    let result = ResidualProgram::read_binary(&path);
    std::fs::remove_file(path).unwrap();
    assert_eq!(result.unwrap_err(), "residual runtime ABI mismatch");
}
