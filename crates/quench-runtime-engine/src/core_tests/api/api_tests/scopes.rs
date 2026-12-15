//! Embedding API regressions: scopes.

use super::*;

#[test]
fn regression_scope_clones_preserve_catch_bindings_and_residual_plans() {
    let source = r#"
            function captures() {
                var reads = [];
                for (let i = 0; i < 2; i++) {
                    try { throw i; } catch (error) { reads.push(() => [i, error]); }
                }
                return reads;
            }
            var reads = captures();
            $262.gc();
            print(reads[0]().join(',')); print(reads[1]().join(','));
            var call = 0, same;
            for (const binding = {}; call < 2; call++) {
                if (call === 0) same = () => binding;
                else print(same() === binding);
            }
        "#;
    assert_output_in_execution_modes(source, &["0,0", "1,1", "true"]);
    let program = Engine::specialize(source, "scope-clone-binary.js").unwrap();
    assert!(
        program
            .functions
            .iter()
            .any(|function| !function.environment_clones.is_empty())
    );
    assert_prints(
        &binary_round_trip(&program, "scope-clone-binary.js"),
        &["0,0", "1,1", "true"],
    );
}

