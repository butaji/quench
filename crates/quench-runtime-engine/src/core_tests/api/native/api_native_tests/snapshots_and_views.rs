//! Native API tests: snapshots and views.

use super::*;

#[test]
fn captured_host_environment_survives_scope_drop_collection_and_guest_reentry() {
    let mut runtime = Runtime::new(capturing_host());
    let program = Engine::specialize(
        "function caller() { let callerLocal = 7; return captured(); } var result = caller();",
        "host-capture.js",
    )
    .unwrap();
    runtime.execute(&program).unwrap();
    runtime.collect(&program).unwrap();
    let global = runtime.global_root().unwrap();
    let key = runtime.string_rooted("external");
    let external = runtime.get_property_rooted(global, key).unwrap();
    assert!(runtime.rooted_value(external).is_some());
    let key = runtime.string_rooted("result");
    let data = runtime.get_property_rooted(global, key).unwrap();
    let key = runtime.string_rooted("answer");
    let answer = runtime.get_property_rooted(data, key).unwrap();
    assert_eq!(
        runtime.rooted_value(answer).unwrap().as_number(),
        Some(42.0)
    );
    let key = runtime.string_rooted("captured");
    let operation = runtime.get_property_rooted(global, key).unwrap();
    let receiver = runtime.root(Value::UNDEFINED);
    let again = runtime.call_rooted(operation, receiver, &[]).unwrap();
    assert_eq!(runtime.rooted_value(again), runtime.rooted_value(data));
    runtime.execute(&program).unwrap();
    assert!(!runtime.root_is_live(data));
    assert!(!runtime.root_is_live(operation));
}

#[test]
fn native_comparison_preserves_coercion_exception_roots_through_collection() {
    let (mut runtime, program, host) = initialized(
        "var payload = {}; var input = { [Symbol.toPrimitive]() { throw echo(payload); } };",
    );
    let global = runtime.global_root().unwrap();
    let payload = property(&mut runtime, global, "payload");
    let input = property(&mut runtime, global, "input");
    let primitive = runtime.root(Value::number(f64::NAN));
    let receiver = runtime.root(Value::UNDEFINED);
    let callback = runtime.host_function(COMPARE).unwrap();
    for operands in [[input, primitive], [primitive, input]] {
        let error = runtime
            .call_rooted(callback, receiver, &operands)
            .unwrap_err();
        let exception = error.exception.unwrap();
        runtime.collect(&program).unwrap();
        assert_eq!(
            runtime.rooted_value(exception),
            runtime.rooted_value(payload)
        );
        assert_eq!(runtime.rooted_value(exception), error.error.thrown_value());
        assert!(runtime.release_root(exception));
        for root in &host.state::<RefCell<State>>().borrow().borrowed {
            assert!(!runtime.root_is_live(*root));
        }
    }
}

pub(super) fn collect_json(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    context.collect()?;
    Ok(context.undefined())
}

#[test]
fn native_instanceof_preserves_original_hooks_proxy_effects_and_abrupt_completions() {
    let source = r#"
    function C(){};const object=new C(),marker={},log=[];
    if(!nativeInstanceOf(object,C)||nativeInstanceOf({},C)||nativeInstanceOf(null,C))throw Error('ordinary membership');
    const constructor={get [Symbol.hasInstance](){log.push('get');return function(value){log.push(this===constructor,value===object);return marker;};}};
    if(!nativeInstanceOf(object,constructor)||JSON.stringify(log)!=='["get",true,true]')throw Error('original hook');
    const proxy=new Proxy(object,{getPrototypeOf(){throw marker;}});
    try{nativeInstanceOf(proxy,C);throw Error('missing proxy error');}catch(error){if(error!==marker)throw error;}
    try{nativeInstanceOf(object,{[Symbol.hasInstance](){throw marker;}});throw Error('missing hook error');}catch(error){if(error!==marker)throw error;}
    for(const constructor of [null,{}, {[Symbol.hasInstance]:1}]){try{nativeInstanceOf(object,constructor);throw Error('missing type error');}catch(error){if(!(error instanceof TypeError))throw error;}}
    "#;
    for program in [
        Engine::compile(quench_runtime::ExecutionRequest {
            source,
            name: "native-instanceof.js",
            kind: quench_runtime::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize(source, "native-instanceof.js").unwrap(),
    ] {
        Runtime::new(instance_of_host()).execute(&program).unwrap();
    }
}

#[test]
fn native_call_stack_source_names_follow_original_compiler_metadata_after_collection() {
    let source = r#"
    function inner(){return nativeCallerSources();}function outer(){return inner();}
    const names=outer();if(names.length===0||names.some(name=>name!=='native-caller-sources.js'))throw Error('caller metadata changed');
    const dynamic=nativeDynamicCaller();if(dynamic[0]!=='dynamic-caller-source.js'||!dynamic.includes('native-caller-sources.js'))throw Error('dynamic caller metadata changed');
    "#;
    for program in [
        Engine::compile(quench_runtime::ExecutionRequest {
            source,
            name: "native-caller-sources.js",
            kind: quench_runtime::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize(source, "native-caller-sources.js").unwrap(),
    ] {
        Runtime::new(caller_sources_host())
            .execute(&program)
            .unwrap();
    }
}

pub(super) fn captured_slots_host() -> TestHost {
    TestHost::default()
        .with_natives(quench_runtime::host_functions![global "capturedSlots" (1) => captured_slots])
        .with_install(|context: &mut NativeContext<'_>| {
            context.evaluate_script_rooted(r#"
                globalThis.holder = { gone: 0, first: 1, tail: 2, void: undefined };
                delete holder.gone;
                Object.defineProperty(holder, 'first', { value: 3 });
                Object.defineProperty(holder, 'access', { get() { throw Error('captured getter ran'); }, configurable: true });
            "#, "captured-slots-bootstrap.js")?;
            context.seal_startup_intrinsics();
            Ok(())
        })
}

pub(super) fn captured_slots(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    context.collect()?;
    let mut values = Vec::new();
    for name in ["first", "tail", "gone", "access", "absent", "void"] {
        let captured = context.startup_data_property_rooted(args[0], name);
        values.push(context.boolean(captured.is_some()));
        values.push(captured.unwrap_or_else(|| context.undefined()));
    }
    context.array_rooted(&values)
}

pub(super) fn native_collection_preview(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = args.first().copied().unwrap_or_else(|| context.undefined());
    let Some(preview) = context.collection_preview_rooted(value)? else {
        return Ok(context.undefined());
    };
    if args.len() > 1 {
        context.evaluate_script_rooted("previewOwner.clear()", "clear-preview-owner.js")?;
    }
    context.collect()?;
    let values = context.array_rooted(&preview.entries)?;
    let pairs = context.boolean(preview.is_key_value);
    context.array_rooted(&[values, pairs])
}

pub(super) fn native_snapshot_metadata(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = args.first().copied().unwrap_or_else(|| context.undefined());
    let target = context
        .proxy_target_rooted(value)?
        .unwrap_or_else(|| context.undefined());
    let (detail_target, handler) = context
        .proxy_details_rooted(value)?
        .unwrap_or_else(|| (context.undefined(), context.undefined()));
    context.collect()?;
    let object = context.boolean(context.has_startup_global_name("Object"));
    let added = context.boolean(context.has_startup_global_name("AddedAfterBootstrap"));
    context.array_rooted(&[object, added, target, detail_target, handler])
}

pub(super) fn bounded_view_host() -> TestHost {
    TestHost::default().with_natives(
        quench_runtime::host_functions![global "nativeBoundedView" (1) => native_bounded_view],
    )
}

pub(super) fn native_bounded_view(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = args.first().copied().unwrap_or_else(|| context.undefined());
    let keys = context.own_non_index_keys_rooted(value, false)?;
    context.collect()?;
    let bytes = context
        .bytes_prefix_rooted(value, 2)
        .ok_or_else(|| RootedError::host("buffer bytes missing"))?;
    let bytes = context.uint8_array_rooted(&bytes)?;
    let keys = context.array_rooted(&keys)?;
    context.array_rooted(&[bytes, keys])
}

#[test]
fn native_bounded_byte_snapshots_and_non_index_keys_preserve_views_and_gc_roots() {
    let source = r#"
      const ab=new Uint8Array([1,2,3,4]).buffer,view=new Uint8Array(ab,1,3),symbol=Symbol('key');view.extra=1;view[symbol]=2;Object.defineProperty(view,'hidden',{value:3});
      const result=nativeBoundedView(view);
      if(result[0].join()!=='2,3'||result[1].length!==3||result[1][0]!=='extra'||result[1][1]!=='hidden'||result[1][2]!==symbol)throw Error('view bytes or keys changed');
      if(nativeBoundedView(ab)[0].join()!=='1,2')throw Error('backing prefix changed');
      if(nativeBoundedView(new DataView(ab,2,2))[0].join()!=='3,4')throw Error('DataView prefix changed');
    "#;
    for program in [
        Engine::compile(quench_runtime::ExecutionRequest {
            source,
            name: "native-bounded-view.js",
            kind: quench_runtime::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize(source, "native-bounded-view.js").unwrap(),
    ] {
        Runtime::new(bounded_view_host()).execute(&program).unwrap();
    }
}

pub(super) fn non_index_key_host() -> TestHost {
    TestHost::default().with_natives(
        quench_runtime::host_functions![global "nativeNonIndexKeys" (2) => native_non_index_keys],
    )
}

pub(super) fn native_non_index_keys(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let enumerable = context.truthy_rooted(args[1])?;
    let keys = context.own_non_index_keys_rooted(args[0], enumerable)?;
    context.collect()?;
    context.array_rooted(&keys)
}

#[test]
fn native_non_index_keys_keep_array_length_order_descriptors_symbols_and_proxy_semantics() {
    let source = r#"
      const symbol=Symbol('extra');
      for(const array of [[1,2],new Array(4096)]) {
        array.extra=3;Object.defineProperty(array,'hidden',{value:4});array[symbol]=5;
        for(const value of [array,new Proxy(array,{})]) {
          const all=nativeNonIndexKeys(value,false),visible=nativeNonIndexKeys(value,true);
          if(all.length!==4||all[0]!=='length'||all[1]!=='extra'||all[2]!=='hidden'||all[3]!==symbol)throw Error('non-index own-key order');
          if(visible.length!==2||visible[0]!=='extra'||visible[1]!==symbol)throw Error('non-index enumerable filter');
        }
      }
      const object={length:7,'0':1,extra:2};
      if(nativeNonIndexKeys(object,false).join()!=='length,extra')throw Error('ordinary length key');
      const view=new Uint8Array(4096);view.extra=1;
      if(nativeNonIndexKeys(view,false).join()!=='extra')throw Error('view indices expanded');
    "#;
    for program in [
        Engine::compile(quench_runtime::ExecutionRequest {
            source,
            name: "native-non-index-keys.js",
            kind: quench_runtime::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize(source, "native-non-index-keys.js").unwrap(),
    ] {
        Runtime::new(non_index_key_host())
            .execute(&program)
            .unwrap();
    }
}

pub(super) fn promise_slots_host() -> TestHost {
    TestHost::default()
        .with_natives(quench_runtime::host_functions![global "promiseSlots" (1) => promise_slots])
}

pub(super) fn promise_slots(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let snapshot = context.promise_snapshot_rooted(args[0])?;
    context.collect()?;
    let result = match snapshot {
        Some(PromiseSnapshot::Pending) => context.string_rooted("pending"),
        Some(PromiseSnapshot::Fulfilled(value) | PromiseSnapshot::Rejected(value)) => value,
        None => context.undefined(),
    };
    if snapshot.is_some() {
        context.mark_promise_handled_rooted(args[0])?;
    }
    Ok(result)
}

#[test]
fn native_promise_slots_preserve_identity_without_observation_or_guest_hooks() {
    let source = r#"
      let ran=false; const value={answer:42};
      const pending=new Promise(()=>{}), fulfilled=Promise.resolve(value), rejected=Promise.reject(value);
      for(const p of [pending,fulfilled,rejected]) {
        Object.defineProperty(p,'then',{get(){throw Error('then getter')}});
        Object.defineProperty(p,'constructor',{get(){throw Error('constructor getter')}});
      }
      Promise.resolve().then(()=>{ran=true});
      if(promiseSlots(pending)!=='pending')throw Error('pending');
      if(promiseSlots(fulfilled)!==value || promiseSlots(rejected)!==value)throw Error('result identity');
      if(promiseSlots({})!==undefined)throw Error('brand');
      if(ran)throw Error('inspection drained jobs');
    "#;
    for program in [
        Engine::compile(quench_runtime::ExecutionRequest {
            source,
            name: "promise-slots.js",
            kind: quench_runtime::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize(source, "promise-slots.js").unwrap(),
    ] {
        let mut runtime = Runtime::new(promise_slots_host());
        runtime.execute(&program).unwrap();
        assert!(runtime.take_promise_rejection_unhandled_events().is_empty());
    }
}

pub(super) fn proxy_snapshot_host() -> TestHost {
    TestHost::default()
        .with_natives(quench_runtime::host_functions![global "snapshotProxy" (2) => snapshot_proxy])
}

pub(super) fn snapshot_proxy(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    let proxy = args.first().copied().unwrap_or(undefined);
    let Some((target, handler)) = context.proxy_details_rooted(proxy)? else {
        return Ok(undefined);
    };
    if let Some(callback) = args.get(1).copied() {
        context.call_rooted(callback, undefined, &[])?;
    }
    context.collect()?;
    context.array_rooted(&[target, handler])
}

#[test]
fn native_proxy_snapshots_survive_revocation_reentry_and_collection_without_traps() {
    let source = r#"
let target={tag:'target'},handler={tag:'handler',get(){throw Error('proxy trap')}};
const pair=Proxy.revocable(target,handler);
const held=snapshotProxy(pair.proxy,()=>{target=null;handler=null;pair.revoke()});
if(held[0].tag!=='target'||held[1].tag!=='handler')throw Error('snapshot lost roots');
const revoked=snapshotProxy(pair.proxy);
if(revoked[0]!==null||revoked[1]!==null)throw Error('revoked snapshot');
if(snapshotProxy({})!==undefined)throw Error('ordinary object snapshot');
"#;
    for program in [
        Engine::specialize_unspecialized(source, "proxy-snapshot.js").unwrap(),
        Engine::specialize(source, "proxy-snapshot.js").unwrap(),
    ] {
        Runtime::new(proxy_snapshot_host())
            .execute(&program)
            .unwrap();
    }
}

pub(super) fn collection_preview_host() -> TestHost {
    TestHost::default().with_natives(
        quench_runtime::host_functions![global "previewCollection" (2) => preview_collection],
    )
}

pub(super) fn preview_collection(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    let source = args.first().copied().unwrap_or(undefined);
    let Some(preview) = context.collection_preview_rooted(source)? else {
        return Ok(undefined);
    };
    if let Some(callback) = args.get(1).copied() {
        context.call_rooted(callback, undefined, &[])?;
    }
    context.collect()?;
    let entries = context.array_rooted(&preview.entries)?;
    let paired = context.boolean(preview.is_key_value);
    context.array_rooted(&[entries, paired])
}

#[test]
fn native_collection_previews_keep_cursors_and_root_entries_across_clear_and_collection() {
    let source = r#"
const map=new Map([[{key:1},{value:2}]]),iterator=map.entries();
const snapshot=previewCollection(iterator,()=>map.clear());
if(!snapshot[1]||snapshot[0][0].key!==1||snapshot[0][1].value!==2)throw Error('preview roots');
if(!iterator.next().done)throw Error('clear visibility');
map.set('a',1);map.set('b',2);const keys=map.keys();keys.next();
const view=previewCollection(keys);if(view[1]||view[0].join()!=='b'||keys.next().value!=='b')throw Error('preview consumed iterator');
if(previewCollection({})!==undefined)throw Error('ordinary object preview');
"#;
    for program in [
        Engine::specialize_unspecialized(source, "collection-preview.js").unwrap(),
        Engine::specialize(source, "collection-preview.js").unwrap(),
    ] {
        Runtime::new(collection_preview_host())
            .execute(&program)
            .unwrap();
    }
}

/// The program source of `constructor_provenance_roots_only_live_nonprototype_instances_across_shape_collection`.
const CONSTRUCTOR_PROVENANCE_ROOTS_ONLY_LIVE_NONPROTOTYPE_INSTANCES_ACROSS_SHAPE_COLLECTION_SOURCE: &str = r#"
var instance,child;
function createInstance(){function Original(){};rememberConstructor(Original);instance=new Original;Object.setPrototypeOf(instance,null);Object.defineProperty(Original,'name',{value:'changed'})}
function checkInstance(){if(constructedName(instance)!=='changed')throw Error('lost debug name')}
function dropInstance(){instance=null}
function createReflected(){function Base(){};function Target(){};rememberConstructor(Base);instance=Reflect.construct(Base,[],Target);Object.setPrototypeOf(instance,null)}
function checkReflected(){if(constructedName(instance)!==undefined)throw Error('derived base name visible')}
function createPrototype(){function PrototypeOwner(){};rememberConstructor(PrototypeOwner);const prototype=new PrototypeOwner;Object.setPrototypeOf(prototype,null);child=Object.create(prototype)}
function checkPrototype(){if(constructedName(Object.getPrototypeOf(child))!==undefined)throw Error('prototype provenance visible')}
"#;

#[test]
fn constructor_provenance_roots_only_live_nonprototype_instances_across_shape_collection() {
    let source = CONSTRUCTOR_PROVENANCE_ROOTS_ONLY_LIVE_NONPROTOTYPE_INSTANCES_ACROSS_SHAPE_COLLECTION_SOURCE;
    let steps = [
        ("createInstance", true),
        ("checkInstance", true),
        ("dropInstance", false),
        ("createReflected", true),
        ("checkReflected", true),
        ("dropInstance", false),
        ("createPrototype", false),
        ("checkPrototype", false),
    ];
    for program in [
        Engine::specialize_unspecialized(source, "constructor-provenance.js").unwrap(),
        Engine::specialize(source, "constructor-provenance.js").unwrap(),
    ] {
        assert_remembered_liveness(constructor_provenance_host, &program, &steps);
    }
}

#[test]
fn error_source_metadata_owns_original_text_across_same_named_scripts_and_collection() {
    for program in [
        Engine::specialize_unspecialized("void 0", "error-source-entry.js").unwrap(),
        Engine::specialize("void 0", "error-source-entry.js").unwrap(),
    ] {
        let mut runtime = Runtime::new(error_source_host());
        runtime.execute(&program).unwrap();
    }
}

#[test]
fn construction_names_keep_the_base_and_target_distinct_across_resets() {
    let mut runtime = Runtime::new(constructor_provenance_host());
    for name in ["First", "Second", "First"] {
        let source = format!(r#"
            function {name}() {{}}
            function Target() {{}}
            Target.prototype = {name}.prototype;
            for (let i = 0; i < 4; i++) {{
                const direct = new {name}();
                const reflected = Reflect.construct({name}, [], Target);
                if (constructedName(direct) !== "{name}") throw Error("lost base");
                if (constructedName(reflected) !== undefined) throw Error("wrong target");
            }}
        "#);
        let program = Engine::specialize(&source, "construction-names.js").unwrap();
        runtime.execute(&program).unwrap();
    }
}

#[test]
fn pending_lazy_group_survives_snapshot_restore() {
    let program = Engine::specialize(
        "if (globalThis.inits !== undefined) throw Error('initialized early'); if (A+B+C+D !== 'abcd' || inits !== 1) throw Error('lazy restore');",
        "pending-lazy-snapshot.js",
    ).unwrap();
    let mut runtime = Runtime::new(lazy_groups::lazy_host());
    let snapshot = runtime.build_snapshot(&program, |_, _| Ok(())).unwrap();
    let mut restored = Runtime::new(lazy_groups::lazy_host());
    let entry = restored.restore_snapshot(std::rc::Rc::new(snapshot), &program, |_, _| Ok(())).unwrap();
    restored.execute_restored(&entry).unwrap();
}
