use super::*;
use crate::ExecutionInterrupt;
use crate::host::HostStatics;

impl Vm {
    #[quench_macros::test_visible]
    pub(crate) fn new<T: crate::Host>(host: T) -> Self {
        Self::new_with_execution_interrupt(host, crate::ExecutionInterrupt::default())
    }

    /// A VM that runs only code its image archived: it installs no JIT routes and no source
    /// routes, so a static executable links neither compiler.
    pub(crate) fn new_static<T: crate::Host>(host: T) -> Self {
        Self::new_static_with_builtins(host, &BuiltinTable::ALL)
    }

    /// `new_static` for an image that proved some intrinsic families unreachable: the realm
    /// installs only `builtins`' families, and a family whose installer is `None` keeps its
    /// code out of the image.
    pub(crate) fn new_static_with_builtins<T: crate::Host>(
        host: T,
        builtins: &'static super::BuiltinTable,
    ) -> Self {
        Self::with_statics(
            host,
            crate::ExecutionInterrupt::default(),
            crate::host::HostStatics::of::<T>(),
            builtins,
        )
    }

    /// A VM only ever restored from a runtime saved at rest (`HostStatics::at_rest`).
    pub(crate) fn new_at_rest<T: crate::Host>(host: T) -> Self {
        Self::with_statics(
            host,
            crate::ExecutionInterrupt::default(),
            crate::host::HostStatics::at_rest::<T>(),
            &BuiltinTable::ALL,
        )
    }

    pub(crate) fn new_restored<T: crate::Host>(host: T) -> Self {
        Self::with_statics(
            host,
            crate::ExecutionInterrupt::default(),
            crate::host::HostStatics::restored::<T>(),
            &BuiltinTable::ALL,
        )
    }

    #[quench_macros::test_visible]
    pub(crate) fn new_with_execution_interrupt<T: crate::Host>(
        host: T,
        execution_interrupt: crate::ExecutionInterrupt,
    ) -> Self {
        Self::new_with_builtins(host, execution_interrupt, &BuiltinTable::ALL)
    }

    pub(crate) fn new_with_builtins<T: Host>(
        host: T,
        execution_interrupt: ExecutionInterrupt,
        builtins: &'static BuiltinTable,
    ) -> Self {
        super::layer_hooks::enable_jit();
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
            builtins,
        )
    }

    /// Bare-realm VM used by non-JS frontends (Lua, standalone Wasm): installs only the JIT
    /// hook without JS Wasm/source routes.
    pub(crate) fn new_bare<T: Host>(host: T) -> Self {
        super::layer_hooks::enable_jit();
        Self::with_statics(
            host,
            ExecutionInterrupt::default(),
            crate::host::HostStatics::of::<T>(),
            &BuiltinTable::NONE,
        )
    }

    fn with_statics<T: Host>(
        host: T,
        interrupt: ExecutionInterrupt,
        statics: HostStatics,
        builtins: &'static BuiltinTable,
    ) -> Self {
        let program = ProgramState::new();
        let active = ActiveState::new(&program);
        let mut heap = Heap::new();
        let atom = AtomState::new(&mut heap);
        Self {
            native: NativeState::new(),
            job: JobState::new(),
            call: CallState::new(),
            execution: ExecutionState::new(interrupt, statics),
            profile: host.profile(),
            host: Box::new(host),
            builtins,
            specialized: true,
            heap,
            realm: Realm::empty(),
            proto: Prototypes::UNSET,
            frames: vec![],
            with_stack: vec![],
            placements: Default::default(),
            unpublished_placements: Default::default(),
            region_records: Default::default(),
            reuse: ReuseSlots::new(),
            specializations: Default::default(),
            program,
            proof: RuntimeProofs::new(),
            lane_stack: Default::default(),
            lane: LaneState::new(),
            active,
            scope: ScopeState::default(),
            startup_intrinsics: Default::default(),
            programs: ProgramStore::default(),
            module: ModuleState::default(),
            shapes: Shape::table(),
            shape: ShapeLayouts::new(),
            well_known_symbols: WellKnownSymbols::default(),
            private: PrivateState::default(),
            atom,
            atoms: hashbrown::HashTable::new(),
            regexp: RegExpState::default(),
            field: FieldSites::new(),
            method: MethodSites::default(),
            descriptors: FxHashMap::default(),
            eval: EvalState::default(),
        }
    }
}

impl AtomState {
    fn new(heap: &mut Heap) -> Self {
        Self {
            array_index: IndexAtoms::default(),
            sequence: Rc::new(crate::bytecode::AtomSequence::new(
                crate::bytecode::AtomTable::static_names(),
            )),
            concat_memo: Default::default(),
            classes: vec![],
            typeof_names: Self::allocate_typeof_names(heap),
            symbol_registry: FxHashMap::default(),
            length: builtins::NO_CACHED_ATOM,
            prototype: builtins::NO_CACHED_ATOM,
            to_fixed: builtins::NO_CACHED_ATOM,
            to_precision: builtins::NO_CACHED_ATOM,
            runtime: RuntimeAtoms::default(),
            meta_hooks: meta_hooks::MetaHookState::default(),
        }
    }

    /// The first string records in every heap. Their permanent roots preserve the
    /// same slots through collection and snapshot restore.
    pub(super) fn allocate_typeof_names(heap: &mut Heap) -> [Value; TYPEOF_NAMES] {
        const ASCII: [&[u8]; TYPEOF_NAMES] = {
            let mut names = [b"".as_slice(); TYPEOF_NAMES];
            let mut index = 0;
            while index < TYPEOF_NAMES {
                let name = crate::bytecode::TYPEOF_NAMES[index];
                assert!(name.is_ascii());
                names[index] = name.as_bytes();
                index += 1;
            }
            names
        };
        ASCII.map(|bytes| heap.alloc_ascii_run(bytes))
    }
}
