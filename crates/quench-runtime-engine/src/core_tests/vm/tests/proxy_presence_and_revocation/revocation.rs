//! VM regressions: proxy revocation ownership and kind.

use super::*;
use quench_runtime::heap::WeakHandle;
use quench_runtime::{ResidualProgram, RootId};

#[test]
fn proxy_revocation_consumes_captured_ownership_and_preserves_kind() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for (kind, body, callable, constructable) in [
            ("object", "return {};", false, false),
            ("callable", "return ()=>42;", true, false),
            ("constructor", "return function(){return 42;};", true, true),
        ] {
            for owner in ["proxy", "revoker", "record"] {
                for entry in ["direct", "call", "guarded"] {
                    let mut vm = Vm::new(TestHost::default().with_test262());
                    let program = compile(
                        &format!("function operand() {{{body}}}"),
                        "proxy-revocation-owners.js",
                    )
                    .unwrap();
                    vm.execute(&program).unwrap();
                    let case = RevocationCase { kind, owner, entry };
                    check_revocation_case(&mut vm, &program, case, (callable, constructable));
                }
            }
        }
    }
}

/// One cell of the revocation matrix: the proxy's kind, which value keeps the revoke
/// function alive, and how revoke is entered.
#[derive(Clone, Copy)]
struct RevocationCase<'a> {
    kind: &'a str,
    owner: &'a str,
    entry: &'a str,
}

/// The VM state a revocation must hand back unchanged.
#[derive(Clone, Copy)]
struct RevocationBaseline {
    roots: usize,
    calls: usize,
    native_frames: usize,
    realm: Value,
}

/// Creates `[target, handler, proxy, revoke, record]` for the program's `operand()` target.
fn revocation_fixture(vm: &mut Vm, program: &ResidualProgram) -> [Value; 5] {
    let atom = vm.intern_atom("operand");
    let factory = vm.own_property(vm.core.realm.globals, atom).unwrap();
    let target = vm
        .call_value(program, factory, Value::UNDEFINED, &[])
        .unwrap();
    let handler = vm.object();
    let record = vm.proxy_revocable(program, &[target, handler]).unwrap();
    let atom = vm.intern_atom("proxy");
    let proxy = vm.own_property(record, atom).unwrap();
    let atom = vm.intern_atom("revoke");
    let revoke = vm.own_property(record, atom).unwrap();
    [target, handler, proxy, revoke, record]
}

fn revocation_baseline(vm: &Vm) -> RevocationBaseline {
    RevocationBaseline {
        roots: vm.core.heap.root_count_for_test(),
        calls: vm.call_stack.active_call_roots.len(),
        native_frames: vm.host_frame_count(),
        realm: vm.core.realm.globals,
    }
}

fn check_revocation_case(
    vm: &mut Vm,
    program: &ResidualProgram,
    case: RevocationCase,
    shape: (bool, bool),
) {
    let values = revocation_fixture(vm, program);
    let [_, _, proxy, revoke, record] = values;
    let handles = values.map(|value| vm.core.heap.weak_handle(value).unwrap());
    let baseline = revocation_baseline(vm);
    let revoke_root = vm.core.heap.root(revoke);
    let owner_root = retain_revocation_owner(vm, case.owner, proxy, record);
    if case.owner == "record" {
        delete_record_proxy_key(vm, program, record);
    }
    vm.collect_now(program);
    assert_revocation_live(vm, &handles, values, case);
    revoke_twice(vm, program, case.entry, revoke, &baseline);
    assert_revocation_shape(vm, proxy, shape, case);
    if case.owner != "revoker" {
        vm.core.heap.release_root(revoke_root);
    }
    vm.collect_now(program);
    assert_revocation_survivors(vm, &handles, values, case);
    if case.owner != "proxy" {
        assert_revoked_function_detached(vm, program, revoke);
    }
    release_revocation_roots(vm, owner_root, revoke_root);
    assert_eq!(vm.core.heap.root_count_for_test(), baseline.roots);
    vm.collect_now(program);
    assert_all_collected(vm, &handles, case);
}

/// The captured target, handler and proxy stay alive until the revoke completes.
fn assert_revocation_live(
    vm: &Vm,
    handles: &[WeakHandle; 5],
    values: [Value; 5],
    case: RevocationCase,
) {
    let RevocationCase { kind, owner, entry } = case;
    for (handle, value) in handles[..4].iter().zip(values) {
        assert_eq!(
            vm.core.heap.weak_value(*handle),
            Some(value),
            "{kind} {owner} {entry}"
        );
    }
}

fn assert_revocation_shape(
    vm: &Vm,
    proxy: Value,
    (callable, constructable): (bool, bool),
    case: RevocationCase,
) {
    let RevocationCase { kind, owner, entry } = case;
    assert_eq!(vm.is_function(proxy), callable, "{kind} {owner} {entry}");
    assert_eq!(
        vm.is_constructable(proxy),
        constructable,
        "{kind} {owner} {entry}"
    );
}

fn assert_all_collected(vm: &Vm, handles: &[WeakHandle; 5], case: RevocationCase) {
    let RevocationCase { kind, owner, entry } = case;
    for handle in handles {
        assert!(
            vm.core.heap.weak_value(*handle).is_none(),
            "{kind} {owner} {entry}"
        );
    }
}

fn delete_record_proxy_key(vm: &mut Vm, program: &ResidualProgram, record: Value) {
    let key = vm.core.heap.alloc_string("proxy".into());
    assert_eq!(
        vm.object_delete_property(program, &[record, key]).unwrap(),
        Value::TRUE
    );
}

fn revoke_twice(
    vm: &mut Vm,
    program: &ResidualProgram,
    entry: &str,
    revoke: Value,
    baseline: &RevocationBaseline,
) {
    for _ in 0..2 {
        let result = match entry {
            "direct" => vm.proxy_revoke(revoke),
            "call" => vm.call_value(program, revoke, Value::TRUE, &[Value::FALSE]),
            _ => vm.call_native_guarded(
                program,
                Native::ProxyRevoke,
                Value::TRUE,
                &[Value::FALSE],
                revoke,
            ),
        };
        assert_eq!(result.unwrap(), Value::UNDEFINED);
        assert_eq!(vm.call_stack.active_call_roots.len(), baseline.calls);
        assert_eq!(vm.host_frame_count(), baseline.native_frames);
        assert_eq!(vm.core.realm.globals, baseline.realm);
    }
}

fn assert_revocation_survivors(
    vm: &Vm,
    handles: &[WeakHandle; 5],
    [_, _, proxy, revoke, record]: [Value; 5],
    case: RevocationCase,
) {
    let RevocationCase { kind, owner, entry } = case;
    assert!(
        vm.core.heap.weak_value(handles[0]).is_none(),
        "target retained: {kind} {owner} {entry}"
    );
    assert!(
        vm.core.heap.weak_value(handles[1]).is_none(),
        "handler retained: {kind} {owner} {entry}"
    );
    assert_eq!(
        vm.core.heap.weak_value(handles[2]),
        (owner == "proxy").then_some(proxy),
        "{kind} {owner} {entry}"
    );
    assert_eq!(
        vm.core.heap.weak_value(handles[3]),
        (owner != "proxy").then_some(revoke)
    );
    assert_eq!(
        vm.core.heap.weak_value(handles[4]),
        (owner == "record").then_some(record)
    );
}

fn assert_revoked_function_detached(vm: &mut Vm, program: &ResidualProgram, revoke: Value) {
    assert!(matches!(
        vm.core.heap.function(revoke),
        Some(quench_runtime::heap::FunctionRecord { env, .. }) if env.is_null()
    ));
    assert_eq!(
        vm.call_value(program, revoke, Value::UNDEFINED, &[])
            .unwrap(),
        Value::UNDEFINED
    );
}

fn retain_revocation_owner(
    vm: &mut Vm,
    owner: &str,
    proxy: Value,
    record: Value,
) -> Option<RootId> {
    match owner {
        "proxy" => Some(vm.core.heap.root(proxy)),
        "record" => Some(vm.core.heap.root(record)),
        _ => None,
    }
}

fn release_revocation_roots(vm: &mut Vm, owner_root: Option<RootId>, revoke_root: RootId) {
    if let Some(root) = owner_root {
        vm.core.heap.release_root(root);
    } else {
        vm.core.heap.release_root(revoke_root);
    }
}
