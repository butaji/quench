//! Module graphs: async imports and waiter order, static graphs compiled once with live
//! bindings, frozen dependency sources, deferred namespaces, and unsettled evaluation.

use super::super::native_units::{compile_native_dependencies, compile_native_unit};
use super::super::*;
use super::ALL_MODES;
use quench_runtime::NativeJsProgram;

const ASYNC_MODULE_SOURCE: &str = r#"
            globalThis.started = Promise.withResolvers();
            globalThis.release = Promise.withResolvers();
            const trace = [];
            const first = import('./waiting.mjs');
            started.promise.then(async () => {
                const second = import('./waiting.mjs');
                await import('./empty.mjs');
                release.resolve();
                await Promise.all([first.then(() => trace.push('first')), second.then(() => trace.push('second'))]);
                if (trace.join(',') !== 'first,second') throw Error('import waiter order');
                const value = await import('./then.mjs');
                if (value !== 42) throw Error('namespace then was not resolved');
            }).then($DONE, $DONE);
        "#;

#[test]
fn async_module_imports_preserve_waiter_order_and_namespace_resolution() {
    let directory = tempfile::tempdir().unwrap();
    let entry = directory.path().join("entry.js");
    std::fs::write(
        directory.path().join("waiting.mjs"),
        "globalThis.started.resolve(); await globalThis.release.promise;",
    )
    .unwrap();
    std::fs::write(directory.path().join("empty.mjs"), "").unwrap();
    std::fs::write(
        directory.path().join("then.mjs"),
        "await 0; export function then(resolve) { resolve(42); }",
    )
    .unwrap();
    for mode in ALL_MODES {
        let mut host = Test262RuntimeHost::new(mode)
            .with_native_support(Some((mode == ExecutionMode::NativeOnly).into()))
            .unwrap();
        host.async_test = true;
        host.execute(ASYNC_MODULE_SOURCE, entry.to_str().unwrap())
            .unwrap_or_else(|error| panic!("{mode:?}: {error}"));
        assert_eq!(host.native_compilation.rejections, 0);
    }
}

#[test]
fn native_static_graph_compiles_cycles_once_and_preserves_harness_await_and_live_bindings() {
    use std::fs;
    let directory = tempfile::tempdir().unwrap();
    fs::create_dir(directory.path().join("sub")).unwrap();
    let entry = directory.path().join("entry.mjs");
    let source = r#"
            import { count, bump } from './dep.mjs';
            import * as first from './dep.mjs';
            export function seed() { return harnessSeed; }
            if (count !== 41) throw Error('initial binding');
            bump();
            if (count !== 42) throw Error('live binding');
            import('./sub/../dep.mjs').then(second => {
                if (first !== second || second.count !== 42) throw Error('namespace identity');
            });
        "#;
    fs::write(&entry, source).unwrap();
    fs::write(directory.path().join("dep.mjs"), "import { seed } from './sub/../entry.mjs'; export let count = await seed(); export function bump() { count++; }").unwrap();
    let mut host = Test262RuntimeHost::new(ExecutionMode::NativeOnly);
    host.execute_after_harness(
        &["const harnessSeed = 41;"],
        source,
        entry.to_str().unwrap(),
        SourceKind::Module,
    )
    .unwrap();
    assert_eq!(host.native_compilation.units.len(), 3);
    assert_eq!(host.native_compilation.rejections, 0);
    assert!(host.native_module_sources.is_empty());
}

const FROZEN_ENTRY: &str = "import { value } from './dep.mjs'; globalThis.saved = () => value; if (value !== 42) throw Error('bad dependency');";

/// Compiles the entry graph, then removes its dependency file: execution must use the
/// sources frozen by compilation.
fn compile_frozen_graph(
    host: &mut Test262RuntimeHost,
    directory: &Path,
    entry: &str,
) -> (NativeJsProgram, Vec<NativeJsProgram>, NativeJsProgram) {
    std::fs::write(
        directory.join("dep.mjs"),
        "export const value = harnessSeed;",
    )
    .unwrap();
    let mut compiler = quench_runtime::NativeJsCompiler::new(false);
    let harness = compiler
        .compile_script("const harnessSeed = 42;", "harness.js", Default::default())
        .unwrap();
    let program = compiler.compile_module(FROZEN_ENTRY, entry).unwrap();
    let dependencies = compile_native_dependencies(host, &mut compiler, &program, entry).unwrap();
    let program = compiler.finish(program).unwrap();
    std::fs::remove_file(directory.join("dep.mjs")).unwrap();
    let modules = dependencies
        .into_iter()
        .map(|(source, program)| {
            let code = compile_native_unit(program, &mut host.native_compilation, None).unwrap();
            host.native_module_sources
                .insert(source.name.clone(), source);
            code
        })
        .collect::<Vec<_>>();
    let harness = compile_native_unit(harness, &mut host.native_compilation, None).unwrap();
    let native = compile_native_unit(program, &mut host.native_compilation, None).unwrap();
    (harness, modules, native)
}

fn run_frozen_graph(
    host: Test262RuntimeHost,
    harness: NativeJsProgram,
    modules: Vec<NativeJsProgram>,
    native: NativeJsProgram,
) {
    let mut runtime = Runtime::new(host);
    runtime.set_execution_mode(ExecutionMode::NativeOnly);
    runtime
        .execute_native_module_graph(&[harness], &modules, &native)
        .unwrap();
    let program = native.residual().clone();
    drop(modules);
    drop(native);
    runtime.collect(&program).unwrap();
    let global = runtime.global_root().unwrap();
    let key = runtime.string_rooted("saved");
    let saved = runtime.get_property_rooted(global, key).unwrap();
    let receiver = runtime.root(quench_runtime::Value::UNDEFINED);
    let result = runtime.call_rooted(saved, receiver, &[]).unwrap();
    assert_eq!(
        runtime.rooted_value(result).unwrap().as_number(),
        Some(42.0)
    );
    assert_eq!(runtime.native_execution_rejections(), 0);
}

/// A dynamic import of a module that compilation never saw is a capability rejection.
fn assert_uncompiled_dynamic_source_rejected(directory: &Path, entry: &Path) {
    std::fs::write(directory.join("dep.mjs"), "export const value = 42;").unwrap();
    let mut host = Test262RuntimeHost::new(ExecutionMode::NativeOnly);
    host.async_test = true;
    let result = host.execute_kind(
        "import('./dep.mjs').then(() => $DONE(), () => $DONE());",
        entry.to_str().unwrap(),
        SourceKind::Module,
    );
    assert!(
        result
            .unwrap_err()
            .starts_with("quench AOT capability rejection:")
    );
    assert!(host.native_compilation.rejections > 0);
}

#[test]
fn native_static_graph_freezes_sources_before_execution_and_rejects_uncompiled_dynamic_source() {
    let directory = tempfile::tempdir().unwrap();
    let entry = directory.path().join("entry.mjs");
    let mut host = Test262RuntimeHost::new(ExecutionMode::NativeOnly);
    let (harness, modules, native) =
        compile_frozen_graph(&mut host, directory.path(), entry.to_str().unwrap());
    run_frozen_graph(host, harness, modules, native);
    assert_uncompiled_dynamic_source_rejected(directory.path(), &entry);
}

#[test]
fn native_deferred_graph_links_before_evaluation_and_keeps_nested_bodies_deferred() {
    use std::fs;
    let directory = tempfile::tempdir().unwrap();
    let entry = directory.path().join("entry.mjs");
    let source = r#"
            import defer * as deferred from './dep.mjs';
            if (effects.length !== 0) throw Error('eager deferred evaluation');
            const child = deferred.child;
            if (effects.join(',') !== 'first,dep') throw Error('deferred dependency order');
            if (child.answer !== 42 || effects.join(',') !== 'first,dep,child') throw Error('nested deferred evaluation');
        "#;
    fs::write(&entry, source).unwrap();
    fs::write(directory.path().join("dep.mjs"), "import './first.mjs'; import defer * as child from './child.mjs'; effects.push('dep'); export { child };").unwrap();
    fs::write(directory.path().join("first.mjs"), "effects.push('first');").unwrap();
    fs::write(
        directory.path().join("child.mjs"),
        "effects.push('child'); export const answer = 42;",
    )
    .unwrap();
    for mode in ALL_MODES {
        let mut host = Test262RuntimeHost::new(mode);
        host.execute_after_harness(
            &["globalThis.effects = [];"],
            source,
            entry.to_str().unwrap(),
            SourceKind::Module,
        )
        .unwrap();
        assert_eq!(host.native_compilation.rejections, 0);
    }
}

#[test]
fn unsettled_module_evaluation_is_never_a_conformance_pass() {
    for mode in ALL_MODES {
        let mut host = Test262RuntimeHost::new(mode);
        let result = host.execute_kind(
            "await new Promise(() => {});",
            "pending.mjs",
            SourceKind::Module,
        );
        assert_eq!(
            result.unwrap_err(),
            "quench runtime module: evaluation did not settle"
        );
        host.execute_kind(
            "await Promise.resolve();",
            "settled.mjs",
            SourceKind::Module,
        )
        .unwrap();
    }
}
