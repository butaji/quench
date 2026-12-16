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

#[test]
fn pending_library_slots_keep_their_shared_environment_across_collections() {
    let mut realm = quench_runtime::Runtime::new_bare(LuaHost::new("aliases.lua", Vec::new()));
    let source = br#"
        local original = package.loaded.table
        math = false
        package.loaded.utf8 = false
        function check_aliases()
            assert(math == false and package.loaded.math.abs(-7) == 7)
            assert(package.loaded.utf8 == false and utf8.len("abc") == 3)
            assert(original == table and table == require("table"))
        end
    "#;
    let program = quench_lua::compiler::compile_chunk(source, "aliases.lua").unwrap();
    realm.execute_bare(&program).unwrap();
    let global = realm.global_root().unwrap();
    let key = realm.string_rooted("check_aliases");
    let check = realm.get_property_rooted(global, key).unwrap();
    for _ in 0..2 {
        realm.collect(&program).unwrap();
        realm.call_rooted(check, global, &[]).unwrap();
    }
}

#[test]
fn abstract_methods_are_own_mutable_fields_of_the_concrete_libraries() {
    use std::fmt::Write;
    let host = LuaHost::new("methods.lua", Vec::new());
    let mut source = String::from(
        r#"
        local function check(name, key)
            local lib = require(name)
            assert(lib == _G[name])
            local callback = rawget(lib, key)
            assert(type(callback) == "function", key)
            rawset(lib, key, false)
            assert(lib[key] == false)
            lib[key] = nil
            assert(rawget(lib, key) == nil)
            lib[key] = callback
            assert(lib[key] == callback)
        end
        "#,
    );
    host.global_methods(&mut |name, key, _| {
        writeln!(source, "check({name:?}, {key:?})").unwrap();
    });
    source.push_str(
        r#"
        assert(getmetatable("").__index == string)
        assert(("abc"):sub(2) == "bc" and "3" + 4 == 7)
        "#,
    );
    let program = quench_lua::compiler::compile_chunk(source.as_bytes(), "methods.lua").unwrap();
    quench_runtime::Runtime::new_bare(host).execute_bare(&program).unwrap();
}
