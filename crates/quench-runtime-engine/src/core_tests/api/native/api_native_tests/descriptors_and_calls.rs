//! Native API tests: descriptors and calls.

use super::*;

pub(super) fn number_coercion_host() -> TestHost {
    TestHost::default().with_natives(
        quench_runtime::host_functions![global "nativeNumber" (1) => native_number_coercion],
    )
}

pub(super) fn native_number_coercion(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    context.collect()?;
    let number = context.to_number(args[0])?;
    Ok(context.number(number))
}

#[test]
fn native_number_conversion_uses_original_hooks_and_shared_language_errors() {
    let source = r#"
      const log=[];
      const value={ [Symbol.toPrimitive](hint){log.push(hint);return '0x10';} };
      if(nativeNumber(value)!==16||log.join()!=='number')throw Error('number coercion changed');
      if(!Number.isNaN(nativeNumber(undefined))||!Object.is(nativeNumber('-0'),-0))throw Error('numeric primitive changed');
      const marker={};try{nativeNumber({valueOf(){throw marker;}});throw Error('missing exception');}catch(error){if(error!==marker)throw error;}
      for(const value of [Symbol('x'),1n]) {try{nativeNumber(value);throw Error('missing type error');}catch(error){if(!(error instanceof TypeError))throw error;}}
    "#;
    for program in [
        Engine::compile(quench_runtime::ExecutionRequest {
            source,
            name: "native-number.js",
            kind: quench_runtime::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize(source, "native-number.js").unwrap(),
    ] {
        Runtime::new(number_coercion_host())
            .execute(&program)
            .unwrap();
    }
}

pub(super) fn instance_of_host() -> TestHost {
    TestHost::default().with_natives(
        quench_runtime::host_functions![global "nativeInstanceOf" (2) => native_instanceof],
    )
}

pub(super) fn native_instanceof(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    context.collect()?;
    let yes = context.instance_of_rooted(args[0], args[1])?;
    Ok(context.boolean(yes))
}

pub(super) fn caller_sources_host() -> TestHost {
    TestHost::default()
        .with_natives(quench_runtime::host_functions![global "nativeCallerSources" (0) => native_caller_sources, global "nativeDynamicCaller" (0) => native_dynamic_caller])
}

pub(super) fn native_caller_sources(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    context.collect()?;
    let sources = context.call_stack_source_names();
    let sources = sources
        .iter()
        .map(|source| context.string_rooted(source))
        .collect::<Vec<_>>();
    context.array_rooted(&sources)
}

pub(super) fn native_dynamic_caller(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    context.evaluate_script_rooted("nativeCallerSources()", "dynamic-caller-source.js")
}

pub(super) fn host_private_symbol_host() -> TestHost {
    TestHost::default()
        .with_natives(&[])
        .with_install(|context: &mut NativeContext<'_>| {
            let global = context.global_root()?;
            for (name, private) in [("nativePrivate", true), ("nativePublic", false)] {
                let symbol = if private {
                    context.private_symbol_rooted(Some("same"))
                } else {
                    context.symbol_rooted(Some("same"))
                };
                let name = context.string_rooted(name);
                context.define_data_property_rooted(global, name, symbol, true, true, true)?;
            }
            context.collect()?;
            Ok(())
        })
}

/// The program source of `host_private_symbols_preserve_explicit_access_and_bypass_public_object_protocols`.
const HOST_PRIVATE_SYMBOLS_PRESERVE_EXPLICIT_ACCESS_AND_BYPASS_PUBLIC_OBJECT_PROTOCOLS_SOURCE:
    &str = r#"
      function check(value) { if (!value) throw new Error('private-symbol check'); }
      const s = nativePrivate, publicKey = nativePublic;
      check(typeof s === 'symbol' && s !== publicKey && s.description === 'same');
      check(String(s) === 'Symbol(same)' && Symbol.keyFor(s) === undefined);
      const o = {}; o[s] = 2; o[publicKey] = 8;
      check(o[s] === 2 && s in o && Object.hasOwn(o, s));
      let d = Object.getOwnPropertyDescriptor(o,s);
      check(d.value === 2 && d.writable && !d.enumerable && d.configurable);
      check(Reflect.ownKeys(o).length === 1 && Reflect.ownKeys(o)[0] === publicKey);
      check(Object.getOwnPropertySymbols(o).length === 1);
      check(!Object.hasOwn(Object.getOwnPropertyDescriptors(o),s));
      check(Object.assign({},o)[s] === undefined && ({...o})[s] === undefined);
      const child = Object.create(o);
      check(child[s] === undefined && !(s in child) && !Object.hasOwn(child,s));
      check(child[publicKey] === 8);
      child[s] = 3; check(child[s] === 3 && o[s] === 2);
      Object.defineProperty(o,s,{value:4,enumerable:true,writable:false,configurable:false});
      check(Object.getOwnPropertyDescriptor(o,s).enumerable);
      check(Reflect.ownKeys(o).length === 1 && !Reflect.deleteProperty(o,s));
      check(!Reflect.set(o,s,5) && o[s] === 4);
      let called = 0;
      const p = new Proxy(o,{
        get(){called++;throw 1}, set(){called++;throw 1}, has(){called++;throw 1},
        getOwnPropertyDescriptor(){called++;throw 1}, defineProperty(){called++;throw 1},
        deleteProperty(){called++;throw 1}, ownKeys(){return [s]}
      });
      check(p[s] === undefined && !(s in p) && !Object.hasOwn(p,s));
      check(!Reflect.set(p,s,6) && !Reflect.defineProperty(p,s,{value:7}));
      check(Reflect.deleteProperty(p,s) && called === 0);
      check(Reflect.ownKeys(p).length === 0);
      const rev = Proxy.revocable({},{});rev.revoke();
      check(rev.proxy[s] === undefined && !(s in rev.proxy));
      check(Reflect.deleteProperty(rev.proxy,s) && !Reflect.set(rev.proxy,s,8));
      const frozen = Object.freeze({});check(Reflect.set(frozen,s,9));
      check(frozen[s] === 9 && Reflect.defineProperty(frozen,s,{value:10}));
      check(Object.isFrozen(frozen) && Reflect.ownKeys(frozen).length === 0);
      let receiver;
      const access = {};
      Object.defineProperty(access,s,{get(){receiver=this;return 12},configurable:true});
      check(access[s] === 12 && receiver === access);
      check(!Reflect.set(access,s,4));
      check(Reflect.deleteProperty(access,s) && access[s] === undefined);
      for (const base of [null, undefined]) {
        let threw = false; try { base[s]; } catch(e) { threw = e instanceof TypeError; }
        check(threw);
      }
      for (const base of [1, true, 'x', Symbol('x')]) {
        check(base[s] === undefined);
        let threw = false;
        try { (function(){ 'use strict'; base[s] = 1; })(); }
        catch(e) { threw = e instanceof TypeError; }
        check(threw);
      }
      let setterReceiver, setterValue;
      const a = {}, receiverObject = {};
      Object.defineProperty(a,s,{get(){return this},set(v){setterReceiver=this;setterValue=v},configurable:true});
      check(Reflect.get(a,s,receiverObject) === receiverObject);
      check(Reflect.set(a,s,33,receiverObject));
      check(setterReceiver === receiverObject && setterValue === 33);
      const marker = {};
      Object.defineProperty(a,s,{get(){throw marker},set(){throw marker}});
      for(const operation of [()=>a[s],()=>Reflect.set(a,s,2)]) {
        let caught; try { operation(); } catch(e) { caught=e; } check(caught===marker);
      }
      for(const target of [{},Object.preventExtensions({})]) {
        let threw=false;try{Reflect.ownKeys(new Proxy(target,{ownKeys(){return [s,s]}}))}catch(e){threw=e instanceof TypeError}
        check(threw);
      }
      let invariantThrew=false;
      try{Reflect.ownKeys(new Proxy(Object.preventExtensions({}),{ownKeys(){return [s]}}))}catch(e){invariantThrew=e instanceof TypeError}
      check(invariantThrew);
      globalThis.privateSurvivor = child;
    "#;

#[test]
fn host_private_symbols_preserve_explicit_access_and_bypass_public_object_protocols() {
    let source =
        HOST_PRIVATE_SYMBOLS_PRESERVE_EXPLICIT_ACCESS_AND_BYPASS_PUBLIC_OBJECT_PROTOCOLS_SOURCE;
    for program in [
        Engine::specialize_unspecialized(source, "native-private-symbol.js").unwrap(),
        Engine::specialize(source, "native-private-symbol.js").unwrap(),
    ] {
        let mut runtime = Runtime::new(host_private_symbol_host());
        runtime.execute(&program).unwrap();
    }
}

#[test]
fn native_calls_reuse_root_lists_instead_of_accumulating_them() {
    let mut runtime = Runtime::new(identity_host());
    let program = Engine::specialize(
        "for (let i = 0; i < 1000; i++) identity(i, [i]);",
        "native-root-lists.js",
    )
    .unwrap();
    runtime.execute(&program).unwrap();
    let pooled = runtime.vm.native.root_lists.len();
    assert!(
        pooled <= 1,
        "{pooled} root lists pooled after sequential native calls"
    );
}

pub(super) fn lane_host() -> TestHost {
    TestHost::default().with_natives(quench_runtime::host_functions![
        global "callBack" (2) => lane_call_back,
        global "raise" (1) => lane_raise,
        global "collected" (1) => lane_collected,
    ])
}

pub(super) fn lane_call_back(
    ctx: &mut NativeContext<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    ctx.call_rooted(args[0], receiver, &args[1..])
}

pub(super) fn lane_raise(
    ctx: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    Err(ctx.throw(args[0]))
}

pub(super) fn lane_collected(
    ctx: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    ctx.collect()?;
    Ok(args[0])
}

#[test]
fn throws_through_lane_host_calls_of_another_program_reach_the_entry_programs_catch() {
    // A wrapper compiled as another program calls a host function from its lane run; the
    // guest callback's throw unwinds through the wrapper into a catch of the loop's entry
    // program, whose handlers the unwind reads from that program, not the wrapper's.
    let mut runtime = Runtime::new(lane_host());
    let program = Engine::specialize(
        "var wrap = new Function('f', 'let s = 0; for (let k = 0; k < 3; k++) s += k; return callBack(f, s);');
         function run(i) {
           let caught = 'none';
           try { wrap((v) => { throw { code: i + v }; }); } catch (e) { caught = e.code; }
           const passed = wrap((v) => v * 10);
           return caught + ':' + passed;
         }
         var out = [];
         for (let i = 0; i < 4; i++) out.push(run(i));
         var result = out.join(',');",
        "lane-host-cross-program.js",
    )
    .unwrap();
    runtime.execute(&program).unwrap();
    let global = runtime.global_root().unwrap();
    let key = runtime.string_rooted("result");
    let result = runtime.get_property_rooted(global, key).unwrap();
    assert_eq!(
        runtime.string_text_rooted(result).unwrap().as_deref(),
        Some("3:30,4:30,5:30,6:30")
    );
}

#[test]
fn host_functions_called_from_lane_frames_keep_reentry_errors_and_roots() {
    // Host functions run in place from a frame's lane run: a guest callback they call
    // sees its arguments, a thrown value reaches the guest's catch, and a collection
    // inside the host keeps the frame's live registers.
    let mut runtime = Runtime::new(lane_host());
    let program = Engine::specialize(
        "function run(i) {
           const o = { i };
           const back = callBack((v) => v.i * 2, o);
           let caught;
           try { raise({ code: i }); } catch (e) { caught = e.code; }
           const same = collected(o) === o;
           return [back, caught, same, o.i].join(':');
         }
         var out = [];
         for (let i = 0; i < 4; i++) out.push(run(i));
         var result = out.join(',');",
        "lane-host.js",
    )
    .unwrap();
    runtime.execute(&program).unwrap();
    let global = runtime.global_root().unwrap();
    let key = runtime.string_rooted("result");
    let result = runtime.get_property_rooted(global, key).unwrap();
    assert_eq!(
        runtime.string_text_rooted(result).unwrap().as_deref(),
        Some("0:0:true:0,2:1:true:1,4:2:true:2,6:3:true:3")
    );
}

pub(super) fn descriptor_fields_host() -> TestHost {
    TestHost::default().with_natives(quench_runtime::host_functions![
        global "nativeCopyProperty" (4) => native_copy_property,
        global "nativeDefineValue" (3) => native_define_value,
        global "nativeDefineMixed" (2) => native_define_mixed
    ])
}

/// `nativeDefineValue(target, key, value)`: `Reflect.defineProperty(target, key, { value })`.
pub(super) fn native_define_value(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let [target, key, value] = args else {
        unreachable!("three arguments")
    };
    let fields = DescriptorFields {
        value: Some(*value),
        ..DescriptorFields::default()
    };
    let defined = context.define_property_fields_rooted(*target, *key, fields)?;
    Ok(context.boolean(defined))
}

/// `nativeDefineMixed(target, key)`: a descriptor with both a value and a getter.
pub(super) fn native_define_mixed(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let [target, key] = args else {
        unreachable!("two arguments")
    };
    let undefined = context.undefined();
    let fields = DescriptorFields {
        value: Some(undefined),
        get: Some(undefined),
        ..DescriptorFields::default()
    };
    let defined = context.define_property_fields_rooted(*target, *key, fields)?;
    Ok(context.boolean(defined))
}

#[test]
fn native_callbacks_and_promise_resolvers_keep_independent_descriptors() {
    let source = r#"
        function check(fn, name, length) {
            if (Object.getPrototypeOf(fn) !== Function.prototype) throw Error("prototype");
            if (Reflect.ownKeys(fn).join() !== "length,name") throw Error("order");
            for (const [key, value] of [["name", name], ["length", length]]) {
                const d = Object.getOwnPropertyDescriptor(fn, key);
                if (d.value !== value || d.writable || d.enumerable || !d.configurable)
                    throw Error(key);
            }
        }
        check(nativeNumber, "nativeNumber", 1);
        const {resolve, reject} = Promise.withResolvers();
        check(resolve, "", 1);
        Object.defineProperty(resolve, "name", {value: "changed"});
        delete nativeNumber.length;
        nativeNumber(42);
        check(reject, "", 1);
        check(Promise.withResolvers().resolve, "", 1);
        if (resolve.name !== "changed" || Object.hasOwn(nativeNumber, "length"))
            throw Error("mutation");
    "#;
    let program = Engine::specialize(source, "native-info.js").unwrap();
    Runtime::new(number_coercion_host())
        .execute(&program)
        .unwrap();
}
