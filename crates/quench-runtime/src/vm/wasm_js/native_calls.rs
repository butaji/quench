//! WebAssembly JS API: native calls.

use super::descriptors_tables_globals::TableReceiver;
use super::*;

/// The `index`th of the arguments `args`, or `undefined` past its end.
fn wasm_js_argument(args: &[Value], index: usize) -> Value {
    args.get(index).copied().unwrap_or(Value::UNDEFINED)
}

/// The `WebAssembly` namespace's functions and the module object's accessors and descriptors.
#[derive(Clone, Copy)]
enum NamespaceNative {
    Validate,
    Compile,
    Instantiate,
    ModuleExports,
    ModuleCustomSections,
    ModuleImports,
}

/// `WebAssembly.Memory.prototype`'s `grow` and `buffer`.
#[derive(Clone, Copy)]
enum MemoryNative {
    Grow,
    BufferGetter,
}

/// `WebAssembly.Table.prototype`'s length, `get`, `set` and `grow`.
#[derive(Clone, Copy)]
enum TableNative {
    LengthGetter,
    Get,
    Set,
    Grow,
}

/// `WebAssembly.Global`'s `value` accessors.
#[derive(Clone, Copy)]
enum GlobalNative {
    ValueGetter,
    ValueOf,
    ValueSetter,
}

/// The WebAssembly JS API's constructors.
#[derive(Clone, Copy)]
enum ConstructorNative {
    Module,
    Instance,
    Memory,
    Table,
    Global,
    Tag,
}

impl ConstructorNative {
    fn native(self) -> Native {
        match self {
            Self::Module => Native::WasmModule,
            Self::Instance => Native::WasmInstance,
            Self::Memory => Native::WasmMemory,
            Self::Table => Native::WasmTable,
            Self::Global => Native::WasmGlobal,
            Self::Tag => Native::WasmTag,
        }
    }

    fn of(native: Native) -> Option<Self> {
        match native {
            Native::WasmModule => Some(Self::Module),
            Native::WasmInstance => Some(Self::Instance),
            Native::WasmMemory => Some(Self::Memory),
            Native::WasmTable => Some(Self::Table),
            Native::WasmGlobal => Some(Self::Global),
            Native::WasmTag => Some(Self::Tag),
            _ => None,
        }
    }
}

/// A WebAssembly JS API native, sorted once at the call edge into the family that runs it.
enum WasmCall {
    Namespace(NamespaceNative),
    InstanceExports,
    ExportedFunction,
    Memory(MemoryNative),
    Table(TableNative),
    Global(GlobalNative),
    Constructor(ConstructorNative),
}

impl WasmCall {
    fn of(native: Native) -> Option<Self> {
        Some(match native {
            Native::WebAssemblyValidate => Self::Namespace(NamespaceNative::Validate),
            Native::WebAssemblyCompile => Self::Namespace(NamespaceNative::Compile),
            Native::WebAssemblyInstantiate => Self::Namespace(NamespaceNative::Instantiate),
            Native::WasmModuleExports => Self::Namespace(NamespaceNative::ModuleExports),
            Native::WasmModuleCustomSections => {
                Self::Namespace(NamespaceNative::ModuleCustomSections)
            }
            Native::WasmModuleImports => Self::Namespace(NamespaceNative::ModuleImports),
            Native::WasmInstanceExportsGetter => Self::InstanceExports,
            Native::WasmExportedFunction => Self::ExportedFunction,
            Native::WasmMemoryGrow => Self::Memory(MemoryNative::Grow),
            Native::WasmMemoryBufferGetter => Self::Memory(MemoryNative::BufferGetter),
            Native::WasmTableLengthGetter => Self::Table(TableNative::LengthGetter),
            Native::WasmTableGet => Self::Table(TableNative::Get),
            Native::WasmTableSet => Self::Table(TableNative::Set),
            Native::WasmTableGrow => Self::Table(TableNative::Grow),
            Native::WasmGlobalValueGetter => Self::Global(GlobalNative::ValueGetter),
            Native::WasmGlobalValueOf => Self::Global(GlobalNative::ValueOf),
            Native::WasmGlobalValueSetter => Self::Global(GlobalNative::ValueSetter),
            _ => Self::Constructor(ConstructorNative::of(native)?),
        })
    }
}

impl Vm {
    pub(in crate::vm) fn call_wasm_js_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match WasmCall::of(native) {
            Some(WasmCall::Namespace(native)) => self.call_wasm_js_namespace(p, native, args),
            Some(WasmCall::InstanceExports) => match self.heap.get(this) {
                Some(Cell::WasmObject {
                    slot: WasmObjectSlot::Instance { exports },
                    ..
                }) => Ok(*exports),
                _ => Err(self.type_error(p, "receiver is not a WebAssembly.Instance".into())),
            },
            Some(WasmCall::ExportedFunction) => self.call_wasm_exported_function(p, args),
            Some(WasmCall::Memory(native)) => self.call_wasm_js_memory(p, native, this, args),
            Some(WasmCall::Table(native)) => self.call_wasm_js_table(p, native, this, args),
            Some(WasmCall::Global(native)) => self.call_wasm_js_global(p, native, this, args),
            Some(WasmCall::Constructor(native)) => {
                Err(self.wasm_js_constructor_without_new(p, native))
            }
            None => Err(JsError("not a WebAssembly native".into())),
        }
    }

    /// The `TypeError` a call of the constructor `native` without `new` raises.
    fn wasm_js_constructor_without_new(
        &mut self,
        p: &ResidualProgram,
        native: ConstructorNative,
    ) -> JsError {
        let native = native.native();
        let name = INTERFACES
            .iter()
            .find(|interface| interface.constructor == native)
            .map_or("", |interface| interface.name);
        self.type_error(
            p,
            format!("WebAssembly.{name}(): WebAssembly.{name} must be invoked with 'new'"),
        )
    }

    /// The `WebAssembly` namespace's functions and the module object's accessors and descriptors.
    fn call_wasm_js_namespace(
        &mut self,
        p: &ResidualProgram,
        native: NamespaceNative,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let arg = |index: usize| wasm_js_argument(args, index);
        match native {
            NamespaceNative::Validate => {
                let mode = self.execution.mode();
                let valid = self.with_wasm_source(
                    p,
                    arg(0),
                    Native::WebAssemblyValidate,
                    |host, bytes| !bytes.is_empty() && host.validate_wasm(bytes, mode),
                )?;
                Ok(Value::boolean(valid))
            }
            NamespaceNative::Compile => {
                let module = self.wasm_compile_module(p, arg(0), Native::WebAssemblyCompile);
                self.settled_promise(p, module)
            }
            NamespaceNative::Instantiate => {
                let result = self.wasm_instantiate_source(p, arg(0), arg(1));
                self.settled_promise(p, result)
            }
            NamespaceNative::ModuleExports => self.wasm_module_export_descriptors(p, arg(0)),
            NamespaceNative::ModuleCustomSections => self.wasm_module_custom_sections(p, args),
            NamespaceNative::ModuleImports => self.wasm_module_import_descriptors(p, arg(0)),
        }
    }

    /// The descriptors of the imports of the module `module_value`, one object per import.
    fn wasm_module_import_descriptors(
        &mut self,
        p: &ResidualProgram,
        module_value: Value,
    ) -> Result<Value, JsError> {
        let module = self.wasm_module_of(p, module_value)?;
        let descriptors = module
            .import_kinds()
            .into_iter()
            .map(|(name, kind)| (name.module.clone(), name.name.clone(), kind))
            .collect::<Vec<_>>();
        let mut values = Vec::with_capacity(descriptors.len());
        for (module, name, kind) in descriptors {
            values.push(self.wasm_descriptor(
                p,
                &[
                    ("module", &module),
                    ("name", &name),
                    ("kind", crate::WasmExternKind::from(kind).name()),
                ],
            )?);
        }
        Ok(self.new_array(values))
    }

    /// `WebAssembly.Memory.prototype`'s `grow` and `buffer`, on the memory `this`.
    fn call_wasm_js_memory(
        &mut self,
        p: &ResidualProgram,
        native: MemoryNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.wasm_memory_receiver(p, this)?;
        match native {
            MemoryNative::Grow => {
                let delta = self.wasm_descriptor_u32(p, wasm_js_argument(args, 0), "delta")?;
                match self.wasm_memory_grow(this, u64::from(delta))? {
                    Some(previous) => Ok(Value::number(previous as f64)),
                    None => Err(self.range_error(
                        p,
                        "WebAssembly.Memory.grow(): maximum memory size exceeded".into(),
                    )),
                }
            }
            MemoryNative::BufferGetter => self
                .wasm_memory_buffer(this)
                .ok_or_else(|| self.type_error(p, "receiver is not a WebAssembly.Memory".into())),
        }
    }

    /// `WebAssembly.Table.prototype`'s length, `get`, `set` and `grow`, on the table `this`.
    fn call_wasm_js_table(
        &mut self,
        p: &ResidualProgram,
        native: TableNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let table = self.wasm_table_receiver(p, this)?;
        match native {
            TableNative::LengthGetter => Ok(Value::number(table.length as f64)),
            TableNative::Get => {
                let index = self.wasm_js_table_index(p, wasm_js_argument(args, 0), table.length)?;
                let value = self.wasm_table_get(this, index as u64)?;
                self.wasm_to_js(p, value, table.element_type, Some(&table.declarations))
            }
            TableNative::Set => self.wasm_js_table_set(p, this, &table, args),
            TableNative::Grow => self.wasm_js_table_grow(p, this, &table, args),
        }
    }

    /// `WebAssembly.Table.prototype.set`: the element at the index's position takes the value.
    fn wasm_js_table_set(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        table: &TableReceiver,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let index = self.wasm_js_table_index(p, wasm_js_argument(args, 0), table.length)?;
        let value = match args.get(1) {
            Some(value) => {
                self.js_to_wasm(p, *value, table.element_type, Some(&table.declarations))?
            }
            None => self.wasm_table_default(table.element_type),
        };
        let target = self.wasm_element_target(value);
        if let Some(Cell::WasmTable { elements, .. }) = self.heap.get_mut(this) {
            elements.fill(index..index + 1, value, target);
        }
        Ok(Value::UNDEFINED)
    }

    /// `WebAssembly.Table.prototype.grow`: the table of `length` elements grows by the delta, its new
    /// elements the value given (or the type's default); the old length is the result.
    fn wasm_js_table_grow(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        table: &TableReceiver,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let length = table.length;
        let delta = self.wasm_descriptor_u32(p, wasm_js_argument(args, 0), "delta")?;
        let value = match args.get(1) {
            Some(value) => {
                self.js_to_wasm(p, *value, table.element_type, Some(&table.declarations))?
            }
            None => self.wasm_table_default(table.element_type),
        };
        let target = self.wasm_element_target(value);
        let Some(Cell::WasmTable { elements, .. }) = self.heap.get_mut(this) else {
            return Err(self.type_error(p, "receiver is not a WebAssembly.Table".into()));
        };
        let grown = usize::try_from(delta)
            .ok()
            .and_then(|delta| length.checked_add(delta))
            .filter(|grown| {
                elements
                    .maximum
                    .is_none_or(|maximum| *grown as u64 <= maximum)
                    && *grown as u64 <= DESCRIPTOR_LIMIT as u64
            });
        let Some(grown) = grown else {
            return Err(
                self.range_error(p, "WebAssembly.Table.grow(): failed to grow table".into())
            );
        };
        elements.resize(grown, value, target);
        Ok(Value::number(length as f64))
    }

    /// `WebAssembly.Global`'s `value` accessors, on the global `this`.
    fn call_wasm_js_global(
        &mut self,
        p: &ResidualProgram,
        native: GlobalNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            GlobalNative::ValueGetter | GlobalNative::ValueOf => {
                let (ty, _) = self.wasm_global_receiver(p, this)?;
                let value = self.wasm_global_load(this)?;
                let declarations = self.wasm_global_declarations(this);
                self.wasm_to_js(p, value, ty, declarations.as_ref())
            }
            GlobalNative::ValueSetter => {
                let (ty, mutable) = self.wasm_global_receiver(p, this)?;
                if !mutable {
                    return Err(self.type_error(
                        p,
                        "cannot set the value of an immutable WebAssembly.Global".into(),
                    ));
                }
                let declarations = self.wasm_global_declarations(this);
                let value =
                    self.js_to_wasm(p, wasm_js_argument(args, 0), ty, declarations.as_ref())?;
                let word = self.wasm_global_bits(ty, value);
                if let Some(Cell::WasmGlobal { bits, .. }) = self.heap.get_mut(this) {
                    *bits = word;
                }
                Ok(Value::UNDEFINED)
            }
        }
    }

    pub(in crate::vm) fn construct_wasm_js_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let arg = |index: usize| wasm_js_argument(args, index);
        let Some(constructor) = ConstructorNative::of(native) else {
            return Err(JsError("not a WebAssembly constructor".into()));
        };
        match constructor {
            ConstructorNative::Module => self.wasm_compile_module(p, arg(0), constructor.native()),
            ConstructorNative::Instance => {
                let module = self.wasm_module_of(p, arg(0))?;
                self.wasm_instantiate(p, &module, arg(1))
            }
            ConstructorNative::Memory => self.construct_wasm_js_memory(p, arg(0)),
            ConstructorNative::Table => self.construct_wasm_js_table(p, args),
            ConstructorNative::Global => self.construct_wasm_global(p, arg(0), arg(1)),
            ConstructorNative::Tag => self.construct_wasm_tag(p, arg(0)),
        }
    }

    /// `new WebAssembly.Memory(descriptor)`: a memory of the descriptor's initial and maximum pages.
    fn construct_wasm_js_memory(
        &mut self,
        p: &ResidualProgram,
        descriptor_value: Value,
    ) -> Result<Value, JsError> {
        let descriptor = self.wasm_descriptor_object(p, descriptor_value)?;
        let initial = self.wasm_descriptor_member(p, descriptor, "initial")?;
        let initial = self.wasm_descriptor_u32(p, initial, "initial")?;
        let maximum = self.wasm_descriptor_maximum(p, descriptor)?;
        let shared = self.wasm_descriptor_member(p, descriptor, "shared")?;
        let shared = self.truthy(shared);
        let ty = wasmparser::MemoryType {
            memory64: false,
            shared,
            initial: u64::from(initial),
            maximum: maximum.map(u64::from),
            page_size_log2: None,
        };
        if maximum.is_some_and(|maximum| maximum < initial)
            || !crate::wasm::memory::supported_memory(&ty)
            || u64::from(initial) > crate::wasm::memory::memory_page_limit(&ty)
            || (shared && maximum.is_none())
        {
            return Err(
                self.range_error(p, "WebAssembly.Memory(): invalid memory descriptor".into())
            );
        }
        self.alloc_wasm_memory(ty).map_err(|_| {
            self.range_error(p, "WebAssembly.Memory(): could not allocate memory".into())
        })
    }

    /// `new WebAssembly.Table(descriptor, value)`: a table of the descriptor's element type, initial
    /// and maximum size, its elements the value given (or the type's default).
    fn construct_wasm_js_table(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let descriptor = self.wasm_descriptor_object(p, wasm_js_argument(args, 0))?;
        let element = self.wasm_descriptor_member(p, descriptor, "element")?;
        let element = self.to_string(p, element)?;
        let Some(element_type) = descriptor_reference_type(&element) else {
            return Err(self.type_error(p, "WebAssembly.Table(): invalid element type".into()));
        };
        let initial = self.wasm_descriptor_member(p, descriptor, "initial")?;
        let initial = self.wasm_descriptor_u32(p, initial, "initial")?;
        let maximum = self.wasm_descriptor_maximum(p, descriptor)?;
        if maximum.is_some_and(|maximum| maximum < initial) {
            return Err(self.range_error(p, "WebAssembly.Table(): maximum is below initial".into()));
        }
        let ty = reference_value_type(element_type);
        let initial_value = match args.get(1) {
            Some(value) if !value.is_undefined() => self.js_to_wasm(p, *value, ty, None)?,
            _ => self.wasm_table_default(ty),
        };
        self.alloc_wasm_table(
            wasmparser::TableType {
                element_type,
                table64: false,
                initial: u64::from(initial),
                maximum: maximum.map(u64::from),
                shared: false,
            },
            crate::WasmTypes::default(),
            initial_value,
        )
    }

    /// The `maximum` member of a memory or table descriptor, when it is given.
    fn wasm_descriptor_maximum(
        &mut self,
        p: &ResidualProgram,
        descriptor: Value,
    ) -> Result<Option<u32>, JsError> {
        let maximum = self.wasm_descriptor_member(p, descriptor, "maximum")?;
        (!maximum.is_undefined())
            .then(|| self.wasm_descriptor_u32(p, maximum, "maximum"))
            .transpose()
    }

    /// `error`, leaving Wasm for the JavaScript that called an export: a trap gets its
    /// `RuntimeError` here, while its JavaScript callers are on the frame stack (deferred lane
    /// activations become frames first), as V8 captures the stack at the throw; made where a
    /// handler takes it, its stack would name only the handler's frame. It stays a trap
    /// (`JsError::wasm_trap`), which no Wasm handler catches.
    pub fn trap_raised_in_javascript(
        &mut self,
        p: &ResidualProgram,
        mut error: JsError,
    ) -> JsError {
        let Some(trap) = error.wasm_trap().filter(|_| error.thrown_value().is_none()) else {
            return error;
        };
        self.materialize_deferred_lane();
        if let Some(object) = self
            .wasm_js_error(p, Native::WasmRuntimeError, trap.to_string())
            .thrown_value()
        {
            error.replace_thrown_value(object);
        }
        error
    }

    /// A Wasm call's results, of types `types`, as JavaScript: undefined, the single value,
    /// or an array.
    pub(super) fn wasm_results_to_js(
        &mut self,
        p: &ResidualProgram,
        results: &[WasmValue],
        types: &[WasmType],
    ) -> Result<Value, JsError> {
        match (results, types) {
            ([], _) => Ok(Value::UNDEFINED),
            ([value], [ty]) => self.wasm_value_to_js(p, *value, *ty),
            _ => {
                let mut values = Vec::with_capacity(results.len());
                for (&value, &ty) in results.iter().zip(types) {
                    values.push(self.wasm_value_to_js(p, value, ty)?);
                }
                Ok(self.new_array(values))
            }
        }
    }
}
