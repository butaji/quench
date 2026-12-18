//! Native API tests: lazy groups.

use super::*;

pub(super) const LAZY_GROUP_SCRIPT: &str = "globalThis.inits = (globalThis.inits || 0) + 1; \
    globalThis.A = 'a'; globalThis.B = 'b'; \
    Object.defineProperty(globalThis, 'C', { value: 'c', writable: true, configurable: true });";

pub(super) fn lazy_host() -> TestHost {
    TestHost::default()
        .with_natives(quench_runtime::host_functions![
            method "initializeGroup" (0) => initialize_lazy_group,
            method "initializeSingle" (0) => initialize_lazy_single,
            method "initializeIntegrity" (0) => initialize_lazy_integrity,
        ])
        .with_install(|context: &mut NativeContext<'_>| {
            let global = context.global_root()?;
            let marker = context.string_rooted("before");
            let key = context.string_rooted("before");
            assert!(context.set_property_rooted(global, key, marker, global)?);
            for (operation, names) in [(0, &["A", "B", "C"][..]), (1, &["D"][..])] {
                let initializer = context.host_function(HostFunctionId(operation))?;
                context.define_lazy_data_properties_rooted(global, names, false, initializer)?;
            }
            let key = context.string_rooted("after");
            assert!(context.set_property_rooted(global, key, marker, global)?);
            install_lazy_integrity_holders(context, global)?;
            context.seal_startup_intrinsics();
            Ok(())
        })
}

/// Installs the `lazyIntegrity` and `lazyArrayIntegrity` holders on `global`, each with a
/// lazy data property that `initialize_lazy_integrity` fills in.
fn install_lazy_integrity_holders(
    context: &mut NativeContext<'_>,
    global: RootId,
) -> Result<(), RootedError> {
    for (name, property, indexed) in [
        ("lazyIntegrity", "value", false),
        ("lazyArrayIntegrity", "0", true),
    ] {
        let holder = if indexed {
            context.array_rooted(&[])?
        } else {
            context.object_rooted()?
        };
        let key = context.string_rooted(property);
        let data = context.array_rooted(&[holder, key])?;
        let initializer = context.host_function_with_data(HostFunctionId(2), data)?;
        context.define_lazy_data_properties_rooted(holder, &[property], true, initializer)?;
        let key = context.string_rooted(name);
        assert!(context.set_property_rooted(global, key, holder, global)?);
    }
    Ok(())
}

pub(super) fn initialize_lazy_group(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    context.evaluate_script_rooted(LAZY_GROUP_SCRIPT, "lazy-group.js")
}

pub(super) fn initialize_lazy_single(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    context.evaluate_script_rooted("globalThis.D = 'd';", "lazy-single.js")
}

pub(super) fn initialize_lazy_integrity(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    context.evaluate_script_rooted(
        "globalThis.integrityInits=(globalThis.integrityInits||0)+1",
        "lazy-integrity.js",
    )?;
    let data = context.host_function_data()?;
    let key = context.string_rooted("0");
    let holder = context.get_property_rooted(data, key)?;
    let key = context.string_rooted("1");
    let key = context.get_property_rooted(data, key)?;
    let value = context.number(42.0);
    context.define_data_property_rooted(holder, key, value, true, true, true)?;
    Ok(context.undefined())
}

#[test]
fn lazy_data_properties_materialize_before_integrity_descriptor_changes() {
    for (holder, key) in [("lazyIntegrity", "value"), ("lazyArrayIntegrity", "0")] {
        for (operation, writable, configurable) in [
            ("Object.freeze(target)", false, false),
            ("Object.seal(target)", true, false),
            (
                "Object.preventExtensions(target); if(Object.isFrozen(target))throw Error('frozen')",
                true,
                true,
            ),
            (
                "Object.preventExtensions(target); if(Object.isSealed(target))throw Error('sealed')",
                true,
                true,
            ),
        ] {
            assert_integrity_descriptor(holder, key, operation, writable, configurable);
        }
    }
}

#[test]
fn lazy_data_properties_materialize_once_as_data_in_place() {
    let mut runtime = Runtime::new(lazy_host());
    let program = Engine::specialize(
        r#"
const check = (ok, message) => { if (!ok) throw new Error(message); };
const names = Object.getOwnPropertyNames(globalThis);
const at = names.indexOf("before");
check(names.slice(at, at + 6).join() === "before,A,B,C,D,after", "definition order");
check(!Object.keys(globalThis).includes("A"), "non-enumerable");
check(globalThis.inits === undefined, "lazy until observed");
globalThis.B = 5;
delete globalThis.C;
check(globalThis.inits === undefined, "assignment and delete need no value");
const a = Object.getOwnPropertyDescriptor(globalThis, "A");
check(globalThis.inits === 1, "one initialization");
check(a.value === "a" && a.writable && !a.enumerable && a.configurable, "data descriptor");
check(B === 5 && !("C" in globalThis), "script changes survive initialization");
check(A === "a" && globalThis.inits === 1, "initialized once");
Object.defineProperty(globalThis, "D", { enumerable: true });
const d = Object.getOwnPropertyDescriptor(globalThis, "D");
check(d.value === "d" && d.writable && d.enumerable, "partial definition keeps the value");
const after = Object.getOwnPropertyNames(globalThis);
check(after.slice(after.indexOf("before"), after.indexOf("before") + 5).join() === "before,A,B,D,after", "order kept");
var result = "ok";
"#,
        "lazy-data.js",
    )
    .unwrap();
    runtime.execute(&program).unwrap();
    let global = runtime.global_root().unwrap();
    let key = runtime.string_rooted("result");
    let result = runtime.get_property_rooted(global, key).unwrap();
    assert!(
        runtime
            .rooted_value(result)
            .is_some_and(|value| !value.is_undefined())
    );
}

pub(super) const INITIALIZE_CHAINED_PROPERTY: HostFunctionId = HostFunctionId(0);

pub(super) const LAZY_CHAIN_LAYERS: u32 = 3;

pub(super) fn initialize_chained_property(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let state = context.host_function_data()?;
    let holder = context.get_named_property_rooted(state, "0")?;
    let remaining = context.get_named_property_rooted(state, "1")?;
    let remaining = context
        .rooted_value(remaining)
        .and_then(Value::as_number)
        .unwrap();
    let next = context.number(remaining - 1.0);
    let key = context.string_rooted("1");
    context.set_property_rooted(state, key, next, state)?;
    if remaining > 1.0 {
        let initializer = context.host_function_with_data(INITIALIZE_CHAINED_PROPERTY, state)?;
        context.define_lazy_data_properties_rooted(holder, &["value"], true, initializer)?;
    } else {
        let key = context.string_rooted("value");
        let value = context.number(42.0);
        context.define_data_property_rooted(holder, key, value, true, true, true)?;
    }
    Ok(context.undefined())
}

#[test]
fn reflection_finishes_replacement_lazy_groups_before_exposing_data_descriptors() {
    for (operation, writable, enumerable, configurable) in [
        (
            "Object.getOwnPropertyDescriptor(chain,'value')",
            true,
            true,
            true,
        ),
        (
            "Reflect.getOwnPropertyDescriptor(chain,'value')",
            true,
            true,
            true,
        ),
        (
            "Object.getOwnPropertyDescriptors(chain).value",
            true,
            true,
            true,
        ),
        (
            "(Object.freeze(chain),Object.getOwnPropertyDescriptor(chain,'value'))",
            false,
            true,
            false,
        ),
        (
            "(Object.defineProperty(chain,'value',{enumerable:false}),Object.getOwnPropertyDescriptor(chain,'value'))",
            true,
            false,
            true,
        ),
    ] {
        assert_reflected_lazy_descriptor(operation, writable, enumerable, configurable);
    }
}

/// Reflects the lazily materialized chain property through `operation` and checks it becomes the expected data descriptor.
fn assert_reflected_lazy_descriptor(
    operation: &str,
    writable: bool,
    enumerable: bool,
    configurable: bool,
) {
    let source = format!(
        "const descriptor={operation}; if(descriptor.value!==42||descriptor.writable!=={writable}||descriptor.enumerable!=={enumerable}||descriptor.configurable!=={configurable}||'get' in descriptor||chainState[1]!==0)throw Error('incomplete lazy chain'); if(chain.value!==42||chainState[1]!==0)throw Error('reinitialized chain');"
    );
    for program in [
        Engine::compile(quench_runtime::ExecutionRequest {
            source: &source,
            name: "lazy-chain.js",
            kind: quench_runtime::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize(&source, "lazy-chain.js").unwrap(),
    ] {
        let host=TestHost::default().with_natives(quench_runtime::host_functions![method "initializeChain" (0) => initialize_chained_property,])
            .with_install(|context: &mut NativeContext<'_>| {
                let holder=context.object_rooted()?; let count=context.number(f64::from(LAZY_CHAIN_LAYERS)); let state=context.array_rooted(&[holder,count])?;
                let initializer=context.host_function_with_data(INITIALIZE_CHAINED_PROPERTY,state)?;
                context.define_lazy_data_properties_rooted(holder,&["value"],true,initializer)?;
                let global=context.global_root()?;
                for (name,value) in [("chain",holder),("chainState",state)] { let key=context.string_rooted(name); context.set_property_rooted(global,key,value,global)?; }
                context.seal_startup_intrinsics(); Ok(())
            });
        Runtime::new(host)
            .execute(&program)
            .unwrap_or_else(|error| panic!("{operation}: {error:?}"));
    }
}

/// The integrity change `operation` leaves the lazy data property `key` of `holder` as its data descriptor.
fn assert_integrity_descriptor(
    holder: &str,
    key: &str,
    operation: &str,
    writable: bool,
    configurable: bool,
) {
    let source = format!(
        r#"
          const target=globalThis[{holder:?}],key={key:?};
          {operation};
          if(integrityInits!==1)throw Error('integrity query did not observe the descriptor');
          const descriptor=Object.getOwnPropertyDescriptor(target,key);
          if(descriptor.value!==42||descriptor.writable!=={writable}||descriptor.configurable!=={configurable}||!descriptor.enumerable)throw Error('integrity descriptor');
          if(target[key]!==42||integrityInits!==1)throw Error('repeated initialization');
        "#
    );
    for program in [
        Engine::compile(quench_runtime::ExecutionRequest {
            source: &source,
            name: "lazy-integrity.js",
            kind: quench_runtime::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize(&source, "lazy-integrity.js").unwrap(),
    ] {
        Runtime::new(lazy_host())
            .execute(&program)
            .unwrap_or_else(|error| panic!("{holder}: {operation}: {error:?}"));
    }
}

#[test]
fn lazy_names_reach_proxy_traps_as_strings_and_guest_keys_keep_their_identity() {
    fn collect_between_definitions(
        context: &mut NativeContext<'_>,
        _: RootId,
        _: &[RootId],
    ) -> Result<RootId, RootedError> {
        context.collect()?;
        Ok(context.undefined())
    }

    fn install(
        context: &mut NativeContext<'_>,
        _: RootId,
        args: &[RootId],
    ) -> Result<RootId, RootedError> {
        let initializer = context.host_function(HostFunctionId(1))?;
        let holder = args[0];
        context.define_lazy_data_properties_rooted(holder, &["α", "0"], true, initializer)?;
        let group = [(args[1], true, false), (args[2], false, false)];
        context.define_lazy_members_rooted(holder, &group, initializer)?;
        context.collect()?;
        for target in [holder, context.object_rooted()?] {
            for id in [0.0, -1.0, 0.5, 4294967296.0, f64::NAN, f64::INFINITY] {
                let numeric = context.number(id);
                assert!(
                    context
                        .define_lazy_members_rooted(target, &[(numeric, true, false)], initializer)
                        .is_err()
                );
            }
        }
        Ok(context.undefined())
    }

    let host = TestHost::default().with_natives(quench_runtime::host_functions![
        global "install" (3) => install,
        method "initializeSingle" (0) => initialize_lazy_single,
        global "collectBetween" (0) => collect_between_definitions,
    ]);
    let program = Engine::specialize(
        r#"
const keys = [], symbol = Symbol('key');
install(new Proxy({}, { defineProperty(target, key, desc) {
    if (key === "guest") collectBetween();
    if (desc.enumerable === (key === symbol)) throw Error("enumerability");
    keys.push(key);
    return true;
} }), "guest", symbol);
if (keys.length !== 4 || keys[0] !== 'α' || keys[1] !== '0' ||
    keys[2] !== 'guest' || keys[3] !== symbol)
    throw new Error('lazy property keys');
"#,
        "lazy-proxy-keys.js",
    )
    .unwrap();
    Runtime::new(host).execute(&program).unwrap();
}

#[test]
fn remaining_lazy_member_keeps_the_initializer_across_collection() {
    let mut runtime = Runtime::new(lazy_host());
    let program = Engine::specialize(
        r#"
        delete globalThis.A;
        globalThis.C = 7;
        if (globalThis.inits !== undefined) throw Error("eager group");
        globalThis.readRemaining = () => {
            if (B !== "b" || C !== 7 || "A" in globalThis || inits !== 1)
                throw Error("lost lazy group");
        };
        "#,
        "lazy-survivor.js",
    )
    .unwrap();
    runtime.execute(&program).unwrap();
    let global = runtime.global_root().unwrap();
    let key = runtime.string_rooted("readRemaining");
    let read = runtime.get_property_rooted(global, key).unwrap();
    for _ in 0..2 {
        runtime.collect(&program).unwrap();
        runtime.call_rooted(read, global, &[]).unwrap();
    }
}

#[test]
fn one_callback_serves_independently_replaced_members_on_distinct_holders() {
    use quench_runtime::{Host, HostClosure, HostFunction};
    struct Slots(usize);
    const INIT: HostClosure<1> = HostClosure::new(HostFunctionId(0));
    fn init(cx: &mut NativeContext<'_>, _: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
        let [value] = INIT.captures(cx)?;
        let [holder, key] = *args else { panic!("missing lazy arguments") };
        cx.host_as::<Slots>().0 += 1;
        assert!(cx.set_property_rooted(holder, key, value, holder)?);
        Ok(cx.undefined())
    }
    impl Host for Slots {
        fn clock_millis(&mut self) -> f64 { 0.0 }
        fn write_line(&mut self, _: &str) {}
        fn functions(&self) -> &[HostFunction] {
            quench_runtime::host_functions![method "initialize" (0) => init,]
        }
        fn initialize(cx: &mut NativeContext<'_>) -> Result<(), RootedError> {
            let global = cx.global_root()?;
            let ns = cx.object_rooted()?;
            let key = cx.string_rooted("ns");
            assert!(cx.set_property_rooted(global, key, ns, global)?);
            let value = cx.object_rooted()?;
            let names = ["alpha", "beta", "gamma"].into_iter();
            INIT.define_lazy_members_on(cx, [value], &[global, ns], names, true)?;
            cx.collect()
        }
    }
    let source = r#"
        globalThis.beta = 7;
        delete ns.gamma;
        if (ns.alpha !== alpha || ns.beta !== alpha || beta !== 7 ||
            'gamma' in ns || ns.alpha !== alpha) throw Error('alias');
    "#;
    let mut realm = Runtime::new(Slots(0));
    realm.execute(&Engine::specialize(source, "aliases.js").unwrap()).unwrap();
    assert_eq!(realm.host_mut().0, 3);
}

#[test]
fn lazy_group_validation_precedes_traps_and_rejection_stops_publication() {
    fn install(
        context: &mut NativeContext<'_>,
        _: RootId,
        args: &[RootId],
    ) -> Result<RootId, RootedError> {
        let init = context.host_function(HostFunctionId(1))?;
        let invalid = context.number(3.0);
        let keys = [(args[1], true, false), (invalid, true, false)];
        assert!(context.define_lazy_members_rooted(args[0], &keys, init).is_err());
        let names = ["first", "second", "stop", "unreachable"];
        assert!(context.define_lazy_data_properties_rooted(args[0], &names, true, init).is_err());
        context.collect()?;
        Ok(context.undefined())
    }

    let host = TestHost::default().with_natives(quench_runtime::host_functions![
        global "install" (2) => install,
        method "initializeSingle" (0) => initialize_lazy_single,
    ]);
    let program = Engine::specialize(
        r#"
        for (const receiver of [{}, function callable() {}]) {
            const seen = [];
            install(new Proxy(receiver, {
                defineProperty(target, key) {
                    seen.push(key);
                    return key !== "stop";
                }
            }), "invalid-prefix");
            if (seen.join(",") !== "first,second,stop") throw Error("lazy definition order");
        }
        "#,
        "lazy-rejection.js",
    )
    .unwrap();
    Runtime::new(host).execute(&program).unwrap();
}

#[test]
fn lazy_publication_resumes_after_existing_keys_and_stops_at_a_fixed_key() {
    fn install(
        context: &mut NativeContext<'_>,
        _: RootId,
        args: &[RootId],
    ) -> Result<RootId, RootedError> {
        let init = context.host_function(HostFunctionId(1))?;
        let names = ["first", "existing", "next", "fixed", "last"];
        let result = context.define_lazy_data_properties_rooted(args[0], &names, true, init);
        assert!(result.is_err());
        context.collect()?;
        for (index, name) in names.iter().enumerate() {
            assert_eq!(context.is_pending_lazy_data_property_rooted(args[0], name)?, index < 3);
        }
        Ok(context.undefined())
    }

    let host = TestHost::default().with_natives(quench_runtime::host_functions![
        global "install" (1) => install,
        method "initializeSingle" (0) => initialize_lazy_single,
    ]);
    let program = Engine::specialize(
        r#"
        for (const target of [{}, function named(x) { return x; }, x => x]) {
            const name = target.name;
            target.existing = 1;
            Object.defineProperty(target, "fixed", {value: 2});
            install(target);
            if (target.fixed !== 2 || "last" in target) throw Error("partial publication");
            if (typeof target === "function" &&
                (target.name !== name || target.length !== 1 || target(7) !== 7))
                throw Error("function metadata");
        }
        "#,
        "lazy-fixed-key.js",
    )
    .unwrap();
    Runtime::new(host).execute(&program).unwrap();
}

#[path = "lazy_group_observation.rs"]
mod observation;
