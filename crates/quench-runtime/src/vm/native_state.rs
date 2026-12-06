//! Native code's state the VM holds (`NativeState`).

use super::*;

/// Native code's state: native frames and roots, the native table and compiled-tier bookkeeping.
#[quench_macros::test_visible]
pub struct NativeState {
    /// Typed array views' element addresses by view (`typed_array_access::TypedViewCache`).
    pub(super) typed_views: typed_array_access::TypedViewCache,
    /// VM-wide running-job admission for native microtask checkpoints.
    pub(super) microtask_running: bool,
    pub(super) table: builtins::NativeTable,
    pub(super) stack_frames: Vec<(usize, String)>,
    /// Emptied root lists of finished native calls, reused by the next `NativeContext`.
    pub(crate) root_lists: Vec<Vec<RootId>>,
    /// Idle JS entry contexts, one per nesting level reached: an entry takes one and a
    /// reentrant entry under it another, so nested native calls allocate none.
    #[allow(clippy::vec_box)]
    #[cfg_attr(not(feature = "native-execution"), allow(dead_code))]
    pub(super) js_contexts: Vec<Box<crate::vm::engine_types::CallContext>>,
    /// The environments native Wasm code holds across its calls into other instances.
    pub roots: Box<crate::vm::engine_types::NativeRoots>,
    pub execution_rejections: u64,
    /// Numeric function bodies whose compile runs on the code generator's thread (`Vm::js_tier_compile`).
    pub js_tier_pending: FxHashMap<
        (ProgramId, u32),
        jit_backend::OffThread<Option<crate::vm::engine_types::NumericImage>>,
    >,
    #[cfg(feature = "native-execution")]
    pub program_resolver: Option<Box<engine_types::NativeProgramResolver>>,
    /// The native each intrinsic name read so far stands for (`bytecode::intrinsic_name_native`),
    /// indexed by atom and recorded by its first read (`load_name_resolve_miss`); it lives as long
    /// as the atoms.
    pub intrinsics: Vec<Option<Native>>,
    /// Each native's family, by discriminant, derived on its first call (`Vm::native_family_of`).
    pub(super) families: Vec<operations::NativeFamily>,
    /// The collation `String.prototype.localeCompare` resolves without locales or options
    /// (`Vm::locale_compare_collation`); the host's default locale fixes it.
    pub default_collation: Option<std::rc::Rc<intl_core::Collation>>,
    pub(super) random_state: u64,
}

impl NativeState {
    /// The state of a VM just made.
    pub(super) fn new() -> Self {
        Self {
            typed_views: Default::default(),
            microtask_running: false,
            table: Default::default(),
            stack_frames: vec![],
            root_lists: vec![],
            js_contexts: Vec::new(),
            roots: crate::vm::engine_types::NativeRoots::new(),
            execution_rejections: 0,
            js_tier_pending: FxHashMap::default(),
            #[cfg(feature = "native-execution")]
            program_resolver: None,
            intrinsics: Vec::new(),
            families: Vec::new(),
            default_collation: None,
            random_state: fresh_random_seed(),
        }
    }
}
