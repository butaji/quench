//! Compile tests: constants.

use super::*;

#[test]
fn scalar_constants_reuse_exact_slots() {
    let mut compiler = Compiler::new(
        "test.js",
        "",
        SpecializationMode::Enabled,
        &NoAtomPrefix,
        FxHashMap::default(),
    );
    assert_eq!(compiler.constant(Constant::Number(1.0)), 0);
    assert_eq!(compiler.constant(Constant::String("x".into())), 1);
    assert_eq!(compiler.constant(Constant::Number(1.0)), 0);
    assert_eq!(compiler.constant(Constant::String("x".into())), 1);
    assert_eq!(compiler.constants.len(), 2);
}

#[test]
fn scalar_constants_preserve_signed_zero_bits() {
    let mut compiler = Compiler::new(
        "test.js",
        "",
        SpecializationMode::Enabled,
        &NoAtomPrefix,
        FxHashMap::default(),
    );
    assert_ne!(
        compiler.constant(Constant::Number(0.0)),
        compiler.constant(Constant::Number(-0.0))
    );
}

#[test]
fn constant_runs_remain_fresh_and_contiguous() {
    let mut compiler = Compiler::new(
        "test.js",
        "",
        SpecializationMode::Enabled,
        &NoAtomPrefix,
        FxHashMap::default(),
    );
    assert_eq!(compiler.constant(Constant::Number(1.0)), 0);
    let start = compiler.constant_run(vec![Constant::Number(1.0), Constant::Number(1.0)]);
    assert_eq!(start, 1);
    assert_eq!(compiler.constants.len(), 3);
    assert_eq!(compiler.constant(Constant::Number(1.0)), 0);
}

#[test]
fn packed_domain_overflow_uses_the_wide_side_table() {
    let source = format!("[{}];", "0,".repeat(4097));
    let program = Engine::specialize(&source, "packed-overflow.js").unwrap();
    assert!(
        program
            .functions
            .iter()
            .any(|function| !function.wide.is_empty())
    );
}

#[test]
fn regexp_literals_lower_to_validated_site_metadata() {
    let program = Engine::specialize(
        "function make() { return function inner() { return /a/g; }; } make()();",
        "regexp-site.js",
    )
    .unwrap();
    program.compile_released();
    assert_eq!(program.regexp_literal_sites.len(), 1);
    let site = &program.regexp_literal_sites[0];
    assert!(matches!(
        program.constants.get(site.pattern_constant as usize),
        Some(Constant::String(pattern)) if &**pattern == "a"
    ));
    assert!(matches!(
        program.constants.get(site.flags_constant as usize),
        Some(Constant::String(flags)) if &**flags == "g"
    ));
    assert!(program.functions.iter().any(|function| {
        function
            .code
            .iter()
            .any(|instruction| instruction.op() == Op::CreateRegExpLiteral)
    }));
    assert!(
        program
            .functions
            .iter()
            .flat_map(|function| &function.code)
            .all(|instruction| instruction.op() != Op::Construct)
    );
    program.validate().unwrap();

    let path = std::env::temp_dir().join(format!("quench-regexp-site-{}", std::process::id()));
    program.write_binary(&path).unwrap();
    let decoded = ResidualProgram::read_binary(&path).unwrap();
    assert_eq!(decoded.regexp_literal_sites, program.regexp_literal_sites);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn constant_computed_property_uses_field_cache_site() {
    let program = Engine::specialize(
        "var object = { answer: 42 }; print(object['answer']);",
        "computed.js",
    )
    .unwrap();
    assert!(
        program.functions[0]
            .code
            .iter()
            .any(|instruction| instruction.op() == Op::GetField)
    );
    assert!(program.field_sites.is_empty());
    assert!(program.cache_sites.get() > 0);
}

#[test]
fn unspecialized_entry_keeps_generic_dispatch_class() {
    let program = Engine::specialize_unspecialized("print(40 + 2);", "generic.js").unwrap();
    assert!(!program.specialized);
    assert!(
        program
            .functions
            .iter()
            .all(|function| function.dispatch == DispatchClass::General)
    );
}

#[test]
fn utf16_excess_scans_match_each_character() {
    let per_character = |text: &str| {
        let mut excess = 0;
        text.char_indices()
            .filter(|(_, character)| !character.is_ascii())
            .map(|(offset, character)| {
                excess += character.len_utf8() - character.len_utf16();
                (offset, excess)
            })
            .collect::<Vec<_>>()
    };
    let pieces = [
        "",
        "a",
        "abcdefgh",
        "\u{e9}",
        "\u{1F600}",
        "\u{4e2d}\u{6587}",
        "0123456789abcdef",
    ];
    for first in pieces {
        for second in pieces {
            for third in pieces {
                let text = format!("{first}{second}x{third}{first}");
                assert_eq!(
                    crate::bytecode::source_utf16_excess(&text),
                    per_character(&text),
                    "{text:?}"
                );
            }
        }
    }
}

#[test]
fn loop_invariant_constants_load_before_their_loop() {
    let source =
        "function f() { let s = 0; for (let i = 0; i < 10; i++) s = s + 1; return s; }\nf();";
    let program = Engine::specialize(source, "loop-constants.js").unwrap();
    let mut loops = 0;
    for function in (0..program.function_count()).map(|index| program.function(index)) {
        for (tail, head) in function.back_edges() {
            loops += 1;
            assert!(
                function.code[head..=tail]
                    .iter()
                    .all(|instruction| instruction.op() != Op::LoadConst),
                "a loop body reloads a constant it could load once before the loop"
            );
        }
    }
    assert!(loops > 0);
}
