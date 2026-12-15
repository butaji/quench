//! The statuses compiled code's callouts return, the VM facts a compiled unit reads, and the
//! stack budget compiled code runs under.

use super::*;

#[quench_macros::ext(CompiledVm)]
impl Vm {
    pub fn vm_facts(&self) -> VmFacts {
        let html_dda = self
            .host
            .globals()
            .iter()
            .any(|global| global.capability == quench_runtime::host::CapabilityId::IsHTMLDDA);
        VmFacts { html_dda }
    }
}

/// The status of a callout that raised: the VM's error (or panic) waits in
/// the context.
pub(super) const RAISED_STATUS: i64 = TRAPS.len() as i64 + 1;
#[quench_macros::test_visible]
pub(super) const TERMINATED_STATUS: i64 = quench_facts::call_record::TERMINATED_STATUS as i64;
const _: () = assert!(
    TERMINATED_STATUS == RAISED_STATUS + 1,
    "the stencils' terminated status follows the raised one"
);

pub(super) fn trap_status(trap: quench_runtime::WasmTrap) -> i64 {
    i64::from(
        trap.compiled_status()
            .expect("compiled code raises only listed traps"),
    )
}

/// Stack compiled code may use below its entry before a call traps as
/// exhausted; the interpreter's own guards bound the remainder.
pub(super) const COMPILED_STACK_BUDGET: usize = 512 * 1024;
