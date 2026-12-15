//! Embedding API regressions: constructors.

use super::*;

#[test]
fn regression_super_constructor_resolution_survives_residual_round_trip() {
    let source = r#"
            function Base(value) { this.value = value; }
            class Direct extends Base {
                constructor() { super((Object.setPrototypeOf(Direct, null), 5)); }
            }
            class Implicit extends Base {}
            print(new Direct().value); print(new Implicit(9).value);
        "#;
    let program = Engine::specialize(source, "super-order-binary.js").unwrap();
    assert_prints(
        &binary_round_trip(&program, "super-order-binary.js"),
        &["5", "9"],
    );
}
