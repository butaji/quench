//! Getter-free constructor display, shared by host inspection and stack APIs.
use super::object_get::DiagnosticProperty;
use super::*;

// Generic Object/empty names defer to prototype or intrinsic class lookup.
fn constructor_name_is_specific(name: &JsString) -> bool {
    !name.units().is_empty() && !name.units().iter().eq("Object".encode_utf16())
}

/// The class name of a promise: an uncaptured factory's promise keeps its class display.
fn promise_class_name(uncaptured_factory: bool) -> &'static str {
    if uncaptured_factory {
        "Promise"
    } else {
        "Object"
    }
}

/// The class name of an iterator of `kind`.
fn iterator_class_name(kind: &IteratorKind) -> &'static str {
    match kind {
        kind if kind.is_array_iterator() => "Array Iterator",
        IteratorKind::MapKeys | IteratorKind::MapValues | IteratorKind::MapEntries => {
            "Map Iterator"
        }
        IteratorKind::SetValues | IteratorKind::SetEntries => "Set Iterator",
        IteratorKind::Generator | IteratorKind::AsyncGenerator => "Generator",
        _ => "Object",
    }
}

/// The `QUENCH_TRACE=bytecode` value that prints lane views in place of the bytecode.
pub const LANE_PLAN: &str = "lanes";

impl Vm {
    /// Prints every loaded program's finished bytecode when `QUENCH_TRACE=bytecode` is set.
    pub(super) fn report_bytecode(&self) {
        if !crate::trace::Channel::Bytecode.on()
            || crate::trace::Channel::Bytecode.value() == Some(LANE_PLAN)
        {
            return;
        }
        for index in 0..self.programs.len() {
            if let Some(residual) = self.programs.get(ProgramId::from_raw(index as u32)) {
                eprintln!(
                    "program {index} {:?}\n{}",
                    residual.source_name,
                    residual.disassemble()
                );
            }
        }
    }

    /// The original name of the constructor that `current` holds under `key`, when it is specific.
    fn named_constructor_on(&self, current: Value, key: Atom) -> Option<JsString> {
        if let DiagnosticProperty::Data(constructor) =
            self.diagnostic_own_property(current, PropertyKey::string(key))
            && matches!(self.heap.function(constructor), Some(FunctionRecord { kind, .. }) if !matches!(kind, FunctionKind::Native(Native::FunctionBoundCall)))
            && let Some(name) = self.original_debug_name(constructor)
            && constructor_name_is_specific(&name)
        {
            return Some(name);
        }
        None
    }

    pub(super) fn constructor_name(&self, value: Value) -> Option<JsString> {
        let object = self.object_data(value)?;
        if let Some(name) = self.proxy_constructor_name(value) {
            return Some(name);
        }
        if let Some(name) = self.constructed_name(value)
            && constructor_name_is_specific(&name)
        {
            return Some(name);
        }
        if let Some(name) = self.prototype_chain_name(value) {
            return Some(name);
        }
        Some(JsString::from_text(
            self.intrinsic_class_name(value, object),
        ))
    }

    /// V8's name for an object whose `toString` is `Object.prototype.toString` in a refusal
    /// message (`#<Name>`): the constructor that made it, else the first specific `constructor`
    /// along its chain, never its `Symbol.toStringTag` (`Math` is `#<Object>`).
    pub(super) fn receiver_constructor_name(&self, value: Value) -> Option<JsString> {
        if let Some(name) = self.constructed_name(value)
            && constructor_name_is_specific(&name)
        {
            return Some(name);
        }
        let key = self.lookup_atom("constructor")?;
        let mut current = value;
        while let Some(data) = self.object_data(current) {
            if self.proxy_parts(current).is_some() {
                return None;
            }
            if let Some(name) = self.named_constructor_on(current, key) {
                return Some(name);
            }
            current = data.proto();
        }
        None
    }

    /// The builtin class tag of `value` (`Array`, `String` for a boxed string, `Object`), as
    /// `Object.prototype.toString` reads it without `Symbol.toStringTag`.
    pub(super) fn builtin_class_tag(&self, value: Value) -> &'static str {
        self.object_data(value)
            .map_or("Object", |object| self.intrinsic_class_name(value, object))
    }

    /// The display name of a proxy: `Function` for a callable one, `Object` otherwise.
    fn proxy_constructor_name(&self, value: Value) -> Option<JsString> {
        if self.proxy_parts(value).is_some() {
            return Some(JsString::from_text(if self.is_function(value) {
                "Function"
            } else {
                "Object"
            }));
        }
        None
    }

    /// The first `Symbol.toStringTag` or specific constructor name along `value`'s prototype
    /// chain, stopping at a proxy.
    fn prototype_chain_name(&self, value: Value) -> Option<JsString> {
        let tag = self.well_known_symbols.get(WellKnownSymbol::ToStringTag);
        let constructor = self.lookup_atom("constructor");
        let mut current = value;
        while let Some(data) = self.object_data(current) {
            if self.proxy_parts(current).is_some() {
                break;
            }
            if let Some(tag) = tag
                && let DiagnosticProperty::Data(tag) =
                    self.diagnostic_own_property(current, PropertyKey::symbol(tag))
                && let Some(name) = self.heap.string(tag)
            {
                return Some(name.clone());
            }
            if current != value
                && let Some(key) = constructor
                && let Some(name) = self.named_constructor_on(current, key)
            {
                return Some(name);
            }
            current = data.proto();
        }
        None
    }

    fn intrinsic_class_name(&self, value: Value, object: &Object) -> &'static str {
        if let Some(name) = self.kind_class_name(value, object) {
            return name;
        }
        // Explicit construction/prototype roles have a physical-class fallback.
        // Uncaptured intrinsic factories retain their existing class display;
        // their mutable constructor identity is a separate provenance gap.
        let uncaptured_factory = !self.heap.object_was_used_as_prototype(value)
            && super::provenance::shape_names(&self.shapes, object.shape())
                .1
                .is_none();
        if self.is_promise(value) {
            return promise_class_name(uncaptured_factory);
        }
        if self.heap.is_function_value(value) {
            return "Function";
        }
        if let Some(iterator) = self.heap.iterator(value) {
            return iterator_class_name(&iterator.kind);
        }
        if self.heap.is_map(value) {
            return "Map";
        }
        if self.heap.is_set(value) {
            return "Set";
        }
        self.cell_class_name(value, uncaptured_factory)
    }

    /// The class name that the value's own kind fixes, ahead of any prototype or factory role.
    fn kind_class_name(&self, value: Value, object: &Object) -> Option<&'static str> {
        if object.is_arguments_object(self.heap.extras_arena()) {
            return Some("Arguments");
        }
        // Arrays may live in the direct-record arena rather than a legacy Cell.
        if self.heap.array(value).is_some() {
            return Some("Array");
        }
        if self.error_is_error(value) {
            return Some("Error");
        }
        self.boxed_primitive_class_name(value)
    }

    /// The class name of a boxed primitive object, or `None` for any other value.
    fn boxed_primitive_class_name(&self, value: Value) -> Option<&'static str> {
        let (brand, _) = self.boxed_primitive_data(value)?;
        use crate::BuiltinBrand as B;
        Some(match brand {
            B::BooleanObject => "Boolean",
            B::NumberObject => "Number",
            B::StringObject => "String",
            B::SymbolObject => "Symbol",
            B::BigIntObject => "BigInt",
            _ => unreachable!("boxed primitive brand"),
        })
    }

    /// The class name of the heap cell that holds `value`, `Object` when it has none.
    fn cell_class_name(&self, value: Value, uncaptured_factory: bool) -> &'static str {
        match self.heap.get(value) {
            // A DataView made by a captured factory shows as a plain object.
            Some(Cell::DataView { .. }) if !uncaptured_factory => "Object",
            cell => cell.and_then(Cell::class_name).unwrap_or("Object"),
        }
    }

    pub(crate) fn embedding_constructor_name(
        &self,
        root: RootId,
    ) -> Result<Option<JsString>, JsError> {
        Ok(self.constructor_name(self.embedding_value(root)?))
    }
}
