//! Test-support hooks of the tier controllers: a forced admission of every compile, and the priors a stress run reads.

use super::*;

#[cfg(any(test, feature = "test-support"))]
pub const TEST_PRIORS: Priors = Priors {
    interpreter_ns: 10,
    body_share: 300,
    compile_ns_per_ir: 3000,
    compile_wall_permille: 1000,
    region_entry_ns: 140,
    body_entry_ns: 330,
    base_body_share: 500,
    quick_body_share: 400,
    quick_compile_permille: 670,
    remaining_divisor: 4,
    plan_ns_per_ir: 1500,
};

#[cfg(any(test, feature = "test-support"))]
thread_local! { pub(super) static FORCED_ADMISSION: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

/// Makes the VMs this thread makes next admit every eligible compile (`ADMITTING`), as the floor
/// row does: for tests of what compiled code does, on fixtures too small to repay a compile.
#[cfg(any(test, feature = "test-support"))]
pub fn force_admission() {
    FORCED_ADMISSION.set(true);
}

#[cfg(any(test, feature = "test-support"))]
impl crate::vm::Vm {
    #[quench_macros::test_visible]
    /// A VM whose tier controllers read `rows`: a stress run needs no build of its own.
    pub(crate) fn with_tier_rows<T: crate::Host>(host: T, rows: TierRows) -> Self {
        let mut vm = Self::new(host);
        vm.program_state.programs.hold_tiers(rows.table());
        vm
    }
}
