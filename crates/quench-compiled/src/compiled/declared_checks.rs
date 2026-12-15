//! The declared parameter types a tier checks at entry. The set and its entry checks are the runtime's
//! (`quench_runtime::staged::declared_checks`), where the solve's edge tests read them too; this module names
//! them for the tiers that lower the check.

pub use quench_runtime::staged::declared_checks::*;
