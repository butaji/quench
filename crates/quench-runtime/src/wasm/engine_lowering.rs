//! Module lowering entry points: a module's declarations and bodies become its shared residual program.

use crate::wasm::unsupported::WasmUnsupported;
use super::*;

impl Engine {
    /// Lower a decoded i32 function after the frontend validates its module.
    /// `locals` counts non-parameter i32 locals. No binary parser or second
    /// instruction representation is introduced at this boundary.
    #[inline]
    pub fn lower_wasm_i32_function<'a>(
        name: &str,
        params: u16,
        locals: u16,
        has_result: bool,
        operators: impl IntoIterator<Item = Result<Operator<'a>, BinaryReaderError>> + Clone,
    ) -> Result<WasmI32Function, Diagnostic> {
        Self::lower_wasm_i32_module(name, 0, [(params, locals, has_result, operators)])
    }

    /// Lower validated i32 function bodies into one shared residual program.
    /// Function indices and signatures retain the frontend's module order.
    pub fn lower_wasm_i32_module<'a, I>(
        name: &str,
        entry: u32,
        bodies: impl IntoIterator<Item = (u16, u16, bool, I)>,
    ) -> Result<WasmI32Function, Diagnostic>
    where
        I: IntoIterator<Item = Result<Operator<'a>, BinaryReaderError>> + Clone,
    {
        Self::lower_wasm_module(
            name,
            entry,
            bodies
                .into_iter()
                .map(|(params, locals, has_result, operators)| WasmFunctionBody {
                    ty: crate::WasmCallableType::Embedded(WasmSignature {
                        params: vec![WasmType::I32; usize::from(params)],
                        results: has_result.then_some(WasmType::I32).into_iter().collect(),
                    }),
                    locals: vec![wasmparser::ValType::I32; usize::from(locals)],
                    operators,
                }),
        )
    }

    /// Lower the frontend's validated scalar signatures and operator streams.
    pub fn lower_wasm_module<'a, I>(
        name: &str,
        entry: u32,
        bodies: impl IntoIterator<Item = WasmFunctionBody<I>>,
    ) -> Result<WasmFunction, Diagnostic>
    where
        I: IntoIterator<Item = Result<Operator<'a>, BinaryReaderError>> + Clone,
    {
        Self::lower_wasm_module_with_types(name, entry, bodies, &WasmTypes::default())
    }

    /// Consume the frontend's canonical module type-index domain for block signatures.
    /// Function signatures remain indexed by function, independently of type indices.
    pub fn lower_wasm_module_with_types<'a, I>(
        name: &str,
        entry: u32,
        bodies: impl IntoIterator<Item = WasmFunctionBody<I>>,
        types: &WasmTypes,
    ) -> Result<WasmFunction, Diagnostic>
    where
        I: IntoIterator<Item = Result<Operator<'a>, BinaryReaderError>> + Clone,
    {
        Self::lower_wasm_module_with_globals(name, entry, bodies, types, &[])
    }

    /// Lower validated module globals to the shared lexical binding operations.
    pub fn lower_wasm_module_with_globals<'a, I>(
        name: &str,
        entry: u32,
        bodies: impl IntoIterator<Item = WasmFunctionBody<I>>,
        types: &WasmTypes,
        globals: &[WasmGlobal],
    ) -> Result<WasmFunction, Diagnostic>
    where
        I: IntoIterator<Item = Result<Operator<'a>, BinaryReaderError>> + Clone,
    {
        Self::lower_wasm_module_definition(name, bodies, types, globals)?
            .function(entry)
            .ok_or_else(|| Diagnostic::unsupported(name, WasmUnsupported::EntryFunctionOutOfBounds))
    }

    /// Lower a validated module independently of selecting an executable entry.
    pub fn lower_wasm_module_definition<'a, I>(
        name: &str,
        bodies: impl IntoIterator<Item = WasmFunctionBody<I>>,
        types: &WasmTypes,
        globals: &[WasmGlobal],
    ) -> Result<WasmModule, Diagnostic>
    where
        I: IntoIterator<Item = Result<Operator<'a>, BinaryReaderError>> + Clone,
    {
        Self::lower_wasm_module_with_state(name, bodies, types, globals, &[], &[])
    }

    /// Lower module state into bindings traced by the shared heap.
    pub fn lower_wasm_module_with_state<'a, I>(
        name: &str,
        bodies: impl IntoIterator<Item = WasmFunctionBody<I>>,
        types: &WasmTypes,
        globals: &[WasmGlobal],
        memories: &[WasmMemory],
        data: &[WasmData],
    ) -> Result<WasmModule, Diagnostic>
    where
        I: IntoIterator<Item = Result<Operator<'a>, BinaryReaderError>> + Clone,
    {
        Self::lower_wasm_module_with_tables(name, bodies, types, globals, memories, data, &[])
    }

    /// Lower validated tables into the same traced instance bindings.
    pub fn lower_wasm_module_with_tables<'a, I>(
        name: &str,
        bodies: impl IntoIterator<Item = WasmFunctionBody<I>>,
        types: &WasmTypes,
        globals: &[WasmGlobal],
        memories: &[WasmMemory],
        data: &[WasmData],
        tables: &[WasmTable],
    ) -> Result<WasmModule, Diagnostic>
    where
        I: IntoIterator<Item = Result<Operator<'a>, BinaryReaderError>> + Clone,
    {
        Self::lower_wasm_module_with_elements(
            name,
            bodies,
            types,
            globals,
            memories,
            data,
            tables,
            &[],
        )
    }

    /// Element declarations and segments retain module order, independently of tables.
    pub fn lower_wasm_module_with_elements<'a, I>(
        name: &str,
        bodies: impl IntoIterator<Item = WasmFunctionBody<I>>,
        types: &WasmTypes,
        globals: &[WasmGlobal],
        memories: &[WasmMemory],
        data: &[WasmData],
        tables: &[WasmTable],
        elements: &[WasmElement],
    ) -> Result<WasmModule, Diagnostic>
    where
        I: IntoIterator<Item = Result<Operator<'a>, BinaryReaderError>> + Clone,
    {
        Self::lower_wasm_module_with_imports(
            name,
            bodies,
            types,
            globals,
            memories,
            data,
            tables,
            elements,
            &[],
        )
    }

    /// Imported functions retain their source identity; only definitions produce bodies.
    pub fn lower_wasm_module_with_imports<'a, I>(
        name: &str,
        bodies: impl IntoIterator<Item = WasmFunctionBody<I>>,
        types: &WasmTypes,
        globals: &[WasmGlobal],
        memories: &[WasmMemory],
        data: &[WasmData],
        tables: &[WasmTable],
        elements: &[WasmElement],
        imports: &[WasmFunctionImport],
    ) -> Result<WasmModule, Diagnostic>
    where
        I: IntoIterator<Item = Result<Operator<'a>, BinaryReaderError>> + Clone,
    {
        Self::lower_wasm_module_with_tags(
            name,
            bodies,
            types,
            globals,
            memories,
            data,
            tables,
            elements,
            imports,
            &[],
        )
    }

    /// Tags share the module's declaration graph and rooted instance bindings.
    pub fn lower_wasm_module_with_tags<'a, I>(
        name: &str,
        bodies: impl IntoIterator<Item = WasmFunctionBody<I>>,
        types: &WasmTypes,
        globals: &[WasmGlobal],
        memories: &[WasmMemory],
        data: &[WasmData],
        tables: &[WasmTable],
        elements: &[WasmElement],
        imports: &[WasmFunctionImport],
        tags: &[WasmTag],
    ) -> Result<WasmModule, Diagnostic>
    where
        I: IntoIterator<Item = Result<Operator<'a>, BinaryReaderError>> + Clone,
    {
        Self::lower_wasm_module_for(
            name,
            bodies,
            types,
            globals,
            memories,
            data,
            tables,
            elements,
            imports,
            tags,
        )
    }

    /// Lower a module. The residual shape (which calls are inlined) follows the
    /// module's size; its meaning does not.
    #[allow(clippy::too_many_arguments)]
    pub fn lower_wasm_module_for<'a, I>(
        name: &str,
        bodies: impl IntoIterator<Item = WasmFunctionBody<I>>,
        types: &WasmTypes,
        globals: &[WasmGlobal],
        memories: &[WasmMemory],
        data: &[WasmData],
        tables: &[WasmTable],
        elements: &[WasmElement],
        imports: &[WasmFunctionImport],
        tags: &[WasmTag],
    ) -> Result<WasmModule, Diagnostic>
    where
        I: IntoIterator<Item = Result<Operator<'a>, BinaryReaderError>> + Clone,
    {
        let (function_types, sources) = body_sources(bodies);
        let declarations = ModuleDeclarations {
            types,
            globals,
            memories,
            data,
            tables,
            elements,
            imports,
            tags,
        };
        Self::lower_wasm_sources(name, function_types, &sources, None, declarations, None)
    }

    /// Keep a small, self-contained module's original operators available
    /// for a later lifetime refinement. The same bytes supply both passes.
    pub fn lower_wasm_with_private_memory(
        name: &str, code: WasmLazyCode, types: &WasmTypes, memory: &WasmMemory,
    ) -> Result<WasmModule, Diagnostic> {
        let mut module = Self::lower_memory_body(name, &code, types, memory, None)?;
        module.replay = Some(Rc::new(code));
        Ok(module)
    }

    pub(crate) fn lower_memory_body(
        name: &str, code: &WasmLazyCode, types: &WasmTypes, memory: &WasmMemory, isolated: Option<usize>,
    ) -> Result<WasmModule, Diagnostic> {
        let mut declarations = ModuleDeclarations {
            types, memories: std::slice::from_ref(memory),
            globals: &[], data: &[], tables: &[], elements: &[], imports: &[], tags: &[],
        };
        if isolated.is_none() && let Some((table, elements)) = code.private_table() {
            declarations.tables = std::slice::from_ref(table);
            declarations.elements = elements;
        }
        let sites = code.call_sites(types, isolated).ok_or_else(|| {
            Diagnostic::unsupported(name, WasmUnsupported::UnsupportedIndirectCallTable)
        })?;
        if let Some(sources) = code.direct_sources(&sites)? {
            return Self::lower_wasm_sources(name, code.callable_types(), &sources, None, declarations, isolated);
        }
        Self::lower_wasm_sources(name, code.callable_types(), &code, None, declarations, isolated)
    }

    /// A module whose functions lower on their first calls, for the interpreter: `code`
    /// keeps the bytes of its code section. Lowering runs once over every function at
    /// compile, which settles the module's constants and signatures and reports what does
    /// not lower; only a function that is called keeps its record.
    #[allow(clippy::too_many_arguments)]
    pub fn lower_wasm_module_lazily(
        name: &str,
        code: WasmLazyCode,
        types: &WasmTypes,
        globals: &[WasmGlobal],
        memories: &[WasmMemory],
        data: &[WasmData],
        tables: &[WasmTable],
        elements: &[WasmElement],
        imports: &[WasmFunctionImport],
        tags: &[WasmTag],
    ) -> Result<WasmModule, Diagnostic> {
        let code = Rc::new(code);
        let function_types = code.callable_types();
        let sources: &WasmLazyCode = &code;
        let declarations = ModuleDeclarations {
            types,
            globals,
            memories,
            data,
            tables,
            elements,
            imports,
            tags,
        };
        Self::lower_wasm_sources(
            name,
            function_types,
            &sources,
            Some(code.clone()),
            declarations,
            None,
        )
    }

    /// `lower_wasm_module_for` over a table of sources; `lazy`, when given, holds the
    /// bytes `sources` reads and the module lowers each function on its first call.
    fn lower_wasm_sources<'a, I>(
        name: &str,
        function_types: Vec<WasmCallableType>,
        sources: &dyn inline::SourceTable<'a, I>,
        lazy: Option<Rc<WasmLazyCode>>,
        declarations: ModuleDeclarations<'_>,
        isolated: Option<usize>,
    ) -> Result<WasmModule, Diagnostic>
    where
        I: inline::Operators<'a>,
    {
        let mut signature_pool = check_module_declarations(name, declarations, function_types)?;
        let mut constants = ConstantPool::with([Constant::Number(0.0), Constant::Undefined]);
        let mut plan = leaf_plan(name, sources, declarations, &signature_pool)?;
        plan.isolated = isolated;
        let bindings = ModuleBindings {
            name,
            globals: declarations.globals,
            memories: declarations.memories,
            data: declarations.data,
            tables: declarations.tables,
            elements: declarations.elements,
            tags: declarations.tags,
        };
        let lazy_lowering = lazy.is_some();
        let slots = lower_module_slots(
            &bindings,
            sources.count(),
            &plan,
            &mut signature_pool,
            &mut constants,
            lazy_lowering,
        )?;
        let facts = plan.facts();
        finish_wasm_module(&bindings, lazy, constants, slots, facts, signature_pool)
            .inspect(|_| quench_alloc::release_all_empty_pages())
    }
}

/// The declarations a module's functions lower against: its types, state, imports and tags.
#[derive(Clone, Copy)]
struct ModuleDeclarations<'a> {
    types: &'a WasmTypes,
    globals: &'a [WasmGlobal],
    memories: &'a [WasmMemory],
    data: &'a [WasmData],
    tables: &'a [WasmTable],
    elements: &'a [WasmElement],
    imports: &'a [WasmFunctionImport],
    tags: &'a [WasmTag],
}

/// Each body's callable type and operator source, in module order.
fn body_sources<I>(
    bodies: impl IntoIterator<Item = WasmFunctionBody<I>>,
) -> (Vec<WasmCallableType>, Vec<inline::Source<I>>) {
    bodies
        .into_iter()
        .map(|body| {
            (
                body.ty,
                inline::Source {
                    locals: body.locals,
                    operators: body.operators,
                },
            )
        })
        .unzip()
}

/// Checks the declarations against one another and against the imports, and returns the
/// module's signature pool.
fn check_module_declarations(
    name: &str,
    declarations: ModuleDeclarations<'_>,
    function_types: Vec<WasmCallableType>,
) -> Result<WasmSignatures, Diagnostic> {
    let ModuleDeclarations {
        types,
        globals,
        memories,
        data,
        tables,
        elements,
        imports,
        tags,
    } = declarations;
    check_instance_declarations(
        name, types, globals, memories, data, tables, elements, imports, tags,
    )?;
    let signature_pool = WasmSignatures::with_imports(name, imports, function_types, types)?;
    check_element_segments(name, types, tables, elements)?;
    check_data_segments(name, memories, data)?;
    check_import_indices(
        name,
        signature_pool.imports(),
        globals,
        memories,
        tables,
        tags,
    )?;
    Ok(signature_pool)
}

/// The inlining plan of a module's defined functions, whose budget follows the module's size.
fn leaf_plan<'m, 'a, I: inline::Operators<'a>>(
    name: &'m str,
    sources: &'m dyn inline::SourceTable<'a, I>,
    declarations: ModuleDeclarations<'m>,
    signatures: &WasmSignatures,
) -> Result<inline::LeafPlan<'m, 'a, I>, Diagnostic> {
    inline::LeafPlan::new(
        name,
        sources,
        inline::Bindings {
            memories: declarations.memories,
            globals: declarations.globals.len(),
        },
        signatures,
        inline::leaf_budget(|| {
            (0..sources.count())
                .map(|index| {
                    sources
                        .operators(index)
                        .map_or(0, |operators| operators.into_iter().count())
                })
                .sum()
        }),
    )
}

/// Lowers each defined function of a module. When the module is lowered lazily, only its
/// first function keeps a record, and each other function keeps its header until its first
/// call.
fn lower_module_slots<'a, I: inline::Operators<'a>>(
    bindings: &ModuleBindings<'_>,
    count: usize,
    plan: &inline::LeafPlan<'_, 'a, I>,
    signature_pool: &mut WasmSignatures,
    constants: &mut ConstantPool,
    lazy_lowering: bool,
) -> Result<Vec<crate::bytecode::FunctionSlot>, Diagnostic> {
    let mut slots = Vec::with_capacity(count);
    for position in 0..count {
        let function = bindings.lower_defined(
            position,
            plan,
            SignaturePool::Building(&mut *signature_pool),
            constants,
            &[],
        )?;
        if lazy_lowering && position > 0 {
            // Kept by its first call; this lowering settled what it interns.
            slots.push(crate::bytecode::FunctionSlot::released(
                crate::bytecode::FunctionHeader::of(&function),
            ));
        } else {
            // A lazily lowered module keeps its first record: an environment's root
            // function is read without a call.
            slots.push(crate::bytecode::FunctionSlot::compiled(function));
        }
    }
    Ok(slots)
}
