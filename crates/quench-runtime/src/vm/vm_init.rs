use super::*;

impl Vm {
    #[quench_macros::test_visible]
    pub(crate) fn new<T: crate::Host>(host: T) -> Self {
        Self::new_with_execution_interrupt(host, crate::ExecutionInterrupt::default())
    }

    /// A VM that runs only code its image archived: it installs no JIT routes and no source
    /// routes, so a static executable links neither compiler.
    pub(crate) fn new_static<T: crate::Host>(host: T) -> Self {
        Self::with_statics(
            host,
            crate::ExecutionInterrupt::default(),
            crate::host::HostStatics::of::<T>(),
        )
    }

    /// `new_static` for an image that proved some intrinsic families unreachable: the realm
    /// installs only `builtins`' families, and a family whose installer is `None` keeps its
    /// code out of the image.
    pub(crate) fn new_static_with_builtins<T: crate::Host>(
        host: T,
        builtins: &'static super::BuiltinTable,
    ) -> Self {
        let mut vm = Self::with_statics(
            host,
            crate::ExecutionInterrupt::default(),
            crate::host::HostStatics::of::<T>(),
        );
        vm.core.builtins = builtins;
        vm
    }

    /// A VM only ever restored from a runtime saved at rest (`HostStatics::at_rest`).
    pub(crate) fn new_at_rest<T: crate::Host>(host: T) -> Self {
        Self::with_statics(
            host,
            crate::ExecutionInterrupt::default(),
            crate::host::HostStatics::at_rest::<T>(),
        )
    }

    pub(crate) fn new_restored<T: crate::Host>(host: T) -> Self {
        Self::with_statics(
            host,
            crate::ExecutionInterrupt::default(),
            crate::host::HostStatics::restored::<T>(),
        )
    }

    #[quench_macros::test_visible]
    pub(crate) fn new_with_execution_interrupt<T: crate::Host>(
        host: T,
        execution_interrupt: crate::ExecutionInterrupt,
    ) -> Self {
        super::layer_hooks::enable_jit();
        super::layer_hooks::install_intl();
        // A build without the WebAssembly frontend (`wasm` off) links none of its JS API.
        #[cfg(feature = "wasm")]
        super::wasm_js::enable_wasm_js();
        // A static image's support (no `source`) links no parser: its routes never install.
        #[cfg(feature = "source")]
        crate::compile::source_routes::enable();
        Self::with_statics(
            host,
            execution_interrupt,
            crate::host::HostStatics::of::<T>(),
        )
    }

    fn with_statics<T: crate::Host>(
        host: T,
        execution_interrupt: crate::ExecutionInterrupt,
        host_statics: crate::host::HostStatics,
    ) -> Self {
        let mut vm = Self {
            core: CoreState::new(host, host_statics),
            prototypes: Prototypes::new(),
            iteration_prototypes: IterationPrototypes::new(),
            job_queue: JobQueue::new(),
            call_stack: CallStack::new(),
            lanes: LaneState::new(execution_interrupt),
            program_state: ProgramState::new(),
            shape_state: ShapeState::new(),
            shape_proofs: ShapeProofs::new(),
            field_state: FieldCaches::new(),
            atom_state: AtomState::new(),
            string_state: StringState::new(),
            object_tables: ObjectTables::new(),
        };
        vm.program_state.active_context = &*vm.program_state.idle_context;
        vm.intern_typeof_names();

        if crate::trace::Dev::RcGc.on() {
            vm.core.heap.set_rc(true);
        }
        vm
    }
}
