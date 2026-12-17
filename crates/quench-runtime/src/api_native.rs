use crate::vm::engine_calls::EngineVm;
use crate::vm::host_function::HostShape;
use {
    super::Runtime,
    crate::{Host, JsError, RootId, RootedError, Value, vm::Vm},
};

#[path = "api_native/buffers_and_views.rs"]
mod buffers_and_views;
#[path = "api_collection.rs"]
mod collection;
#[path = "api_native/coroutines.rs"]
mod coroutines;
#[path = "api_native/host_callbacks.rs"]
mod host_callbacks;
pub use host_callbacks::{HostClosure, HostGlobals, HostRecord};
#[path = "api_native/lazy_properties.rs"]
mod lazy_properties;
#[path = "api_native/promises_and_microtasks.rs"]
mod promises_and_microtasks;
#[path = "api_native/property_access.rs"]
mod property_access;
#[path = "api_native/scope_roots.rs"]
mod scope_roots;
#[path = "api_native/scripts_and_modules.rs"]
mod scripts_and_modules;
#[path = "api_native/structured_clone.rs"]
mod structured_clone;
#[path = "api_native/table_and_meta.rs"]
mod table_and_meta;
#[path = "api_native/value_conversion.rs"]
mod value_conversion;
pub use crate::vm::{CoroutineResume, CoroutineStatus, META_HOOK_COUNT, MetaHook};
pub use collection::CollectionContext;
#[path = "api_native_values.rs"]
mod values;
pub use values::Detach;
#[path = "api_native/vocabulary.rs"]
mod vocabulary;
pub use vocabulary::{
    ArrayPrimordial, BoxedBrand, BufferStorage, BuiltinBrand, BuiltinData, CollectionPreview,
    DescriptorFields, ErrorSourcePosition, HostCallback, HostFunction, HostFunctionDescriptor, HostFunctionId, HostBinding,
    HostWeakRoot, IntactBuiltin, ModuleAcceptArguments, ModuleAcceptCallback, NativeArithmetic,
    PromiseSnapshot, RootedIterator, SourceStackFrame, SynchronousModule, ValueType,
};

/// Immutable host Script code compiled for one runtime state. It retains no
/// guest objects; each evaluation creates fresh runtime metadata and functions
/// in the chosen realm. A reset or another runtime invalidates this handle.
#[derive(Clone)]
pub struct PreparedScript {
    pub program: std::rc::Rc<crate::ResidualProgram>,
    #[cfg(feature = "native-execution")]
    pub native: Option<std::rc::Rc<crate::vm::engine_types::NativeJsCode>>,
}

/// A logical host Script with one source identity and separate execution caches
/// in each realm. The handle owns code, not guest objects or realm globals.
#[quench_macros::test_visible]
#[derive(Clone)]
pub struct CompiledScript {
    pub(crate) state: std::rc::Rc<CompiledScriptState>,
}

#[quench_macros::test_visible]
pub(crate) struct CompiledScriptState {
    pub(crate) program: std::rc::Rc<crate::ResidualProgram>,
    pub(crate) source: crate::vm::ProgramId,
}

/// An embedder's hooks for its scripted serializer (V8's `ValueSerializer::Delegate`).
pub trait SerializerDelegate {
    /// Write a host object's contents; its tag is already written. A returned value is
    /// written next, through the same serializer.
    fn write_host_object(
        &mut self,
        context: &mut NativeContext<'_>,
        output: &crate::WireOutput,
        object: RootId,
    ) -> Result<Option<RootId>, RootedError>;
    fn shared_array_buffer_id(
        &mut self,
        context: &mut NativeContext<'_>,
        buffer: RootId,
    ) -> Result<u32, RootedError>;
    /// The exception for a value that cannot be cloned, already thrown.
    fn data_clone_error(&mut self, context: &mut NativeContext<'_>, message: &str) -> RootedError;
}

/// An embedder's hooks for its scripted deserializer (V8's `ValueDeserializer::Delegate`).
pub trait DeserializerDelegate {
    fn read_host_object(
        &mut self,
        context: &mut NativeContext<'_>,
        input: &crate::SharedWireInput,
    ) -> Result<crate::HostObjectRead<RootId>, RootedError>;
    fn shared_array_buffer(
        &mut self,
        context: &mut NativeContext<'_>,
        id: u32,
    ) -> Result<RootId, RootedError>;
}

/// Embedder delegates seen as the serializer's internal hooks: each call runs in a
/// native scope over the VM.
struct Scripted<'d, D: ?Sized>(&'d mut D);

fn hook_value(
    context: &mut NativeContext<'_>,
    result: Result<RootId, RootedError>,
) -> Result<Value, JsError> {
    result
        .map(|root| context.vm.root_value(root).unwrap_or(Value::UNDEFINED))
        .map_err(|error| error.error)
}

impl<D: SerializerDelegate + ?Sized> crate::vm::WriteHooks for Scripted<'_, D> {
    fn write_host_object(
        &mut self,
        vm: &mut Vm,
        _: &crate::ResidualProgram,
        output: &crate::WireOutput,
        object: Value,
    ) -> Result<Option<Value>, JsError> {
        let mut context = NativeContext::new(vm);
        let object = context.scoped_value(object);
        match self.0.write_host_object(&mut context, output, object) {
            Ok(Some(next)) => hook_value(&mut context, Ok(next)).map(Some),
            Ok(None) => Ok(None),
            Err(error) => Err(error.error),
        }
    }

    fn shared_array_buffer_id(
        &mut self,
        vm: &mut Vm,
        _: &crate::ResidualProgram,
        buffer: Value,
    ) -> Result<u32, JsError> {
        let mut context = NativeContext::new(vm);
        let buffer = context.scoped_value(buffer);
        self.0
            .shared_array_buffer_id(&mut context, buffer)
            .map_err(|error| error.error)
    }

    fn data_clone_error(
        &mut self,
        vm: &mut Vm,
        _: &crate::ResidualProgram,
        message: &str,
    ) -> JsError {
        let mut context = NativeContext::new(vm);
        self.0.data_clone_error(&mut context, message).error
    }
}

impl<D: DeserializerDelegate + ?Sized> crate::vm::ReadHooks for Scripted<'_, D> {
    fn read_host_object(
        &mut self,
        vm: &mut Vm,
        _: &crate::ResidualProgram,
        input: &crate::SharedWireInput,
    ) -> Result<crate::HostObjectRead<Value>, JsError> {
        let mut context = NativeContext::new(vm);
        match self.0.read_host_object(&mut context, input) {
            Ok(crate::HostObjectRead::Object(object)) => {
                hook_value(&mut context, Ok(object)).map(crate::HostObjectRead::Object)
            }
            Ok(crate::HostObjectRead::NextValue) => Ok(crate::HostObjectRead::NextValue),
            Err(error) => Err(error.error),
        }
    }

    fn shared_array_buffer(
        &mut self,
        vm: &mut Vm,
        _: &crate::ResidualProgram,
        id: u32,
    ) -> Result<Value, JsError> {
        let mut context = NativeContext::new(vm);
        let result = self.0.shared_array_buffer(&mut context, id);
        hook_value(&mut context, result)
    }
}

/// Declare global and module-owned native descriptors from one binding table.
#[macro_export]
macro_rules! host_functions {
    // Only the compact projection is emitted. Combined and split catalogs
    // share the same declaration order without retaining callback addresses.
    (@globals $catalog:expr) => {{
        ::std::borrow::Cow::Borrowed(&$crate::host_functions!(@global_rows $catalog)[..])
    }};
    (@global_record $catalog:expr) => {{
        const RECORD: $crate::HostGlobals =
            $crate::HostGlobals::new($crate::host_functions!(@global_rows $catalog));
        RECORD
    }};
    (@global_rows $catalog:expr) => {{
        const DESCRIPTORS: &[$crate::HostFunctionDescriptor] = &{
            let mut entries = [$crate::HostFunctionDescriptor {
                name: "", length: 0, global: None,
            }; $catalog.len()];
            let mut index = 0;
            while index < entries.len() {
                entries[index] = $catalog[index].descriptor();
                index += 1;
            }
            entries
        };
        $crate::host_functions!(@binding_rows DESCRIPTORS)
    }};
    (@global_descriptors $catalog:expr) => {{
        ::std::borrow::Cow::Borrowed(&$crate::host_functions!(@binding_rows $catalog)[..])
    }};
    (@binding_rows $catalog:expr) => {{
        const N: usize = $crate::HostBinding::count($catalog);
        const ROWS: &[$crate::HostBinding<'static>; N] = &$crate::HostBinding::project($catalog);
        ROWS
    }};
    // Both split descriptors and combined HostFunctions use catalog order as identity.
    (@id $catalog:expr, $name:expr) => {{
        let mut index = 0;
        loop {
            assert!(index < $catalog.len(), "unregistered host operation");
            if $crate::property_names::same_text($catalog[index].name, $name) {
                assert!(index <= u32::MAX as usize);
                break $crate::HostFunctionId(index as u32);
            }
            index += 1;
        }
    }};
    // A host operation may run beside a frameless activation only by declaration.
    (@beside) => { false };
    (@beside beside) => { true };
    (@beside leaf) => { true };
    // A host operation runs no guest code (`Host::host_function_runs_no_guest_code`) only by declaration.
    (@leaf) => { false };
    (@leaf beside) => { false };
    (@leaf leaf) => { true };
    (@policies $vis:vis $table:ident, $catalog:ident; $($flags:tt)*) => {
        $vis const $table: $crate::bitset::ConstBitSet<{
            $crate::bitset::words_for($catalog.len())
        }> = $crate::bitset::ConstBitSet::from_flags(&[$($flags)*]);
    };
    // Grouped catalogs project the same entries into the dispatch table and named
    // member lists. An underscore group holds only globals and private callbacks.
    (@catalog $vis:vis $catalog:ident, $beside:ident, $leaf:ident, $intrinsics:ident; $($group:tt $([$($prefix:expr),*])? {
        $($scope:ident $name:literal ($arity:literal $(, $policy:ident)?) => $call:path
            $([$key:expr])? $(as $field:literal)? $(, $intrinsic:ident)?;)*
    })*) => {
        $vis const $catalog: &[$crate::HostFunction] = $crate::host_functions! {
            $($($scope $name ($arity) => $call $([$key])?,)*)*
        };
        $crate::host_functions!(@policies $vis $beside, $catalog;
            $($($crate::host_functions!(@beside $($policy)?),)*)*
        );
        $crate::host_functions!(@policies $vis $leaf, $catalog;
            $($($crate::host_functions!(@leaf $($policy)?),)*)*
        );
        $vis const $intrinsics: &[Option<$crate::HostIntrinsic>] = &[
            $($($crate::host_functions!(@intrinsic $($intrinsic)?),)*)*
        ];
        $($crate::host_functions!(@members $group [$($($prefix),*)?], $catalog; $($(($field, $name),)?)*);)*
    };
    (@intrinsic) => { None };
    (@intrinsic $kind:ident) => { Some($crate::HostIntrinsic::$kind) };
    (@members _ [], $catalog:ident;) => {};
    (@members $table:ident [$($prefix:expr),*], $catalog:ident; $(($field:literal, $name:expr),)*) => {
        pub(super) const $table: $crate::HostRecord<{ <[&str]>::len(&[$($prefix),*]) }> = {
            const NAMES: &[&str] = &[$($prefix,)* $($field,)*];
            const METHODS: &[$crate::HostFunctionId] =
                &[$($crate::host_functions!(@id $catalog, $name),)*];
            $crate::HostRecord::new(NAMES, METHODS)
        };
    };
    (@descriptors; $( $(#[$attribute:meta])* $scope:ident $name:literal ($length:literal) => $callback:path ),* $(,)?) => {
        &[$($(#[$attribute])* $crate::HostFunctionDescriptor {
            name: $name,
            length: $length,
            global: $crate::host_functions!(@global $scope $name),
        }),*]
    };
    (@callbacks; $( $(#[$attribute:meta])* $scope:ident $name:literal ($length:literal) => $callback:path ),* $(,)?) => {
        &[$($(#[$attribute])* { $callback as $crate::HostCallback }),*]
    };
    ($( $(#[$attribute:meta])* $scope:ident $name:literal ($length:literal) => $callback:path $([$key:expr])? ),* $(,)?) => {
        &[$($(#[$attribute])* $crate::HostFunction {
            name: $name,
            length: $length,
            global: $crate::host_functions!(@global $scope $name $([$key])?),
            call: $callback,
        }),*]
    };
    (@global global $name:literal [$key:expr]) => { Some($key) };
    (@global global $name:literal) => { Some($name) };
    (@global method $name:literal) => { None };
}

/// Borrowed shared-VM access during a Rust native call. Roots created here
/// expire when the call returns. `retain` explicitly promotes a root for the
/// host to release later; fresh execution invalidates promoted roots too.
pub struct NativeContext<'a> {
    vm: &'a mut Vm,
    /// The listed roots this scope releases one by one when it ends.
    roots: Vec<RootId>,
    /// Where this scope's scoped roots (`scoped_value`) begin on the root table's stack,
    /// which its end truncates to.
    scoped_height: usize,
    /// `new.target` when this context runs a host constructor's [[Construct]].
    new_target: Option<Value>,
}

/// Where a native scope's roots begin (`NativeContext::root_scope_mark`): the roots made
/// after it, listed or scoped, are a nested scope's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RootScopeMark {
    listed: usize,
    scoped: usize,
}

impl<'a> NativeContext<'a> {
    /// The core string representation's maximum UTF-16 code-unit count.
    pub const MAX_STRING_CODE_UNITS: usize = crate::vm::wtf16::MAX_STRING_UNITS;

    #[quench_macros::test_visible]
    pub(crate) fn new(vm: &'a mut Vm) -> Self {
        Self::with_new_target(vm, None)
    }
}

/// The largest root list a finished native call returns for reuse; a call that scoped more
/// values frees its list rather than keep that capacity alive for every later call.
const RETAINED_NATIVE_ROOT_LIST_CAPACITY: usize = 256;

impl Drop for NativeContext<'_> {
    fn drop(&mut self) {
        self.vm.release_root_scope(self.scoped_height);
        for root in &self.roots {
            self.vm.release_root(*root);
        }
        let mut roots = std::mem::take(&mut self.roots);
        if roots.capacity() != 0 && roots.capacity() <= RETAINED_NATIVE_ROOT_LIST_CAPACITY {
            roots.clear();
            self.vm.native.root_lists.push(roots);
        }
    }
}

impl<H: crate::Host> Runtime<H> {
    /// The string names of the active realm's global object's own properties: every global the
    /// realm and its host bind.
    pub fn global_names(&mut self) -> Vec<String> {
        // A fresh runtime has no realm yet. Install its bindings on
        // demand, without executing a guest entry or resetting a live VM.
        if self.vm.embedding_program().is_err()
            && self.vm.initialize_shared(&Default::default(), super::RealmScope::Complete).is_err()
        {
            return Vec::new();
        }
        let mut context = NativeContext::new(&mut self.vm);
        let global = context.global_object();
        let keys = context.own_keys_rooted(global).unwrap_or_default();
        keys.into_iter()
            .filter_map(|key| context.string_text(key).ok().flatten())
            .collect()
    }

    /// Create a persistent native callable from this host's stable table.
    pub fn host_function(&mut self, id: HostFunctionId) -> Result<RootId, RootedError> {
        match self.vm.create_host_function(id, HostShape::Function, None, None) {
            Ok(value) => Ok(self.root(value)),
            Err(error) => Err(RootedError::retain(&mut self.vm, error)),
        }
    }

    pub fn host_constructor(&mut self, id: HostFunctionId) -> Result<RootId, RootedError> {
        match self.vm.create_host_function(id, HostShape::Constructor, None, None) {
            Ok(value) => Ok(self.root(value)),
            Err(error) => Err(RootedError::retain(&mut self.vm, error)),
        }
    }
}
