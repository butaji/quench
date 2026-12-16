use super::*;

impl quench_runtime::Host for SplitHost {
    fn profile(&self) -> quench_runtime::HostProfile {
        quench_runtime::HostProfile::without_lane()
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

#[test]
fn host_record_prefix_and_aliases_survive_collection() {
    use quench_runtime::{Host, HostFunction, HostFunctionId, HostRecord};
    struct Catalog;
    fn echo(cx: &mut NativeContext<'_>, _: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
        Ok(args.first().copied().unwrap_or_else(|| cx.undefined()))
    }
    impl Host for Catalog {
        fn write_line(&mut self, _: &str) { unreachable!() }
        fn clock_millis(&mut self) -> f64 { 0.0 }
        fn functions(&self) -> &[HostFunction] {
            quench_runtime::host_functions![method "echo" (1) => echo,]
        }
        fn initialize(cx: &mut NativeContext<'_>) -> Result<(), RootedError> {
            static NAMES: &[&str] = &["token", "first", "second"];
            const RECORD: HostRecord<1> = HostRecord::new(NAMES, &[HostFunctionId(0); 2]);
            let token = cx.object_rooted()?;
            let short = cx.record_rooted(true, &NAMES[..1], &[token])?;
            let full = RECORD.create(cx, [token])?;
            let global = cx.global_root()?;
            for (name, value) in [("short", short), ("full", full)] {
                let key = cx.string_rooted(name);
                assert!(cx.set_property_rooted(global, key, value, global)?);
            }
            cx.collect()
        }
    }
    let source = r#"
        const f = full.first;
        if (Object.keys(short).join() !== 'token' || Object.getPrototypeOf(full) !== null ||
            Object.keys(full).join() !== 'token,first,second' || f.name !== 'echo' ||
            f.length !== 1 || f === full.second || f(short.token) !== full.token) throw Error('record');
        full.first = 7;
        if (!delete full.second || full.first !== 7 || 'second' in full) throw Error('mutation');
    "#;
    Runtime::new(Catalog).execute(&Engine::specialize(source, "record.js").unwrap()).unwrap();
}
