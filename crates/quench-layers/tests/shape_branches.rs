//! One shared prefix can split at every depth. A collection rebuilds those
//! branches, and a restored realm can extend and revisit them in any order.
extern crate quench_layers;

use quench_runtime::{Engine, ExecutionMode, Runtime, SystemHost};
use std::rc::Rc;

const BUILD: &str = r#"
    globalThis.saved = [];
    globalThis.make = function(i) {
        const o = {prefix: 3};
        o["branch" + (i % 61)] = i;
        o["leaf" + i] = i + 1;
        Object.defineProperty(o, "end", {value: i * 2, writable: (i & 1) === 0});
        return o;
    };
    for (let i = 0; i < 512; i++) saved.push(make(i));
"#;

const CHECK: &str = r#"
    for (let i = 1023; i >= 0; i--) {
        const a = make(i);
        const b = i < saved.length ? saved[i] : make(i);
        for (const o of [a, b]) {
            const branch = "branch" + (i % 61), leaf = "leaf" + i;
            const d = Object.getOwnPropertyDescriptor(o, "end");
            if (o.prefix !== 3 || o[branch] !== i || o[leaf] !== i + 1 ||
                d.value !== 2 * i || d.writable !== ((i & 1) === 0))
                throw Error("wrong branch " + i);
            delete o[branch];
            delete o[leaf];
            delete o.prefix;
            o[leaf] = 4;
            if (branch in o || o[leaf] !== 4 || o.end !== i * 2)
                throw Error("wrong deletion " + i);
        }
    }
    globalThis.completed = "revisited";
"#;

#[test]
fn grow_collect_restore_and_revisit_branches() {
    // Snapshots omit the main program. Restore the same function table for the
    // saved factory and run the second half against the surviving objects.
    let source = format!("if (!globalThis.saved) {{ {BUILD} }} else {{ {CHECK} }}");
    let program = Engine::specialize(&source, "branch.js").unwrap();
    let mut builder = Runtime::new(SystemHost);
    builder.set_execution_mode(ExecutionMode::Interpreted);
    builder.execute(&program).unwrap();
    builder.collect(&program).unwrap();
    let snapshot = builder.snapshot_at_rest(&program, |_, _| Ok(())).unwrap();
    let mut runtime = Runtime::new(SystemHost);
    runtime.set_execution_mode(ExecutionMode::Interpreted);
    let entry = runtime
        .restore_snapshot(Rc::new(snapshot), &program, |_, _| Ok(()))
        .unwrap();
    runtime.execute_restored(&entry).unwrap();
    let global = runtime.global_root().unwrap();
    let marker = runtime
        .get_named_property_rooted(global, "completed")
        .unwrap();
    assert_eq!(
        runtime.string_text_rooted(marker).unwrap().as_deref(),
        Some("revisited")
    );
}
