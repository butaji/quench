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
    let mut runtime = restore_and_run(&source, "branch.js");
    let global = runtime.global_root().unwrap();
    let marker = runtime
        .get_named_property_rooted(global, "completed")
        .unwrap();
    assert_eq!(
        runtime.string_text_rooted(marker).unwrap().as_deref(),
        Some("revisited")
    );
}

// A deleted key frees a position in a rebuilt index, while physical slots
// continue counting the holes. New keys must still follow insertion order.
const WIDE: &str = r#"
    if (!globalThis.wide) {
        globalThis.wide = {};
        for (let i = 0; i < 160; i++) {
            let key = "k" + i;
            Object.defineProperty(wide, key, {
                configurable: true, enumerable: !!(i % 3), writable: true, value: i
            });
        }
        for (let i = 0; i < 160; i += 4) delete wide["k" + i];
        for (let i = 0; i < 160; i += 4) wide["k" + i] = i + 500;
        Object.defineProperty(wide, "k2", {get() { return 321; }});
    } else {
        const names = Object.getOwnPropertyNames(wide);
        if (names.length !== 160) throw Error("wrong size");
        for (let i = 0; i < 160; i++) {
            const key = "k" + i, d = Object.getOwnPropertyDescriptor(wide, key);
            const position = i % 4 ? i - 1 - (i >> 2) : 120 + (i >> 2);
            if (names[position] !== key || d.enumerable !== (!(i % 4) || !!(i % 3)))
                throw Error("wrong position or flags " + i);
            if (wide[key] !== (i === 2 ? 321 : i % 4 ? i : i + 500))
                throw Error("wrong slot " + i);
        }
        delete wide.k2;
        wide.k2 = 55;
        if (wide.k2 !== 55 || Object.keys(wide).pop() !== "k2") throw Error("reinsert");
    }
"#;

#[test]
fn wide_layout_retains_order_and_descriptors_after_restore() {
    restore_and_run(WIDE, "wide.js");
}

fn restore_and_run(source: &str, name: &str) -> Runtime<SystemHost> {
    let program = Engine::specialize(source, name).unwrap();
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
    runtime
}
