//! Host and core realm state of a Vm.

use super::*;

/// The host, the realm's core records and the per-realm runtime tables.
#[quench_macros::test_visible]
pub struct CoreState {
    /// Typed array views' element addresses by view (`typed_array_access::TypedViewCache`).
    pub(super) typed_views: typed_array_access::TypedViewCache,
    pub host: Box<dyn Host>,
    /// The host type's associated functions (`HostStatics::of`), the only host calls that
    /// are not methods of `host`.
    pub(crate) host_statics: crate::host::HostStatics,
    /// `Host::runs_lane`, read once: whether bodies run in the lane (`dispatch_fast`).
    pub runs_lane: bool,
    /// The intrinsic families this realm installs (`builtin_table`): `ALL` unless an image
    /// proved a family unreachable from its program.
    pub(crate) builtins: &'static BuiltinTable,
    pub specialized: bool,
    pub(crate) heap: Heap,
    pub realm: Realm,
    /// The first realm this VM initialized: the creation realm every function record without a
    /// realm override carries (`Vm::record_realm`). Set once and kept, rooted by the GC.
    pub(super) main_realm: Value,
    pub(super) natives: builtins::NativeTable,
    /// The realm's intrinsics as the host bootstrap left them (`seal_startup_intrinsics`).
    pub(super) startup_intrinsics: startup_intrinsics::StartupIntrinsics,
    pub(super) test262_agent: Test262AgentState,
    pub(super) random_state: u64,
    pub(super) profile: Profile,
}

impl CoreState {
    pub(super) fn new<T: crate::Host>(host: T, host_statics: crate::host::HostStatics) -> Self {
        let runs_lane = host.runs_lane();
        Self {
            typed_views: Default::default(),
            host: Box::new(host),
            host_statics,
            runs_lane,
            builtins: &BuiltinTable::ALL,
            specialized: true,
            heap: Heap::new(),
            realm: Realm {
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
            },
            main_realm: Value::NULL,
            natives: Default::default(),
            startup_intrinsics: Default::default(),
            test262_agent: Default::default(),
            random_state: fresh_random_seed(),
            profile: Default::default(),
        }
    }
}
