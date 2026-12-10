//! A read that meets a getter stays in the lane: its site's miss is the getter's forward or its frameless call
//! (`protocol_misses::element_miss_of`), never the general step, which would call the getter through the VM's
//! frame entry on every read.
use super::*;
use quench_runtime::test_host::TestHost;

/// The handler the `GetField` record of `name`'s first read holds once `source` has run in the interpreter.
fn read_handler(source: &str, name: &str) -> *const () {
    let program = quench_runtime::Engine::specialize(source, "getter-site.js").unwrap();
    let mut vm = quench_runtime::test_support::vm(TestHost::default());
    quench_runtime::test_support::execute(&mut vm, &program).unwrap();
    let atom = vm.lookup_atom(name).unwrap();
    // The stored program, whose functions the run compiled: a function's body is made at its first call.
    let code = vm
        .programs
        .residual(super::program_store::ProgramId::MAIN)
        .unwrap();
    let (function, record) = code
        .functions
        .iter()
        .enumerate()
        .find_map(|(index, slot)| {
            slot.record()
                .filter(|f| f.name == Some(atom))
                .map(|f| (index, f))
        })
        .unwrap();
    let pc = record
        .instructions()
        .position(|i| i.op().is_get_field())
        .unwrap();
    let views = vm
        .programs
        .views_in_lane(super::program_store::ProgramId::MAIN)
        .unwrap();
    let view = super::program_store::derived_lane_view(&views[function]).unwrap();
    // SAFETY: `pc` is a record of the function's view, which the VM keeps.
    unsafe { (*view.records().add(pc)).handler }
}

#[test]
fn a_getter_read_in_a_loop_keeps_its_lane_handler() {
    let handler = read_handler(
        "var o={_v:1,get v(){return this._v}}; function run(n){var s=0;for(var i=0;i<n;i++){s=(s+o.v)|0;}return s;} for(var j=0;j<20;j++)run(100);",
        "run",
    );
    assert_ne!(handler, general_step_in_lane as Handler as *const ());
}
