//! Bytecode tests: decoder rejections.

use super::*;
use crate::bytecode::SourcePositions;

#[test]
fn decoder_rejects_out_of_range_local_load() {
    let program = one_function_program(
        vec![Instr::new(Op::LoadLocal, 0, 0, 0, 1)],
        Default::default(),
    );
    assert_eq!(
        residual_round_trip(&program, "invalid-local").unwrap_err(),
        "invalid residual local load"
    );
}

/// A stored source position table is untrusted input: a final entry that is not the coded
/// table's last, a truncated varint and an overlong one each fail decoding with an error.
#[test]
fn decoder_rejects_inconsistent_source_position_tables() {
    let code = || {
        vec![
            Instr::new(Op::Return, 0, 0, 0, 0),
            Instr::new(Op::Return, 0, 0, 0, 0),
        ]
    };
    let valid: SourcePositions = [
        SourceOffset { pc: 0, offset: 1 },
        SourceOffset { pc: 1, offset: 3 },
    ]
    .into_iter()
    .collect();
    assert!(
        residual_round_trip(
            &one_function_program(code(), valid.clone()),
            "positions-valid"
        )
        .is_ok()
    );
    for (name, table) in malformed_position_tables(&valid) {
        let error = residual_round_trip(&one_function_program(code(), table), name).unwrap_err();
        assert!(
            error.contains("invalid source positions"),
            "{name}: {error}"
        );
    }
}

/// The malformed tables of `valid`'s encoding, each named: a mismatched last entry, a missing
/// last entry, a truncated varint and an overlong one.
fn malformed_position_tables(valid: &SourcePositions) -> [(&'static str, SourcePositions); 4] {
    let (bytes, last) = valid.encoded();
    let bytes = bytes.to_vec();
    let truncated = bytes[..bytes.len() - 1]
        .iter()
        .copied()
        .chain([0x80])
        .collect();
    [
        (
            "mismatched",
            SourcePositions::from_encoded(bytes.clone(), Some(SourceOffset { pc: 1, offset: 9 })),
        ),
        ("missing-last", SourcePositions::from_encoded(bytes, None)),
        ("truncated", SourcePositions::from_encoded(truncated, last)),
        (
            "overlong",
            SourcePositions::from_encoded(vec![0xff; 32], last),
        ),
    ]
}

#[test]
fn decoder_rejects_unknown_property_definition_modes() {
    for wide in [false, true] {
        let mut program = crate::Engine::specialize(
            "class Check {method() {return 42;}}",
            "invalid-definition-mode.js",
        )
        .unwrap();
        let path = std::env::temp_dir().join(format!(
            "quench-invalid-definition-mode-{}-{wide}",
            std::process::id()
        ));
        program.write_binary(&path).unwrap();
        ResidualProgram::read_binary(&path).unwrap();
        let function: &mut Function = program
            .functions
            .iter_mut()
            .find(|f| f.code.iter().any(|i| i.op() == Op::DefinePropertyRecord))
            .unwrap();
        set_invalid_definition_mode(function, wide);
        program.write_binary(&path).unwrap();
        let result = ResidualProgram::read_binary(&path);
        std::fs::remove_file(path).unwrap();
        assert!(
            result
                .unwrap_err()
                .contains("DefinePropertyRecord has an out-of-domain operand")
        );
    }
}

/// Replaces the first `DefinePropertyRecord` mode operand of `function` with an out-of-domain
/// value, inline or through a wide instruction.
fn set_invalid_definition_mode(function: &mut Function, wide: bool) {
    let instruction = function
        .code
        .iter_mut()
        .find(|i| i.op() == Op::DefinePropertyRecord)
        .unwrap();
    let invalid = u32::try_from(PropertyDefinitionMode::ALL.len()).unwrap();
    if wide {
        let index = function.wide.len();
        function.wide.push(WideInstruction::new(
            Op::DefinePropertyRecord,
            instruction.a(),
            instruction.b(),
            instruction.c(),
            invalid,
        ));
        *instruction = Instr::wide(index).unwrap();
    } else {
        *instruction = Instr::new(
            Op::DefinePropertyRecord,
            instruction.a(),
            instruction.b(),
            instruction.c(),
            invalid,
        );
    }
}

/// Corrupts the binding-site metadata of the first function that has binding sites, in the
/// way `corrupt` names (0 to 3).
fn corrupt_binding_sites(program: &mut ResidualProgram, corrupt: usize) {
    let function = program
        .functions
        .iter_mut()
        .find(|f| !f.binding_sites.is_empty())
        .unwrap();
    match corrupt {
        0 => function.binding_sites[0].resume_pc = 0,
        1 => function.binding_sites[0].resume_pc = function.code.len() as u32 + 1,
        2 => {
            function.binding_sites[0].bindings[0].location =
                EvalBindingLocation::Local(function.locals)
        }
        3 => {
            let mut sites = function.binding_sites.to_vec();
            sites.insert(0, sites[0].clone());
            function.binding_sites = sites.into();
        }
        _ => unreachable!(),
    }
}

#[test]
fn decoder_rejects_invalid_binding_site_metadata() {
    let program = crate::Engine::specialize(
        "for (let x of [1]) { with ({}) { x++; } }",
        "binding-sites.js",
    )
    .unwrap();
    let path = std::env::temp_dir().join(format!(
        "quench-invalid-binding-sites-{}",
        std::process::id()
    ));
    for corrupt in 0..4 {
        let mut invalid = program.clone();
        corrupt_binding_sites(&mut invalid, corrupt);
        invalid.write_binary(&path).unwrap();
        let error = ResidualProgram::read_binary(&path).unwrap_err();
        assert!(
            error.contains("invalid binding sites")
                || error.contains("invalid name binding")
                || error.contains("invalid binding-site metadata"),
            "unexpected decoder error: {error}"
        );
    }
    std::fs::remove_file(path).unwrap();
}
