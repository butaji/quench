use crate::vm::engine_calls::EngineVm;
use {
    super::Runtime,
    crate::{Host, JsError, RootId, RootedError, Value, vm::Vm},
};

#[path = "api_native/buffers_and_views.rs"]
mod buffers_and_views;
#[path = "api_collection.rs"]
mod collection;
#[path = "api_native/host_callbacks.rs"]
mod host_callbacks;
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
#[path = "api_native/value_conversion.rs"]
mod value_conversion;
pub use collection::CollectionContext;
#[path = "api_native_values.rs"]
mod values;
pub use values::Detach;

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

/// Opaque index into the embedding's stable native-operation table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostFunctionId(pub u32);

/// A host's synchronous module request never starts an async graph or re-enters
/// a currently evaluating module. Namespace roots use the native call's scope.
pub enum SynchronousModule<T> {
    Namespace(T),
    AsyncGraph,
    Evaluating,
}

/// How one module accept callback receives a replaced module's namespace.
pub enum ModuleAcceptArguments {
    /// `accept(callback)` or `accept(specifier, callback)`: the namespace itself.
    Namespace,
    /// `accept([specifiers], callback)`: an array of `length` with the namespace at each
    /// updated specifier's index and `undefined` elsewhere.
    NamespaceArray {
        length: usize,
        updated_indices: Vec<usize>,
    },
}

/// A module accept callback and the namespace shape it expects.
pub struct ModuleAcceptCallback {
    pub callback: RootId,
    pub arguments: ModuleAcceptArguments,
}

/// Arithmetic operations at native boundaries use the same guest coercions as code.
#[derive(Clone, Copy)]
pub enum NativeArithmetic {
    Add,
    Multiply,
    Divide,
    BitwiseAnd,
}

/// A copied projection of a genuine JavaScript activation. Native helper frames are excluded.
pub struct SourceStackFrame {
    /// UTF-16 code units preserve function names, including lone surrogates.
    pub function_name: Vec<u16>,
    /// Positive, non-reused compiled-source identity; zero is reserved for no script.
    pub script_id: u64,
    pub script_name: String,
    /// True when the activation belongs to an unnamed eval Script.
    pub is_eval: bool,
    pub line_number: u32,
    pub column_number: u32,
}

/// Compiler-owned source for an unformatted captured error, or the current activation.
/// Positions are one-based, as in source stack frames; hosts choose their API projection.
pub struct ErrorSourcePosition {
    pub source_line: Option<String>,
    pub script_name: Option<String>,
    pub line_number: u32,
    pub column_number: u32,
}

/// Private weak host reference, pruned by the core collector before slot reuse.
/// Its persistent root must be released when the host resource is discarded.
#[derive(Clone, Copy, Debug)]
pub struct HostWeakRoot(pub(crate) RootId);

/// Iterator and cached next method, owned by its NativeContext's live roots.
pub struct RootedIterator {
    iterator: RootId,
    next: RootId,
}

/// An ECMAScript language type; `Function` marks callable objects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueType {
    Undefined,
    Null,
    Boolean,
    Number,
    String,
    Symbol,
    BigInt,
    Object,
    Function,
}

impl ValueType {
    /// Whether the type is `undefined` or `null`.
    pub fn is_nullish(self) -> bool {
        matches!(self, ValueType::Undefined | ValueType::Null)
    }
}

/// The bytes an ArrayBuffer or view names. `kind` is the view's specific brand
/// (`ArrayBuffer`, `SharedArrayBuffer`, `DataView` or a typed-array constructor brand).
#[derive(Clone, Copy, Debug)]
pub struct BufferStorage {
    pub kind: BuiltinBrand,
    /// The first byte of the view (the buffer's base plus `byte_offset`); null when empty.
    pub data: *mut u8,
    pub byte_offset: usize,
    pub byte_length: usize,
    /// Element count for a typed array, otherwise the byte length.
    pub length: usize,
    pub buffer: RootId,
}

/// Builtin methods a host's native step can require to be the realm's own
/// (`NativeContext::builtins_intact`): a step that computes what guest code calling them
/// would compute is unobservable only while that code would reach them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntactBuiltin {
    StringCharCodeAt,
    StringIncludes,
    RegExpTest,
    RegExpExec,
}

/// Builtin internal-slot brands, independent of prototypes and guest property hooks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuiltinBrand {
    External,
    Date,
    RegExp,
    NativeError,
    Promise,
    Map,
    Set,
    WeakMap,
    WeakSet,
    Proxy,
    ArrayBuffer,
    SharedArrayBuffer,
    AnyArrayBuffer,
    DataView,
    TypedArray,
    ArrayBufferView,
    Uint8Array,
    Uint8ClampedArray,
    Uint16Array,
    Uint32Array,
    Int8Array,
    Int16Array,
    Int32Array,
    BigInt64Array,
    BigUint64Array,
    Float16Array,
    Float32Array,
    Float64Array,
    ArgumentsObject,
    AsyncFunction,
    GeneratorFunction,
    GeneratorObject,
    MapIterator,
    SetIterator,
    ModuleNamespaceObject,
    BooleanObject,
    NumberObject,
    StringObject,
    SymbolObject,
    BigIntObject,
    BoxedPrimitive,
}

/// A property descriptor's fields, as [[GetOwnProperty]] reports them or [[DefineOwnProperty]]
/// reads them, without a descriptor object. An absent field is `None`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DescriptorFields<T = RootId> {
    pub value: Option<T>,
    pub writable: Option<bool>,
    pub get: Option<T>,
    pub set: Option<T>,
    pub enumerable: Option<bool>,
    pub configurable: Option<bool>,
}

impl<T> Default for DescriptorFields<T> {
    fn default() -> Self {
        Self {
            value: None,
            writable: None,
            get: None,
            set: None,
            enumerable: None,
            configurable: None,
        }
    }
}

impl<T> DescriptorFields<T> {
    fn try_map_values<U, E>(
        self,
        mut map: impl FnMut(T) -> Result<U, E>,
    ) -> Result<DescriptorFields<U>, E> {
        Ok(DescriptorFields {
            value: self.value.map(&mut map).transpose()?,
            writable: self.writable,
            get: self.get.map(&mut map).transpose()?,
            set: self.set.map(&mut map).transpose()?,
            enumerable: self.enumerable,
            configurable: self.configurable,
        })
    }
}

/// A real Promise's current settlement, without running reactions or guest hooks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PromiseSnapshot<T = RootId> {
    Pending,
    Fulfilled(T),
    Rejected(T),
}

/// Flat native collection entries, preserving the current iterator position.
#[derive(Debug)]
pub struct CollectionPreview<T = RootId> {
    pub entries: Vec<T>,
    pub is_key_value: bool,
}

/// Intrinsic payload snapshot. Value roots remain scoped to the native callback.
#[derive(Debug)]
pub enum BuiltinData<T = RootId> {
    Primitive { brand: BuiltinBrand, value: T },
    Bytes { brand: BuiltinBrand, bytes: Vec<u8> },
    Map(Vec<(T, T)>),
    Set(Vec<T>),
    RegExp,
    Error,
    Opaque,
}

impl<T> BuiltinData<T> {
    pub(crate) fn map_values<U>(self, mut map: impl FnMut(T) -> U) -> BuiltinData<U> {
        match self {
            Self::Primitive { brand, value } => BuiltinData::Primitive {
                brand,
                value: map(value),
            },
            Self::Bytes { brand, bytes } => BuiltinData::Bytes { brand, bytes },
            Self::Map(entries) => BuiltinData::Map(
                entries
                    .into_iter()
                    .map(|(key, value)| (map(key), map(value)))
                    .collect(),
            ),
            Self::Set(entries) => BuiltinData::Set(entries.into_iter().map(map).collect()),
            Self::RegExp => BuiltinData::RegExp,
            Self::Error => BuiltinData::Error,
            Self::Opaque => BuiltinData::Opaque,
        }
    }
}

pub type HostCallback =
    for<'a> fn(&mut NativeContext<'a>, RootId, &[RootId]) -> Result<RootId, RootedError>;

/// Stable operation metadata, independent of its executable callback address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostFunctionDescriptor {
    pub name: &'static str,
    pub length: u16,
    pub global: Option<&'static str>,
}

/// One authority for a native operation's descriptor and Rust implementation.
pub struct HostFunction {
    pub name: &'static str,
    pub length: u16,
    pub global: Option<&'static str>,
    pub call: HostCallback,
}

/// Declare global and module-owned native descriptors from one binding table.
#[macro_export]
macro_rules! host_functions {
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
    ($( $(#[$attribute:meta])* $scope:ident $name:literal ($length:literal) => $callback:path ),* $(,)?) => {
        &[$($(#[$attribute])* $crate::HostFunction {
            name: $name,
            length: $length,
            global: $crate::host_functions!(@global $scope $name),
            call: $callback,
        }),*]
    };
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
        if roots.capacity() <= RETAINED_NATIVE_ROOT_LIST_CAPACITY {
            roots.clear();
            self.vm.native_root_lists.push(roots);
        }
    }
}

impl<H: crate::Host> Runtime<H> {
    /// Create a persistent native callable from this host's stable table.
    pub fn host_function(&mut self, id: HostFunctionId) -> Result<RootId, RootedError> {
        match self.vm.create_host_function(id) {
            Ok(value) => Ok(self.root(value)),
            Err(error) => Err(RootedError::retain(&mut self.vm, error)),
        }
    }

    pub fn host_constructor(&mut self, id: HostFunctionId) -> Result<RootId, RootedError> {
        match self.vm.create_host_constructor(id) {
            Ok(value) => Ok(self.root(value)),
            Err(error) => Err(RootedError::retain(&mut self.vm, error)),
        }
    }
}
