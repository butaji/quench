//! Both consumers of a host catalog must see the same operation IDs and aliases.

use quench_lua::stdlib::LuaHost;
use quench_runtime::{Host, HostBinding, HostFunctionDescriptor, HostFunctionId};
use std::borrow::Cow;
use std::cell::Cell;

#[test]
fn static_globals_preserve_catalog_indices_and_aliases() {
    let host = LuaHost::new("bindings.lua", Vec::new());
    let Cow::Borrowed(bindings) = host.global_functions() else {
        panic!("the static catalog allocated a global list");
    };
    let expected = host
        .functions()
        .iter()
        .enumerate()
        .filter_map(|(index, op)| Some((HostFunctionId(index as u32), op.global?)));
    assert!(bindings.iter().map(|b| (b.id(), b.key())).eq(expected));
    assert!(
        bindings
            .iter()
            .any(|b| host.functions()[b.id().0 as usize].name != b.key())
    );
}

const SPLIT: &[HostFunctionDescriptor] = &[
    HostFunctionDescriptor {
        name: "private",
        length: 0,
        global: None,
    },
    HostFunctionDescriptor {
        name: "callback",
        length: 2,
        global: Some("alias"),
    },
];

struct Dynamic(Cell<usize>);

impl Host for Dynamic {
    fn write_line(&mut self, _: &str) {
        unreachable!()
    }

    fn clock_millis(&mut self) -> f64 {
        unreachable!()
    }

    fn function_count(&self) -> usize {
        SPLIT.len()
    }

    fn function_descriptor(&self, index: usize) -> Option<HostFunctionDescriptor> {
        self.0.set(self.0.get() + 1);
        SPLIT.get(index).copied()
    }
}

#[test]
fn static_projection_matches_one_dynamic_catalog_pass() {
    let host = Dynamic(Cell::new(0));
    let projected: Cow<'static, [HostBinding<'static>]> =
        quench_runtime::host_functions!(@global_descriptors SPLIT);
    assert_eq!(projected, host.global_functions());
    assert_eq!(host.0.get(), SPLIT.len());
    assert_eq!(projected.len(), 1);
    assert_eq!(projected[0].id(), HostFunctionId(1));
    assert_eq!(projected[0].key(), "alias");
}
