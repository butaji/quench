use super::*;

mod pending_listener {
    use super::*;

    fn listener(
        cx: &mut NativeContext<'_>,
        _: RootId,
        args: &[RootId],
    ) -> Result<RootId, RootedError> {
        let [index, value] = args else {
            panic!("listener arguments")
        };
        let global = cx.global_root()?;
        let index_key = cx.string_rooted("listenerIndex");
        let value_key = cx.string_rooted("listenerValue");
        assert!(cx.set_property_rooted(global, index_key, *index, global)?);
        assert!(cx.set_property_rooted(global, value_key, *value, global)?);
        Ok(cx.undefined())
    }
    fn initialize(
        cx: &mut NativeContext<'_>,
        _: RootId,
        args: &[RootId],
    ) -> Result<RootId, RootedError> {
        let holder = args[0];
        let a = cx.string_rooted("first-value");
        let b = cx.string_rooted("second-value");
        for (name, value) in [("first", a), ("second", b)] {
            let key = cx.string_rooted(name);
            cx.define_data_property_rooted(holder, key, value, true, true, true)?;
        }
        Ok(cx.undefined())
    }
    fn setup(cx: &mut NativeContext<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
        let holder = cx.object_rooted()?;
        let init = cx.host_function(HostFunctionId(1))?;
        let listener = cx.host_function(HostFunctionId(2))?;
        cx.define_lazy_data_properties_rooted(holder, &["first", "second"], true, init)?;
        let key = cx.string_rooted("first");
        assert!(
            cx.pending_lazy_data_property_rooted(holder, key, listener, 17)?
                .is_some()
        );
        let global = cx.global_root()?;
        let key = cx.string_rooted("lazyHolder");
        assert!(cx.set_property_rooted(global, key, holder, global)?);
        Ok(cx.undefined())
    }

    #[test]
    fn pending_lazy_member_listener_receives_index_and_materialized_value() {
        let host = TestHost::default().with_natives(quench_runtime::host_functions![
            global "setup" (0) => setup,
            method "initialize" (0) => initialize,
            method "listener" (0) => listener,
        ]);
        let program = Engine::specialize(r#"
            setup();
            if (lazyHolder.second !== "second-value" || listenerIndex !== 17 || listenerValue !== "first-value")
                throw Error("pending listener did not receive materialized member");
        "#, "pending-listener.js").unwrap();
        Runtime::new(host).execute(&program).unwrap();
    }
}

mod sealed_startup {
    use super::*;

    fn initialize(
        context: &mut NativeContext<'_>,
        _: RootId,
        args: &[RootId],
    ) -> Result<RootId, RootedError> {
        let [holder, first_name] = args else {
            panic!("initializer arguments")
        };
        let global = context.global_root()?;
        let observed_key = context.string_rooted("observedPendingName");
        assert!(context.set_property_rooted(global, observed_key, *first_name, global)?);
        let first_value = context.string_rooted("materialized-first");
        let second_value = context.string_rooted("materialized-second");
        context.define_data_property_rooted(*holder, *first_name, first_value, true, true, true)?;
        let second = context.string_rooted("second");
        context.define_data_property_rooted(*holder, second, second_value, true, true, true)?;
        Ok(context.undefined())
    }

    fn setup(
        context: &mut NativeContext<'_>,
        _: RootId,
        _: &[RootId],
    ) -> Result<RootId, RootedError> {
        let global = context.global_root()?;
        let initial = context.string_rooted("original-first");
        let first = context.string_rooted("first");
        assert!(context.set_property_rooted(global, first, initial, global)?);
        let initializer = context.host_function(HostFunctionId(1))?;
        context.define_lazy_data_properties_rooted(
            global,
            &["first", "second"],
            true,
            initializer,
        )?;
        context.seal_startup_intrinsics();
        Ok(context.undefined())
    }

    #[test]
    fn sealed_startup_swap_preserves_replacement_after_lazy_group_trigger() {
        let host = TestHost::default().with_natives(quench_runtime::host_functions![
            global "setup" (0) => setup,
            method "initialize" (0) => initialize,
        ]);
        let program = Engine::specialize(
            r#"
            setup();
            globalThis.first = "replacement-first";
            void globalThis.second;
            if (observedPendingName !== "first") throw Error("initializer received wrong pending key");
            if (first !== "replacement-first") throw Error("replacement first value was overwritten");
            if (second !== "materialized-second") throw Error("second member not materialized");
            "#,
            "sealed-lazy-group.js",
        )
        .unwrap();
        Runtime::new(host).execute(&program).unwrap();
    }
}

mod batch_meta {
    use super::*;

    fn initialize(cx: &mut NativeContext<'_>, _: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
        let holder = args[0];
        let index = cx.host_function(HostFunctionId(2))?;
        let newindex = cx.host_function(HostFunctionId(3))?;
        let global = cx.global_root()?;
        for (name, value) in [("expectedIndex", index), ("expectedNewindex", newindex)] {
            let key = cx.string_rooted(name);
            assert!(cx.set_property_rooted(global, key, value, global)?);
        }
        for (name, value) in [
            ("ordinary", cx.number(1.0)),
            ("__index", index),
            ("other", cx.number(2.0)),
            ("__newindex", newindex),
        ] {
            let key = cx.string_rooted(name);
            cx.define_data_property_rooted(holder, key, value, true, true, true)?;
        }
        Ok(cx.undefined())
    }
    fn index_hook(cx: &mut NativeContext<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
        Ok(cx.undefined())
    }
    fn newindex_hook(cx: &mut NativeContext<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
        Ok(cx.undefined())
    }
    fn setup(cx: &mut NativeContext<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
        cx.register_meta_hooks([
            "__index", "__newindex", "__call", "__add", "__sub", "__mul", "__div", "__idiv",
            "__mod", "__pow", "__unm", "__band", "__bor", "__bxor", "__bnot", "__shl",
            "__shr", "__concat", "__len", "__eq", "__lt", "__le", "__tostring", "__pairs",
            "__metatable", "__name",
        ]);
        let meta = cx.object_rooted()?;
        let target = cx.object_rooted()?;
        cx.set_meta_descriptor(target, meta)?;
        let initializer = cx.host_function(HostFunctionId(1))?;
        cx.define_lazy_data_properties_rooted(meta, &["ordinary", "__index", "other", "__newindex"], true, initializer)?;
        let global = cx.global_root()?;
        let key = cx.string_rooted("meta");
        assert!(cx.set_property_rooted(global, key, meta, global)?);
        Ok(cx.undefined())
    }

    #[test]
    fn attached_metatable_batched_lazy_hook_slots_materialize_with_identity() {
        let host = TestHost::default().with_natives(quench_runtime::host_functions![
            global "setup" (0) => setup,
            method "initialize" (0) => initialize,
            method "indexHook" (0) => index_hook,
            method "newindexHook" (0) => newindex_hook,
        ]);
        let program = Engine::specialize(r#"
            setup();
            if (meta.ordinary !== 1 || meta.other !== 2) throw Error("ordinary lazy members missing");
            if (meta.__index !== expectedIndex || meta.__newindex !== expectedNewindex) throw Error("materialized hook identity changed");
        "#, "batch-meta-hooks.js").unwrap();
        Runtime::new(host).execute(&program).unwrap();
    }
}
