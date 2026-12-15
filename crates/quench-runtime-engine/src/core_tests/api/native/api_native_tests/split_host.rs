use super::*;

impl quench_runtime::Host for SplitHost {
    // Its tests exercise no lane behaviour (`HostProfile::runs_lane`).
    fn profile(&self) -> quench_runtime::HostProfile {
        quench_runtime::HostProfile {
            runs_lane: false,
            ..quench_runtime::HostProfile::standard()
        }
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

struct SparseHost(u32);

impl quench_runtime::Host for SparseHost {
    fn write_line(&mut self, line: &str) {
        panic!("unexpected output: {line}")
    }

    fn clock_millis(&mut self) -> f64 {
        0.0
    }

    fn function_descriptor(&self, index: usize) -> Option<HostFunctionDescriptor> {
        assert_eq!(index, self.0 as usize);
        Some(HostFunctionDescriptor {
            name: "operation",
            length: 0,
            global: None,
        })
    }

    fn function_callback(&self, index: usize) -> Option<HostCallback> {
        assert_eq!(index, self.0 as usize);
        Some(probe)
    }

    fn initialize(cx: &mut NativeContext<'_>) -> Result<(), RootedError> {
        let id = HostFunctionId(cx.host_as::<Self>().0);
        let receiver = cx.undefined();
        let plain = cx.host_function(id)?;
        let captured = cx.host_function_with_data(id, plain)?;
        for operation in [plain, captured] {
            let result = cx.call_rooted(operation, receiver, &[])?;
            assert_eq!(cx.to_number(result)?, 42.0);
        }
        Ok(())
    }
}

#[test]
fn plain_and_captured_callbacks_preserve_unsigned_operation_ids() {
    let program = Engine::specialize("", "operation-id.js").unwrap();
    for id in [0, i32::MAX as u32, i32::MAX as u32 + 1, u32::MAX] {
        let host = SparseHost(id);
        Runtime::new(host).execute(&program).unwrap();
    }
}
