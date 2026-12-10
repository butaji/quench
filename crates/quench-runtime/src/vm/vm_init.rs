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
        vm.builtins = builtins;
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

    fn with_statics<T: Host>(host: T, interrupt: ExecutionInterrupt, statics: HostStatics) -> Self {
        Self {
            native: NativeState::new(),
            job: JobState::new(),
            call: CallState::new(),
            execution: ExecutionState::new(
                interrupt,
                statics,
                (host.runs_lane(), host.proper_tail_calls()),
            ),
            host: Box::new(host),
            builtins: &BuiltinTable::ALL,
            specialized: true,
            heap: Heap::new(),
            realm: Self::empty_realm(),
            proto: Prototypes::UNSET,
            frames: vec![],
            with_stack: vec![],
            reuse: ReuseSlots::new(),
            program: ProgramState::new(),
            proof: RuntimeProofs::new(),
            lane_stack: Default::default(),
            lane: LaneState::new(),
            active: ActiveState::new(),
            scope: ScopeState::default(),
            startup_intrinsics: Default::default(),
            programs: ProgramStore::default(),
            module: ModuleState::default(),
            cache_epochs: Default::default(),
            profile: Default::default(),
            shapes: Shape::table(),
            shape: ShapeLayouts::new(),
            well_known_symbols: WellKnownSymbols::default(),
            private: PrivateState::default(),
            atom: Self::empty_atoms(),
            atoms: hashbrown::HashTable::new(),
            regexp: RegExpState::default(),
            field: FieldSites::new(),
            method: MethodSites::default(),
            descriptors: FxHashMap::default(),
            eval: EvalState::new(),
        }
        .initialized()
    }

    fn empty_atoms() -> AtomState {
        AtomState {
            name_memo: Default::default(),
            text: AtomTable::default(),
            array_index: IndexAtoms::default(),
            sequence: Rc::new(crate::bytecode::AtomSequence::new(Default::default())),
            concat_memo: Default::default(),
            classes: vec![],
            dynamic_strings: None,
            typeof_names: [Value::UNDEFINED; TYPEOF_NAMES],
            symbol_registry: FxHashMap::default(),
            length: u32::MAX,
            prototype: builtins::NO_CACHED_ATOM,
            to_fixed: u32::MAX,
            to_precision: u32::MAX,
            runtime: RuntimeAtoms::default(),
            meta_hooks: meta_hooks::MetaHookState::default(),
        }
    }

    /// A realm with no globals, bindings or intrinsics installed yet.
    fn empty_realm() -> Realm {
        Realm {
            globals: Value::NULL,
            global_lexical_declarations: super::AtomSet::default(),
            global_lexical_bindings: Default::default(),
            immutable_global_lexical_bindings: FxHashSet::default(),
            global_lexical_states: FxHashMap::default(),
            parked: None,
            intrinsics: RealmIntrinsics::default(),
            jobs: std::collections::VecDeque::new(),
            template_objects: FxHashMap::default(),
            promise: Default::default(),
        }
    }

    /// What a VM needs once its fields exist: the idle context active, the `typeof` names
    /// interned, and reference counting on where the `RcGc` switch asks for it.
    fn initialized(mut self) -> Self {
        self.active.context = &*self.program.idle_context;
        self.intern_typeof_names();
        if crate::trace::Dev::RcGc.on() {
            self.heap.set_rc(true);
        }
        self
    }
}
