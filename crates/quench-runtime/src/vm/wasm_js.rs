//! The `WebAssembly` namespace: the JavaScript interface to the shared Wasm machinery.
//!
//! Memories, tables and globals are their own `WebAssembly.Memory`, `.Table` and `.Global`
//! objects; modules and instances are `Cell::WasmObject`s. Values cross the boundary through
//! ToJSValue and ToWebAssemblyValue, so Wasm code only ever sees encoded Wasm values: a Wasm
//! function reaches JavaScript as an exported-function wrapper, and a JavaScript callable
//! reaches Wasm as a host function that converts on each call.

use super::promise::PromiseState;
use super::*;
use crate::heap::{WasmHostTarget, WasmObjectSlot};
use crate::vm::layer_hooks::Linked;
use crate::{WasmType, WasmValue};
use wasmparser::ExternalKind;

mod descriptors_tables_globals;
mod emscripten_memcpy;
mod export_objects;
mod import_resolution;
mod installation;
mod module_compile;
mod native_calls;
pub(super) use native_calls::ConstructorNative;
mod value_conversion;

/// The WebAssembly JS API's entries the VM's native dispatch reaches, installed by the binary
/// (`enable_wasm_js`): `Vm::new` and an image whose program can reach WebAssembly
/// (`quench::host::enable_wasm`). An image that never installs them links none of the API.
struct WasmJsRoutes {
    install: fn(&mut Vm, &ResidualProgram) -> Result<(), JsError>,
    call: fn(&mut Vm, &ResidualProgram, Native, Value, &[Value]) -> Result<Value, JsError>,
    construct: fn(&mut Vm, &ResidualProgram, ConstructorNative, &[Value]) -> Result<Value, JsError>,
}

static WASM_JS_ROUTES: Linked<WasmJsRoutes> = Linked::unlinked();
static WASM_JS_INSTALLER: std::sync::atomic::AtomicPtr<()> =
    std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());

fn wasm_js_table() -> &'static WasmJsRoutes {
    static TABLE: WasmJsRoutes = WasmJsRoutes {
        install: |vm, p| vm.install_webassembly(p),
        call: |vm, p, native, this, args| vm.call_wasm_js_native(p, native, this, args),
        construct: |vm, p, constructor, args| vm.construct_wasm_js_native(p, constructor, args),
    };
    &TABLE
}

/// Links the WebAssembly JS API into this binary; the first installation holds.
pub fn enable_wasm_js() {
    let _ = WASM_JS_INSTALLER.compare_exchange(
        std::ptr::null_mut(),
        wasm_js_table as *mut (),
        std::sync::atomic::Ordering::Release,
        std::sync::atomic::Ordering::Relaxed,
    );
}

#[cold]
#[inline(never)]
fn resolve_wasm_js_routes() -> Option<&'static WasmJsRoutes> {
    let installer = WASM_JS_INSTALLER.load(std::sync::atomic::Ordering::Acquire);
    if installer.is_null() {
        return None;
    }
    // SAFETY: `enable_wasm_js` stores only `fn() -> &'static WasmJsRoutes`.
    let make: fn() -> &'static WasmJsRoutes = unsafe { std::mem::transmute(installer) };
    let table = make();
    WASM_JS_ROUTES.install(table);
    Some(table)
}

impl Vm {
    fn wasm_js_routes(&mut self, p: &ResidualProgram) -> Result<&'static WasmJsRoutes, JsError> {
        WASM_JS_ROUTES
            .get()
            .or_else(resolve_wasm_js_routes)
            .ok_or_else(|| self.type_error(p, "WebAssembly is not linked into this image".into()))
    }

    /// `WebAssembly`'s lazy initializer, through the installed API (`enable_wasm_js`).
    pub(super) fn install_webassembly_routed(
        &mut self,
        p: &ResidualProgram,
    ) -> Result<(), JsError> {
        (self.wasm_js_routes(p)?.install)(self, p)
    }

    /// A WebAssembly JS API native's call, through the installed API.
    pub(super) fn call_wasm_js_routed(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        (self.wasm_js_routes(p)?.call)(self, p, native, this, args)
    }

    /// A WebAssembly JS API constructor's construction, through the installed API.
    pub(super) fn construct_wasm_js_routed(
        &mut self,
        p: &ResidualProgram,
        constructor: ConstructorNative,
        args: &[Value],
    ) -> Result<Value, JsError> {
        (self.wasm_js_routes(p)?.construct)(self, p, constructor, args)
    }
}

mod copy_shape;

use super::call_arguments::INLINE_ARGUMENTS;

/// Whether a value of `ty` may encode into a fresh heap cell (`Vm::encode_wasm_value`): 64-bit
/// payloads outside the in-place range (`Vm::encode_bits64`) and vectors. 32-bit values encode
/// in place and references as the values they are.
fn encoding_allocates(ty: WasmType) -> bool {
    matches!(ty, WasmType::I64 | WasmType::F64 | WasmType::V128)
}

fn note_emscripten_memcpy_fast_path(counter: *mut u64) {
    if !counter.is_null() {
        // SAFETY: diagnostics allocate this counter for the duration of the
        // compiled invocation; normal execution passes a null pointer.
        unsafe {
            *counter = (*counter).saturating_add(1);
        }
    }
}

/// The main realm's interface prototypes, which every new Wasm object of the matching kind
/// receives. Null until the namespace is installed.
#[derive(Clone, Copy, Debug)]
pub(crate) struct WasmJsIntrinsics {
    pub(crate) module: Value,
    pub(crate) instance: Value,
    pub(crate) memory: Value,
    pub(crate) table: Value,
    pub(crate) global: Value,
    pub(crate) tag: Value,
    /// `WebAssembly.JSTag`: the tag whose one `externref` parameter carries a JavaScript
    /// exception through Wasm.
    pub(crate) js_tag: Value,
}

impl WasmJsIntrinsics {
    /// Where `constructor`'s new objects find their prototype.
    fn prototype_slot(&mut self, constructor: Native) -> Option<&mut Value> {
        Some(match constructor {
            Native::WasmModule => &mut self.module,
            Native::WasmInstance => &mut self.instance,
            Native::WasmMemory => &mut self.memory,
            Native::WasmTable => &mut self.table,
            Native::WasmGlobal => &mut self.global,
            Native::WasmTag => &mut self.tag,
            _ => return None,
        })
    }
}

impl Default for WasmJsIntrinsics {
    fn default() -> Self {
        Self {
            module: Value::NULL,
            instance: Value::NULL,
            memory: Value::NULL,
            table: Value::NULL,
            global: Value::NULL,
            tag: Value::NULL,
            js_tag: Value::NULL,
        }
    }
}

impl WasmJsIntrinsics {
    pub(crate) fn roots(&self) -> [Value; 7] {
        [
            self.module,
            self.instance,
            self.memory,
            self.table,
            self.global,
            self.tag,
            self.js_tag,
        ]
    }
}

/// The interface constructors: name, constructor, prototype methods and accessors.
struct Interface {
    name: Atom,
    constructor: Native,
    statics: &'static [(Atom, Native)],
    methods: &'static [(Atom, Native)],
    getters: &'static [(Atom, Native, Option<Native>)],
}

const INTERFACES: &[Interface] = &[
    Interface {
        name: crate::vm::static_atoms::static_atom!("Module"),
        constructor: Native::WasmModule,
        statics: &[
            (crate::vm::static_atoms::static_atom!("exports"), Native::WasmModuleExports),
            (crate::vm::static_atoms::static_atom!("imports"), Native::WasmModuleImports),
            (crate::vm::static_atoms::static_atom!("customSections"), Native::WasmModuleCustomSections),
        ],
        methods: &[],
        getters: &[],
    },
    Interface {
        name: crate::vm::static_atoms::static_atom!("Instance"),
        constructor: Native::WasmInstance,
        statics: &[],
        methods: &[],
        getters: &[(crate::vm::static_atoms::static_atom!("exports"), Native::WasmInstanceExportsGetter, None)],
    },
    Interface {
        name: crate::vm::static_atoms::static_atom!("Memory"),
        constructor: Native::WasmMemory,
        statics: &[],
        methods: &[(crate::vm::static_atoms::static_atom!("grow"), Native::WasmMemoryGrow)],
        getters: &[(crate::vm::static_atoms::static_atom!("buffer"), Native::WasmMemoryBufferGetter, None)],
    },
    Interface {
        name: crate::vm::static_atoms::static_atom!("Table"),
        constructor: Native::WasmTable,
        statics: &[],
        methods: &[
            (crate::vm::static_atoms::static_atom!("grow"), Native::WasmTableGrow),
            (crate::vm::static_atoms::static_atom!("get"), Native::WasmTableGet),
            (crate::vm::static_atoms::static_atom!("set"), Native::WasmTableSet),
        ],
        getters: &[(crate::vm::static_atoms::static_atom!("length"), Native::WasmTableLengthGetter, None)],
    },
    Interface {
        name: crate::vm::static_atoms::static_atom!("Global"),
        constructor: Native::WasmGlobal,
        statics: &[],
        methods: &[(crate::vm::static_atoms::static_atom!("valueOf"), Native::WasmGlobalValueOf)],
        getters: &[(crate::vm::static_atoms::static_atom!("value"),
            Native::WasmGlobalValueGetter,
            Some(Native::WasmGlobalValueSetter),
        )],
    },
    Interface {
        name: crate::vm::static_atoms::static_atom!("Tag"),
        constructor: Native::WasmTag,
        statics: &[],
        methods: &[],
        getters: &[],
    },
];

const NAMESPACE_FUNCTIONS: &[(Atom, Native)] = &[
    (crate::vm::static_atoms::static_atom!("compile"), Native::WebAssemblyCompile),
    (crate::vm::static_atoms::static_atom!("validate"), Native::WebAssemblyValidate),
    (crate::vm::static_atoms::static_atom!("instantiate"), Native::WebAssemblyInstantiate),
];

fn wasm_source_consumer_name(native: Native) -> &'static str {
    NAMESPACE_FUNCTIONS
        .iter()
        .find(|(_, operation)| *operation == native)
        .map(|(name, _)| crate::vm::static_atoms::name_text(*name))
        .or_else(|| {
            INTERFACES
                .iter()
                .find(|interface| interface.constructor == native)
                .map(|interface| crate::vm::static_atoms::name_text(interface.name))
        })
        .expect("Wasm source consumer has installed API metadata")
}

pub(super) const WASM_ERRORS: &[(Atom, Native)] = &[
    (crate::vm::static_atoms::static_atom!("CompileError"), Native::WasmCompileError),
    (crate::vm::static_atoms::static_atom!("LinkError"), Native::WasmLinkError),
    (crate::vm::static_atoms::static_atom!("RuntimeError"), Native::WasmRuntimeError),
];

/// The largest page count or element count a WebIDL `unsigned long` descriptor member holds.
const DESCRIPTOR_LIMIT: f64 = u32::MAX as f64;

/// The WebAssembly JS API natives `FAMILY_ROUTES` routes: those `wasm_js_native_length` gives a
/// length, except the error classes, and the exported function.
pub(super) fn is_wasm_js_native(native: Native) -> bool {
    native == Native::WasmExportedFunction
        || (wasm_js_native_length(native).is_some() && !native.is_error_constructor())
}

/// The `length` of `WebAssembly.Module.customSections`: the module and the section name.
const CUSTOM_SECTIONS_LENGTH: u8 = 2;

pub(super) const fn wasm_js_native_length(native: Native) -> Option<u8> {
    Some(match native {
        Native::WebAssemblyValidate
        | Native::WebAssemblyCompile
        | Native::WebAssemblyInstantiate
        | Native::WasmModule
        | Native::WasmModuleExports
        | Native::WasmModuleImports
        | Native::WasmInstance
        | Native::WasmMemory
        | Native::WasmMemoryGrow
        | Native::WasmTable
        | Native::WasmTableGrow
        | Native::WasmTableGet
        | Native::WasmTableSet
        | Native::WasmGlobal
        | Native::WasmGlobalValueSetter
        | Native::WasmTag
        | Native::WasmCompileError
        | Native::WasmLinkError
        | Native::WasmRuntimeError => 1,
        Native::WasmInstanceExportsGetter
        | Native::WasmMemoryBufferGetter
        | Native::WasmTableLengthGetter
        | Native::WasmGlobalValueGetter
        | Native::WasmGlobalValueOf => 0,
        Native::WasmModuleCustomSections => CUSTOM_SECTIONS_LENGTH,
        _ => return None,
    })
}

/// The reference types a `WebAssembly.Table` descriptor names.
pub(super) fn descriptor_reference_type(name: &str) -> Option<wasmparser::RefType> {
    Some(match name {
        "anyfunc" => wasmparser::RefType::FUNCREF,
        "externref" => wasmparser::RefType::EXTERNREF,
        "anyref" => wasmparser::RefType::ANYREF,
        "eqref" => wasmparser::RefType::EQREF,
        "i31ref" => wasmparser::RefType::I31REF,
        "structref" => wasmparser::RefType::STRUCTREF,
        "arrayref" => wasmparser::RefType::ARRAYREF,
        _ => return None,
    })
}

/// The value types a `WebAssembly.Global` descriptor names.
fn descriptor_value_type(name: &str) -> Option<WasmType> {
    Some(match name {
        "i32" => WasmType::I32,
        "i64" => WasmType::I64,
        "f32" => WasmType::F32,
        "f64" => WasmType::F64,
        _ => return descriptor_reference_type(name).map(reference_value_type),
    })
}

/// The value type of a table's elements, as the JavaScript conversions see it.
fn reference_value_type(element_type: wasmparser::RefType) -> WasmType {
    reference_value_type_in(element_type, &crate::WasmTypes::default())
}

/// `reference_value_type` for a type `declarations` may name. A type the conversions have
/// no form for (a shared one) converts as `externref` did before GC types reached them.
fn reference_value_type_in(
    element_type: wasmparser::RefType,
    declarations: &crate::WasmTypes,
) -> WasmType {
    declarations
        .callable_value_type(wasmparser::ValType::Ref(element_type))
        .unwrap_or_else(|| WasmType::Reference {
            kind: crate::WasmReferenceKind::External,
            nullable: element_type.is_nullable(),
        })
}

impl Vm {
    /// The one Exported Function wrapping Wasm callable `function` (a Wasm closure or a
    /// host function), made on first request. Its name is the callable's index in the module
    /// exporting it when known.
    #[quench_macros::test_visible]
    pub(super) fn wasm_js_function(
        &mut self,
        function: Value,
        index: Option<u32>,
    ) -> Result<Value, JsError> {
        if function.is_null() {
            return Ok(Value::NULL);
        }
        if let Some(wrapper) = self
            .module
            .wasm_exported_functions
            .get(&function)
            .and_then(|handle| self.heap.weak_value(*handle))
        {
            return Ok(wrapper);
        }
        let length = self
            .wasm_callable_signature(function)
            .ok_or_else(|| JsError::validation("not a Wasm callable".into()))?
            .params
            .len();
        let name = index.map_or_else(String::new, |index| index.to_string());
        let wrapper = self.named_native_function(
            Native::WasmExportedFunction,
            function,
            &name,
            length as f64,
        );
        let handle = self
            .heap
            .weak_handle(wrapper)
            .expect("a fresh wrapper is a heap cell");
        self.module.wasm_exported_functions.insert(function, handle);
        Ok(wrapper)
    }
}

#[cfg(test)]
mod tests {
    use crate::{Engine, ExecutionMode, Runtime, test_host::TestHost};
    use std::{cell::RefCell, rc::Rc};

    const EMPTY_MODULE: &[u8] = b"\0asm\x01\0\0\0";

    #[test]
    fn shared_memory_views_preserve_aliasing_and_lengths_across_growth() {
        let source = r#"
            const memory = new WebAssembly.Memory({initial: 1, maximum: 3, shared: true});
            const before = memory.buffer;
            const integers = new Int32Array(before);
            Atomics.store(integers, 0, 42);
            if (memory.grow(1) !== 1) throw 'wrong previous size';
            const after = memory.buffer;
            if (!(before instanceof SharedArrayBuffer) || !(after instanceof SharedArrayBuffer)
                || before === after || memory.buffer !== after
                || before.byteLength !== 65536 || after.byteLength !== 131072) throw 'wrong shared views';
            Atomics.add(new Int32Array(after), 0, 1);
            if (integers[0] !== 43 || new DataView(before).getInt32(0, true) !== 43) throw 'lost alias';
            new Uint8Array(after)[65536] = 17;
            new Uint8Array(before, 8, 1).set(new Uint8Array(after, 65536, 1));
            if (new Uint8Array(before)[8] !== 17) throw 'cross-prefix copy failed';
            memory.grow(0);
            if (memory.buffer === after || after.byteLength !== 131072) throw 'wrong grow-zero identity';
            const ordinary = new WebAssembly.Memory({initial: 1});
            const old = ordinary.buffer;
            ordinary.grow(0);
            if (old.byteLength !== 0 || old === ordinary.buffer) throw 'ordinary buffer not detached';
        "#;
        let program = Engine::specialize(source, "shared-memory-views.js").unwrap();
        for mode in [ExecutionMode::Interpreted, ExecutionMode::Compiled] {
            let mut runtime = Runtime::new(TestHost::default());
            runtime.set_execution_mode(mode);
            runtime.execute(&program).unwrap();
        }
    }

    #[test]
    fn validation_runs_without_a_host_compiler_in_interpreter_and_jit_modes() {
        fn validate(host: &mut TestHost, bytes: &[u8], mode: ExecutionMode) -> bool {
            assert_eq!(bytes, EMPTY_MODULE);
            host.state::<RefCell<Vec<ExecutionMode>>>()
                .borrow_mut()
                .push(mode);
            true
        }
        let source = format!(
            "if (!WebAssembly.validate(new Uint8Array({EMPTY_MODULE:?}))) throw 'validation required a compiler';"
        );
        let program = Engine::specialize(&source, "validation-only.js").unwrap();
        for mode in [ExecutionMode::Interpreted, ExecutionMode::Compiled] {
            let calls = Rc::new(RefCell::new(Vec::<ExecutionMode>::new()));
            let host = TestHost::default()
                .with_state(calls.clone())
                .with_wasm_validation(validate);
            let mut runtime = Runtime::new(host);
            runtime.set_execution_mode(mode);
            runtime.execute(&program).unwrap();
            assert_eq!(*calls.borrow(), [mode]);
        }
    }
}

/// An exported Wasm function's call as `Vm::wasm_export_frame_call` admits it, for the
/// wrapper `callee` (`LaneStack::callees.wasm_export`).
#[derive(Clone, Copy)]
pub(super) struct WasmExportCall {
    callee: Value,
    program: crate::vm::ProgramId,
    index: u32,
    env: Value,
    /// The parameters, each an i32 or, where its bit in `f32_params` is set, an f32.
    params: u8,
    f32_params: u16,
    result: Option<WasmType>,
}
