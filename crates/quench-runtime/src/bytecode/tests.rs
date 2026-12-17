mod flag_encoding;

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
            kind: FunctionKind::Ordinary(Body::Plain),
            self_binding_slot: None,
            source_span: None,
            params: 0,
            length: 0,
            parameter_end_pc: 0,
            parameter_atoms: vec![].into(),
            rare: None,
            rest: false,
            constant_fields: Default::default(),
            super_home_atom: None,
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
    let mut program = crate::bytecode::ProgramBuilder::new(
        crate::bytecode::KeyRule::CoerceToString,
        String::new(),
    )
    .build();
    program.functions = vec![one_function!(code, source_positions, 1, 1, Default::default()).into()].into();
    program
}

/// `program` written to a residual file and read back.
fn residual_round_trip(program: &ResidualProgram, name: &str) -> Result<ResidualProgram, String> {
    let path = std::env::temp_dir().join(format!("quench-{name}-{}", std::process::id()));
    program.write_binary(&path).unwrap();
    let result = ResidualProgram::read_binary(&path);
    std::fs::remove_file(path).unwrap();
    result
}

#[test]
fn successor_labels_end_at_the_last_handler_and_clear_on_reuse() {
    use ControlEdge::{Handler as Abrupt, Normal};
    let mut function = Function::default();
    function.code = vec![Instr::new(Op::Nop, 0, 0, 0, 0); 4];
    let mut table = Successors::of_code(&function);
    assert!(table.edges().is_empty());
    let plain = Successors::plain(&function.instructions().collect::<Vec<_>>());
    assert_eq!(table, plain);

    function.handlers = vec![Handler {
        start: 1,
        end: 2,
        target: 3,
        slot: None,
        return_target: Some(0),
        return_slot: None,
        with_depth: 0,
    }]
    .into();
    table.refill(&function);
    assert_eq!(table.edges(), &[Normal, Normal, Abrupt, Abrupt]);
    assert_eq!(table.targets(), &[1, 2, 3, 0, 3, 4]);
    assert_eq!(
        table.at(1).collect::<Vec<_>>(),
        [(2, Normal), (3, Abrupt), (0, Abrupt)]
    );
    assert_eq!(table.at(2).collect::<Vec<_>>(), [(3, Normal)]);
    assert_eq!(table.at(3).collect::<Vec<_>>(), [(4, Normal)]);

    function.handlers = Default::default();
    table.refill(&function);
    assert_eq!(table, plain);
}
