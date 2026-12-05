use super::*;

/// Packages the lowered functions, constants and signatures of a module as its program.
pub(super) fn finish_wasm_module(
    bindings: &ModuleBindings<'_>,
    lazy: Option<Rc<WasmLazyCode>>,
    constants: ConstantPool,
    slots: Vec<crate::bytecode::FunctionSlot>,
    facts: inline::PlanFacts,
    signatures: WasmSignatures,
) -> Result<WasmModule, Diagnostic> {
    let ModuleBindings {
        name,
        globals,
        memories,
        data,
        tables,
        elements,
        tags,
    } = *bindings;
    let signatures = Rc::new(signatures);
    let globals: Rc<[WasmGlobal]> = globals.into();
    let memories: Rc<[WasmMemory]> = memories.into();
    let data: Rc<[WasmData]> = data.into();
    let tables: Rc<[WasmTable]> = tables.into();
    let elements: Rc<[WasmElement]> = elements.into();
    let tags: Rc<[WasmTag]> = tags.into();
    let lazy_lowering = lazy.is_some();
    let (program_constants, kept_constants) = if lazy_lowering {
        let (settled, pool) = constants.settle();
        (settled, Some(pool))
    } else {
        (constants.into_constants(), None)
    };
    let wasm_lazy = lazy.zip(kept_constants).map(|(code, constants)| {
        Rc::new(WasmLazy {
            name: name.into(),
            code,
            facts,
            constants: std::cell::RefCell::new(constants),
            signatures: signatures.clone(),
            globals: globals.clone(),
            memories: memories.clone(),
            data: data.clone(),
            tables: tables.clone(),
            elements: elements.clone(),
            tags: tags.clone(),
        })
    });
    let program = wasm_residual_program(name, program_constants, slots, wasm_lazy)?;
    Ok(WasmModule {
        program: Rc::new(program),
        signatures,
        globals,
        memories,
        data,
        tables,
        elements,
        tags,
        start: None,
        exports: Rc::default(),
        custom_sections: Rc::default(),
    })
}
/// The residual program of a lowered module, validated and established.
pub(super) fn wasm_residual_program(
    name: &str,
    program_constants: Vec<Constant>,
    slots: Vec<crate::bytecode::FunctionSlot>,
    wasm_lazy: Option<Rc<WasmLazy>>,
) -> Result<ResidualProgram, Diagnostic> {
    let program = ResidualProgram {
        specialized: false,
        kind: ProgramKind::Wasm,
        module_requests: vec![],
        module_imports: vec![],
        module_link_plan: None,
        declared_types: None,
        source_name: name.into(),
        source: None,
        atoms: AtomTable::default(),
        constants: program_constants.into(),
        functions: slots.into(),
        cache_sites: Default::default(),
        method_sites: vec![].into(),
        method_arguments: vec![].into(),
        field_sites: vec![].into(),
        object_sites: vec![].into(),
        regexp_literal_sites: vec![].into(),
        literal_templates: Vec::new().into(),
        superinstructions: vec![].into(),
        rewrite_ranges: Default::default(),
        replay: None,
        template_sites: 0,
        first_call_scopes: Default::default(),
        encoded_records: None,
        validated: Default::default(),
        undefined_constant: Default::default(),
        load_encoding: Default::default(),
        closure_reads: None,
        wasm_lazy,
    };
    program
        .validate()
        .map_err(|e| Diagnostic::unsupported(name, e))?;
    program.validated.establish();
    Ok(program)
}
