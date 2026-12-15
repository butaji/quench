//! Native API tests: captured environments.

use super::*;

#[test]
fn guest_catch_does_not_hide_unavailable_native_host_operations() {
    fn unavailable(
        c: &mut NativeContext<'_>,
        _: RootId,
        _: &[RootId],
    ) -> Result<RootId, RootedError> {
        Err(c.native_execution_unavailable("native operation is not linked"))
    }
    let host = TestHost::default()
        .with_natives(quench_runtime::host_functions![global "unavailable" (0) => unavailable]);
    let program = Engine::specialize(
        "try { unavailable(); } catch (error) { if (error.message !== 'native operation is not linked') throw error; }",
        "caught-native-host-rejection.js",
    ).unwrap();
    let mut runtime = Runtime::new(host);
    runtime.execute(&program).unwrap();
    assert_eq!(runtime.native_execution_rejections(), 1);
}

pub(super) fn capturing_host() -> TestHost {
    TestHost::default()
        .with_natives(quench_runtime::host_functions![method "captured" (0) => captured])
        .with_install(|context: &mut NativeContext<'_>| {
            let external = context.external_rooted(0x1234)?;
            assert_eq!(context.external_address_rooted(external), Some(0x1234));
            assert!(context.has_builtin_brand_rooted(external, BuiltinBrand::External)?);
            let object = context.object_rooted()?;
            assert!(!context.has_builtin_brand_rooted(object, BuiltinBrand::External)?);
            assert_eq!(context.external_address_rooted(object), None);
            let global = context.global_root()?;
            let key = context.string_rooted("external");
            context.set_property_rooted(global, key, external, global)?;
            let data = context.object_rooted()?;
            let key = context.string_rooted("answer");
            let answer = context.number(42.0);
            assert!(context.set_property_rooted(data, key, answer, data)?);
            let operation = context.host_function_with_data(HostFunctionId(0), data)?;
            let global = context.global_root()?;
            let key = context.string_rooted("captured");
            assert!(context.set_property_rooted(global, key, operation, global)?);
            Ok(())
        })
}

#[test]
fn native_strict_delete_matches_guest_effects_and_failures() {
    fn remove(
        context: &mut NativeContext<'_>,
        _: RootId,
        args: &[RootId],
    ) -> Result<RootId, RootedError> {
        context.delete_property_strict_rooted(args[0], args[1])?;
        Ok(context.undefined())
    }
    let host = TestHost::default()
        .with_natives(quench_runtime::host_functions![global "nativeDelete" (2) => remove]);
    let program = Engine::specialize(r#"
      function guestDelete(object, key) { 'use strict'; delete object[key]; }
      const symbol = Symbol('key');
      const cases = [() => ({x: 1}), () => Object.freeze({x: 1}),
        () => [1, 2], () => 'abc', () => 7, () => null, () => undefined,
        () => ({[symbol]: 1}),
        () => new Proxy({x: 1}, {deleteProperty(t, k) { effects++; return false; }}),
        () => new Proxy({x: 1}, {deleteProperty(t, k) { effects++; return Reflect.deleteProperty(t, k); }}),
        () => new Proxy({}, {deleteProperty() { effects++; throw new RangeError('trap'); }})];
      let effects = 0;
      function run(operation, factory, key) {
        const object = factory(); effects = 0;
        let outcome;
        try { outcome = String(operation(object, key)); } catch (e) { outcome = e.name; }
        return JSON.stringify([outcome, effects, object == null ? null : Reflect.ownKeys(Object(object)).map(String)]);
      }
      for (const factory of cases) for (const key of ['x', '0', 'length', symbol,
        {[Symbol.toPrimitive]() { effects++; return 'x'; }}]) {
        const expected = run(guestDelete, factory, key);
        const actual = run(nativeDelete, factory, key);
        if (actual !== expected) throw Error(actual + ' != ' + expected);
      }
    "#, "native-strict-delete.js").unwrap();
    Runtime::new(host).execute(&program).unwrap();
}

pub(super) fn captured(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let data = context.host_function_data()?;
    context.collect()?;
    let global = context.global_root()?;
    let key = context.string_rooted("external");
    let external = context.get_property_rooted(global, key)?;
    assert_eq!(context.external_address_rooted(external), Some(0x1234));
    assert!(context.has_builtin_brand_rooted(external, BuiltinBrand::External)?);
    let fake =
        context.evaluate_script_rooted("Object.create(external)", "external-prototype.js")?;
    assert!(!context.has_builtin_brand_rooted(fake, BuiltinBrand::External)?);
    // Named host re-entry must neither reset roots nor capture the calling frame.
    let wrapper = context.evaluate_script_rooted(
        "(function(value) { if (typeof callerLocal !== 'undefined') throw 1; return value; });",
        "host-reentry.js",
    )?;
    let receiver = context.undefined();
    let result = context.call_rooted(wrapper, receiver, &[data])?;
    assert_eq!(context.rooted_value(result), context.rooted_value(data));
    assert!(context.truthy_rooted(result)?);
    assert!(context.same_value_rooted(result, data)?);
    assert!(context.equal_rooted(result, data)?);
    let restored = context.host_function_data()?;
    assert_eq!(context.rooted_value(restored), context.rooted_value(data));
    context.collect()?;
    Ok(result)
}

pub(super) const CONSTRUCT: HostFunctionId = HostFunctionId(5);

#[test]
fn captured_errors_and_exposed_callsites_trace_callable_identity_until_release() {
    let source = r#"
var error,sites;
Error.prepareStackTrace=(_,frames)=>frames;
function createStack(){function Frame(){return new Error};rememberConstructor(Frame);error=Frame()}
function exposeSites(){sites=error.stack;if(sites[0].getFunctionName()!=='Frame')throw Error('lost frame name')}
function dropError(){error=null}
function dropSites(){sites=null}
"#;
    for program in [
        Engine::specialize_unspecialized(source, "stack-name-roots.js").unwrap(),
        Engine::specialize(source, "stack-name-roots.js").unwrap(),
    ] {
        let mut runtime = Runtime::new(constructor_provenance_host());
        runtime.execute(&program).unwrap();
        for (operation, alive) in [
            ("createStack", true),
            ("exposeSites", true),
            ("dropError", true),
            ("dropSites", false),
        ] {
            let global = runtime.global_root().unwrap();
            let key = runtime.string_rooted(operation);
            let function = runtime.get_property_rooted(global, key).unwrap();
            let result = runtime.call_rooted(function, global, &[]).unwrap();
            for root in [result, function, key, global] {
                assert!(runtime.release_root(root));
            }
            runtime.collect(&program).unwrap();
            let weak = runtime
                .host_mut()
                .state::<Remembered>()
                .get()
                .expect("remembered frame");
            assert_eq!(runtime.host_weak_root_is_live(weak), alive, "{operation}");
        }
    }
}

fn tuple_capture_host() -> TestHost {
    use quench_runtime::HostClosure;
    const READ: HostClosure<3> = HostClosure::new(HostFunctionId(0));

    fn read(cx: &mut NativeContext<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
        cx.collect()?;
        let [object, flag, key] = READ.captures(cx)?;
        assert!(cx.truthy_rooted(flag)?);
        assert!(HostClosure::<2>::new(HostFunctionId(0)).captures(cx).is_err());
        assert!(HostClosure::<3>::new(HostFunctionId(1)).captures(cx).is_err());
        cx.get_property_rooted(object, key)
    }

    TestHost::default()
        .with_natives(quench_runtime::host_functions![method "read" (0) => read])
        .with_install(|cx| {
            let object = cx.object_rooted()?;
            let key = cx.string_rooted("answer");
            let answer = cx.number(42.0);
            cx.set_property_rooted(object, key, answer, object)?;
            let flag = cx.boolean(true);
            let function = READ.bind(cx, [object, flag, key])?;
            let global = cx.global_root()?;
            let name = cx.string_rooted("read");
            cx.set_property_rooted(global, name, function, global)?;
            Ok(())
        })
}

#[test]
fn host_captures_survive_collection_and_preserve_callability() {
    let program = Engine::specialize(
        "if (read() !== 42) throw 1; try { new read(); throw 2 } catch (e) { if (!(e instanceof TypeError)) throw e }",
        "host-captures.js",
    ).unwrap();
    Runtime::new(tuple_capture_host()).execute(&program).unwrap();
}
