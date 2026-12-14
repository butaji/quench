use super::*;
use crate::{Engine, test_host::TestHost};

#[test]
fn a_new_realm_can_use_the_creators_unobserved_math_namespace() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        let program = compile("var other = $262.createRealm().global; print(typeof other.Math); print(typeof other.Math.sin); print(other.Math.abs(-4));", "lazy-realm-math.js").unwrap();
        for mode in [
            crate::ExecutionMode::Interpreted,
            crate::ExecutionMode::Compiled,
        ] {
            let mut vm = Vm::new(TestHost::default().with_test262());
            vm.set_execution_mode(mode);
            vm.execute(&program).unwrap();
            assert_eq!(
                &*vm.host_as::<TestHost>().lines(),
                &["object", "function", "4"]
            );
        }
    }
}

#[test]
fn independent_builtin_namespaces_remain_unallocated_until_observed() {
    let program = Engine::specialize("0", "namespace-preparation.js").unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.initialize(&program).unwrap();
    for name in [
        "Math",
        "Temporal",
        "Atomics",
        "Intl",
        "WebAssembly",
        "Reflect",
        "Proxy",
        "WeakRef",
        "FinalizationRegistry",
        "DataView",
    ] {
        let atom = vm.lookup_atom(name).unwrap();
        assert!(
            vm.is_pending_lazy_data_property(vm.realm.globals, PropertyKey::string(atom)),
            "{name}"
        );
    }
    assert!(vm.native.table.get(Native::MathSin).is_none());
    assert!(vm.native.table.get(Native::Proxy).is_none());
    assert!(vm.native.table.get(Native::ProxyRevocable).is_none());
}
