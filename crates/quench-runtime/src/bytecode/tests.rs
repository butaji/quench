use super::*;

/// A `Function` running `$code` with the given source positions, locals, registers and root
/// registers, every other field empty. A macro, since the literal names every field of
/// `Function`.
macro_rules! one_function {
    ($code:expr, $source_positions:expr, $locals:expr, $registers:expr, $register_roots:expr) => {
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
            locals: $locals,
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
            source_positions: $source_positions,
            environment_clones: vec![].into(),
            code: $code,
            wide: vec![],
            registers: $registers,
            dispatch: DispatchClass::General,
            decoded: Default::default(),
            plain_locals: Default::default(),
            caches: Default::default(),
            lazy_flags: Default::default(),
            call_plan: Default::default(),
            handlers: vec![].into(),
            register_roots: $register_roots,
            undefined_register: None,
            parameter_registers: None,
            initial_register: Default::default(),
        }
    };
}

pub(super) use one_function;

mod decoder_rejections;
mod encoded_records;
mod numeric_lowering_denotations;
mod register_metadata;
mod residual_round_trip;
mod runtime_abi_checks;
mod source_positions;

/// A residual of one function with `code` and `source_positions`, the rest empty.
fn one_function_program(
    code: Vec<Instr>,
    source_positions: crate::bytecode::SourcePositions,
) -> ResidualProgram {
    ResidualProgram {
        specialized: true,
        kind: crate::bytecode::ProgramKind::Script,
        key_rule: crate::bytecode::KeyRule::CoerceToString,
        module_requests: Vec::new(),
        module_imports: Vec::new(),
        module_link_plan: None,
        declared_types: None,
        source_name: String::new(),
        source: None,
        atoms: AtomTable::default(),
        constants: vec![].into(),
        functions: vec![one_function!(code, source_positions, 1, 1, Default::default()).into()]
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
    }
}

/// `program` written to a residual file and read back.
fn residual_round_trip(program: &ResidualProgram, name: &str) -> Result<ResidualProgram, String> {
    let path = std::env::temp_dir().join(format!("quench-{name}-{}", std::process::id()));
    program.write_binary(&path).unwrap();
    let result = ResidualProgram::read_binary(&path);
    std::fs::remove_file(path).unwrap();
    result
}
