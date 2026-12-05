//! Source first known at execution: `Function` and `eval` constructors, their identities and
//! scopes, and global lexical bindings that outlive the script that declared them.

use super::super::*;
use super::ALL_MODES;
use quench_layers::engine::NativeJsProgramOps1 as _;
use quench_runtime::{NativeJsProgram, NativeSourceError};

const LINKED_DYNAMIC_SOURCE: &str = r#"
            (function() {
            const local = 40;
            const text = ['local', '+', '2'].join('');
            if (eval(text) !== 42) throw Error('direct eval lexical environment');
            const FunctionKind = (function() {}).constructor;
            const body = ['return', 'x + 2'].join(' ');
            const fn = FunctionKind('x', body);
            if (fn(40) !== 42 || fn === FunctionKind('x', body)) throw Error('Function value or identity');
            Promise.resolve().then(() => {
                if ((0, eval)(['typeof', 'local'].join(' ')) !== 'undefined') throw Error('indirect eval scope');
                $DONE();
            });
            })();
        "#;

/// Runs the linked dynamic-source case once; the host must be reset to the same state
/// after each run, whether or not the mode admits the dynamic source.
fn run_linked_dynamic_case(host: &mut Test262RuntimeHost, mode: ExecutionMode) {
    host.async_test = true;
    let prepared = host
        .prepare_native_programs(
            &[],
            LINKED_DYNAMIC_SOURCE,
            "linked-dynamic.js",
            SourceKind::Script,
        )
        .unwrap();
    let graph = LinkedCasePrograms {
        harness: vec![],
        modules: vec![],
        entry: NativeJsProgram::compile_eager(prepared.entry).unwrap(),
        module_sources: vec![],
    };
    let result = host.execute_linked_programs(graph, |_, _| Ok::<_, NativeSourceError>(None));
    if mode == ExecutionMode::Compiled {
        result.unwrap();
        assert_eq!(host.native_compilation.rejections, 0);
        assert!(host.native_compilation.dynamic_source);
    } else {
        assert!(
            result
                .unwrap_err()
                .starts_with("quench AOT capability rejection:")
        );
        assert!(host.native_compilation.rejections > 0);
    }
    assert!(host.native_module_sources.is_empty());
    assert!(host.timers.is_empty());
    assert!(matches!(
        host.module_input_access,
        ModuleInputAccess::Filesystem
    ));
}

#[test]
fn linked_graph_shares_dynamic_source_semantics_and_resets_after_rejection() {
    // Inputs become known only inside guest execution. Native roots call
    // dynamic bodies through the same heap, lexical environment and jobs.
    for mode in [ExecutionMode::NativeOnly, ExecutionMode::Compiled] {
        let mut host = Test262RuntimeHost::new(ExecutionMode::NativeOnly)
            .with_native_support(Some((mode == ExecutionMode::Compiled).into()))
            .unwrap();
        for _ in 0..2 {
            run_linked_dynamic_case(&mut host, mode);
        }
        if mode == ExecutionMode::Compiled {
            host.execute(LINKED_DYNAMIC_SOURCE, "hybrid-source-verification.js")
                .unwrap();
            assert!(!host.native_compilation.units.is_empty());
            assert_eq!(host.native_compilation.rejections, 0);
        }
    }
}

const STRICT_DYNAMIC_SCRIPTS: [&str; 3] = [
    r#"
            'use strict';
            for (const text of ['#!', '#!comment', '#!\n', '#!\r', '#! ', '#! ']) {
                if (eval(text) !== undefined) throw Error('hashbang completion');
            }
            if (eval('#!comment\n40 + 2') !== 42) throw Error('hashbang body');
            class PrivateContext {
                #value = 42;
                read() { return eval('#!comment\nthis.#value'); }
            }
            if (new PrivateContext().read() !== 42) throw Error('private eval context');
            try { eval(' #!\n'); throw Error('accepted misplaced hashbang'); }
            catch (error) { if (!(error instanceof SyntaxError)) throw error; }
        "#,
    r#"
            'use strict';
            globalThis.objectBinding = 1;
            Object.preventExtensions(globalThis);
            $262.evalScript('let lexicalBinding = 1; const constantBinding = 3; class classBinding {}');
            lexicalBinding = 2;
            classBinding = 5;
            if (lexicalBinding !== 2 || constantBinding !== 3 || classBinding !== 5) throw Error('lexical values');
            for (const name of ['lexicalBinding', 'constantBinding', 'classBinding']) {
                if (Object.hasOwn(globalThis, name)) throw Error('lexical became property');
            }
            try { constantBinding = 4; throw Error('constant assignment accepted'); }
            catch (error) { if (!(error instanceof TypeError)) throw error; }
            objectBinding = ($262.evalScript('let objectBinding = 100;'), 2);
            if (globalThis.objectBinding !== 1 || objectBinding !== 2) throw Error('global environment reference');
            let trace = '';
            try { $262.evalScript('throw 1; let uninitializedBinding;'); } catch (error) { if (error !== 1) throw error; }
            try { uninitializedBinding = (trace += 'rhs', 2); throw Error('TDZ assignment accepted'); }
            catch (error) { if (!(error instanceof ReferenceError) || trace !== 'rhs') throw error; }
        "#,
    r#"
            'use strict';
            let callerLexical = 1;
            $262.evalScript('callerLexical = 2;');
            if (callerLexical !== 2) throw Error('caller lexical did not update');
            callerLexical = 3;
            if ($262.evalScript('callerLexical') !== 3) throw Error('caller lexical read stale');
            const callerConstant = 1;
            try { $262.evalScript('callerConstant = 2;'); throw Error('caller constant assigned'); }
            catch (error) { if (!(error instanceof TypeError)) throw error; }
            $262.evalScript('let nestedLexical = 1; $262.evalScript("nestedLexical = 2;");');
            if (nestedLexical !== 2) throw Error('finished script overwrote nested lexical');
        "#,
];

#[test]
fn strict_dynamic_scripts_preserve_hashbangs_and_captured_global_bindings() {
    for source in STRICT_DYNAMIC_SCRIPTS {
        for mode in ALL_MODES {
            let mut host = Test262RuntimeHost::new(mode)
                .with_native_support(Some((mode == ExecutionMode::NativeOnly).into()))
                .unwrap();
            host.execute(source, "dynamic-script-contract.js")
                .unwrap_or_else(|error| panic!("{mode:?}: {error}"));
            assert_eq!(host.native_compilation.rejections, 0);
        }
    }
}

#[test]
fn global_lexicals_outlive_the_script_root() {
    let source = r#"
            let laterLive = 1;
            const readLater = () => laterLive;
            Promise.resolve().then(() => {
                $262.evalScript('laterLive = 2;');
                if (readLater() !== 2) throw Error('completed root lexical');
                laterLive = 3;
                if ($262.evalScript('laterLive') !== 3) throw Error('completed root closure write');
            }).then($DONE, $DONE);
        "#;
    for mode in ALL_MODES {
        let mut host = Test262RuntimeHost::new(mode)
            .with_native_support(Some((mode == ExecutionMode::NativeOnly).into()))
            .unwrap();
        host.async_test = true;
        host.execute(source, "completed-script-root.js")
            .unwrap_or_else(|error| panic!("{mode:?}: {error}"));
        assert_eq!(host.native_compilation.rejections, 0);
    }
}

const CATALOG_DEPENDENCY: &str = r#"
            export const fromModule = Function('x', 'return x + 2;');
            export const nested = Function("return Function('return 42;');");
        "#;

const CATALOG_ENTRY: &str = r#"
            import { fromModule, nested } from './dep.mjs';
            if (fromHarness() !== 40 || fromModule(40) !== 42 || nested()() !== 42) throw Error('source graph');
            const fresh = Function('return 42;');
            if (fresh === nested() || fresh.prototype === nested().prototype) throw Error('identity');
            if (false) Function('let invalid = ;');
            let effects = '';
            try { Function({toString() { effects += 'body'; return 'let invalid = ;'; }}); throw Error('accepted syntax'); }
            catch (error) { if (!(error instanceof SyntaxError) || effects !== 'body') throw error; }
        "#;

#[test]
fn native_function_catalog_covers_harness_modules_nested_bodies_and_resets() {
    let directory = tempfile::tempdir().unwrap();
    let entry = directory.path().join("entry.mjs");
    std::fs::write(directory.path().join("dep.mjs"), CATALOG_DEPENDENCY).unwrap();
    for mode in ALL_MODES {
        let mut host = Test262RuntimeHost::new(mode);
        host.execute_after_harness(
            &["function fromHarness() { return Function('return 40;')(); }"],
            CATALOG_ENTRY,
            entry.to_str().unwrap(),
            SourceKind::Module,
        )
        .unwrap();
        assert_eq!(host.native_compilation.rejections, 0);
        assert!(host.native_module_sources.is_empty());
        if mode == ExecutionMode::NativeOnly {
            let error = host
                .execute("const body = 'return 42;'; Function(body)();", "unknown.js")
                .unwrap_err();
            assert!(
                error.starts_with("quench AOT capability rejection:"),
                "{error}"
            );
        }
    }
}

#[test]
fn native_function_catalog_keeps_async_and_generator_kinds() {
    let source = r#"
            const generator = new (function*(){}).constructor('yield 42;');
            const async = (async function(){}).constructor('return 42;');
            const asyncGenerator = (async function*(){}).constructor('yield 42;');
            if (generator().next().value !== 42) throw Error('generator');
            Promise.all([async(), asyncGenerator().next()]).then(values => {
                if (values[0] !== 42 || values[1].value !== 42 || values[1].done) throw Error('async');
                $DONE();
            });
        "#;
    for mode in ALL_MODES {
        let mut host = Test262RuntimeHost::new(mode);
        host.async_test = true;
        host.execute(source, "constructor-kinds.js").unwrap();
        assert_eq!(host.native_compilation.rejections, 0);
    }
}

#[test]
fn function_constructor_validation_uses_the_combined_parameter_context() {
    let source = r#"
            const first = Function('a/*', '#!comment*/', 'return a;');
            const second = Function('/*', '#!comment*/', 'return 42;');
            if (first(42) !== 42 || first.length !== 1 || second() !== 42 || second.length !== 0) throw Error('comment context');
            if (first.toString() !== 'function anonymous(a/*,#!comment*/\n) {\nreturn a;\n}') throw Error('source text');
            for (const action of [() => Function('a', '#!bad'), () => Function('#!bad', 'return 1;')]) {
                try { action(); throw Error('accepted hashbang'); }
                catch (error) { if (!(error instanceof SyntaxError) || error.message !== 'Invalid or unexpected token') throw error; }
            }
        "#;
    for mode in ALL_MODES {
        Test262RuntimeHost::new(mode)
            .execute(source, "parameter-comment-context.js")
            .unwrap();
    }
}

#[test]
fn constructor_aliases_keep_scope_assignment_and_loop_identities_guarded() {
    let source = r#"
            const Alias = Function;
            let assigned;
            assigned = Alias;
            const constructors = [assigned, (function*(){}).constructor];
            for (const Target of constructors) {
                const created = new Target('return 42;');
                const value = created();
                if (typeof value === 'object') {
                    const result = value.next();
                    if (result.value !== 42 || !result.done) throw Error('generator alias');
                } else if (value !== 42) throw Error('ordinary alias');
            }
            {
                const Alias = () => 7;
                if (Alias('let invalid = ;') !== 7) throw Error('shadowed alias');
            }
            const Async = (async function(){}).constructor;
            const Generator = (function*(){}).constructor;
            const AsyncGenerator = (async function*(){}).constructor;
            for (const Target of [Function, Async, Generator, AsyncGenerator]) {
                try { Target('#!\n_', ''); throw Error('accepted source'); }
                catch (error) { if (!(error instanceof SyntaxError)) throw error; }
            }
        "#;
    for mode in ALL_MODES {
        let mut host = Test262RuntimeHost::new(mode);
        host.execute(source, "constructor-aliases.js").unwrap();
        assert_eq!(host.native_compilation.rejections, 0);
    }
}
