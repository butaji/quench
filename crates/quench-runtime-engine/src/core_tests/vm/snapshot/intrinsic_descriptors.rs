//! Initial descriptors must survive both realm creation and snapshot rebasing.
use quench_runtime::{Engine, ExecutionMode, Runtime, SystemHost};
use std::rc::Rc;

#[test]
fn frozen_prototypes_and_symbol_slots_preserve_flags_and_identity() {
    let check = r#"
        function check(owner, key, expected, writable, configurable) {
            const d = Object.getOwnPropertyDescriptor(owner, key);
            if (!d || d.value !== expected || d.enumerable ||
                d.writable !== writable || d.configurable !== configurable)
                throw Error("incorrect builtin descriptor " + String(key));
        }
        for (const C of [Map, Set, WeakMap, WeakSet, String, Uint8Array, Int32Array])
            check(C, "prototype", C.prototype, false, false);
        check(Map.prototype, Symbol.iterator, Map.prototype.entries, true, true);
        check(Set.prototype, Symbol.iterator, Set.prototype.values, true, true);
        check(Array.prototype, Symbol.iterator, Array.prototype.values, true, true);
        check(Map.prototype, Symbol.toStringTag, "Map", false, true);
        check(Function.prototype, Symbol.hasInstance,
              Function.prototype[Symbol.hasInstance], false, false);
    "#;
    let program = Engine::specialize(check, "intrinsic-descriptors.js").unwrap();
    let mut builder = Runtime::new(SystemHost);
    builder.set_execution_mode(ExecutionMode::Interpreted);
    builder.execute(&program).unwrap();
    let snapshot = builder.snapshot_at_rest(&program, |_, _| Ok(())).unwrap();
    let mut restored = Runtime::new(SystemHost);
    restored.set_execution_mode(ExecutionMode::Interpreted);
    let entry = restored
        .restore_snapshot(Rc::new(snapshot), &program, |_, _| Ok(()))
        .unwrap();
    restored.execute_restored(&entry).unwrap();
}

#[test]
fn program_names_alias_runtime_descriptor_keys_after_rebasing() {
    let source = r#"
        globalThis.target = { name: "original", done: true, "": 42 };
        globalThis.desc = { enumerable: true, value: 7, writable: false };
    "#;
    let check = r#"
        Object.defineProperty(target, "λ", desc);
        const d = Object.getOwnPropertyDescriptor(target, "λ");
        if (d.value !== 7 || !d.enumerable || d.writable || d.configurable ||
            target.name !== "original" || !target.done || target[""] !== 42)
            throw Error("rebased runtime keys");
    "#;
    let program = Engine::specialize(source, "keys.js").unwrap();
    let entry = Engine::specialize(check, "descriptor.js").unwrap();
    let mut builder = Runtime::new(SystemHost);
    builder.set_execution_mode(ExecutionMode::Interpreted);
    builder.execute(&program).unwrap();
    let snapshot = builder.snapshot_at_rest(&program, |_, _| Ok(())).unwrap();
    let mut restored = Runtime::new(SystemHost);
    restored.set_execution_mode(ExecutionMode::Interpreted);
    let rebased = restored
        .restore_snapshot(Rc::new(snapshot), &entry, |_, _| Ok(()))
        .unwrap();
    restored.execute_restored(&rebased).unwrap();
}
