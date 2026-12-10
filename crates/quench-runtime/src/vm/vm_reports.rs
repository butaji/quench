//! Diagnostic reports of a finished or running VM: the execution-end reports.

use super::*;

impl Vm {
    pub(super) fn report_execution(&mut self) {
        self.report_bytecode();
        self.report_lane_plan();
    }
}
