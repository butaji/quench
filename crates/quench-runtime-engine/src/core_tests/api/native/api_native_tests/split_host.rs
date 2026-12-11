use super::*;

impl quench_runtime::Host for SplitHost {
    // Its tests exercise no lane behaviour (`Host::runs_lane`).
    fn runs_lane(&self) -> bool {
        false
    }
    fn write_line(&mut self, _: &str) {
        panic!("unexpected output")
    }
    fn clock_millis(&mut self) -> f64 {
        0.0
    }
    fn functions(&self) -> &[HostFunction] {
        panic!("combined catalog must not be read")
    }
    fn function_count(&self) -> usize {
        2
    }
    fn function_descriptor(&self, index: usize) -> Option<HostFunctionDescriptor> {
        quench_runtime::host_functions![@descriptors;
            method "hidden" (0) => probe,
            global "catalogProbe" (2) => probe,
        ]
        .get(index)
        .copied()
    }
    fn function_callback(&self, index: usize) -> Option<HostCallback> {
        assert_eq!(
            index, 1,
            "metadata reads must not resolve callback addresses"
        );
        self.0.set(self.0.get() + 1);
        Some(probe)
    }
}
