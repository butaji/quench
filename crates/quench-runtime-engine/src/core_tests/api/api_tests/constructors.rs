//! Embedding API regressions: constructors.

use super::*;

const ESCAPED_ARROWS_SOURCE: &str = r#"
                var initialize, read, nestedRead, calls = 0, seenTarget;
                var instance = {value: 45};
                class Base {
                    constructor() { calls++; seenTarget = new.target; return instance; }
                }
                class Escaping extends Base {
                    constructor() {
                        initialize = () => super();
                        read = () => this;
                        nestedRead = (() => () => this)();
                    }
                }
                try { new Escaping(); } catch (error) { print(error.name); }
                for (var arrow of [read, nestedRead]) {
                    try { arrow(); } catch (error) { print(error.name); }
                }
                $262.gc();
                print(initialize() === instance);
                print(seenTarget === Escaping);
                print(read() === instance); print(nestedRead() === instance);
                try { initialize(); } catch (error) { print(error.name); }
                print(calls); print(read() === instance);
                class Active extends Base {
                    constructor() {
                        var initialize = () => super(), read = () => this;
                        var enclosing = () => {
                            initialize();
                            print(this === read());
                            print(eval('this') === read());
                        };
                        enclosing();
                        print(this === instance);
                    }
                }
                print(new Active() === instance);
                var ordinaryRead;
                class Independent extends Base {
                    constructor() {
                        function ordinary() { return () => this; }
                        ordinaryRead = ordinary();
                        super();
                    }
                }
                new Independent(); print(ordinaryRead() === undefined);
                $262.gc(); print(read() === instance);
"#;

const ESCAPED_ARROWS_OUTPUT: &[&str] = &[
    "ReferenceError",
    "ReferenceError",
    "ReferenceError",
    "true",
    "true",
    "true",
    "true",
    "ReferenceError",
    "2",
    "true",
    "true",
    "true",
    "true",
    "true",
    "true",
    "true",
];

#[test]
fn regression_escaped_arrows_share_constructor_this_initialization() {
    assert_output_in_execution_modes(ESCAPED_ARROWS_SOURCE, ESCAPED_ARROWS_OUTPUT);
}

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

