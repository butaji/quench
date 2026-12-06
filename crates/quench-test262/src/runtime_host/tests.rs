//! Contract tests of the Test262 runtime host, grouped by the seam each group exercises.

use quench_runtime::ExecutionMode;

mod dynamic_source;
mod entry_contracts;
mod modules;

/// Every execution mode a contract is checked under, in the order the host reports them.
const ALL_MODES: [ExecutionMode; 3] = [
    ExecutionMode::Interpreted,
    ExecutionMode::Compiled,
    ExecutionMode::NativeOnly,
];
