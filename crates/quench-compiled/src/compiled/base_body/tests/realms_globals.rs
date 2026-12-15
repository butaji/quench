//! Realms and globals in a body: callees of another realm, global counters and accessors.

use super::*;

/// A callee of the realm active when a body is compiled may be inlined; once another realm is active
/// the same function belongs to a foreign one, and the fold is refused (its rows would read the
/// active realm's globals, not its own).
#[test]
fn a_callee_of_another_realm_is_not_inlinable() {
    let program = Engine::specialize("function g(x) { return x + 1; }", "realm.js").unwrap();
    let mut vm = quench_runtime::test_support::vm(TestHost::default());
    quench_runtime::test_support::execute(&mut vm, &program).unwrap();
    let atom = vm.lookup_atom("g").unwrap();
    let callee = vm.own_property(vm.realm.globals, atom).unwrap();
    let Some(quench_runtime::tier_surface::FunctionRecord {
        kind: quench_runtime::tier_surface::FunctionKind::User(_, function),
        ..
    }) = vm.function_record(callee)
    else {
        panic!("a script function")
    };
    let function = *function;
    let residual = vm.programs.get(vm.active.program).unwrap();
    assert!(
        vm.same_realm_user_target(callee).is_some(),
        "the function belongs to the active realm"
    );
    let foreign = vm.create_realm_global(&program).unwrap();
    vm.switch_realm_global(foreign);
    assert!(
        vm.inlinable_callee(&residual, callee, function).is_none(),
        "a callee of another realm is not folded"
    );
}

/// A global counter read and written by name, and the `typeof` of a global, run as rows over the
/// global object's slot (held under its layout), so a body makes none of them leave.
#[test]
fn global_counter_loops_run_in_a_body_without_leaving() {
    assert_bodies_never_leave(
        "var counter = 0;
         function bump(n) { for (let i = 0; i < n; i++) { counter = (counter + i) | 0; } return counter; }
         function kind() { return typeof counter; }
         let t = 0; for (let k = 0; k < 300; k++) t = (t + bump(9)) | 0;
         print(t); print(counter); print(kind());",
    );
}

/// A global redefined as an accessor retires the code that held its slot: the writes and reads that
/// follow are the accessor's, as in the interpreter, and so is a store of another type.
#[test]
fn a_global_redefined_as_an_accessor_retires_the_bodies_that_held_it() {
    let (interpreted, compiled, [runs, _]) = run_both(
        "globalThis.total = 0; let reads = 0;
         function bump(n) { for (let i = 0; i < n; i++) { total = (total + i) | 0; } return total; }
         let t = 0; for (let k = 0; k < 300; k++) t = (t + bump(5)) | 0;
         print(t);
         Object.defineProperty(globalThis, 'total', { get() { reads++; return 3; }, set(v) { reads += 10; }, configurable: true });
         for (let k = 0; k < 20; k++) t = (t + bump(5)) | 0;
         print(t); print(reads); print(typeof total);
         total = 'text'; print(typeof total); print(bump(2));",
    );
    assert_eq!(interpreted, compiled);
    assert!(runs > 100, "the body ran {runs} times");
}

