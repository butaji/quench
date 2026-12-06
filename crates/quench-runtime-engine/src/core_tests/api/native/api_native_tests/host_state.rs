//! Native API tests: host state.

use super::*;
use crate::ext_traits::*;

pub(super) struct SplitHost(pub(super) Rc<std::cell::Cell<usize>>);

#[test]
fn split_host_catalog_preserves_descriptors_and_dispatch_indices() {
    let source = "if (catalogProbe.name !== 'catalogProbe' || catalogProbe.length !== 2 || typeof hidden !== 'undefined') throw new Error('descriptor'); if (catalogProbe(1, 2) !== 42) throw new Error('dispatch');";
    for compile in [Engine::specialize, Engine::specialize_unspecialized] {
        let program = compile(source, "split-host-catalog.js").unwrap();
        let calls = Rc::new(std::cell::Cell::new(0));
        let mut runtime = Runtime::new(SplitHost(calls.clone()));
        runtime.execute(&program).unwrap();
        assert_eq!(calls.get(), 1);
        {
            let native = quench_runtime::NativeJsProgram::compile_eager(program).unwrap();
            let calls = Rc::new(std::cell::Cell::new(0));
            let mut runtime = Runtime::new(SplitHost(calls.clone()));
            runtime.set_execution_mode(quench_runtime::ExecutionMode::NativeOnly);
            runtime.execute_native(&native).unwrap();
            assert_eq!(calls.get(), 1);
            assert_eq!(runtime.native_execution_rejections(), 0);
        }
    }
}

pub(super) const TRAP: HostFunctionId = HostFunctionId(4);

#[derive(Clone, Copy, Default)]
pub(super) enum Initialization {
    #[default]
    Install,
    Throw,
    Foreign(RootId),
    Trap,
    Unrooted(Value),
}

#[derive(Default)]
pub(super) struct InitializerState {
    pub(super) mode: Initialization,
    pub(super) scoped: Vec<RootId>,
}

pub(super) fn initializing_host(state: Rc<RefCell<InitializerState>>) -> TestHost {
    TestHost::default()
        .with_state(state)
        .with_install(|context: &mut NativeContext<'_>| {
            let object = context.object_rooted()?;
            let global = context.global_root()?;
            let key = context.string_rooted("installed");
            let state = context
                .host_as::<TestHost>()
                .state::<RefCell<InitializerState>>();
            state.borrow_mut().scoped.extend([object, global, key]);
            context.collect()?;
            let mode = state.borrow().mode;
            match mode {
                Initialization::Install => {
                    assert!(context.set_property_rooted(global, key, object, global)?);
                    context.collect()
                }
                Initialization::Throw => {
                    let error = context.throw(object);
                    state.borrow_mut().scoped.extend(error.exception);
                    context.collect()?;
                    Err(error)
                }
                Initialization::Foreign(root) => {
                    let mut error = RootedError::host("foreign initializer exception");
                    error.exception = Some(root);
                    Err(error)
                }
                Initialization::Trap => typed_trap(context, global, &[]).map(drop),
                Initialization::Unrooted(value) => Err(RootedError {
                    error: JsError::thrown(value, "unrooted initializer exception".into()),
                    exception: None,
                }),
            }
        })
}

#[test]
fn host_initialization_scopes_objects_and_validates_exceptions_before_guest_execution() {
    let host = initializing_host(Rc::default());
    let mut runtime = Runtime::new(host.clone());
    let program = Engine::specialize("var reached = installed;", "host-initialization.js").unwrap();
    assert_successful_initializations(&mut runtime, &host, &program);
    host.state::<RefCell<InitializerState>>().borrow_mut().mode = Initialization::Throw;
    let error = runtime.execute(&program).unwrap_err();
    let exception = runtime.root(error.thrown_value().unwrap());
    runtime.collect(&program).unwrap();
    assert!(runtime.root_is_live(exception));
    for root in &host.state::<RefCell<InitializerState>>().borrow().scoped {
        assert!(!runtime.root_is_live(*root));
    }
    let global = runtime.global_root().unwrap();
    let key = runtime.string_rooted("reached");
    let result = runtime.get_property_rooted(global, key).unwrap();
    assert!(runtime.rooted_value(result).unwrap().is_undefined());
    let mut other = Runtime::new(state_host(Rc::default()));
    let foreign = other.root(Value::number(1.0));
    host.state::<RefCell<InitializerState>>().borrow_mut().mode = Initialization::Foreign(foreign);
    let error = runtime.execute(&program).unwrap_err();
    assert_eq!(error.to_string(), "released or foreign embedding root");
    assert!(error.thrown_value().is_none());
    for root in &host.state::<RefCell<InitializerState>>().borrow().scoped {
        assert!(!runtime.root_is_live(*root));
    }
    host.state::<RefCell<InitializerState>>().borrow_mut().mode = Initialization::Trap;
    let error = runtime.execute(&program).unwrap_err();
    assert_eq!(
        error.wasm_trap(),
        Some(quench_runtime::WasmTrap::Unreachable)
    );
    host.state::<RefCell<InitializerState>>().borrow_mut().mode =
        Initialization::Unrooted(other.rooted_value(foreign).unwrap());
    let error = runtime.execute(&program).unwrap_err();
    assert!(error.thrown_value().is_none());
    assert_eq!(error.to_string(), "unrooted initializer exception");
}

/// Runs the initializer twice and checks each run's scoped handles are released after collection.
fn assert_successful_initializations(
    runtime: &mut Runtime<TestHost>,
    host: &TestHost,
    program: &ResidualProgram,
) {
    for _ in 0..2 {
        runtime.execute(program).unwrap();
        let global = runtime.global_root().unwrap();
        let key = runtime.string_rooted("reached");
        let result = runtime.get_property_rooted(global, key).unwrap();
        let initialized = runtime.string_rooted("installed");
        let object = runtime.get_property_rooted(global, initialized).unwrap();
        runtime.collect(program).unwrap();
        assert_eq!(runtime.rooted_value(result), runtime.rooted_value(object));
        for root in &host.state::<RefCell<InitializerState>>().borrow().scoped {
            assert!(!runtime.root_is_live(*root));
        }
    }
}

#[derive(Default)]
pub(super) struct State {
    pub(super) borrowed: Vec<RootId>,
    pub(super) retained: Vec<RootId>,
    pub(super) invalid_result: Option<RootId>,
    pub(super) invalid_exception: bool,
    pub(super) calls: usize,
}

pub(super) fn state_host(state: Rc<RefCell<State>>) -> TestHost {
    TestHost::default()
        .with_state(state)
        .with_natives(quench_runtime::host_functions![
            #[cfg(not(any()))]
            global "echo" (1) => echo,
            #[cfg(any())]
            method "unavailable" (0) => unavailable_platform::callback,
            method "reenter" (1) => reenter,
            method "reject" (1) => reject,
            method "escaped" (0) => escaped,
            method "trap" (0) => typed_trap,
            method "construct" (2) => construct,
            method "compare" (2) => compare,
            global "collectJSON" (0) => collect_json,
        ])
}

pub(super) fn typed_trap(
    _: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    Err(RootedError {
        error: JsError::wasm_trap_error(quench_runtime::WasmTrap::Unreachable),
        exception: None,
    })
}

pub(super) fn initialized(source: &str) -> (Runtime<TestHost>, ResidualProgram, TestHost) {
    let host = state_host(Rc::default());
    let mut runtime = Runtime::new(host.clone());
    let program = Engine::specialize(source, "native-host.js").unwrap();
    runtime.execute(&program).unwrap();
    (runtime, program, host)
}

pub(super) fn property(runtime: &mut Runtime<TestHost>, object: RootId, name: &str) -> RootId {
    let key = runtime.string_rooted(name);
    let result = runtime.get_property_rooted(object, key).unwrap();
    assert!(runtime.release_root(key));
    result
}

#[derive(Default)]
pub(super) struct PreparedScriptState {
    pub(super) script: Option<PreparedScript>,
    pub(super) invalidations: usize,
}

#[derive(Default)]
pub(super) struct CompiledScriptStateForTest {
    pub(super) script: Option<CompiledScript>,
    pub(super) invalidations: usize,
}

pub(super) fn compiled_script_identity(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let frame = context
        .source_stack_frames(1)
        .pop()
        .expect("actual Script activation");
    assert_eq!(frame.script_name, "owned-host-script.js");
    assert!(!frame.is_eval);
    Ok(context.number(frame.script_id as f64))
}

#[test]
fn compiled_host_scripts_keep_source_identity_and_own_separate_realm_execution_state() {
    for program in [
        Engine::specialize_unspecialized("void 0", "owned-entry.js").unwrap(),
        Engine::specialize("void 0", "owned-entry.js").unwrap(),
    ] {
        let state = Rc::new(RefCell::new(CompiledScriptStateForTest::default()));
        let mut runtime = Runtime::new(compiled_script_host(state.clone()));
        runtime.execute(&program).unwrap();
        runtime.execute(&program).unwrap();
        let mut foreign = Runtime::new(compiled_script_host(state.clone()));
        foreign.execute(&program).unwrap();
        assert_eq!(state.borrow().invalidations, 2);
    }
}

pub(super) fn identity_host() -> TestHost {
    TestHost::default()
        .with_natives(quench_runtime::host_functions![method "identity" (1) => identity])
        .with_install(|context: &mut NativeContext<'_>| {
            let operation = context.host_function(HostFunctionId(0))?;
            let global = context.global_root()?;
            let key = context.string_rooted("identity");
            assert!(context.set_property_rooted(global, key, operation, global)?);
            Ok(())
        })
}

pub(super) fn identity(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    Ok(args.first().copied().unwrap_or_else(|| context.undefined()))
}

/// `nativeCopyProperty(source, key, target, targetKey)`: whether [[GetOwnProperty]] found the
/// property, after defining it on `target` from the fields it reported.
pub(super) fn native_copy_property(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let [source, key, target, target_key] = args else {
        unreachable!("four arguments")
    };
    let Some(fields) = context.own_property_fields_rooted(*source, *key)? else {
        return Ok(context.boolean(false));
    };
    context.collect()?;
    let defined = context.define_property_fields_rooted(*target, *target_key, fields)?;
    Ok(context.boolean(defined))
}

#[test]
fn native_descriptor_fields_match_get_own_property_and_define_property() {
    let source = r#"
      const same=(a,b)=>JSON.stringify(a)===JSON.stringify(b)&&(a===undefined||(a.get===b.get&&a.set===b.set&&Object.is(a.value,b.value)));
      const symbol=Symbol('s');
      const source={plain:1,[symbol]:2,get g(){return 3},set s(v){}};
      Object.defineProperty(source,'fixed',{value:4,writable:false,enumerable:false,configurable:false});
      const target={};
      for(const key of Reflect.ownKeys(source)){
        if(!nativeCopyProperty(source,key,target,key))throw Error('copy failed');
        if(!same(Object.getOwnPropertyDescriptor(source,key),Object.getOwnPropertyDescriptor(target,key)))throw Error('descriptor differs');
      }
      if(nativeCopyProperty(source,'missing',target,'missing')||'missing' in target)throw Error('missing property');
      const traps=[];
      const proxy=new Proxy({p:5},{getOwnPropertyDescriptor(t,k){traps.push(k);return Reflect.getOwnPropertyDescriptor(t,k)}});
      if(!nativeCopyProperty(proxy,'p',target,'fromProxy')||traps.join()!=='p'||target.fromProxy!==5)throw Error('proxy trap');
      if(!nativeDefineValue(target,'fresh',6))throw Error('fresh value');
      if(!same(Object.getOwnPropertyDescriptor(target,'fresh'),{value:6,writable:false,enumerable:false,configurable:false}))throw Error('absent fields default');
      Object.defineProperty(target,'kept',{value:7,writable:true,enumerable:true,configurable:true});
      nativeDefineValue(target,'kept',8);
      if(!same(Object.getOwnPropertyDescriptor(target,'kept'),{value:8,writable:true,enumerable:true,configurable:true}))throw Error('absent fields keep');
      if(nativeDefineValue(target,'fixed',9)||target.fixed!==4)throw Error('rejected redefinition');
      let caught;try{nativeDefineMixed(target,'mixed')}catch(error){caught=error}
      if(!(caught instanceof TypeError))throw Error('mixed fields');
    "#;
    for program in [
        Engine::compile(quench_runtime::ExecutionRequest {
            source,
            name: "native-descriptor-fields.js",
            kind: quench_runtime::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize(source, "native-descriptor-fields.js").unwrap(),
    ] {
        Runtime::new(descriptor_fields_host())
            .execute(&program)
            .unwrap();
    }
}

const ENTRY: &str = r#"
        import { count, bump } from './barrel.mjs';
        import * as first from './dep.mjs';
        export function seed() { return 41; }
        if (count !== 41) throw Error('initial live binding');
        bump();
        if (count !== 42) throw Error('updated live binding');
        globalThis.savedModuleClosure = () => count;
        import('./dep.mjs').then(second => {
            if (first !== second || second.count !== 42) throw Error('namespace identity');
            globalThis.moduleJobFinished = true;
        });
    "#;
const BARREL: &str = "export { count, bump } from './dep.mjs';";

type GraphEntries = Rc<RefCell<Vec<(String, String, quench_runtime::NativeJsProgram)>>>;

#[test]
fn native_module_graph_shares_cycles_live_bindings_await_and_namespace_identity() {
    for awaited in [false, true] {
        let dependency = format!(
            "import {{ seed }} from './entry.mjs'; export let count = {}seed(); export function bump() {{ count++; }}",
            if awaited { "await " } else { "" },
        );
        let sources = [
            ("./entry.mjs", ENTRY),
            ("./barrel.mjs", BARREL),
            ("./dep.mjs", dependency.as_str()),
        ];
        let (entry, entries) = compile_graph_modules(&sources);
        let host = graph_host(&sources, entries.clone());
        let native = quench_runtime::NativeJsProgram::compile_eager(entry.clone()).unwrap();
        let mut runtime = Runtime::new(host);
        runtime.set_execution_mode(quench_runtime::ExecutionMode::NativeOnly);
        runtime.execute_native(&native).unwrap();
        drop(native);
        entries.borrow_mut().clear();
        runtime.collect(&entry).unwrap();
        let global = runtime.global_root().unwrap();
        let key = runtime.string_rooted("moduleJobFinished");
        let finished = runtime.get_property_rooted(global, key).unwrap();
        assert_eq!(runtime.rooted_value(finished), Some(Value::TRUE));
        let key = runtime.string_rooted("savedModuleClosure");
        let closure = runtime.get_property_rooted(global, key).unwrap();
        let receiver = runtime.root(Value::UNDEFINED);
        let value = runtime.call_rooted(closure, receiver, &[]).unwrap();
        assert_eq!(runtime.rooted_value(value).unwrap().as_number(), Some(42.0));
        assert_eq!(runtime.native_execution_rejections(), 0);
    }
}

/// Compiles the graph's modules under the unspecialized module goal; the first module is the entry.
fn compile_graph_modules(sources: &[(&str, &str)]) -> (ResidualProgram, GraphEntries) {
    let mut compiler = quench_runtime::NativeJsCompiler::new(false);
    let mut programs = sources
        .iter()
        .map(|(name, source)| {
            let key = quench_runtime::NativeSourceKey::new(
                name,
                &["unspecialized", quench_runtime::STATIC_MODULE_GOAL, source],
            )
            .unwrap();
            compiler.compile_source(&key).unwrap()
        })
        .collect::<Vec<_>>();
    let entry = compiler.finish(programs.remove(0)).unwrap();
    let entries = Rc::new(RefCell::new(
        programs
            .into_iter()
            .zip(&sources[1..])
            .map(|(program, (name, source))| {
                (
                    name.to_string(),
                    source.to_string(),
                    quench_runtime::NativeJsProgram::compile_eager(program).unwrap(),
                )
            })
            .collect::<Vec<_>>(),
    ));
    (entry, entries)
}

/// The host that resolves the graph's module sources and serves its compiled dependencies from `entries`.
fn graph_host(sources: &[(&str, &str)], entries: GraphEntries) -> TestHost {
    let module_sources: Vec<_> = sources
        .iter()
        .map(|(name, source)| quench_runtime::ModuleSource::text(*name, *source))
        .collect();
    TestHost::default()
        .with_modules(move |name| {
            Ok(module_sources
                .iter()
                .find(|module| module.name == name)
                .cloned())
        })
        .with_native_programs(move |name, parts| {
            Ok(entries
                .borrow()
                .iter()
                .find(|(candidate, source, _)| {
                    candidate == name
                        && parts
                            == [
                                "unspecialized",
                                quench_runtime::STATIC_MODULE_GOAL,
                                source.as_str(),
                            ]
                })
                .map(|(_, _, native)| native.clone()))
        })
}
