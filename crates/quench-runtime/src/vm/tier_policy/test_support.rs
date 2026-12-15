//! Test-support hooks of the tier controllers: a forced admission of every compile, and the priors a stress run reads.

use super::*;

#[cfg(any(test, feature = "test-support"))]
pub const TEST_PRIORS: Priors = Priors {
    // The calibrated table, but a compile of 3000 ns (12,000 Ir at 4 Ir per ns) that waits on the program whole.
    costs: quench_rows::cost::CALIBRATED
        .with_ir(quench_rows::cost::CostKind::CompilePerIr, quench_rows::cost::Ir::measured(12_000))
        .with_per_mille(quench_rows::cost::CostKind::CompileWallShare, PER_MILLE),
    remaining_divisor: 4,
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
        vm.programs.hold_tiers(rows.table());
        vm
    }
}
