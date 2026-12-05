//! The tests of the runtime's `compile::rewrite::tests` that run programs.
use crate::ext_traits::*;

#[test]
fn conditional_local_field_copy_keeps_valid_native_metadata() {
    let cases = [
        (
            "value",
            "const factory = () => ({model:42}); function Copy() { const result = factory(); if (result === null) {} this.model = result.model; } if (new Copy().model !== 42) throw Error('field copy failed');",
        ),
        (
            "effects",
            r#"
            const events = [], poison = {};
            let fail = false;
            const factory = () => ({get model() { events.push('get'); if (fail) throw poison; return 42; }});
            function Copy() { const result = factory(); if (result === null) {} this.model = result.model; }
            Object.defineProperty(Copy.prototype, 'model', {set(value) { events.push('set:' + value); }});
            new Copy(); fail = true;
            try { new Copy(); throw Error('missing getter error'); } catch (error) { if (error !== poison) throw error; }
            if (events.join('|') !== 'get|set:42|get') throw Error('field copy reordered effects');
        "#,
        ),
    ];
    for (name, source) in cases {
        for generic in [false, true] {
            assert_round_trips_native(name, source, generic);
        }
    }
}

/// Specializes `source` (generically when `generic`), round-trips it through the binary format
/// and runs it interpreted, compiled and native-only with no native rejection.
fn assert_round_trips_native(name: &str, source: &str, generic: bool) {
    let program = if generic {
        quench_runtime::Engine::specialize_unspecialized(source, "local-field-copy.js")
    } else {
        quench_runtime::Engine::specialize(source, "local-field-copy.js")
    }
    .unwrap();
    assert!(program.validate().is_ok(), "{:?}", program.field_sites);
    let path = std::env::temp_dir().join(format!(
        "quench-local-field-copy-{}-{name}-{generic}",
        std::process::id()
    ));
    program.write_binary(&path).unwrap();
    let program = quench_runtime::ResidualProgram::read_binary(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    for mode in [
        quench_runtime::ExecutionMode::Interpreted,
        quench_runtime::ExecutionMode::Compiled,
    ] {
        let mut runtime = quench_runtime::Runtime::new(quench_runtime::SystemHost);
        runtime.set_execution_mode(mode);
        runtime.execute(&program).unwrap();
    }
    let native = quench_runtime::NativeJsProgram::compile_eager(program).unwrap();
    let mut runtime = quench_runtime::Runtime::new(quench_runtime::SystemHost);
    runtime.set_execution_mode(quench_runtime::ExecutionMode::NativeOnly);
    runtime.execute_native(&native).unwrap();
    assert_eq!(runtime.native_execution_rejections(), 0);
}

#[test]
fn local_field_keeps_the_pair_for_a_local_past_the_packed_field() {
    // Each captured binding and its function take a local, so the bindings declared after
    // them lie past what a packed field base holds; a field read of one (`hasOwn.call`)
    // must keep its load (Node oracle: no error).
    let bindings = (0..3000)
        .map(|index| {
            format!("var c{index} = {index}; function f{index}() {{ return c{index}; }}\n")
        })
        .collect::<String>();
    let source = format!(
        r#"(function () {{ 'use strict';
{bindings}var hasOwn = Object.prototype.hasOwnProperty;
var side = {{ A: true }}, leap = {{ B: true }};
for (var type in leap) {{ if (hasOwn.call(leap, type)) side[type] = leap[type]; }}
if (Object.keys(side).join() !== 'A,B' || f1() !== 1) throw Error('field read');
}})();"#
    );
    let program = quench_runtime::Engine::specialize(&source, "local-field-wide.js").unwrap();
    quench_runtime::Runtime::new(quench_runtime::SystemHost)
        .execute(&program)
        .unwrap();
}
