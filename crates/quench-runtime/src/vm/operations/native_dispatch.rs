use super::*;
use super::native_table::{Routed, TABLE_ROUTES};

/// A route: answers `Some` for the natives it lists and `None` for the rest, by `native` alone.
pub(in crate::vm) type Route = fn(&mut Vm, &ResidualProgram, Native, Value, &[Value]) -> Routed;

/// A route over a family of natives: `$member` lists them, `$body` runs one.
macro_rules! family {
    (|$vm:ident, $p:ident, $native:ident, $this:ident, $args:ident| $member:expr => $body:expr) => {
        |$vm: &mut Vm, $p: &ResidualProgram, $native: Native, $this: Value, $args: &[Value]| {
            let _ = (&$p, &$this, &$args);
            ($member).then(|| $body)
        }
    };
}

/// The families of natives that share an implementation, in precedence order: a native runs in
/// the first that lists it, else in the first `TABLE_ROUTES` route that lists it.
pub(super) const FAMILY_ROUTES: &[Route] = &[
    family!(|vm, p, native, this, args| native == Native::WasmExportedFunction
        => vm.call_wasm_exported_function(p, args)),
    family!(|vm, p, native, this, args| matches!(
        native,
        Native::GeneratorNext | Native::GeneratorReturn | Native::GeneratorThrow
    ) => vm.generator_prototype_method(p, native, this, args)),
    family!(|vm, p, native, this, args| native.is_array_callback()
        => vm.array_callback_native(p, native, this, args)),
    family!(|vm, p, native, this, args| super::string::is_string_html_method(native)
        => vm.string_html_method(p, native, this, args).expect("an HTML method's family is its own")),
    family!(|vm, p, native, this, args| Vm::is_finalization_native(native)
        => vm.call_finalization_registry_native(p, native, this, args)),
    family!(|vm, p, native, this, args| Vm::is_disposal_native(native)
        => vm.call_disposal_native(p, native, this, args)),
    family!(|vm, p, native, this, args| Vm::is_collection_native(native)
        => vm.call_collection_native(p, native, this, args)),
    #[cfg(feature = "wasm")]
    family!(|vm, p, native, this, args| super::wasm_js::is_wasm_js_native(native)
        => vm.call_wasm_js_routed(p, native, this, args)),
    family!(|vm, p, native, this, args| matches!(
        native,
        Native::ShadowRealmEvaluate
            | Native::ShadowRealmImportValue
            | Native::ShadowRealmImportValueFulfilled
            | Native::ShadowRealmWrappedFunction
    ) => vm.shadow_realm_native(p, native, this, args)),
    family!(|vm, p, native, this, args| native == Native::ShadowRealm
        => Err(vm.expected_error(p, Expected::ShadowRealmConstructorRequiresNew))),
    family!(|vm, p, native, this, args| matches!(native, Native::WeakMap | Native::WeakSet | Native::WeakRef)
        => Err(vm.type_error(p, format!("Constructor {} requires 'new'", weak_constructor_name(native))))),
    family!(|vm, p, native, this, args| native.is_typed_array_method() || native.is_typed_array_iterator()
        => vm.maybe_call_typed_array_native(p, native, this, args).expect("a typed array method's family is its own")),
    family!(|vm, p, native, this, args| native.is_typed_array_constructor()
        => Err(vm.expected_error(p, Expected::TypedArrayConstructorRequiresNew))),
    family!(|vm, p, native, this, args| native.is_atomics_native() => vm.atomics_native(p, native, args)),
    family!(|vm, p, native, this, args| native == Native::Test262Agent => vm.call_test262_agent(p, args)),
    family!(|vm, p, native, this, args| native.is_bigint_native() => vm.bigint_native(p, native, this, args)),
    family!(|vm, p, native, this, args| native.is_promise_native()
        => vm.call_promise_native(p, native, this, args)),
    family!(|vm, p, native, this, args| matches!(
        native,
        Native::AsyncFromSyncValue
            | Native::AsyncFromSyncValueRejected
            | Native::AsyncGeneratorReturnFulfilled
            | Native::AsyncGeneratorReturnRejected
            | Native::AsyncGeneratorDelegateReturnStart
    ) => vm.call_async_iteration_reaction(p, native, args)),
    family!(|vm, p, native, this, args| native.is_object_static() => vm.call_object_native(p, native, args)),
    family!(|vm, p, native, this, args| native == Native::LazyDataProperty
        => vm.lazy_data_property_access(p, this, args)),
    family!(|vm, p, native, this, args| native == Native::ProxyRevoke => vm
        .active_native_callable()
        .ok_or_else(|| JsError("proxy revoke requires an active callee".into()))
        .and_then(|callee| vm.proxy_revoke(callee))),
    family!(|vm, p, native, this, args| native.is_data_view_native()
        => vm.data_view_native(p, native, this, args)),
];

/// The name of the weak collection a weak constructor called without `new` names.
fn weak_constructor_name(native: Native) -> &'static str {
    match native {
        Native::WeakMap => "WeakMap",
        Native::WeakSet => "WeakSet",
        _ => "WeakRef",
    }
}

impl Vm {
    /// The `String` function called: its argument's string, a symbol's descriptive text.
    pub(super) fn call_string_function_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        _this: Value,
        args: &[Value],
    ) -> Routed {
        (native == Native::String).then(|| {
            let argument = self.string_constructor_argument(args);
            let text = match self.heap.symbol_description(argument) {
                Some(symbol) => symbol_descriptive_text(symbol.as_deref()),
                None => self.coerce_js_string(p, argument)?,
            };
            Ok(self.heap.alloc_string(text))
        })
    }

    /// The primitive natives: every native no other route lists.
    pub(super) fn call_primitive_route(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Routed {
        Some(self.call_primitive_native(p, native, this, args))
    }

    /// The route that runs `native`, derived on its first call: the first family that lists it
    /// (none for the string, RegExp and `Math` functions), else the first table route. The route
    /// is recorded as the native's entry, so later calls run it directly.
    #[cold]
    #[inline(never)]
    pub(in crate::vm) fn resolve_native_route(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Routed {
        let families: &[Route] = if native.is_string_regexp_or_math() { &[] } else { FAMILY_ROUTES };
        for &route in families.iter().chain(TABLE_ROUTES) {
            if let Some(result) = route(self, p, native, this, args) {
                self.native.routes[native as usize] = route;
                return Some(result);
            }
        }
        unreachable!("the primitive route lists every native")
    }
}

impl Vm {
    /// Write `console`'s arguments to the host's stream, separated by spaces: Node's console
    /// prints all of them rather than only the first. Console output is I/O bound: the host write
    /// and the text it sends cost more than any allocation of the text here.
    #[cold]
    #[inline(never)]
    pub(super) fn console_write(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        capability: crate::host::CapabilityId,
    ) -> Result<Value, JsError> {
        let mut text = String::new();
        for (index, argument) in args.iter().enumerate() {
            if index != 0 {
                text.push(' ');
            }
            let value = self.to_string(p, *argument)?;
            text.push_str(&value);
        }
        HostContext::new(&mut *self.host).invoke(capability, Some(&text));
        Ok(Value::UNDEFINED)
    }
}
