use super::*;

impl Vm {
    /// The natives no family above claims, by kind.
    pub(super) fn call_native_table(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::String => {
                let argument = self.string_constructor_argument(args);
                let text = match self.heap.symbol_data(argument) {
                    Some(symbol) => symbol_descriptive_text(symbol.as_deref()),
                    None => self.coerce_js_string(p, argument)?,
                };
                Ok(self.heap.alloc_string(text))
            }
            _ => self.call_routed_native(p, native, this, args),
        }
    }
}

/// The entry that runs a native's call (`Vm::call_native_dispatch`), one per family of
/// natives that share an implementation; `Table` for the natives no family claims.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub(in crate::vm) enum NativeFamily {
    /// Not derived yet (`Vm::native_families`).
    Unresolved,
    /// An embedder's host function (`Native::HostFunction`): its host operation runs directly.
    Host,
    WasmExport,
    Generator,
    ArrayCallback,
    StringHtml,
    Finalization,
    Disposal,
    Collection,
    WasmJs,
    ShadowRealm,
    ShadowRealmCalled,
    WeakCalled,
    TypedArray,
    TypedArrayCalled,
    Atomics,
    Test262Agent,
    BigInt,
    Promise,
    /// The reaction natives of async-from-sync iteration and async generators' `return`.
    AsyncReaction,
    ObjectStatic,
    LazyDataProperty,
    ProxyRevoke,
    DataView,
    Table,
}

impl Vm {
    /// `native`'s family, by the families' own membership tests in their precedence order: the
    /// string, RegExp and Math methods belong to none of the families after them.
    pub(super) fn native_family(native: Native) -> NativeFamily {
        Self::native_family_head(native)
            .or_else(|| Self::native_family_middle(native))
            .or_else(|| Self::native_family_tail(native))
            .unwrap_or(NativeFamily::Table)
    }

    pub(super) fn native_family_head(native: Native) -> Option<NativeFamily> {
        use NativeFamily as F;
        match native {
            Native::HostFunction => return Some(F::Host),
            Native::WasmExportedFunction => return Some(F::WasmExport),
            Native::GeneratorNext | Native::GeneratorReturn | Native::GeneratorThrow => {
                return Some(F::Generator);
            }
            _ => {}
        }
        if native.is_string_regexp_or_math() {
            return Some(F::Table);
        }
        if native.is_array_callback() {
            return Some(F::ArrayCallback);
        }
        if super::string::is_string_html_method(native) {
            return Some(F::StringHtml);
        }
        if Self::is_finalization_native(native) {
            return Some(F::Finalization);
        }
        if Self::is_disposal_native(native) {
            return Some(F::Disposal);
        }
        if Self::is_collection_native(native) {
            return Some(F::Collection);
        }
        #[cfg(feature = "wasm")]
        if super::wasm_js::is_wasm_js_native(native) {
            return Some(F::WasmJs);
        }
        None
    }

    pub(super) fn native_family_middle(native: Native) -> Option<NativeFamily> {
        use NativeFamily as F;
        match native {
            Native::ShadowRealmEvaluate
            | Native::ShadowRealmImportValue
            | Native::ShadowRealmImportValueFulfilled
            | Native::ShadowRealmWrappedFunction => return Some(F::ShadowRealm),
            Native::ShadowRealm => return Some(F::ShadowRealmCalled),
            Native::WeakMap | Native::WeakSet | Native::WeakRef => return Some(F::WeakCalled),
            _ => {}
        }
        if native.is_typed_array_method() || native.is_typed_array_iterator() {
            return Some(F::TypedArray);
        }
        if native.is_typed_array_constructor() {
            return Some(F::TypedArrayCalled);
        }
        if native.is_atomics_native() {
            return Some(F::Atomics);
        }
        None
    }

    pub(super) fn native_family_tail(native: Native) -> Option<NativeFamily> {
        use NativeFamily as F;
        match native {
            Native::Test262Agent => return Some(F::Test262Agent),
            _ if native.is_bigint_native() => return Some(F::BigInt),
            _ if native.is_promise_native() => return Some(F::Promise),
            Native::AsyncFromSyncValue
            | Native::AsyncFromSyncValueRejected
            | Native::AsyncGeneratorReturnFulfilled
            | Native::AsyncGeneratorReturnRejected
            | Native::AsyncGeneratorDelegateReturnStart => return Some(F::AsyncReaction),
            _ if native.is_object_static() => return Some(F::ObjectStatic),
            Native::LazyDataProperty => return Some(F::LazyDataProperty),
            Native::ProxyRevoke => return Some(F::ProxyRevoke),
            _ if native.is_data_view_native() => return Some(F::DataView),
            _ => {}
        }
        None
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
