use crate::ext_traits::*;
use quench_runtime::{Engine, Host, NativeContext, RootId, RootedError, Runtime};
use std::cell::RefCell;
use std::rc::Rc;

/// The `body` text of `native_loop_calls_return_their_integer_state_with_a_captured_constant`.
const NATIVE_LOOP_CALLS_RETURN_THEIR_INTEGER_STATE_WITH_A_CAPTURED_CONSTANT_BODY: &str = r#"
            const feedback = 0xD008;
            function state(n, seed) {
                n |= 0; let x = seed | 0;
                for (let i = 0; i < n; i = (i + 1) | 0) {
                    if ((x & 1) === 0) x = x >> 1;
                    else x = (x >> 1) ^ feedback;
                }
                return x | 0;
            }
            for (let warm = 0; warm < 64; warm++) state(1, warm);
            const args = ['-1', '0', '123456789', '1', '17'];
            print(state(Number(args[0]), Number(args[1])));
            print(state(Number(args[1]), Number(args[2])));
            print(state(Number(args[3]), Number(args[2])));
            print(state(Number(args[4]), Number(args[2])));
        "#;

#[test]
fn native_loop_calls_return_their_integer_state_with_a_captured_constant() {
    let body = NATIVE_LOOP_CALLS_RETURN_THEIR_INTEGER_STATE_WITH_A_CAPTURED_CONSTANT_BODY;
    let method = format!(
        "const sink = {{ log: print }}; {}",
        body.replace("print(state(", "sink.log(state(")
    );
    for source in [
        body.to_owned(),
        format!("(function () {{ {body} }})();"),
        format!("(function () {{ {method} }})();"),
    ] {
        let program = Engine::specialize(&source, "native-loop-result.js").unwrap();
        let mut expected = Runtime::new(quench_runtime::test_host::TestHost::default());
        expected.set_execution_mode(quench_runtime::ExecutionMode::Interpreted);
        expected.execute(&program).unwrap();
        let expected = expected.host_mut().lines().to_vec();
        let native = quench_runtime::NativeJsProgram::compile_eager(program.clone()).unwrap();
        let mut builder = Runtime::new(quench_runtime::test_host::TestHost::default());
        let bytes = builder.build_snapshot(&program, |_, _| Ok(())).unwrap();
        let mut runtime = Runtime::new(quench_runtime::test_host::TestHost::default());
        runtime.set_execution_mode(quench_runtime::ExecutionMode::NativeOnly);
        runtime
            .execute_native_from_snapshot(Rc::new(bytes), &native, |_, _| Ok(()))
            .unwrap();
        assert_eq!(runtime.host_mut().lines().to_vec(), expected, "{source}");
    }
}

#[test]
fn native_bootstrap_preserves_static_namespace_and_retains_code_for_jobs() {
    let program = Engine::specialize(
        r#"
            function fold(n, x) { for (let i = 0; i < n; i++) x = (x ^ (x << 3)) | 0; return x; }
            print(fold(17, 7));
            Promise.resolve(9).then(value => print(value));
        "#,
        "native-bootstrap.js",
    )
    .unwrap();
    let mut builder = Runtime::new(quench_runtime::test_host::TestHost::default());
    let bytes = builder.build_snapshot(&program, |_, _| Ok(())).unwrap();
    let mut expected = Runtime::new(quench_runtime::test_host::TestHost::default());
    expected.execute(&program).unwrap();
    let expected = expected.host_mut().lines().to_vec();
    for mode in [
        quench_runtime::ExecutionMode::Compiled,
        quench_runtime::ExecutionMode::NativeOnly,
    ] {
        let native = quench_runtime::NativeJsProgram::compile_eager(program.clone()).unwrap();
        let mut runtime = Runtime::new(quench_runtime::test_host::TestHost::default());
        runtime.set_execution_mode(mode);
        runtime
            .execute_native_from_snapshot(Rc::new(bytes.clone()), &native, |_, _| Ok(()))
            .unwrap();
        let program = native.residual().clone();
        drop(native);
        runtime.run_host_jobs(&program).unwrap();
        assert_eq!(&*runtime.host_mut().lines(), &expected);
        assert_eq!(runtime.native_execution_rejections(), 0);
    }
}

fn foreign_mismatches() -> [(quench_runtime::ResidualProgram, &'static str); 3] {
    [
        (
            Engine::specialize(
                "function foreign() { print('effect'); } foreign();",
                "foreign.js",
            )
            .unwrap(),
            "atom IDs",
        ),
        (
            Engine::specialize(
                "function foreign(argument) { print(extra); } foreign();",
                "foreign.js",
            )
            .unwrap(),
            "atom IDs",
        ),
        (
            Engine::specialize_unspecialized(
                "function original() { print('effect'); } original();",
                "native-bootstrap.js",
            )
            .unwrap(),
            "specialization",
        ),
    ]
}

#[test]
fn native_bootstrap_rejects_namespace_or_specialization_mismatch_before_entry() {
    let program = Engine::specialize(
        "function original() { print('effect'); } original();",
        "native-bootstrap.js",
    )
    .unwrap();
    let mut builder = Runtime::new(quench_runtime::test_host::TestHost::default());
    let bytes = builder.build_snapshot(&program, |_, _| Ok(())).unwrap();
    for (foreign, message) in foreign_mismatches() {
        let native = quench_runtime::NativeJsProgram::compile_eager(foreign).unwrap();
        let mut runtime = Runtime::new(quench_runtime::test_host::TestHost::default());
        runtime.set_execution_mode(quench_runtime::ExecutionMode::NativeOnly);
        let error = runtime
            .execute_native_from_snapshot(Rc::new(bytes.clone()), &native, |_, _| Ok(()))
            .unwrap_err();
        assert!(error.to_string().contains(message), "{error}");
        assert!(runtime.host_mut().lines().is_empty());
    }
}

/// Global code a host runs while installing: what a snapshot keeps.
const SETUP: &str = r#"
        var counter = 0;
        function bump() { return ++counter; }
        var pattern = /a(b+)c/g;
        var proxied = new Proxy({ key: 1 }, {});
        if (!('key' in proxied)) throw Error('warm has trap');
        var Point = class Point {
            #x;
            constructor(x) { this.#x = x; }
            get x() { return this.#x; }
            #twice() { return this.#x * 2; }
            twice() { return this.#twice(); }
            static #made = 0;
            static make(x) { Point.#made++; return new Point(x); }
            static has(object) { return #x in object; }
            static get count() { return Point.#made; }
        };
        var kept = new Point(9);
        let lexical = 'lexical';
        function readLexical() { return lexical; }
        var map = new Map([[1, 'one'], [2, 'two']]);
        var set = new Set(['member']);
        var registered = Symbol.for('registered');
        var local = Symbol('local');
        var record = { [local]: 7, nested: { deep: [1, 2, 3] } };
        Object.defineProperty(record, 'hidden', { value: 3, enumerable: false });
        function root() { return { snapshotPrefix: 1 }; }
        var first = root();
        first.original = 2;
        var bound = bump.bind(null);
        var bytes = new Uint8Array([1, 2, 3]);
        var epoch = new Date(0);
        var weak = new WeakMap([[record, 'weak']]);
        var settled = Promise.resolve('settled');
        var template = (strings => strings)`a${1}b`;
        (function () { globalThis.resumed = counter + 100; })
    "#;

/// The entry a restored runtime runs against the setup's realm.
const ENTRY: &str = r#"
        // The has trap was demanded before the snapshot, deleteProperty was not.
        if (!('key' in proxied) || !delete proxied.key || 'key' in proxied)
            throw Error('restored trap names');
        const exec = RegExp.prototype.exec;
        const length = Object.getOwnPropertyDescriptor(exec, 'length');
        if (length.value !== 1 || length.writable || length.enumerable || !length.configurable)
            throw Error('restored native length descriptor');
        Object.defineProperty(exec, 'length', { value: 7 });
        if (exec.length !== 7 || !delete exec.length || Object.hasOwn(exec, 'length') ||
            exec.name !== 'exec' || Object.defineProperty.length !== 3)
            throw Error('shared native length mutation');
        const branch = root(), again = root();
        branch.sibling = 3;
        again.original = 4;
        if (first.original !== 2 || branch.sibling !== 3 || again.original !== 4 ||
            'original' in branch || 'sibling' in again) throw Error('restored shape branch');
        print(bump(), bump(), bound(), resumed);
        print(readLexical(), pattern.exec('xabbc')[1], Point.make(4).x, typeof Point, Point.has(kept), Point.has({}), kept.x, kept.twice(), Point.count);
        print(map.get(2), set.has('member'), Symbol.for('registered') === registered);
        print(record[local], JSON.stringify(record), Object.getOwnPropertyNames(record).join());
        print(bytes.join(), epoch.toISOString(), weak.get(record), template.raw.join('|'));
        print([3, 1, 2].sort().join(), 'abc'.replace(/b/, 'B'), new Error('failed').message);
        settled.then(value => print(value));
    "#;

#[derive(Default)]
struct SnapshotHost {
    output: Rc<RefCell<Vec<String>>>,
    /// Whether `initialize` stops where a snapshot is taken.
    building: bool,
    resume_callback: Option<RootId>,
}

impl SnapshotHost {
    fn finish_installation(context: &mut NativeContext<'_>) -> Result<(), RootedError> {
        let callback = context
            .host_as::<Self>()
            .resume_callback
            .take()
            .expect("installed callback");
        let undefined = context.undefined();
        context.call_rooted(callback, undefined, &[])?;
        context.release_root(callback);
        Ok(())
    }
}

impl Host for SnapshotHost {
    fn profile(&self) -> quench_runtime::HostProfile {
        quench_runtime::HostProfile::without_lane()
    }
    fn write_line(&mut self, line: &str) {
        self.output.borrow_mut().push(line.into());
    }

    fn clock_millis(&mut self) -> f64 {
        0.0
    }

    fn initialize(context: &mut NativeContext<'_>) -> Result<(), RootedError> {
        let callback = context.evaluate_script_rooted(SETUP, "setup.js")?;
        let callback = context.retain(callback)?;
        context.host_as::<Self>().resume_callback = Some(callback);
        if context.host_as::<Self>().building {
            return Ok(());
        }
        Self::finish_installation(context)
    }

    fn resume(context: &mut NativeContext<'_>) -> Result<(), RootedError> {
        Self::finish_installation(context)
    }
}

fn output_of(
    runtime: &mut Runtime<SnapshotHost>,
    program: &quench_runtime::ResidualProgram,
) -> Vec<String> {
    runtime.execute_restored(program).unwrap();
    runtime.run_host_jobs(program).unwrap();
    runtime.host_mut().output.borrow().clone()
}

#[test]
fn restored_realm_runs_an_entry_as_the_installing_one_does() {
    let entry = Engine::specialize(ENTRY, "entry.js").unwrap();
    let mut direct = Runtime::new(SnapshotHost::default());
    direct.execute_deferred_jobs(&entry).unwrap();
    direct.run_host_jobs(&entry).unwrap();
    let expected = direct.host_mut().output.borrow().clone();
    assert_eq!(expected.len(), 7, "{expected:?}");

    // The builder's own entry differs from the restored one: only its atoms carry over.
    let builder_entry = Engine::specialize("print('builder');", "builder.js").unwrap();
    let mut builder = Runtime::new(SnapshotHost {
        building: true,
        ..SnapshotHost::default()
    });
    let snapshot = builder
        .build_snapshot(&builder_entry, |host, writer| {
            writer.option_root(host.resume_callback)
        })
        .unwrap();
    assert!(builder.host_mut().output.borrow().is_empty());

    for _ in 0..2 {
        let mut restored = Runtime::new(SnapshotHost::default());
        let program = restored
            .restore_snapshot(Rc::new(snapshot.clone()), &entry, |host, reader| {
                host.resume_callback = reader.option_root()?;
                Ok(())
            })
            .unwrap();
        assert_eq!(output_of(&mut restored, &program), expected);
    }
}

#[test]
fn restored_names_preserve_base_and_appended_ids() {
    let source = r#"globalThis.keys = {λ: 2, 7: 3};
        for (let i = 0; i < 600; ++i) keys["key" + i] = i;
        keys[String.fromCharCode(0xd800)] = 4;
        keys[String.fromCharCode(0xfffd)] = 5;"#;
    let program = Engine::specialize(source, "base.js").unwrap();
    let mut builder = Runtime::new(quench_runtime::SystemHost);
    builder.execute(&program).unwrap();
    let snapshot = builder.snapshot_at_rest(&program, |_, _| Ok(())).unwrap();
    let check = r#"if (keys.λ !== 2 || keys[7] !== 3 || keys["\ud800"] !== 4 ||
        keys["\ufffd"] !== 5) throw Error("atom identity");
        for (let i = 0; i < 600; ++i)
            if (keys["key" + i] !== i) throw Error("lost key " + i);"#;
    let entry = Engine::specialize(check, "entry.js").unwrap();
    let mut restored = Runtime::new(quench_runtime::SystemHost);
    let rebased = restored
        .restore_snapshot(Rc::new(snapshot), &entry, |_, _| Ok(()))
        .unwrap();
    restored.execute_restored(&rebased).unwrap();
}

#[test]
fn native_creation_names_survive_public_edits_and_restore() {
    let source = r#"
        globalThis.left = Array.prototype.map;
        globalThis.right = Array.prototype.filter;
        Object.defineProperty(left, "name", {
            get() { throw Error("read public name"); }, configurable: true
        });
        delete right.name;
        Object.defineProperty(right, "name", { value: "later" });
    "#;
    let check = r#"
        const source = fn => Function.prototype.toString.call(fn);
        if (source(left) !== "function map() { [native code] }" ||
            source(right) !== "function filter() { [native code] }" ||
            right.name !== "later" || left !== Array.prototype.map ||
            right !== Array.prototype.filter) throw Error("lost native identity");
    "#;
    let entry = Engine::specialize(source, "named-natives.js").unwrap();
    let mut builder = Runtime::new(quench_runtime::SystemHost);
    builder.execute(&entry).unwrap();
    let snapshot = builder.snapshot_at_rest(&entry, |_, _| Ok(())).unwrap();
    let mut restored = Runtime::new(quench_runtime::SystemHost);
    let program = Engine::specialize(check, "read-names.js").unwrap();
    let rebased = restored
        .restore_snapshot(Rc::new(snapshot), &program, |_, _| Ok(()))
        .unwrap();
    restored.execute_restored(&rebased).unwrap();
}

#[test]
fn call_sites_survive_restore_before_and_after_first_use() {
    for source in [
        "Error.stackTraceLimit = 0; Error.prepareStackTrace = (_, sites) => sites.length;
         if (new Error().stack !== 0) throw Error('expected empty stack');",
        "Error.prepareStackTrace = (_, sites) => Object.getPrototypeOf(sites[0]);
         globalThis.saved = new Error().stack;
         saved.marker = 42;",
    ] {
        let program = Engine::specialize(source, "capture.js").unwrap();
        let mut builder = Runtime::new(quench_runtime::SystemHost);
        builder.set_execution_mode(quench_runtime::ExecutionMode::Interpreted);
        builder.execute(&program).unwrap();
        let snapshot = builder.snapshot_at_rest(&program, |_, _| Ok(())).unwrap();
        let check = r#"
            Error.stackTraceLimit = 10;
            Error.prepareStackTrace = (_, sites) => sites[0];
            function frame() { return new Error().stack; }
            const a = frame(), b = frame();
            const proto = Object.getPrototypeOf(a);
            if (proto !== Object.getPrototypeOf(b) || proto.constructor.prototype !== proto ||
                a.getFunctionName() !== "frame" || a.getFileName() !== "verify.js")
                throw Error("lost CallSite identity");
            if (globalThis.saved && (saved !== proto || proto.marker !== 42))
                throw Error("replaced CallSite prototype");
        "#;
        let entry = Engine::specialize(check, "verify.js").unwrap();
        let mut restored = Runtime::new(quench_runtime::SystemHost);
        restored.set_execution_mode(quench_runtime::ExecutionMode::Interpreted);
        let rebased = restored
            .restore_snapshot(Rc::new(snapshot), &entry, |_, _| Ok(()))
            .unwrap();
        restored.execute_restored(&rebased).unwrap();
    }
}

#[test]
fn lazy_constructor_families_preserve_independent_demand_across_restore() {
    struct FamilyHost;
    impl Host for FamilyHost {
        fn profile(&self) -> quench_runtime::HostProfile {
            quench_runtime::HostProfile::without_lane()
        }
        fn write_line(&mut self, _: &str) {}
        fn clock_millis(&mut self) -> f64 {
            0.0
        }
        fn initialize(ctx: &mut NativeContext<'_>) -> Result<(), RootedError> {
            let global = ctx.global_root()?;
            for name in ["WeakSet", "WeakRef", "Int32Array", "Int16Array"] {
                assert!(ctx.is_pending_lazy_data_property_rooted(global, name)?, "{name}");
            }
            ctx.evaluate_script_rooted(
                "globalThis.savedSet = WeakSet; globalThis.savedArray = Int32Array;",
                "observe.js",
            )?;
            Self::resume(ctx)
        }
        fn resume(ctx: &mut NativeContext<'_>) -> Result<(), RootedError> {
            let global = ctx.global_root()?;
            for (name, pending) in [
                ("WeakSet", false), ("WeakRef", true),
                ("Int32Array", false), ("Int16Array", true),
            ] {
                assert_eq!(ctx.is_pending_lazy_data_property_rooted(global, name)?, pending, "{name}");
            }
            Ok(())
        }
    }

    let program = Engine::specialize("0", "bootstrap.js").unwrap();
    let mut builder = Runtime::new(FamilyHost);
    builder.set_execution_mode(quench_runtime::ExecutionMode::Interpreted);
    let bytes = builder.build_snapshot(&program, |_, _| Ok(())).unwrap();
    let source = r#"
        const key = {};
        if (savedSet !== WeakSet || savedArray !== Int32Array ||
            !new savedSet([key]).has(key) || new WeakRef(key).deref() !== key ||
            new Int16Array(3).byteLength !== 6 || new savedArray(3).byteLength !== 12)
            throw Error("lost constructor family state");
    "#;
    let entry = Engine::specialize(source, "demand.js").unwrap();
    let mut restored = Runtime::new(FamilyHost);
    restored.set_execution_mode(quench_runtime::ExecutionMode::Interpreted);
    let rebased = restored.restore_snapshot(Rc::new(bytes), &entry, |_, _| Ok(())).unwrap();
    restored.execute_restored(&rebased).unwrap();
}

#[test]
fn initial_method_records_keep_descriptors_and_edits_across_restore() {
    let setup = r#"
        globalThis.records = [
            [Map.prototype, "get"], [WeakMap.prototype, "get"],
            [Number.prototype, "toFixed"], [Object.getPrototypeOf(Uint8Array.prototype), "fill"], [Reflect, "get"]
        ].map(([owner, key]) => {
            const d = Object.getOwnPropertyDescriptor(owner, key);
            if (!d.writable || d.enumerable || !d.configurable || d.value.name !== key)
                throw Error("incorrect initial method descriptor");
            return [owner, key, d.value, Object.getOwnPropertyNames(owner).join(",")];
        });
        Object.defineProperty(Map.prototype, "get", { writable: false });
        delete WeakMap.prototype.get;
        Number.prototype.toFixed = 42;
    "#;
    let program = Engine::specialize(setup, "methods.js").unwrap();
    let mut builder = Runtime::new(quench_runtime::SystemHost);
    builder.set_execution_mode(quench_runtime::ExecutionMode::Interpreted);
    builder.execute(&program).unwrap();
    let snapshot = builder.snapshot_at_rest(&program, |_, _| Ok(())).unwrap();
    let check = r#"
        for (const [owner,key,value,keys] of records) {
            if (owner === WeakMap.prototype) {
                if (Object.hasOwn(owner, key)) throw Error("deleted slot restored");
            } else if (Object.getOwnPropertyNames(owner).join(",") !== keys ||
                owner[key] !== (owner === Number.prototype ? 42 : value))
                throw Error("lost method order or value");
        }
        if (Object.getOwnPropertyDescriptor(Map.prototype, "get").writable ||
            Object.getOwnPropertyNames(Number.prototype)[0] !== "constructor")
            throw Error("lost descriptor edit or leading constructor");
    "#;
    let entry = Engine::specialize(check, "check.js").unwrap();
    let mut restored = Runtime::new(quench_runtime::SystemHost);
    restored.set_execution_mode(quench_runtime::ExecutionMode::Interpreted);
    let rebased = restored.restore_snapshot(Rc::new(snapshot), &entry, |_, _| Ok(())).unwrap();
    restored.execute_restored(&rebased).unwrap();
}

#[test]
fn bound_captures_survive_collection_and_restore() {
    let setup = r#"
        globalThis.join = Array.prototype.join.bind(["a", "b"], ":");
        globalThis.trim = String.prototype.trim.bind("  ok  ");
        globalThis.List = Array.bind(null, "first");
    "#;
    let program = Engine::specialize(setup, "captures.js").unwrap();
    let mut builder = Runtime::new(quench_runtime::SystemHost);
    builder.set_execution_mode(quench_runtime::ExecutionMode::Interpreted);
    builder.execute(&program).unwrap();
    builder.collect(&program).unwrap();
    let snapshot = builder.snapshot_at_rest(&program, |_, _| Ok(())).unwrap();
    let check = r#"
        const a = new List("second");
        if (join() !== "a:b" || trim() !== "ok" || !(a instanceof List) ||
            a.join("-") !== "first-second") throw Error("lost bound capture");
    "#;
    let entry = Engine::specialize(check, "check.js").unwrap();
    let mut restored = Runtime::new(quench_runtime::SystemHost);
    restored.set_execution_mode(quench_runtime::ExecutionMode::Interpreted);
    let rebased = restored.restore_snapshot(Rc::new(snapshot), &entry, |_, _| Ok(())).unwrap();
    restored.execute_restored(&rebased).unwrap();
}
