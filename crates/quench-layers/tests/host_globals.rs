//! The same host catalog serves the solver, fresh slots and existing holders.
extern crate quench_layers;
use quench_runtime::staged::abstract_stage::Abstract;
use quench_runtime::{
    Engine, ExecutionRequest, Host, HostBinding, HostFunction, HostGlobals, NativeContext, RootId,
    RootedError, Runtime,
};
use std::borrow::Cow;

fn identity(_: &mut NativeContext<'_>, _: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    Ok(args[0])
}

const fn operation(key: &'static str) -> HostFunction {
    HostFunction {
        name: "identity",
        length: 1,
        global: Some(key),
        call: identity,
    }
}

const OPS: &[HostFunction] = &[operation("third"), operation("first"), operation("second")];

struct Catalog<const STATIC: bool>;

impl<const STATIC: bool> Host for Catalog<STATIC> {
    fn write_line(&mut self, _: &str) {}
    fn clock_millis(&mut self) -> f64 {
        0.0
    }

    fn functions(&self) -> &[HostFunction] {
        OPS
    }

    fn global_record(&self) -> Option<HostGlobals> {
        STATIC.then_some(quench_runtime::host_functions!(@global_record OPS))
    }

    fn global_functions(&self) -> Cow<'static, [HostBinding<'static>]> {
        assert!(!STATIC, "static declarations take precedence");
        quench_runtime::host_functions!(@globals OPS)
    }

    fn initialize(cx: &mut NativeContext<'_>) -> Result<(), RootedError> {
        let global = cx.global_object();
        cx.collect()?;
        let mut names = Vec::new();
        for key in cx.enumerable_own_keys_rooted(global, false, false)? {
            let name = cx.to_string(key)?;
            if OPS.iter().any(|op| op.global == Some(&name)) {
                names.push(name);
            }
        }
        assert_eq!(names, ["third", "first", "second"]);
        Ok(())
    }
}

fn exercise<const STATIC: bool>(bare: bool) {
    let host = Catalog::<STATIC>;
    let _facts = Abstract::bare_host(&host, "root");
    let program = Engine::compile(ExecutionRequest::script("", "catalog.js")).unwrap();
    let mut runtime = if bare {
        Runtime::new_bare(host)
    } else {
        Runtime::new(host)
    };
    for _ in 0..2 {
        if bare {
            runtime.execute_bare(&program).unwrap();
        } else {
            runtime.execute(&program).unwrap();
        }
        runtime.collect(&program).unwrap();
        let global = runtime.global_root().unwrap();
        let value = runtime.string_rooted("round trip");
        for key in ["third", "first", "second"] {
            let callback = runtime.get_named_property_rooted(global, key).unwrap();
            let result = runtime.call_rooted(callback, global, &[value]).unwrap();
            assert_eq!(
                runtime.string_text_rooted(result).unwrap().as_deref(),
                Some("round trip")
            );
            runtime
                .set_named_property_rooted(global, key, value)
                .unwrap();
            let stored = runtime.get_named_property_rooted(global, key).unwrap();
            assert_eq!(
                runtime.string_text_rooted(stored).unwrap().as_deref(),
                Some("round trip")
            );
        }
    }
}

#[test]
fn static_globals_keep_aliases_order_and_values_across_collection_and_reset() {
    exercise::<true>(true);
    exercise::<true>(false);
}

#[test]
fn ordered_installation_preserves_the_same_semantics() {
    exercise::<false>(true);
    exercise::<false>(false);
}

#[test]
fn reused_host_buffer_and_guest_strings_keep_distinct_keys_across_growth_and_reset() {
    let program = Engine::specialize("globalThis.first = 'initial';", "keys.js").unwrap();
    let mut runtime = Runtime::new(quench_runtime::SystemHost);
    let mut buffer = String::with_capacity(5);
    for _ in 0..2 {
        runtime.execute(&program).unwrap();
        let global = runtime.global_root().unwrap();
        for name in ["first", "other", "αxyz"] {
            buffer.clear();
            buffer.push_str(name);
            let value = runtime.string_rooted(name);
            runtime
                .set_named_property_rooted(global, &buffer, value)
                .unwrap();
        }
        let fill = runtime.string_rooted("fill");
        for i in 0..2048 {
            runtime
                .set_named_property_rooted(global, &format!("key{i}"), fill)
                .unwrap();
        }
        runtime.collect(&program).unwrap();
        for name in ["αxyz", "first", "other"] {
            let key = runtime.string_rooted(name);
            let value = runtime.get_property_rooted(global, key).unwrap();
            assert_eq!(
                runtime.string_text_rooted(value).unwrap().as_deref(),
                Some(name)
            );
        }
    }
}
