//! Diagnostic reports of a finished or running VM: the profile-gated and execution-end reports.

use super::*;

impl Vm {
    pub(super) fn report_execution(&mut self, program: &ResidualProgram) {
        self.report_bytecode();
        self.report_lane_plan();
        self.profile
            .report(&self.heap, ProgramId::MAIN.raw(), program);
    }
}
