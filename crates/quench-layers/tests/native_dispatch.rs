//! Native selection is shared. Receivers, arguments and memoized atoms belong to one VM.
extern crate quench_layers;

use quench_runtime::{Engine, ExecutionMode, Runtime, SystemHost};
use std::sync::Barrier;

#[test]
fn native_routes_execute_in_the_calling_realm() {
    let start = Barrier::new(4);
    std::thread::scope(|scope| {
        for id in 0..4 {
            let start = &start;
            scope.spawn(move || {
                let mut runtime = Runtime::new(SystemHost);
                runtime.set_execution_mode(ExecutionMode::Interpreted);
                start.wait();
                for round in 0..3 {
                    let prefix = format!("realm{id}run{round}");
                    let source = format!(
                        r#"
                        const key = "{prefix}";
                        const map = new Map();
                        const values = [];
                        for (let i = 0; i < 16; i++) {{
                            const name = key + i;
                            map.set(name, Math.max(i, 3));
                            values.push(name);
                        }}
                        for (let i = 0; i < values.length; i++) {{
                            const name = key + i;
                            if (name !== values[i] || name.slice(0, key.length) !== key ||
                                map.get(name) !== (i < 3 ? 3 : i)) throw new Error(name);
                        }}
                        "#
                    );
                    let program = Engine::specialize(&source, "native-dispatch.js").unwrap();
                    runtime.execute(&program).unwrap();
                }
            });
        }
    });
}
