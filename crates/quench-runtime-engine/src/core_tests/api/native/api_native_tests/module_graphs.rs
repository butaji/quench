//! Native API tests: module graphs.

use super::*;
use crate::ext_traits::*;

/// Requires that the prepared script's secrets, prototypes and error stacks keep each
/// realm's objects apart while the same realm reuses its own secret.
fn assert_prepared_script_objects_are_separate(
    context: &mut NativeContext<'_>,
    left: RootId,
    again: RootId,
    right: RootId,
) -> Result<(), RootedError> {
    let property = |context: &mut NativeContext<'_>, object, name| {
        let key = context.string_rooted(name);
        context.get_property_rooted(object, key)
    };
    let left_secret = property(context, left, "secret")?;
    let same_secret = property(context, again, "secret")?;
    let right_secret = property(context, right, "secret")?;
    assert_eq!(
        context.rooted_value(left_secret),
        context.rooted_value(same_secret)
    );
    assert_ne!(
        context.rooted_value(left_secret),
        context.rooted_value(right_secret)
    );
    for name in ["array", "error"] {
        let left = property(context, left, name)?;
        let right = property(context, right, name)?;
        let left = context.prototype_rooted(left)?;
        let right = context.prototype_rooted(right)?;
        assert_ne!(context.rooted_value(left), context.rooted_value(right));
    }
    for object in [left, right] {
        let error = property(context, object, "error")?;
        let stack = property(context, error, "stack")?;
        assert!(context.to_string(stack)?.contains("prepared-host.js"));
    }
    Ok(())
}

pub(super) fn prepared_script_host(state: Rc<RefCell<PreparedScriptState>>) -> TestHost {
    TestHost::default()
        .with_state(state)
        .with_natives(&[])
        .with_install(|context: &mut NativeContext<'_>| {
            let state = context.host_as::<TestHost>().state::<RefCell<PreparedScriptState>>();
            let first = context.create_realm_rooted()?;
            let second = context.create_realm_rooted()?;
            let old = state.borrow_mut().script.take();
            if let Some(old) = old {
                assert!(!context.prepared_script_is_current(&old));
                assert!(context.evaluate_prepared_script_in_realm_rooted(first, &old).is_err());
                state.borrow_mut().invalidations += 1;
            }
            let prepared = context.prepare_specialized_script_in_realm_with_origin(
                first,
                "(() => { const secret = {}; return function(value) { return { value, secret, array: [], error: new Error('prepared') }; }; })()",
                "prepared-host.js", 0, 0,
            )?;
            assert!(context.prepared_script_is_current(&prepared));
            context.collect()?;
            let left_factory = context.evaluate_prepared_script_in_realm_rooted(first, &prepared)?;
            let right_factory = context.evaluate_prepared_script_in_realm_rooted(second, &prepared)?;
            context.collect()?;
            let undefined = context.undefined();
            let one = context.number(1.0);
            let two = context.number(2.0);
            let left = context.call_rooted(left_factory, undefined, &[one])?;
            let again = context.call_rooted(left_factory, undefined, &[two])?;
            let right = context.call_rooted(right_factory, undefined, &[two])?;
            context.collect()?;
            assert_prepared_script_objects_are_separate(context, left, again, right)?;
            state.borrow_mut().script = Some(prepared);
            Ok(())
        })
}

/// Requires that `error` captured `source` as its line `line` of `same-source-name.js`.
fn assert_captured_source_position(
    context: &mut NativeContext<'_>,
    error: RootId,
    source: &str,
    line: u32,
) -> Result<(), RootedError> {
    let position = context
        .error_source_position_rooted(error)?
        .expect("captured source");
    assert_eq!(position.source_line.as_deref(), Some(source));
    assert_eq!(position.script_name.as_deref(), Some("same-source-name.js"));
    assert_eq!(position.line_number, line);
    assert_eq!(position.column_number, 1);
    Ok(())
}

pub(super) fn error_source_host() -> TestHost {
    TestHost::default()
        .with_natives(&[])
        .with_install(|context: &mut NativeContext<'_>| {
            let first_source = "new Error('first')";
            let second_source = "\nnew Error('second')";
            let global = context.global_root()?;
            let first = context.evaluate_script_in_realm_rooted(
                global,
                first_source,
                "same-source-name.js",
            )?;
            let second = context.evaluate_script_in_realm_rooted(
                global,
                second_source,
                "same-source-name.js",
            )?;
            // The metadata owns immutable source text, not a lookup by a reusable filename
            // or a borrowed Script slot. Collection and later compilation must preserve it.
            context.collect()?;
            assert_captured_source_position(context, first, first_source, 1)?;
            assert_captured_source_position(context, second, second_source.trim_start(), 2)?;
            let eval = context.evaluate_script_rooted("new Error('eval')", "named-eval.js")?;
            context.collect()?;
            let position = context
                .error_source_position_rooted(eval)?
                .expect("captured eval source");
            assert_eq!(position.source_line.as_deref(), Some("new Error('eval')"));
            // An embedding evaluation is a named Script (not eval), so its errors name it.
            assert_eq!(position.script_name.as_deref(), Some("named-eval.js"));
            assert_eq!((position.line_number, position.column_number), (1, 1));
            Ok(())
        })
}

/// Requires that the class from two evaluations of one compiled script yields distinct
/// classes whose instances keep their own private fields.
fn assert_compiled_class_instances_are_fresh(
    context: &mut NativeContext<'_>,
    left: RootId,
    again: RootId,
) -> Result<(), RootedError> {
    let get = |context: &mut NativeContext<'_>, object, name| {
        let key = context.string_rooted(name);
        context.get_property_rooted(object, key)
    };
    let first_class = get(context, left, "Class")?;
    let second_class = get(context, again, "Class")?;
    assert!(!context.strict_equal_rooted(first_class, second_class)?);
    let first_instance = context.construct_rooted(first_class, first_class, &[])?;
    let second_instance = context.construct_rooted(second_class, second_class, &[])?;
    let read = get(context, first_instance, "read")?;
    let one = context.call_rooted(read, first_instance, &[])?;
    assert_eq!(context.rooted_value(one), Some(Value::number(1.0)));
    assert!(context.call_rooted(read, second_instance, &[]).is_err());
    Ok(())
}

pub(super) fn compiled_script_host(state: Rc<RefCell<CompiledScriptStateForTest>>) -> TestHost {
    TestHost::default()
        .with_state(state)
        .with_natives(quench_runtime::host_functions![method "scriptIdentity" (0) => compiled_script_identity])
        .with_install(|context: &mut NativeContext<'_>| {
            let state = context.host_as::<TestHost>().state::<RefCell<CompiledScriptStateForTest>>();
            let previous = state.borrow().script.clone();
            if let Some(script) = previous {
                assert!(!context.compiled_script_is_current(&script));
                let global = context.global_root()?;
                assert!(context.evaluate_compiled_script_in_realm_rooted(global, &script).is_err());
                state.borrow_mut().invalidations += 1;
                return Ok(());
            }
            let first = context.create_realm_rooted()?;
            let second = context.create_realm_rooted()?;
            let script = compile_identity_script(context, first, second)?;
            let left = context.evaluate_compiled_script_in_realm_rooted(first, &script)?;
            let again = context.evaluate_compiled_script_in_realm_rooted(first, &script)?;
            let right = context.evaluate_compiled_script_in_realm_rooted(second, &script)?;
            context.collect()?;
            assert_identity_script_objects(context, left, again, right)?;
            let after = context.evaluate_compiled_script_in_realm_rooted(first, &script)?;
            let old = script_property(context, left, "identity")?;
            let fresh = script_property(context, after, "identity")?;
            assert!(context.strict_equal_rooted(old, fresh)?);
            state.borrow_mut().script = Some(script);
            Ok(())
        })
}

/// Defines `scriptIdentity` in both realms, then compiles the identity probe in `first`.
fn compile_identity_script(
    context: &mut NativeContext<'_>,
    first: RootId,
    second: RootId,
) -> Result<CompiledScript, RootedError> {
    for global in [first, second] {
        let function = context.host_function(HostFunctionId(0))?;
        let key = context.string_rooted("scriptIdentity");
        context.define_data_property_rooted(global, key, function, true, true, true)?;
    }
    let script = context.compile_script_in_realm_with_origin(
        first,
        "({identity:scriptIdentity(), array:[], error:new Error('owned'), template:((x)=>x)`site`, Class:class { #value=1; read(){return this.#value} }})",
        "owned-host-script.js",
        0,
        0,
    )?;
    context.collect()?;
    context.collect()?;
    Ok(script)
}

fn script_property(
    context: &mut NativeContext<'_>,
    object: RootId,
    name: &str,
) -> Result<RootId, RootedError> {
    let key = context.string_rooted(name);
    context.get_property_rooted(object, key)
}

/// Checks the identity probe's objects across two evaluations in `first` and one in `second`.
fn assert_identity_script_objects(
    context: &mut NativeContext<'_>,
    left: RootId,
    again: RootId,
    right: RootId,
) -> Result<(), RootedError> {
    for name in ["identity", "template"] {
        let a = script_property(context, left, name)?;
        let b = script_property(context, again, name)?;
        assert!(context.strict_equal_rooted(a, b)?);
        let c = script_property(context, right, name)?;
        assert_eq!(context.strict_equal_rooted(a, c)?, name == "identity");
    }
    for name in ["array", "error"] {
        let a = script_property(context, left, name)?;
        let b = script_property(context, again, name)?;
        assert!(!context.strict_equal_rooted(a, b)?);
        let c = script_property(context, right, name)?;
        let a = context.prototype_rooted(a)?;
        let c = context.prototype_rooted(c)?;
        assert!(!context.strict_equal_rooted(a, c)?);
    }
    assert_compiled_class_instances_are_fresh(context, left, again)
}

/// Keeps compiled programs in memory, shared by the runtimes of one test.
pub(super) struct EntryCacheHost {
    kept: Rc<RefCell<std::collections::HashMap<(String, Vec<String>), Vec<u8>>>>,
    lines: Rc<RefCell<Vec<String>>>,
}

impl Host for EntryCacheHost {
    // Its tests exercise no lane behaviour (`Host::runs_lane`).
    fn runs_lane(&self) -> bool {
        false
    }
    fn write_line(&mut self, line: &str) {
        self.lines.borrow_mut().push(line.to_owned());
    }
    fn clock_millis(&mut self) -> f64 {
        0.0
    }
    fn kept_compiled_program(
        &mut self,
        name: &str,
        parts: &[&str],
    ) -> Option<quench_runtime::KeptBytes> {
        let key = (
            name.to_owned(),
            parts.iter().map(|part| (*part).to_owned()).collect(),
        );
        self.kept
            .borrow()
            .get(&key)
            .cloned()
            .map(|bytes: Vec<u8>| Rc::new(bytes) as quench_runtime::KeptBytes)
    }
    fn keeps_compiled_programs(&self) -> bool {
        true
    }
    fn keep_compiled_program(&mut self, name: &str, parts: &[&str], bytes: &[u8]) {
        let key = (
            name.to_owned(),
            parts.iter().map(|part| (*part).to_owned()).collect(),
        );
        self.kept.borrow_mut().insert(key, bytes.to_vec());
    }
}

#[test]
fn compiled_entry_is_kept_and_decodes_to_the_same_program() {
    let kept = Rc::new(RefCell::new(std::collections::HashMap::new()));
    let source = "function outer(n){const inner=k=>k*n;return [1,2,3].map(inner).join()}\nprint(`${outer(2)} ${typeof outer} ${outer.toString().length}`);";
    let mut outputs = Vec::new();
    for _ in 0..2 {
        let lines = Rc::new(RefCell::new(Vec::new()));
        let mut runtime = Runtime::new(EntryCacheHost {
            kept: kept.clone(),
            lines: lines.clone(),
        });
        let program = runtime
            .compile_entry(quench_runtime::ExecutionRequest {
                source,
                name: "entry.js",
                kind: quench_runtime::SourceKind::Script,
            })
            .unwrap();
        assert!(
            program.validated.holds(),
            "an entry compiled or decoded here is proven valid"
        );
        runtime.execute(&program).unwrap();
        outputs.push(lines.borrow().clone());
    }
    assert_eq!(
        kept.borrow().len(),
        1,
        "the second runtime decodes the kept entry"
    );
    assert_eq!(outputs[0], outputs[1]);
    assert_eq!(outputs[0], ["2,4,6 function 70"]);
    assert_module_goal_is_a_different_entry(&kept, source);
}

/// Requires that compiling `source` as a module adds a second kept entry beside the script.
fn assert_module_goal_is_a_different_entry(
    kept: &Rc<RefCell<std::collections::HashMap<(String, Vec<String>), Vec<u8>>>>,
    source: &str,
) {
    // A different goal or text is a different entry.
    let lines = Rc::new(RefCell::new(Vec::new()));
    let mut runtime = Runtime::new(EntryCacheHost {
        kept: kept.clone(),
        lines,
    });
    runtime
        .compile_entry(quench_runtime::ExecutionRequest {
            source,
            name: "entry.js",
            kind: quench_runtime::SourceKind::Module,
        })
        .unwrap();
    assert_eq!(kept.borrow().len(), 2);
}

#[test]
fn eager_native_module_keeps_harness_closures_alive_after_owner_drop() {
    let mut compiler = quench_runtime::NativeJsCompiler::new(false);
    let harness = compiler
        .compile_script(
            "const seed = 7; function readSeed() { return seed; }",
            "harness.js",
            Default::default(),
        )
        .unwrap();
    let entry = compiler.compile_module(
        "globalThis.answer = seed + readSeed() + 28; Promise.resolve().then(() => { answer += 1; });",
        "entry.mjs",
    ).unwrap();
    let entry = compiler.finish(entry).unwrap();
    let residual = entry.clone();
    let harness = quench_runtime::NativeJsProgram::compile_eager(harness).unwrap();
    let native = quench_runtime::NativeJsProgram::compile_eager(entry).unwrap();
    let mut runtime = Runtime::new(TestHost::default());
    runtime.set_execution_mode(quench_runtime::ExecutionMode::NativeOnly);
    runtime
        .execute_native_after_scripts(&[harness], &native)
        .unwrap();
    drop(native);
    runtime.collect(&residual).unwrap();
    let global = runtime.global_root().unwrap();
    let key = runtime.string_rooted("answer");
    let answer = runtime.get_property_rooted(global, key).unwrap();
    assert_eq!(
        runtime.rooted_value(answer).unwrap().as_number(),
        Some(43.0)
    );
    let key = runtime.string_rooted("readSeed");
    let read = runtime.get_property_rooted(global, key).unwrap();
    let receiver = runtime.root(Value::UNDEFINED);
    let result = runtime.call_rooted(read, receiver, &[]).unwrap();
    assert_eq!(runtime.rooted_value(result).unwrap().as_number(), Some(7.0));
}

#[test]
fn strict_unresolvable_reference_defers_putvalue_error_until_after_rhs() {
    let source = r#""use strict";
const effects = [];
try { absentReference = (() => { effects.push("rhs"); throw new RangeError("rhs"); })(); throw Error("missing RHS error"); }
catch (error) { if (!(error instanceof RangeError)) throw error; }
try { absentReference = (effects.push("create"), Object.defineProperty(globalThis, "absentReference", { value: 3, configurable: true, writable: true }), 9); throw Error("missing captured reference error"); }
catch (error) { if (!(error instanceof ReferenceError)) throw error; }
if (globalThis.absentReference !== 3) throw Error("RHS property creation was not preserved");
delete globalThis.absentReference;
try { absentReference = (effects.push("plain"), 1); throw Error("missing reference error"); }
catch (error) { if (!(error instanceof ReferenceError)) throw error; }
try { absentReference += (effects.push("compound"), 1); throw Error("missing compound error"); }
catch (error) { if (!(error instanceof ReferenceError)) throw error; }
try { absentReference ||= (effects.push("logical"), 1); throw Error("missing logical error"); }
catch (error) { if (!(error instanceof ReferenceError)) throw error; }
if (effects.join(",") !== "rhs,create,plain") throw Error(effects.join(","));
"#;
    let program = Engine::specialize_unspecialized(source, "strict-reference-order.js").unwrap();
    let modes = [
        quench_runtime::ExecutionMode::Interpreted,
        quench_runtime::ExecutionMode::Compiled,
    ]
    .into_iter();
    let modes = modes.chain([quench_runtime::ExecutionMode::NativeOnly]);
    for mode in modes {
        let mut runtime = Runtime::new(TestHost::default());
        runtime.set_execution_mode(mode);
        if mode == quench_runtime::ExecutionMode::NativeOnly {
            let native = quench_runtime::NativeJsProgram::compile_eager(program.clone()).unwrap();
            runtime.execute_native(&native).unwrap();
        } else {
            runtime.execute(&program).unwrap();
        }
    }
}

/// Requires that the native module of `program` places code for each of its functions.
// Rewritten from "more definitions than functions": per-region definitions are deleted; an AOT
// image places one compiled base body (`NativeFunction::Code`) per function (`aot_image::object`).
fn assert_native_regions_lower_to_definitions(program: &quench_runtime::ResidualProgram) {
    let module = crate::native_object::lower_native_js_module(program, "native_regions").unwrap();
    let placed = module
        .functions
        .iter()
        .filter(|function| matches!(function, crate::native_object::NativeFunction::Code(_)))
        .count();
    assert!(
        placed >= program.function_count(),
        "placed {placed} of {} functions",
        program.function_count()
    );
    crate::native_object::emit_native_module("native_regions", module.functions, module.data)
        .unwrap();
}

const NATIVE_REGIONS_SOURCE: &str = r#"
        globalThis.answer = 0;
        function grow(n) {
            let sum = 0;
            for (let i = 0; i < n; i++) {
                try { if (i === 3) throw i; sum += i; }
                catch (error) { sum += error * 2; }
                finally { sum += 1; }
            }
            return () => sum;
        }
        globalThis.saved = grow(8);
        answer = saved();
        Promise.resolve().then(() => { answer += 1; });
"#;

#[test]
fn native_regions_preserve_cross_region_calls_backedges_exceptions_jobs_and_owners() {
    let program =
        Engine::specialize_unspecialized(NATIVE_REGIONS_SOURCE, "native-regions.js").unwrap();
    assert_native_regions_lower_to_definitions(&program);
    let native = quench_runtime::NativeJsProgram::compile_eager(program.clone()).unwrap();
    let mut runtime = Runtime::new(TestHost::default());
    runtime.set_execution_mode(quench_runtime::ExecutionMode::NativeOnly);
    runtime.execute_native(&native).unwrap();
    drop(native);
    runtime.collect(&program).unwrap();
    let global = runtime.global_root().unwrap();
    let key = runtime.string_rooted("answer");
    let answer = runtime.get_property_rooted(global, key).unwrap();
    assert_eq!(
        runtime.rooted_value(answer).unwrap().as_number(),
        Some(40.0)
    );
    let key = runtime.string_rooted("saved");
    let saved = runtime.get_property_rooted(global, key).unwrap();
    let receiver = runtime.root(Value::UNDEFINED);
    let value = runtime.call_rooted(saved, receiver, &[]).unwrap();
    assert_eq!(runtime.rooted_value(value).unwrap().as_number(), Some(39.0));
    assert_eq!(runtime.native_execution_rejections(), 0);
}
