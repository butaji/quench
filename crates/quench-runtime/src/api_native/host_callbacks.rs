//! Native context API: host callbacks.

use super::*;
use crate::vm::host_function::HostShape;

/// A host operation with a fixed private capture layout. Captures live in
/// the traced callback environment and never need a guest object or array.
#[derive(Clone, Copy)]
pub struct HostClosure<const N: usize>(HostFunctionId);

impl<const N: usize> HostClosure<N> {
    pub const fn new(id: HostFunctionId) -> Self {
        Self(id)
    }

    pub fn bind(self, cx: &mut NativeContext<'_>, roots: [RootId; N]) -> Result<RootId, RootedError> {
        let mut values = [Value::UNDEFINED; N];
        for (slot, root) in values.iter_mut().zip(roots) {
            *slot = cx.vm.embedding_value(root).map_err(|error| cx.error(error))?;
        }
        let result = cx.vm.create_host_function_with_captures(self.0, &values);
        cx.completion(result)
    }

    pub fn captures(self, cx: &mut NativeContext<'_>) -> Result<[RootId; N], RootedError> {
        let values = cx.vm.host_captures::<N>(self.0).map_err(|error| cx.error(error))?;
        Ok(values.map(|value| cx.scoped_value(value)))
    }
}

const fn validate_record_names(names: &[&str]) {
    let mut i = 0;
    while i < names.len() {
        let bytes = names[i].as_bytes();
        assert!(!bytes.is_empty() && !bytes[0].is_ascii_digit());
        let mut j = 0;
        while j < i {
            assert!(!crate::property_names::same_text(names[i], names[j]));
            j += 1;
        }
        i += 1;
    }
}

/// A static catalog whose keys can be projected directly onto a fresh record.
/// The ordered bindings also serve abstract lookup and populated realms.
#[derive(Clone, Copy)]
pub struct HostGlobals(&'static [HostBinding<'static>]);

impl HostGlobals {
    pub const fn new<const N: usize>(bindings: &'static [HostBinding<'static>; N]) -> Self {
        let mut names = [""; N];
        let mut i = 0;
        while i < N {
            names[i] = bindings[i].key();
            i += 1;
        }
        validate_record_names(&names);
        Self(bindings)
    }

    /// Abstract lookup and installation on populated holders must agree
    /// with fresh allocation even if a host also overrides the legacy list.
    pub(crate) fn for_host(
        host: &(impl crate::Host + ?Sized),
    ) -> std::borrow::Cow<'static, [HostBinding<'static>]> {
        match host.global_record() {
            Some(record) => std::borrow::Cow::Borrowed(record.bindings()),
            None => host.global_functions(),
        }
    }

    pub const fn bindings(self) -> &'static [HostBinding<'static>] {
        self.0
    }
}

/// A fresh, prototype-free record with N supplied values followed by catalog
/// methods. The same ordered declaration feeds abstract lookup and allocation.
#[derive(Clone, Copy)]
pub struct HostRecord<const N: usize> {
    names: &'static [&'static str],
    methods: &'static [HostFunctionId],
}

impl<const N: usize> HostRecord<N> {
    /// Catalogs only admit distinct non-index names. Restrict the first byte
    /// so no numeric spelling can require indexed storage.
    pub const fn new(names: &'static [&'static str], methods: &'static [HostFunctionId]) -> Self {
        assert!(names.len() == N + methods.len());
        validate_record_names(names);
        Self { names, methods }
    }

    pub fn methods(self) -> impl Iterator<Item = (&'static str, HostFunctionId)> {
        self.names[N..].iter().copied().zip(self.methods.iter().copied())
    }

    /// Build once at the final shape. No partially installed object can escape.
    pub fn create(self, cx: &mut NativeContext<'_>, values: [RootId; N]) -> Result<RootId, RootedError> {
        let result = cx.vm.create_embedding_record(true, self.names, &values, self.methods);
        cx.completion(result)
    }
}

impl<'a> NativeContext<'a> {
    /// Install a host's declared operations as ordinary own data properties.
    /// The target is a fresh record owned by the host, as during global setup.
    pub fn install_host_functions(
        &mut self,
        target: RootId,
        members: &[(&str, HostFunctionId)],
    ) -> Result<(), RootedError> {
        let target = self.vm.embedding_value(target).map_err(|e| self.error(e))?;
        for &(key, id) in members {
            self.vm
                .install_host_function(target, key, id)
                .map_err(|error| self.error(error))?;
        }
        Ok(())
    }

    /// Capture a guest value as private native environment data, traced by the VM.
    pub fn host_function_with_data(
        &mut self,
        id: HostFunctionId,
        data: RootId,
    ) -> Result<RootId, RootedError> {
        self.host_callable(id, HostShape::Function, None, Some(data))
    }

    pub fn host_function_data(&mut self) -> Result<RootId, RootedError> {
        let result = self.vm.host_function_data();
        self.completion(result)
    }

    pub fn host_mut(&mut self) -> &mut dyn Host {
        &mut *self.vm.host
    }

    pub(crate) fn host_statics(&self) -> crate::host::HostStatics {
        self.vm.execution.host_statics
    }

    /// The host as its own type. The VM names no host type; a native written for one host
    /// recovers it here (one type check, which the host's natives assume).
    #[inline]
    pub fn host_as<T: Host>(&mut self) -> &mut T {
        crate::host::host_as::<T>(&mut *self.vm.host)
    }

    /// Retain a private weak reference without ECMAScript kept-object effects.
    pub fn host_weak_root(&mut self, target: RootId) -> Result<HostWeakRoot, RootedError> {
        self.vm
            .embedding_host_weak_root(target)
            .map(HostWeakRoot)
            .map_err(|error| self.error(error))
    }

    /// Probe a private weak reference without creating a temporary strong root
    /// or changing ECMAScript kept-object state, exactly as Runtime does.
    pub fn host_weak_root_is_live(&self, reference: HostWeakRoot) -> bool {
        self.vm.embedding_host_weak_value(reference.0).is_some()
    }

    /// Resolve a host weak reference into this callback's temporary root scope.
    pub fn resolve_host_weak_root(&mut self, reference: HostWeakRoot) -> Option<RootId> {
        self.vm
            .embedding_host_weak_value(reference.0)
            .map(|value| self.scoped_value(value))
    }

    pub fn release_host_weak_root(&mut self, reference: HostWeakRoot) -> bool {
        self.vm.release_root(reference.0)
    }

    pub fn global_root(&mut self) -> Result<RootId, RootedError> {
        match self.vm.global_root() {
            Ok(root) => {
                self.listed_roots().push(root);
                Ok(root)
            }
            Err(error) => Err(self.error(error)),
        }
    }

    /// The one path every host callback takes: a function or an ordinary constructor,
    /// optionally named and optionally holding one traced private value.
    fn host_callable(
        &mut self,
        id: HostFunctionId,
        shape: HostShape,
        name: Option<&str>,
        data: Option<RootId>,
    ) -> Result<RootId, RootedError> {
        let data = data.map(|root| self.vm.embedding_value(root)).transpose();
        let result = data.and_then(|data| self.vm.create_host_function(id, shape, name, data));
        self.completion(result)
    }

    pub fn host_function(&mut self, id: HostFunctionId) -> Result<RootId, RootedError> {
        self.host_callable(id, HostShape::Function, None, None)
    }

    /// Create a callback with an intrinsic JavaScript name independent of its
    /// private dispatch-table key, including unnamed native bindings.
    pub fn host_function_named(
        &mut self,
        id: HostFunctionId,
        name: &str,
    ) -> Result<RootId, RootedError> {
        self.host_callable(id, HostShape::Function, Some(name), None)
    }

    /// Create a named callback with private traced environment data.
    pub fn host_function_named_with_data(
        &mut self,
        id: HostFunctionId,
        name: &str,
        data: RootId,
    ) -> Result<RootId, RootedError> {
        self.host_callable(id, HostShape::Function, Some(name), Some(data))
    }

    /// Create a native-backed ordinary constructor. Primitive completions return
    /// the allocated receiver; object completions replace it, like JavaScript functions.
    pub fn host_constructor(&mut self, id: HostFunctionId) -> Result<RootId, RootedError> {
        self.host_callable(id, HostShape::Constructor, None, None)
    }

    /// Create an ordinary constructor with its immutable JavaScript creation name.
    pub fn host_constructor_named(
        &mut self,
        id: HostFunctionId,
        name: &str,
    ) -> Result<RootId, RootedError> {
        self.host_callable(id, HostShape::Constructor, Some(name), None)
    }

    /// Retain traced private data on a named ordinary constructor.
    pub fn host_constructor_named_with_data(
        &mut self,
        id: HostFunctionId,
        name: &str,
        data: RootId,
    ) -> Result<RootId, RootedError> {
        self.host_callable(id, HostShape::Constructor, Some(name), Some(data))
    }

    pub fn host_constructor_with_data(
        &mut self,
        id: HostFunctionId,
        data: RootId,
    ) -> Result<RootId, RootedError> {
        self.host_callable(id, HostShape::Constructor, None, Some(data))
    }

    /// Global object of the active realm as a scoped root.
    pub fn global_object(&mut self) -> RootId {
        self.scoped_value(self.vm.realm.globals)
    }

    /// Creates an exact signed 64-bit integer value (inline `i32` when representable).
    pub fn exact_int64(&mut self, value: i64) -> RootId {
        let value = self.vm.exact_int64(value);
        self.scoped_value(value)
    }

    /// Reads an exact signed 64-bit integer if `id` holds an integer subtype.
    pub fn from_exact_int64(&self, id: RootId) -> Option<i64> {
        self.vm
            .embedding_value(id)
            .ok()
            .and_then(|value| self.vm.as_exact_int64(value))
    }

    /// Returns whether `id` holds an exact integer value (`i32` or `ExactInt64`).
    pub fn is_exact_integer(&self, id: RootId) -> bool {
        self.vm
            .embedding_value(id)
            .ok()
            .is_some_and(|value| self.vm.is_exact_integer(value))
    }

    /// Creates a floating-point `Value` without canonicalizing integral values to integers.
    pub fn float64(&mut self, value: f64) -> RootId {
        let value = Value::from_float_bits64(value.to_bits());
        self.scoped_value(value)
    }
}
