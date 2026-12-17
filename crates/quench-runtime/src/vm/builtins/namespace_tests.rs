use super::*;
use crate::{Engine, test_host::TestHost};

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
        "WeakSet",
        "WeakRef",
        "ShadowRealm",
        "DisposableStack",
        "AsyncDisposableStack",
        "FinalizationRegistry",
        "DataView",
    ] {
        let atom = vm.lookup_atom(name).unwrap();
        assert!(
            vm.is_pending_lazy_data_property(vm.realm.globals, PropertyKey::string(atom)),
            "{name}"
        );
    }
    for native in [Native::ShadowRealm, Native::DisposableStack, Native::AsyncDisposableStack] {
        assert!(vm.native.table.get(native).is_none());
    }
    assert!(vm.native.table.get(Native::MathSin).is_none());
    assert!(vm.native.table.get(Native::Proxy).is_none());
    assert!(vm.native.table.get(Native::ProxyRevocable).is_none());
}
