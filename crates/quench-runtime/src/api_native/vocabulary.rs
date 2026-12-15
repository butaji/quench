//! Host-facing vocabulary of native calls: module requests, error sources, descriptors,
//! brands, promise and collection snapshots, and the host function table entries.

use super::*;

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

/// An `Array.prototype` method the host runs as Node's primordials do (`ArrayPrototypeIndexOf`,
/// `ArrayPrototypePush`, `ArrayPrototypeSplice`): the builtin's own steps, whatever the guest
/// wrote on the prototype since.
#[derive(Clone, Copy)]
pub enum ArrayPrimordial {
    IndexOf,
    Push,
    Splice,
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
    pub(super) iterator: RootId,
    pub(super) next: RootId,
}

pub use quench_edge::types::ValueType;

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
    Boxed(BoxedBrand),
    BoxedPrimitive,
}

/// The brands of boxed primitives: the wrappers whose payload is a primitive value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoxedBrand {
    Boolean,
    Number,
    String,
    BigInt,
    Symbol,
}

impl BoxedBrand {
    /// The constructor name a wrapper of this brand reports.
    pub fn class_name(self) -> &'static str {
        match self {
            Self::Boolean => "Boolean",
            Self::Number => "Number",
            Self::String => "String",
            Self::BigInt => "BigInt",
            Self::Symbol => "Symbol",
        }
    }
}

/// A property descriptor's fields, as [[GetOwnProperty]] reports them or [[DefineOwnProperty]]
/// reads them, without a descriptor object. An absent field is `None`. This is the one shape of
/// a descriptor in the crate: the VM's record is `DescriptorFields<Value>` and its rooted form
/// `DescriptorFields<RootId>`, so the fields are defined once.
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
    pub(super) fn try_map_values<U, E>(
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

impl HostFunction {
    pub const fn descriptor(&self) -> HostFunctionDescriptor {
        HostFunctionDescriptor { name: self.name, length: self.length, global: self.global }
    }
}

/// A catalog operation with a resolved property key. The binding
/// may be an alias and is independent of the function's observable name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostBinding<'a> {
    id: HostFunctionId,
    key: &'a str,
    pub(crate) name: &'static str,
    pub(crate) length: u16,
}

impl<'a> HostBinding<'a> {
    pub(crate) const fn named(id: HostFunctionId, key: &'a str, descriptor: HostFunctionDescriptor) -> Self {
        Self { id, key, name: descriptor.name, length: descriptor.length }
    }

    pub const fn id(self) -> HostFunctionId {
        self.id
    }

    pub const fn key(self) -> &'a str {
        self.key
    }
}

impl HostBinding<'static> {
    pub const fn resolve(id: HostFunctionId, descriptor: HostFunctionDescriptor) -> Option<Self> {
        let Some(key) = descriptor.global else { return None };
        Some(Self::named(id, key, descriptor))
    }

    #[doc(hidden)]
    pub const fn count(catalog: &[HostFunctionDescriptor]) -> usize {
        let mut count = 0;
        let mut index = 0;
        while index < catalog.len() {
            count += catalog[index].global.is_some() as usize;
            index += 1;
        }
        count
    }

    #[doc(hidden)]
    pub const fn project<const N: usize>(catalog: &[HostFunctionDescriptor]) -> [Self; N] {
        let mut rows = [Self { id: HostFunctionId(0), key: "", name: "", length: 0 }; N];
        let mut index = 0;
        let mut next = 0;
        while index < catalog.len() {
            assert!(index <= u32::MAX as usize);
            let id = HostFunctionId(index as u32);
            if let Some(row) = Self::resolve(id, catalog[index]) {
                rows[next] = row;
                next += 1;
            }
            index += 1;
        }
        assert!(next == N);
        rows
    }
}
