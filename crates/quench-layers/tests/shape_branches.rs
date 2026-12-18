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
        .get_named_property_rooted(global, quench_runtime::static_name!("completed"))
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

#[test]
fn shared_and_distinct_accessor_endpoints_survive_restore() {
    let source = r#"
    if (!globalThis.pairs) {
        const both = function(v) {
            if (arguments.length) this.n = v;
            else return this.n;
        };
        const set = function(v) { this.n = v + 1; };
        globalThis.pairs = [both, set].map(fn => Object.defineProperty(
            {n: 0}, "x", {get: both, set: fn, configurable: true}
        ));
    } else {
        const [a, b] = pairs;
        const desc = o => Object.getOwnPropertyDescriptor(o, "x");
        const both = desc(a).get, set = desc(b).set;
        if (both !== desc(a).set || both !== desc(b).get || both === set)
            throw Error("endpoint identity");
        function check(o, i, offset) {
            o.x = i;
            if (o.x !== i + offset) throw Error("wrong pair");
        }
        for (let i = 0; i < 1024; ++i) check(pairs[i & 1], i, i & 1);
        Object.defineProperty(a, "x", {set});
        Object.defineProperty(b, "x", {set: both});
        check(a, 3, 1);
        check(b, 4, 0);
        Object.defineProperty(b, "x", {value: both});
        if (b.x !== both || desc(b).get !== undefined) throw Error("data");
    }
"#;
    restore_and_run(source, "pairs.js");
}

#[test]
fn moving_add_preserves_live_slots_and_notifies_inheritors() {
    let source = r#"
    if (!globalThis.owners) {
        globalThis.owners = [{}, {prefix: 17}, [11, 13], function() {}];
        globalThis.children = owners.map(o => Object.create(o));
    } else {
        const read = (o, key) => o[key];
        for (let i = 0; i < owners.length; ++i) {
            const owner = owners[i], child = children[i];
            for (let j = 0; j < 80; ++j) {
                const key = "slot" + j;
                for (let k = 0; k < 8; ++k)
                    if (read(child, key) !== undefined) throw Error("premature property");
                owner[key] = j === 0 ? 1.25 : {index: j};
                if (read(child, key) !== owner[key]) throw Error("stale prototype lookup");
            }
            if (child.slot0 !== 1.25) throw Error("lost double");
            for (let j = 1; j < 80; ++j)
                if (child["slot" + j].index !== j) throw Error("lost object");
        }
        if (owners[1].prefix !== 17 || owners[2].length !== 2 ||
            owners[2][0] !== 11 || owners[2][1] !== 13) throw Error("lost payload");
    }
"#;
    restore_and_run(source, "move.js");
}

#[test]
fn error_records_keep_builtin_descriptors_across_collection_and_restore() {
    let source = r#"
    {
        const classes = [Error, TypeError, RangeError, ReferenceError, SyntaxError, URIError,
                         EvalError, AggregateError];
        if (typeof WebAssembly !== "undefined")
            classes.push(WebAssembly.CompileError, WebAssembly.LinkError, WebAssembly.RuntimeError);
        for (const C of classes) {
            const p = C.prototype;
            const fields = Object.getOwnPropertyNames(p).slice(0, 3);
            if (fields.join(",") !== "constructor,name,message" ||
                p.constructor !== C || p.name !== C.name || p.message !== "")
                throw Error("wrong error prototype " + C.name);
            for (const field of fields) {
                const d = Object.getOwnPropertyDescriptor(p, field);
                if (!d.writable || d.enumerable || !d.configurable)
                    throw Error("wrong descriptor " + field);
            }
            if (Object.getPrototypeOf(p) !== (C === Error ? Object.prototype : Error.prototype))
                throw Error("wrong parent " + C.name);
        }
    }
    if (globalThis.restoring) {
        RangeError.prototype.message = "own";
        delete SyntaxError.prototype.name;
        if (new RangeError().message !== "own" || new SyntaxError().name !== "Error" ||
            new ReferenceError().message !== "") throw Error("shared prototype storage");
        const other = new ShadowRealm();
        other.evaluate("TypeError.prototype.message = 'foreign'");
        if (other.evaluate("new TypeError().message") !== "foreign" ||
            TypeError.prototype.message !== "") throw Error("shared error value");
    }
    globalThis.restoring = true;
    "#;
    restore_and_run(source, "errors.js");
}

#[test]
fn one_store_site_observes_changed_descriptors_and_extensibility_after_restore() {
    let source = r#"
    (function() {
        "use strict";
        function write(o, v) { o.key = v; }
        function refused(o) {
            try { write(o, 42); }
            catch (e) { if (e instanceof TypeError) return; throw e; }
            throw Error("write should fail");
        }
        const o = globalThis.record || {};
        for (let i = 0; i < 256; i++) write(o, i);
        if (o.key !== 255) throw Error("update");
        delete o.key;
        write(o, 9);
        Object.defineProperty(o, "key", { writable: false });
        refused(o);
        if (o.key !== 9) throw Error("read-only");
        delete o.key;
        Object.preventExtensions(o);
        refused(o);
        const sealed = Object.seal({key: 7});
        write(sealed, 5);
        if (sealed.key !== 5) throw Error("sealed overwrite");
        refused(Object.freeze(sealed));
        globalThis.record = {key: 0};
    })();
    "#;
    restore_and_run(source, "checked-store.js");
}

#[test]
fn restored_single_child_splits_by_attributes_and_key() {
    restore_and_run(
        r#"
        (function() {
            function make(key, enumerable, value) {
                const o = {};
                o.uniquePrefix = 1;
                Object.defineProperty(o, key, {value, enumerable, configurable: true});
                return o;
            }
            if (!globalThis.first) {
                globalThis.first = make("left", true, 7);
                return;
            }
            const hidden = make("left", false, 8);
            const right = make("right", true, 9);
            const again = make("left", true, 10);
            if (first.left !== 7 || hidden.left !== 8 || right.right !== 9 ||
                again.left !== 10 || "left" in right || "right" in first)
                throw Error("wrong branch");
            if (Object.keys(hidden).join() !== "uniquePrefix" ||
                Object.keys(again).join() !== "uniquePrefix,left")
                throw Error("wrong attributes");
        })();
        "#,
        "first-split.js",
    );
}

#[test]
fn restore_pending_realm_constructors_and_demand_independently() {
    restore_and_run(
        r#"
        if (!globalThis.restored) {
            globalThis.restored = true;
        } else {
            let count = 0;
            { using resource = { [Symbol.dispose]() { count++; } }; }
            if (count !== 1) throw Error("implicit stack");
            for (const name of ["AsyncDisposableStack", "ShadowRealm", "WeakRef",
                                "DisposableStack", "WeakSet"]) {
                const d = Object.getOwnPropertyDescriptor(globalThis, name);
                const C = d.value;
                if (d.enumerable || !d.configurable || !d.writable ||
                    C !== globalThis[name] || C.name !== name ||
                    C.prototype.constructor !== C ||
                    Object.getOwnPropertyDescriptor(C, "prototype").writable ||
                    C.prototype[Symbol.toStringTag] !== name) throw Error(name);
            }
            if (new ShadowRealm().evaluate("3+4") !== 7) throw Error("shadow");
        }
        "#,
        "constructor.js",
    );
}

#[test]
fn implicit_disposal_preserves_mutated_bindings_across_restore() {
    restore_and_run(
        r#"
        if (!globalThis.restored) {
            globalThis.restored = true;
            globalThis.DisposableStack = 17;
            delete globalThis.AsyncDisposableStack;
        } else {
            let count = 0;
            { using resource = { [Symbol.dispose]() { count++; } }; }
            if (count !== 1 || DisposableStack !== 17 ||
                "AsyncDisposableStack" in globalThis) throw Error("binding");
        }
        "#,
        "mutated.js",
    );
}

#[test]
fn demand_defines_dispose_symbols_without_inherited_setters() {
    restore_and_run(
        r#"
        if (!globalThis.restored) {
            globalThis.restored = true;
        } else {
            for (const key of [Symbol.dispose, Symbol.asyncDispose]) {
                Object.defineProperty(Object.prototype, key, {
                    set() { throw Error("setter"); }, configurable: true
                });
            }
            const sync = DisposableStack.prototype;
            const asyncStack = AsyncDisposableStack.prototype;
            if (sync[Symbol.dispose] !== sync.dispose ||
                asyncStack[Symbol.asyncDispose] !== asyncStack.disposeAsync)
                throw Error("dispose alias");
        }
        "#,
        "dispose.js",
    );
}
