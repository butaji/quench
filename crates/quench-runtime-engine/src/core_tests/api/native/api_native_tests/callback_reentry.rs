//! Native API tests: callback reentry.

use super::*;
use crate::ext_traits::*;

pub(super) const ECHO: HostFunctionId = HostFunctionId(0);

pub(super) const REENTER: HostFunctionId = HostFunctionId(1);

pub(super) const REJECT: HostFunctionId = HostFunctionId(2);

pub(super) const ESCAPED: HostFunctionId = HostFunctionId(3);

pub(super) fn echo(
    ctx: &mut NativeContext<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let retained = ctx.retain(args[0])?;
    let state = ctx.host_as::<TestHost>().state::<RefCell<State>>();
    {
        let mut state = state.borrow_mut();
        state.borrowed.extend([receiver, args[0]]);
        state.retained.push(retained);
        state.calls += 1;
    }
    ctx.collect()?;
    Ok(args[0])
}

pub(super) fn reenter(
    ctx: &mut NativeContext<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let result = ctx.call_rooted(args[0], receiver, &args[1..]);
    ctx.collect()?;
    let root = match &result {
        Ok(root) => Some(*root),
        Err(error) => error.exception,
    };
    ctx.host_as::<TestHost>()
        .state::<RefCell<State>>()
        .borrow_mut()
        .borrowed
        .extend(root);
    result
}

pub(super) fn reject(
    ctx: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    ctx.collect()?;
    Err(ctx.throw(args[0]))
}

pub(super) fn construct(
    ctx: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let result = ctx.construct_rooted(args[0], args[1], &args[2..]);
    ctx.collect()?;
    let state = ctx.host_as::<TestHost>().state::<RefCell<State>>();
    state.borrow_mut().borrowed.extend_from_slice(args);
    match &result {
        Ok(root) => state.borrow_mut().borrowed.push(*root),
        Err(error) => state.borrow_mut().borrowed.extend(error.exception),
    }
    result
}

#[test]
fn native_construction_reentry_scopes_results_and_retains_thrown_identity() {
    let (mut runtime, program, host) = initialized(
        "var payload = {}; var Target = function() {};\n         var Constructor = eval('(function(value) { this.payload = echo(value); })');\n         var Throwing = eval('(function(value) { throw {payload: echo(value)}; })');",
    );
    let global = runtime.global_root().unwrap();
    let payload = property(&mut runtime, global, "payload");
    let target = property(&mut runtime, global, "Target");
    let constructor = property(&mut runtime, global, "Constructor");
    let throwing = property(&mut runtime, global, "Throwing");
    let callback = runtime.host_function(CONSTRUCT).unwrap();
    let receiver = runtime.root(Value::UNDEFINED);
    let instance = runtime
        .call_rooted(callback, receiver, &[constructor, target, payload])
        .unwrap();
    let error = runtime
        .call_rooted(callback, receiver, &[throwing, target, payload])
        .unwrap_err();
    let exception = error.exception.unwrap();
    runtime.collect(&program).unwrap();
    for root in [instance, exception] {
        let value = property(&mut runtime, root, "payload");
        assert_eq!(runtime.rooted_value(value), runtime.rooted_value(payload));
        assert!(runtime.release_root(value));
    }
    assert_eq!(runtime.rooted_value(exception), error.error.thrown_value());
    for root in &host.state::<RefCell<State>>().borrow().borrowed {
        assert!(!runtime.root_is_live(*root));
    }
    runtime.execute(&program).unwrap();
    for root in [instance, exception, callback] {
        assert!(!runtime.root_is_live(root));
    }
}

#[test]
fn native_backed_ordinary_constructors_preserve_completion_and_new_target() {
    let (mut runtime, constructor, target) = ordinary_constructor_fixture();
    let global = runtime.global_root().unwrap();
    let payload = property(&mut runtime, global, "payload");
    let callback = runtime.host_function(CONSTRUCT).unwrap();
    let receiver = runtime.root(Value::UNDEFINED);
    let number = runtime.root(Value::number(42.0));
    let instance = runtime
        .call_rooted(callback, receiver, &[constructor, target, number])
        .unwrap();
    let object = property(&mut runtime, global, "Object");
    let get_prototype = property(&mut runtime, object, "getPrototypeOf");
    let object_prototype = runtime
        .call_rooted(get_prototype, object, &[instance])
        .unwrap();
    let target_prototype = property(&mut runtime, target, "prototype");
    assert_eq!(
        runtime.rooted_value(object_prototype),
        runtime.rooted_value(target_prototype)
    );
    let returned = runtime
        .call_rooted(callback, receiver, &[constructor, target, payload])
        .unwrap();
    assert_eq!(
        runtime.rooted_value(returned),
        runtime.rooted_value(payload)
    );
    let original_prototype = runtime
        .call_rooted(get_prototype, object, &[payload])
        .unwrap();
    assert_ne!(
        runtime.rooted_value(original_prototype),
        runtime.rooted_value(target_prototype)
    );
}

#[test]
fn native_backed_ordinary_constructors_keep_private_construct_after_public_prototype_write() {
    let (mut runtime, _constructor, target) = ordinary_constructor_fixture();
    let callback = runtime.host_function(CONSTRUCT).unwrap();
    let receiver = runtime.root(Value::UNDEFINED);
    let number = runtime.root(Value::number(42.0));
    let target_prototype = property(&mut runtime, target, "prototype");
    // Adding a public prototype does not change the private [[Construct]] fact.
    let ordinary = runtime.host_function(ECHO).unwrap();
    let key = runtime.string_rooted("prototype");
    assert!(
        runtime
            .set_property_rooted(ordinary, key, target_prototype, ordinary)
            .unwrap()
    );
    assert!(
        runtime
            .call_rooted(callback, receiver, &[ordinary, ordinary, number])
            .is_err()
    );
}

/// Initializes `Target` and checks that the native ECHO constructor links its `prototype.constructor`.
fn ordinary_constructor_fixture() -> (Runtime<TestHost>, RootId, RootId) {
    let (mut runtime, _program, _host) =
        initialized("var payload = {}; var Target = function() {};");
    let global = runtime.global_root().unwrap();
    let target = property(&mut runtime, global, "Target");
    let constructor = runtime.host_constructor(ECHO).unwrap();
    let prototype = property(&mut runtime, constructor, "prototype");
    let linked_constructor = property(&mut runtime, prototype, "constructor");
    assert_eq!(
        runtime.rooted_value(linked_constructor),
        runtime.rooted_value(constructor)
    );
    (runtime, constructor, target)
}

pub(super) fn escaped(
    ctx: &mut NativeContext<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let state = ctx.host_as::<TestHost>().state::<RefCell<State>>();
    let mut state = state.borrow_mut();
    state.borrowed.push(receiver);
    let root = state.invalid_result.unwrap();
    if state.invalid_exception {
        Err(RootedError {
            error: JsError("invalid host exception".into()),
            exception: Some(root),
        })
    } else {
        Ok(root)
    }
}

#[test]
fn callback_scopes_expire_but_promoted_handles_keep_guest_identity() {
    let (mut runtime, program, host) = initialized("var value = {}; var result = echo(value);");
    let global = runtime.global_root().unwrap();
    let value = property(&mut runtime, global, "value");
    let result = property(&mut runtime, global, "result");
    assert_eq!(runtime.rooted_value(value), runtime.rooted_value(result));
    assert_eq!(host.state::<RefCell<State>>().borrow().calls, 1);
    for root in &host.state::<RefCell<State>>().borrow().borrowed {
        assert!(!runtime.root_is_live(*root));
    }
    let retained = host.state::<RefCell<State>>().borrow().retained[0];
    runtime.collect(&program).unwrap();
    assert_eq!(runtime.rooted_value(retained), runtime.rooted_value(result));
    assert!(runtime.release_root(retained));
    let callback = runtime.host_function(ECHO).unwrap();
    let receiver = runtime.root(Value::UNDEFINED);
    let result = runtime.call_rooted(callback, receiver, &[value]).unwrap();
    assert_eq!(runtime.rooted_value(result), runtime.rooted_value(value));
    for root in &host.state::<RefCell<State>>().borrow().borrowed {
        assert!(!runtime.root_is_live(*root));
    }
    let retained = host.state::<RefCell<State>>().borrow().retained[1];
    runtime.execute(&program).unwrap();
    assert!(!runtime.root_is_live(retained));
    assert!(!runtime.root_is_live(callback));
}

#[test]
fn callbacks_cannot_return_foreign_or_released_handles() {
    let (mut runtime, _, host) = initialized("");
    let mut other = Runtime::new(state_host(Rc::default()));
    let foreign = other.root(Value::number(1.0));
    let stale = runtime.root(Value::number(2.0));
    assert!(runtime.release_root(stale));
    let receiver = runtime.root(Value::UNDEFINED);
    let callback = runtime.host_function(ESCAPED).unwrap();
    for exception in [false, true] {
        host.state::<RefCell<State>>()
            .borrow_mut()
            .invalid_exception = exception;
        for invalid in [foreign, stale] {
            host.state::<RefCell<State>>().borrow_mut().invalid_result = Some(invalid);
            let error = runtime.call_rooted(callback, receiver, &[]).unwrap_err();
            assert!(error.exception.is_none());
            assert_eq!(error.to_string(), "released or foreign embedding root");
            for root in &host.state::<RefCell<State>>().borrow().borrowed {
                assert!(!runtime.root_is_live(*root));
            }
        }
    }
    assert!(
        runtime
            .host_function(HostFunctionId(u32::MAX))
            .unwrap_err()
            .exception
            .is_none()
    );
    let trap = runtime.host_function(TRAP).unwrap();
    let error = runtime.call_rooted(trap, receiver, &[]).unwrap_err();
    assert_eq!(
        error.error.wasm_trap(),
        Some(quench_runtime::WasmTrap::Unreachable)
    );
    assert!(error.exception.is_none());
}

/// The weak root a test host's `remember*` native keeps.
pub(super) type Remembered = std::cell::Cell<Option<HostWeakRoot>>;

pub(super) fn constructor_provenance_host() -> TestHost {
    TestHost::default()
        .with_state(Rc::new(Remembered::default()))
        .with_natives(quench_runtime::host_functions![
            global "rememberConstructor" (1) => remember_constructor,
            global "constructedName" (1) => constructed_name,
        ])
}

pub(super) fn remember_constructor(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let weak = context.host_weak_root(args[0])?;
    context
        .host_as::<TestHost>()
        .state::<Remembered>()
        .set(Some(weak));
    Ok(context.undefined())
}

pub(super) fn constructed_name(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    Ok(context
        .constructed_name_rooted(args[0])?
        .unwrap_or_else(|| context.undefined()))
}

#[test]
fn prepared_host_scripts_share_code_but_own_realm_state_and_reject_runtime_reset_handles() {
    for program in [
        Engine::specialize_unspecialized("void 0", "prepared-entry.js").unwrap(),
        Engine::specialize("void 0", "prepared-entry.js").unwrap(),
    ] {
        let state = Rc::new(RefCell::new(PreparedScriptState::default()));
        let mut runtime = Runtime::new(prepared_script_host(state.clone()));
        runtime.execute(&program).unwrap();
        runtime.execute(&program).unwrap();
        let mut other = Runtime::new(prepared_script_host(state.clone()));
        other.execute(&program).unwrap();
        assert_eq!(state.borrow().invalidations, 2);
    }
}

#[test]
fn native_execution_audit_retains_guest_caught_source_rejections() {
    let program = Engine::specialize_unspecialized(
        "try { eval('1'); } catch (error) { if (!(error instanceof TypeError)) throw error; }",
        "caught-eval.js",
    )
    .unwrap();
    let native = quench_runtime::NativeJsProgram::compile_eager(program).unwrap();
    let mut runtime = Runtime::new(TestHost::default());
    runtime.set_execution_mode(quench_runtime::ExecutionMode::NativeOnly);
    runtime.execute_native(&native).unwrap();
    assert_eq!(runtime.native_execution_rejections(), 1);
}

#[test]
fn native_module_admission_rejects_wrong_goal_namespace_and_source_before_effects() {
    for mismatch in ["goal", "namespace", "source"] {
        assert_mismatched_dependency_rejected(mismatch);
    }
}

const MISMATCH_DEPENDENCY_SOURCE: &str = "globalThis.dependencyRan = true;";

/// Admits an entry whose dependency has the wrong goal, namespace or source, then checks no effect ran.
fn assert_mismatched_dependency_rejected(mismatch: &'static str) {
    let mut compiler = quench_runtime::NativeJsCompiler::new(false);
    let entry = compiler
        .compile_module(
            "import './dep.mjs'; globalThis.entryRan = true;",
            "./entry.mjs",
        )
        .unwrap();
    let dependency = mismatched_dependency(&mut compiler, mismatch);
    let entry = compiler.finish(entry).unwrap();
    let dependency = quench_runtime::NativeJsProgram::compile_eager(dependency).unwrap();
    let host = mismatch_host(mismatch, dependency);
    let native = quench_runtime::NativeJsProgram::compile_eager(entry).unwrap();
    let mut runtime = Runtime::new(host);
    runtime.set_execution_mode(quench_runtime::ExecutionMode::NativeOnly);
    let error = runtime.execute_native(&native).unwrap_err().to_string();
    let expected = match mismatch {
        "goal" => "wrong parse goal",
        "namespace" => "atom IDs do not match",
        _ => "source compilation is unavailable",
    };
    assert!(error.contains(expected), "{mismatch}: {error}");
    let global = runtime.global_root().unwrap();
    for name in ["entryRan", "dependencyRan"] {
        let key = runtime.string_rooted(name);
        let value = runtime.get_property_rooted(global, key).unwrap();
        assert_eq!(
            runtime.rooted_value(value),
            Some(Value::UNDEFINED),
            "{mismatch}: {name}"
        );
    }
    assert_eq!(runtime.native_execution_rejections(), 1);
}

/// Compiles the dependency that `mismatch` makes inadmissible for the entry.
fn mismatched_dependency(
    compiler: &mut quench_runtime::NativeJsCompiler,
    mismatch: &str,
) -> ResidualProgram {
    if mismatch == "goal" {
        compiler
            .compile_script(MISMATCH_DEPENDENCY_SOURCE, "./dep.mjs", Default::default())
            .unwrap()
    } else if mismatch == "namespace" {
        quench_runtime::NativeJsCompiler::new(false)
            .compile_module(MISMATCH_DEPENDENCY_SOURCE, "./dep.mjs")
            .unwrap()
    } else {
        compiler
            .compile_module(MISMATCH_DEPENDENCY_SOURCE, "./dep.mjs")
            .unwrap()
    }
}

/// The host that serves the dependency under the source or goal named by `mismatch`.
fn mismatch_host(mismatch: &'static str, dependency: quench_runtime::NativeJsProgram) -> TestHost {
    TestHost::default()
        .with_modules(move |name| {
            Ok((name == "./dep.mjs").then(|| {
                quench_runtime::ModuleSource::text(
                    name,
                    if mismatch == "source" {
                        "globalThis.dependencyRan = false;"
                    } else {
                        MISMATCH_DEPENDENCY_SOURCE
                    },
                )
            }))
        })
        .with_native_programs(move |name, parts| {
            Ok((name == "./dep.mjs"
                && parts
                    == [
                        "unspecialized",
                        quench_runtime::STATIC_MODULE_GOAL,
                        MISMATCH_DEPENDENCY_SOURCE,
                    ])
            .then(|| dependency.clone()))
        })
}

fn assert_no_entry_effects(runtime: &mut Runtime<TestHost>) {
    let global = runtime.global_root().unwrap();
    for name in ["harnessRan", "entryRan", "depRan"] {
        let key = runtime.string_rooted(name);
        let value = runtime.get_property_rooted(global, key).unwrap();
        assert_eq!(runtime.rooted_value(value), Some(Value::UNDEFINED));
    }
}

#[test]
fn native_graph_rejects_conflicting_module_tables_before_harness_or_entry_effects() {
    let mut compiler = quench_runtime::NativeJsCompiler::new(false);
    let harness = compiler
        .compile_script(
            "globalThis.harnessRan = true;",
            "harness.js",
            Default::default(),
        )
        .unwrap();
    let entry = compiler
        .compile_module("globalThis.entryRan = true;", "entry.mjs")
        .unwrap();
    let dependency = compiler
        .compile_module("globalThis.depRan = true; export {};", "dep.mjs")
        .unwrap();
    let entry =
        quench_runtime::NativeJsProgram::compile_eager(compiler.finish(entry).unwrap()).unwrap();
    let dependency = quench_runtime::NativeJsProgram::compile_eager(dependency).unwrap();
    let harness = quench_runtime::NativeJsProgram::compile_eager(harness).unwrap();
    for (modules, message) in [
        (vec![entry.clone()], "duplicates the entry module"),
        (
            vec![dependency.clone(), dependency],
            "duplicate native module identity",
        ),
        (vec![harness.clone()], "wrong parse goal"),
    ] {
        let mut runtime = Runtime::new(TestHost::default());
        runtime.set_execution_mode(quench_runtime::ExecutionMode::NativeOnly);
        let error = runtime
            .execute_native_module_graph(std::slice::from_ref(&harness), &modules, &entry)
            .unwrap_err();
        assert!(error.to_string().contains(message), "{error}");
        assert_no_entry_effects(&mut runtime);
    }
}
