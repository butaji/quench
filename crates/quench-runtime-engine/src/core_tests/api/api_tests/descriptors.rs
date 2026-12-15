//! Embedding API regressions: descriptors.

use super::*;

const DEFINITION_MODES_SOURCE: &str = r#"
            var calls = 0, savedDefine = Object.defineProperty;
            Object.defineProperty = function() {calls++; throw 'guest define';};
            var instance, literal;
            try {
                class Encoded {
                    #privateMethod() {return 41;}
                    method() {return this.#privateMethod() + 1;}
                    get value() {return this.stored;}
                    set value(next) {this.stored = next;}
                }
                instance = new Encoded(); instance.value = 43;
                literal = {get value() {return this.stored;}, set value(next) {this.stored = next;}};
                literal.value = 44;
            } finally {Object.defineProperty = savedDefine;}
            print(calls); print(instance.method()); print(instance.value); print(literal.value);
            var prototype = Object.getPrototypeOf(instance);
            var method = Object.getOwnPropertyDescriptor(prototype,'method');
            var accessor = Object.getOwnPropertyDescriptor(prototype,'value');
            var own = Object.getOwnPropertyDescriptor(literal,'value');
            print(method.writable); print(method.enumerable); print(method.configurable);
            print(typeof accessor.get); print(typeof accessor.set); print(accessor.enumerable);
            print(typeof own.get); print(typeof own.set); print(own.enumerable);
        "#;

#[test]
fn regression_definition_modes_execute_after_residual_round_trip() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        let program = compile(DEFINITION_MODES_SOURCE, "definition-modes.js").unwrap();
        let path =
            std::env::temp_dir().join(format!("quench-definition-modes-{}", std::process::id()));
        program.write_binary(&path).unwrap();
        let decoded = ResidualProgram::read_binary(&path);
        std::fs::remove_file(path).unwrap();
        let decoded = decoded.unwrap();
        let host = TestHost::default().with_test262();
        let output = host.clone();
        let mut runtime = Runtime::new(host);
        runtime.execute(&decoded).unwrap();
        assert_eq!(
            output.lines().as_slice(),
            &[
                "0", "42", "43", "44", "true", "false", "true", "function", "function", "false",
                "function", "function", "true"
            ]
        );
    }
}
