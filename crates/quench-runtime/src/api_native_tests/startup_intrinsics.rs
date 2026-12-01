//! Native API tests: startup intrinsics.

use super::*;

#[test]
fn intrinsic_json_serialization_preserves_hooks_exceptions_and_scoped_roots() {
    let (mut runtime, program, _) = initialized(
        r#"
var marker={tag:'original'},calls=[];
var object={toJSON(key){calls.push(key);return {get value(){collectJSON();return 7}}}};
var throwing={toJSON(){collectJSON();throw marker}};
JSON.stringify=()=>{throw 'public alias'};
"#,
    );
    let global = runtime.global_root().unwrap();
    let object = property(&mut runtime, global, "object");
    let throwing = property(&mut runtime, global, "throwing");
    let marker = property(&mut runtime, global, "marker");
    let serialized;
    {
        let mut context = NativeContext::new(&mut runtime.vm);
        serialized = context.stringify_json_rooted(object).unwrap();
        assert_eq!(
            context.string_text(serialized).unwrap().as_deref(),
            Some("{\"value\":7}")
        );
        let error = context.stringify_json_rooted(throwing).unwrap_err();
        assert_eq!(
            context.rooted_value(error.exception.unwrap()),
            context.rooted_value(marker)
        );
        assert_eq!(error.error.thrown_value(), context.rooted_value(marker));
        context.release_root(error.exception.unwrap());
        let undefined = context.undefined();
        let output = context.stringify_json_rooted(undefined).unwrap();
        assert!(context.rooted_value(output).unwrap().is_undefined());
    }
    assert!(!runtime.root_is_live(serialized));
    runtime.collect(&program).unwrap();
    assert!(runtime.root_is_live(marker));
}

pub(super) fn restart_intrinsics_host() -> TestHost {
    TestHost::default().with_install(|context: &mut NativeContext<'_>| {
        context.with_startup_intrinsics(|context| {
            context.evaluate_script_rooted(
                "Array.bootstrapRealmMarker = { fresh: true };",
                "restart-intrinsics-bootstrap.js",
            )
        })?;
        context.seal_startup_intrinsics();
        Ok(())
    })
}

#[test]
fn startup_intrinsics_are_reset_before_a_replacement_realm_bootstraps() {
    let source = "if (!Array.bootstrapRealmMarker.fresh) throw new Error('stale bootstrap'); Array.bootstrapRealmMarker.fresh = false;";
    for program in [
        Engine::compile(crate::ExecutionRequest {
            source,
            name: "restart-intrinsics.js",
            kind: crate::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize(source, "restart-intrinsics.js").unwrap(),
    ] {
        let mut runtime = Runtime::new(restart_intrinsics_host());
        for _ in 0..2 {
            runtime.execute(&program).unwrap();
        }
    }
}

pub(super) fn snapshot_metadata_host() -> TestHost {
    TestHost::default()
        .with_natives(crate::host_functions![global "nativeSnapshotMetadata" (1) => native_snapshot_metadata, global "nativeCollectionPreview" (1) => native_collection_preview])
        .with_install(|context: &mut NativeContext<'_>| { context.seal_startup_intrinsics(); Ok(()) })
}

#[test]
fn startup_captured_slots_preserve_deleted_keys_accessors_and_original_values_after_restore() {
    let source = r#"
        Object.defineProperty(holder, 'first', { get() { throw Error('replacement getter ran'); } });
        delete holder.tail; holder.tail = 99;
        Object.defineProperty(holder, 'access', { value: 77 });
        const values = capturedSlots(holder);
        if (JSON.stringify(values) !== '[true,3,true,2,false,null,false,null,false,null,true,null]') throw Error('captured slots changed');
    "#;
    for mode in [
        crate::ExecutionMode::Interpreted,
        crate::ExecutionMode::Compiled,
    ] {
        let program = Engine::specialize(source, "captured-slots.js").unwrap();
        let mut runtime = Runtime::new(captured_slots_host());
        runtime.set_execution_mode(mode);
        runtime.execute(&program).unwrap();
        let mut builder = Runtime::new(captured_slots_host());
        let bytes = builder.build_snapshot(&program, |_, _| Ok(())).unwrap();
        let mut restored = Runtime::new(captured_slots_host());
        restored.set_execution_mode(mode);
        restored
            .restore_snapshot(std::rc::Rc::new(bytes), &program, |_, _| Ok(()))
            .unwrap();
        restored.execute_restored(&program).unwrap();
    }
}

#[test]
fn native_bootstrap_names_and_proxy_targets_survive_mutation_revocation_and_collection() {
    let source = r#"
      delete globalThis.Object;globalThis.AddedAfterBootstrap=function AddedAfterBootstrap(){};
      let traps=0;
      const target={marker:42};
      const handler={get(){traps++;throw Error('introspection invoked get');},ownKeys(){traps++;throw Error('introspection invoked ownKeys');}};
      const pair=Proxy.revocable(target,handler);
      const info=nativeSnapshotMetadata(pair.proxy);
      if(info[0]!==true||info[1]!==false||info[2]!==target||info[3]!==target||info[4]!==handler||traps!==0)throw Error('snapshot or proxy slots changed');
      pair.revoke();const revoked=nativeSnapshotMetadata(pair.proxy);if(revoked[2]!==null||revoked[3]!==null||revoked[4]!==null||traps!==0)throw Error('revoked slots changed');
      if(nativeSnapshotMetadata(target)[2]!==undefined)throw Error('ordinary object acquired proxy slots');
      const map=new Map([[1,'a'],[2,'b'],[3,'c']]);const iterator=map.entries();iterator.next();map.delete(2);map.set(4,'d');
      const preview=nativeCollectionPreview(iterator);
      if(preview[1]!==true||preview[0].join(',')!=='3,c,4,d'||iterator.next().value.join(',')!=='3,c')throw Error('preview consumed iterator or ignored live slots');
      const setPreview=nativeCollectionPreview(new Set([42]).entries());
      if(setPreview[1]!==true||setPreview[0].join(',')!=='42,42')throw Error('Set pair preview changed');
      if(nativeCollectionPreview(new Proxy(map,handler))!==undefined||traps!==0)throw Error('preview invoked proxy traps');
      globalThis.previewOwner=new Map([[{key:42},{marker:99}]]);
      const retained=nativeCollectionPreview(previewOwner,true);
      if(previewOwner.size!==0||retained[0][0].key!==42||retained[0][1].marker!==99)throw Error('preview roots lost cleared entries');
    "#;
    for program in [
        Engine::compile(crate::ExecutionRequest {
            source,
            name: "native-snapshot-metadata.js",
            kind: crate::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize(source, "native-snapshot-metadata.js").unwrap(),
    ] {
        Runtime::new(snapshot_metadata_host())
            .execute(&program)
            .unwrap();
    }
}

pub(super) fn bootstrap_reg_exp_host() -> TestHost {
    TestHost::default()
        .with_natives(
            crate::host_functions![global "nativeBootstrapRegExp" (1) => native_bootstrap_regexp],
        )
        .with_install(|context: &mut NativeContext<'_>| {
            context.seal_startup_intrinsics();
            Ok(())
        })
}

pub(super) fn native_bootstrap_regexp(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let missing = context.undefined();
    let fail = context.truthy_rooted(args.first().copied().unwrap_or(missing))?;
    context.with_startup_intrinsics(|context| {
        context.evaluate_script_rooted(
            "/(host)(setup)/.exec('beforehostsetupafter');",
            "host-regexp.js",
        )?;
        context.collect()?;
        context.with_startup_intrinsics(|context| {
            context.evaluate_script_rooted("/(nested)/.exec('nested');", "nested-host-regexp.js")
        })?;
        if fail {
            context.evaluate_script_rooted("throw globalThis.failure;", "failing-host-regexp.js")
        } else {
            Ok(context.undefined())
        }
    })
}

#[test]
fn native_builtin_setup_preserves_regexp_statics_across_nested_gc_and_throw() {
    let source = r#"
      function state(){return [RegExp.input,RegExp.lastMatch,RegExp.lastParen,RegExp.leftContext,RegExp.rightContext,RegExp.$1,RegExp.$2,RegExp.$9]}
      /(left)-(right)/.exec('beforeleft-rightafter');
      RegExp.input='caller assigned input';
      const before=JSON.stringify(state());
      nativeBootstrapRegExp(false);
      if(JSON.stringify(state())!==before)throw Error('builtin setup changed caller match');
      globalThis.failure={marker:42};let caught;
      try{nativeBootstrapRegExp(true)}catch(error){caught=error}
      if(caught!==failure)throw Error('bootstrap throw lost identity');
      if(JSON.stringify(state())!==before)throw Error('failed builtin setup changed caller match');
      /(next)/.exec('next');if(RegExp.$1!=='next')throw Error('later guest match was suppressed');
    "#;
    for program in [
        Engine::compile(crate::ExecutionRequest {
            source,
            name: "native-bootstrap-regexp.js",
            kind: crate::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize(source, "native-bootstrap-regexp.js").unwrap(),
    ] {
        Runtime::new(bootstrap_reg_exp_host())
            .execute(&program)
            .unwrap();
    }
}

pub(super) fn function_metadata_host() -> TestHost {
    TestHost::default()
        .with_natives(
            crate::host_functions![global "metadataCallback" (2) => empty_metadata_callback],
        )
        .with_install(|context: &mut NativeContext<'_>| {
            let global = context.global_root()?;
            let data = context.object_rooted()?;
            for (name, constructor) in [("MetadataCaptured", false), ("MetadataCtor", true)] {
                let function = if constructor {
                    context.host_constructor_with_data(HostFunctionId(0), data)?
                } else {
                    context.host_function_with_data(HostFunctionId(0), data)?
                };
                let key = context.string_rooted(name);
                context.define_data_property_rooted(global, key, function, true, true, true)?;
            }
            let named_constructor = context.host_constructor_named(HostFunctionId(0), "")?;
            let key = context.string_rooted("MetadataAnonymousCtor");
            context.define_data_property_rooted(
                global,
                key,
                named_constructor,
                true,
                true,
                true,
            )?;
            let captured_constructor =
                context.host_constructor_named_with_data(HostFunctionId(0), "", data)?;
            let key = context.string_rooted("MetadataAnonymousCapturedCtor");
            context.define_data_property_rooted(
                global,
                key,
                captured_constructor,
                true,
                true,
                true,
            )?;
            let anonymous = context.host_function_named(HostFunctionId(0), "")?;
            let key = context.string_rooted("MetadataAnonymous");
            context.define_data_property_rooted(global, key, anonymous, true, true, true)?;
            Ok(())
        })
}

pub(super) fn empty_metadata_callback(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    Ok(context.undefined())
}

#[test]
fn native_function_metadata_preserves_standard_key_order_and_constructor_views() {
    let source = r#"
for(const [functionValue,constructor] of [[metadataCallback,false],[MetadataCaptured,false],[MetadataCtor,true],[MetadataAnonymous,false],[MetadataAnonymousCtor,true],[MetadataAnonymousCapturedCtor,true]]) {
 const keys=Reflect.ownKeys(functionValue).join(',');
 if(keys!==(constructor?'length,name,prototype':'length,name'))throw Error(keys);
 if(functionValue.name!==(functionValue===MetadataAnonymous||functionValue===MetadataAnonymousCtor||functionValue===MetadataAnonymousCapturedCtor?'':'metadataCallback')||functionValue.length!==2)throw Error('metadata values');
 for(const name of ['length','name']){
  const d=Object.getOwnPropertyDescriptor(functionValue,name);
  if(d.writable||d.enumerable||!d.configurable)throw Error('metadata attributes');
 }
 if(constructor){if(!(new functionValue() instanceof functionValue))throw Error('constructor view');}
 else{let threw=false;try{new functionValue()}catch(error){threw=error instanceof TypeError}if(!threw)throw Error('callback is constructible');}
}
"#;
    for program in [
        Engine::compile(crate::ExecutionRequest {
            source,
            name: "host-function-metadata.js",
            kind: crate::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize(source, "host-function-metadata.js").unwrap(),
    ] {
        Runtime::new(function_metadata_host())
            .execute(&program)
            .unwrap();
    }
}

pub(super) fn protected_startup_host() -> TestHost {
    TestHost::default()
        .with_natives(crate::host_functions![global "protectedStartup" (1) => protected_startup])
        .with_install(|context: &mut NativeContext<'_>| {
            context.seal_startup_intrinsics();
            Ok(())
        })
}

pub(super) fn protected_startup(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let fail = args
        .first()
        .is_some_and(|arg| context.rooted_value(*arg).and_then(Value::as_bool) == Some(true));
    context.with_startup_intrinsics(|context| {
        let result = context.evaluate_script_rooted(
            "JSON.stringify([[1,2,3].slice(1), [2,3].map(x=>x*2), 'abc'.slice(1), Object.entries({x:1})])",
            "protected-startup-originals.js",
        )?;
        context.collect()?;
        if fail {
            context.evaluate_script_rooted("throw globalThis.protectedMarker", "protected-startup-throw.js")
        } else {
            Ok(result)
        }
    })
}

#[test]
fn startup_intrinsics_restore_frozen_replacements_and_deleted_nonextensible_properties() {
    let source = r#"
const descriptor=Object.getOwnPropertyDescriptor;
const bad=function bad(){throw Error('guest replacement');};
const getter=function getter(){throw Error('guest getter');};
globalThis.protectedMarker={};
Object.defineProperty(Array.prototype,'slice',{value:bad,writable:false,configurable:false});
delete Array.prototype.map;
Object.preventExtensions(Array.prototype);
Object.defineProperty(String.prototype,'slice',{get:getter,configurable:false});
Object.defineProperty(Object,'entries',{value:bad,writable:false,configurable:false});
function check(){
 const a=descriptor(Array.prototype,'slice'),s=descriptor(String.prototype,'slice'),o=descriptor(Object,'entries');
 if(a.value!==bad||a.writable||a.configurable||s.get!==getter||s.configurable||o.value!==bad||o.writable||o.configurable)throw Error('guest descriptor changed');
 if(Object.isExtensible(Array.prototype)||descriptor(Array.prototype,'map')!==undefined)throw Error('guest integrity changed');
}
check();
if(protectedStartup(false)!=='[[2,3],[4,6],"bc",[["x",1]]]')throw Error('startup values changed');
check();
try{protectedStartup(true);throw Error('missing throw');}catch(error){if(error!==protectedMarker)throw error;}
check();
if(protectedStartup(false)!=='[[2,3],[4,6],"bc",[["x",1]]]')throw Error('repeated startup changed');
check();
"#;
    for program in [
        Engine::compile(crate::ExecutionRequest {
            source,
            name: "protected-startup.js",
            kind: crate::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize(source, "protected-startup.js").unwrap(),
    ] {
        Runtime::new(protected_startup_host())
            .execute(&program)
            .unwrap();
    }
}

#[test]
fn function_factories_preserve_original_intrinsic_constructor_and_prototype_identity() {
    let source = r#"
const factories=[()=>function(){},()=>()=>{},()=>async function(){},()=>function*(){},()=>async function*(){}];
for(const factory of factories){
 const first=factory(),prototype=Object.getPrototypeOf(first),C=prototype.constructor;
 const name=Object.getOwnPropertyDescriptor(C,'name'),descriptor=Object.getOwnPropertyDescriptor(prototype,'constructor');
 Object.defineProperty(C,'name',{value:'Changed'+name.value});
 Object.defineProperty(prototype,'constructor',{value:null});
 const second=factory();
 if(Object.getPrototypeOf(second)!==prototype)throw Error('factory prototype follows public constructor');
 for(const value of [first,second]){Object.setPrototypeOf(value,null);if(constructedName(value)!=='Changed'+name.value)throw Error('factory lost original constructor')}
 Object.defineProperty(prototype,'constructor',descriptor);Object.defineProperty(C,'name',name);
}
const asyncPrototype=Object.getPrototypeOf(async function(){}),generatorPrototype=Object.getPrototypeOf(function*(){}),asyncGeneratorPrototype=Object.getPrototypeOf(async function*(){});
globalThis.AsyncFunction={prototype:{fake:true}};globalThis.GeneratorFunction={prototype:{fake:true}};globalThis.AsyncGeneratorFunction={prototype:{fake:true}};
if(Object.getPrototypeOf(async function(){})!==asyncPrototype||Object.getPrototypeOf(function*(){})!==generatorPrototype||Object.getPrototypeOf(async function*(){})!==asyncGeneratorPrototype)throw Error('factory follows mutable globals');
"#;
    for program in [
        Engine::specialize_unspecialized(source, "function-factory-origins.js").unwrap(),
        Engine::specialize(source, "function-factory-origins.js").unwrap(),
    ] {
        Runtime::new(constructor_provenance_host())
            .execute(&program)
            .unwrap();
    }
}

#[test]
fn completed_generator_creation_origin_retains_then_releases_its_function_identity() {
    let source = r#"
var state;
function createIterator(){function* Creator(){};rememberConstructor(Creator);const value=Creator();state={value,next:value.next};Object.setPrototypeOf(value,null);Object.defineProperty(Creator,'name',{value:'Changed'})}
function closeIterator(){state.next.call(state.value);if(constructedName(state.value)!=='Changed')throw Error('lost completed generator origin')}
function dropIterator(){state=null}
"#;
    for program in [
        Engine::specialize_unspecialized(source, "generator-origin-roots.js").unwrap(),
        Engine::specialize(source, "generator-origin-roots.js").unwrap(),
    ] {
        let mut runtime = Runtime::new(constructor_provenance_host());
        runtime.execute(&program).unwrap();
        for (operation, alive) in [
            ("createIterator", true),
            ("closeIterator", true),
            ("dropIterator", false),
        ] {
            let global = runtime.global_root().unwrap();
            let key = runtime.string_rooted(operation);
            let function = runtime.get_property_rooted(global, key).unwrap();
            let result = runtime.call_rooted(function, global, &[]).unwrap();
            for root in [result, function, key, global] {
                assert!(runtime.release_root(root));
            }
            runtime.collect(&program).unwrap();
            let weak = runtime.host_mut().state::<Remembered>().get().unwrap();
            assert_eq!(runtime.host_weak_root_is_live(weak), alive, "{operation}");
        }
    }
}

pub(super) fn boxed_primitive_host() -> TestHost {
    TestHost::default()
        .with_state(Rc::new(Remembered::default()))
        .with_natives(
            crate::host_functions![global "rememberPayload" (1) => remember_boxed_payload],
        )
}

pub(super) fn remember_boxed_payload(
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

#[test]
fn boxed_primitive_internal_values_survive_collection_and_release_with_the_wrapper() {
    let source = r#"
var wrapper;
function createWrapper(){const value=Symbol('payload');rememberPayload(value);wrapper=Object(value);Object.setPrototypeOf(wrapper,null)}
function readWrapper(){const value=Symbol.prototype.valueOf.call(wrapper);if(typeof value!=='symbol'||value.description!=='payload')throw Error('lost wrapper payload')}
function dropWrapper(){wrapper=null}
"#;
    for program in [
        Engine::specialize_unspecialized(source, "boxed-primitive-roots.js").unwrap(),
        Engine::specialize(source, "boxed-primitive-roots.js").unwrap(),
    ] {
        let mut runtime = Runtime::new(boxed_primitive_host());
        runtime.execute(&program).unwrap();
        for (operation, alive) in [
            ("createWrapper", true),
            ("readWrapper", true),
            ("dropWrapper", false),
        ] {
            let global = runtime.global_root().unwrap();
            let key = runtime.string_rooted(operation);
            let function = runtime.get_property_rooted(global, key).unwrap();
            let result = runtime.call_rooted(function, global, &[]).unwrap();
            for root in [result, function, key, global] {
                assert!(runtime.release_root(root));
            }
            runtime.collect(&program).unwrap();
            let payload = runtime.host_mut().state::<Remembered>().get().unwrap();
            assert_eq!(
                runtime.host_weak_root_is_live(payload),
                alive,
                "{operation}"
            );
        }
    }
}
