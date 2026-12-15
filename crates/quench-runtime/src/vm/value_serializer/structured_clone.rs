//! value serializer: structured clone.

use super::*;

/// Longer function sources and symbol descriptions show both ends.
const SHOWN_LIMIT: usize = 128;
const SOURCE_HEAD: usize = 111;
const SOURCE_TAIL: usize = 2;
const DESCRIPTION_END: usize = 56;
const OMITTED: &str = "...<omitted>...";

fn shorten(text: String, head: usize, tail: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    if units.len() <= SHOWN_LIMIT {
        return text;
    }
    let start = String::from_utf16_lossy(&units[..head]);
    let end = String::from_utf16_lossy(&units[units.len() - tail..]);
    format!("{start}{OMITTED}{end}")
}

/// The `Native` brand check shared by the description and class-name paths.
fn native_function_is(vm: &Vm, function: Option<Value>, native: Native) -> bool {
    function.is_some_and(|function| {
        matches!(vm.heap.function(function), Some(record) if matches!(record.kind(), FunctionKind::Native(found) if found == native))
    })
}

/// The name of a boxed primitive's class, as `class_name` reports it.
fn boxed_class_name(brand: crate::BuiltinBrand) -> &'static str {
    match brand {
        crate::BuiltinBrand::BooleanObject => "Boolean",
        crate::BuiltinBrand::NumberObject => "Number",
        crate::BuiltinBrand::StringObject => "String",
        crate::BuiltinBrand::BigIntObject => "BigInt",
        crate::BuiltinBrand::SymbolObject => "Symbol",
        _ => "Object",
    }
}

impl Vm {
    #[quench_macros::test_visible]
    pub(crate) fn embedding_structured_clone(
        &mut self,
        source: RootId,
        options: Option<RootId>,
    ) -> Result<Value, JsError> {
        let program = self.embedding_program()?;
        let mut roots = Vec::new();
        let transfers = self.structured_clone_transfers(&program, options, &mut roots);
        let serialized =
            transfers.and_then(|transfers| self.embedding_serialize(source, &transfers, &[]));
        for root in roots {
            self.heap.release_root(root);
        }
        self.deserialize_message(&program, serialized?, &[])
    }

    /// How V8 shows a value in an error without running guest code
    /// (`Object::NoSideEffectsToString`).
    pub(crate) fn clone_description(&mut self, value: Value) -> String {
        let mut value = value;
        while let Some((target, _)) = self.proxy_parts(value) {
            value = target;
        }
        if let Some(description) = self.heap.symbol_description(value) {
            let description = description
                .as_deref()
                .map(|text| shorten(text.to_string(), DESCRIPTION_END, DESCRIPTION_END));
            return format!("Symbol({})", description.unwrap_or_default());
        }
        if self.is_function(value) {
            return self.function_description(value);
        }
        let to_string = self.data_property(value, "toString");
        if self.object_data(value).is_some_and(|object| object.has_error_data(self.heap.extras_arena()))
            || native_function_is(self, to_string, Native::ErrorToString)
        {
            return self.error_description(value);
        }
        if let Some(description) = self.constructor_description(value, to_string) {
            return description;
        }
        let tag = self
            .well_known_symbols
            .get(WellKnownSymbol::ToStringTag)
            .and_then(|symbol| self.diagnostic_data_property(value, PropertyKey::symbol(symbol)))
            .and_then(|tag| self.heap.string(tag).map(|string| string.to_string()));
        format!(
            "[object {}]",
            tag.unwrap_or_else(|| self.class_name(value).to_owned())
        )
    }

    /// `#<Name>` for an object still using `Object.prototype.toString`, when its constructor
    /// has a name.
    fn constructor_description(
        &mut self,
        value: Value,
        to_string: Option<Value>,
    ) -> Option<String> {
        if !native_function_is(self, to_string, Native::ObjectPrototypeToString) {
            return None;
        }
        let constructor = self
            .data_property(value, "constructor")
            .filter(|constructor| self.is_function(*constructor));
        let name = constructor.and_then(|constructor| {
            self.original_debug_name(constructor)
                .or_else(|| self.debug_function_name(constructor))
        })?;
        (!name.units().is_empty()).then(|| format!("#<{name}>"))
    }

    /// A function's source text, or V8's native-code stub when no source is kept.
    fn function_description(&mut self, value: Value) -> String {
        let source = self
            .function_source_value(value)
            .and_then(|source| self.heap.string(source).map(|string| string.to_string()));
        let source = source.unwrap_or_else(|| {
            let name = self
                .debug_function_name(value)
                .map(|name| name.to_string())
                .unwrap_or_default();
            format!("function {name}() {{ [native code] }}")
        });
        shorten(source, SOURCE_HEAD, SOURCE_TAIL)
    }

    /// An error's `name: message` form, with an empty side dropped.
    fn error_description(&mut self, value: Value) -> String {
        let text = |vm: &mut Self, name: &str| {
            vm.data_property(value, name)
                .and_then(|value| vm.heap.string(value).map(|string| string.to_string()))
        };
        let name = text(self, "name").unwrap_or_else(|| "Error".to_owned());
        let message = text(self, "message").unwrap_or_default();
        match (name.is_empty(), message.is_empty()) {
            (true, _) => message,
            (_, true) => name,
            _ => format!("{name}: {message}"),
        }
    }

    /// `JSReceiver::GetDataProperty`: the first property along the prototype chain when
    /// it holds data; accessors and proxies answer nothing.
    pub(super) fn data_property(&mut self, object: Value, name: &str) -> Option<Value> {
        let atom = self.intern_atom(name);
        self.diagnostic_data_property(object, PropertyKey::string(atom))
    }

    /// `JSReceiver::class_name`: the receiver's built-in kind. Typed arrays on resizable
    /// buffers have no per-type name.
    pub(super) fn class_name(&self, value: Value) -> &'static str {
        if self
            .object_data(value)
            .is_some_and(|object| object.is_arguments_object(self.heap.extras_arena()))
        {
            return "Arguments";
        }
        if let Some((brand, _)) = self.boxed_primitive_data(value) {
            return boxed_class_name(brand);
        }
        if self.object_data(value).is_some_and(|object| object.has_error_data(self.heap.extras_arena())) {
            return "Error";
        }
        self.heap_class_name(value)
    }

    /// The class of a value whose kind lives in the heap: promises, arrays, maps, sets and cells.
    fn heap_class_name(&self, value: Value) -> &'static str {
        if self.is_promise(value) {
            return "Promise";
        }
        if self.heap.array(value).is_some() {
            return "Array";
        }
        if self.heap.is_map(value) {
            return "Map";
        }
        if self.heap.is_set(value) {
            return "Set";
        }
        match self.heap.get(value) {
            // A typed array on a resizable buffer has no per-type name.
            Some(Cell::TypedArray { buffer, .. }) if self.array_buffer_resizable(*buffer) => {
                "Object"
            }
            Some(cell) if let Some(name) = cell.class_name() => name,
            _ if self.is_function(value) => "Function",
            _ => "Object",
        }
    }

    /// The structured-clone DataCloneError: an Error named DataCloneError that hosts
    /// present as their DOMException.
    pub(in crate::vm) fn data_clone_error(
        &mut self,
        program: &ResidualProgram,
        message: &str,
    ) -> JsError {
        let message_value = self.heap.alloc_string(message.into());
        let error = self
            .construct_error_native(program, Native::Error, &[message_value])
            .unwrap_or_else(|_| self.heap.alloc_error_object(self.proto.object));
        let name = self.heap.alloc_string("DataCloneError".into());
        let _ = self.set_builtin_value_named(error, "name", name);
        JsError::data_clone(error, message)
    }
}
