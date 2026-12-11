use super::*;

/// The module's tables and signatures, converted once and shared by the residual program
/// and its lazy lowering.
struct ModuleTables {
    signatures: Rc<WasmSignatures>,
    globals: Rc<[WasmGlobal]>,
    memories: Rc<[WasmMemory]>,
    data: Rc<[WasmData]>,
    tables: Rc<[WasmTable]>,
    elements: Rc<[WasmElement]>,
    tags: Rc<[WasmTag]>,
}

impl ModuleTables {
    fn new(bindings: &ModuleBindings<'_>, signatures: WasmSignatures) -> Self {
        let ModuleBindings {
            globals,
            memories,
            data,
            tables,
            elements,
            tags,
            ..
        } = *bindings;
        Self {
            signatures: Rc::new(signatures),
            globals: globals.into(),
            memories: memories.into(),
            data: data.into(),
            tables: tables.into(),
            elements: elements.into(),
            tags: tags.into(),
        }
    }

    fn lazy_state(
        &self,
        name: &str,
        code: Rc<WasmLazyCode>,
        facts: inline::PlanFacts,
        constants: ConstantPool,
    ) -> WasmLazy {
        WasmLazy {
            name: name.into(),
            code,
            facts,
            constants: std::cell::RefCell::new(constants),
            signatures: self.signatures.clone(),
            globals: self.globals.clone(),
            memories: self.memories.clone(),
            data: self.data.clone(),
            tables: self.tables.clone(),
            elements: self.elements.clone(),
            tags: self.tags.clone(),
        }
    }

    fn into_module(self, program: ResidualProgram) -> WasmModule {
        WasmModule {
            program: Rc::new(program),
            signatures: self.signatures,
            globals: self.globals,
            memories: self.memories,
            data: self.data,
            tables: self.tables,
            elements: self.elements,
            tags: self.tags,
            start: None,
            exports: Rc::default(),
            custom_sections: Rc::default(),
        }
    }
}

/// Packages the lowered functions, constants and signatures of a module as its program.
pub(super) fn finish_wasm_module(
    bindings: &ModuleBindings<'_>,
    lazy: Option<Rc<WasmLazyCode>>,
    constants: ConstantPool,
    slots: Vec<crate::bytecode::FunctionSlot>,
    facts: inline::PlanFacts,
    signatures: WasmSignatures,
) -> Result<WasmModule, Diagnostic> {
    let name = bindings.name;
    let tables = ModuleTables::new(bindings, signatures);
    let (program_constants, kept_constants) = settle_constants(lazy.is_some(), constants);
    let wasm_lazy = lazy
        .zip(kept_constants)
        .map(|(code, constants)| Rc::new(tables.lazy_state(name, code, facts, constants)));
    let program = wasm_residual_program(name, program_constants, slots, wasm_lazy)?;
    Ok(tables.into_module(program))
}

/// The constants the program keeps, and the pool that lazy lowering continues from when the
/// module lowers its functions on their first calls.
fn settle_constants(
    lazy_lowering: bool,
    constants: ConstantPool,
) -> (Vec<Constant>, Option<ConstantPool>) {
    if lazy_lowering {
        let (settled, pool) = constants.settle();
        (settled, Some(pool))
    } else {
        (constants.into_constants(), None)
    }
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
    validated_residual(name, program)
}

/// Validates a residual program built for a module, then marks it established.
fn validated_residual(name: &str, program: ResidualProgram) -> Result<ResidualProgram, Diagnostic> {
    program
        .validate()
        .map_err(|e| Diagnostic::unsupported(name, e))?;
    program.validated.establish();
    Ok(program)
}
