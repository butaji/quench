//! Language subset tests: numeric dispatch.

use super::*;

#[test]
fn numeric_dispatch_class_is_data_derived_and_semantics_neutral() {
    let chain = "        x = x * b; x = x + a; x = x * b; x = x + a;\n".repeat(8);
    let body = format!(
        "\n      function dense(a, b) {{\n        var x = a + b;\n{chain}        return x;\n      }}\n      print(dense(2, 3));\n    "
    );
    let edited = format!("var irrelevant = 1; {body}");
    for source in [body.as_str(), edited.as_str()] {
        let program = Engine::specialize(source, "dispatch-class.js").unwrap();
        assert!(
            program
                .disassemble()
                .lines()
                .any(|line| line.contains(" dense ") && line.ends_with("dispatch=Numeric"))
        );
        assert_eq!(output(source), ["258280325"]);
    }
    assert_tdz_bindings_run_under_numeric_dispatch();
}

/// Generated functions exercise the Numeric execution view's binding checks, which guest
/// conformance inputs cannot require a compiler to select.
fn assert_tdz_bindings_run_under_numeric_dispatch() {
    let arithmetic = std::iter::repeat_n("z", 50).collect::<Vec<_>>().join("+");
    for (index, binding) in ["let a = (a &&= 0);", "a = 0; let a;"]
        .into_iter()
        .enumerate()
    {
        let source = format!(
            "function tdz() {{ var z=1; var n={arithmetic}; {binding} }} \
             try {{ tdz(); print(false); }} catch(e) {{ print(e instanceof ReferenceError); }}"
        );
        let program = Engine::specialize(&source, "numeric-tdz.js").unwrap();
        assert!(
            program
                .disassemble()
                .lines()
                .any(|line| { line.contains(" tdz ") && line.ends_with("dispatch=Numeric") })
        );
        let path = std::env::temp_dir().join(format!(
            "quench-numeric-tdz-{}-{index}.residual",
            std::process::id()
        ));
        program.write_binary(&path).unwrap();
        let decoded = quench_runtime::ResidualProgram::read_binary(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        let generic = Engine::specialize_unspecialized(&source, "numeric-tdz.js").unwrap();
        for program in [&program, &decoded, &generic] {
            let host = TestHost::default();
            let view = host.clone();
            Runtime::new(host).execute(program).unwrap();
            assert_eq!(view.lines().as_slice(), ["true"]);
        }
    }
}

#[test]
fn numeric_method_arguments_flow_directly_from_caller_registers() {
    let chain = "        x = x * b; x = x + a; x = x * b; x = x + a;\n".repeat(8);
    let source = format!(
        "\n      function Holder() {{}}\n      Holder.prototype.dense = function(a, b) {{\n        var x = a + b;\n{chain}        return x;\n      }};\n      var holder = new Holder();\n      print(holder.dense(2, 3));\n    "
    );
    let program = Engine::specialize(&source, "numeric-method.js").unwrap();
    assert!(
        program
            .disassemble()
            .lines()
            .any(|line| line.ends_with("dispatch=Numeric"))
    );
    assert_eq!(output(&source), ["258280325"]);
}

#[test]
fn case_mapping_preserves_lone_surrogates() {
    assert_eq!(
        output(
            "var s = 'a\\ud800b\\udc00\\ud83d\\ude00\\u03a3'; print(Array.from(s.toUpperCase(), function (c) { return c.codePointAt(0).toString(16); }).join()); print(Array.from(s.toLowerCase(), function (c) { return c.codePointAt(0).toString(16); }).join());"
        ),
        ["41,d800,42,dc00,1f600,3a3", "61,d800,62,dc00,1f600,3c3"]
    );
}

#[test]
fn shared_atomics_round_trip_negative_bigints() {
    assert_eq!(
        output(
            "const view = new BigInt64Array(new SharedArrayBuffer(16)); view[0] = -5n; const old = Atomics.add(view, 0, 2n); print([old, view[0], Atomics.exchange(view, 1, -1n), view[1]].join());"
        ),
        ["-5,-3,0,-1"]
    );
}

