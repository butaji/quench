//! VM regressions: osr number conversions.

use super::*;
mod relations_and_remainders;
mod wrapping_and_bounds;

/// Runs `program` in a compiled-mode VM with JS entry specializations disabled, capturing its output.
fn execute_compiled_script(
    program: &quench_runtime::ResidualProgram,
) -> (Vm, Rc<RefCell<Vec<String>>>) {
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.program_state.programs.disable_js_entry_specializations();
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    vm.execute(program).unwrap();
    (vm, output)
}
