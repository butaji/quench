//! Lowering pipeline and final `ResidualProgram` assembly for [`ProgramBuilder`].

use super::*;
use crate::bytecode::{FunctionSlot, ProgramKind, SiteCount};
use crate::compile::capture_layout::{self, FunctionFacts, InstanceInitializer};
use crate::compile::lower_helpers::{LoweringTables, lower_settled};
use crate::compile::{CompileScratch, liveness, rewrite};

impl<'a> ProgramBuilder<'a> {
    /// Runs capture layout, peephole rewrites, register promotion, and validation.
    pub fn finish(mut self) -> Result<ResidualProgram, String> {
        let mut functions = take_functions(&mut self.functions)?;
        let facts: Vec<FunctionFacts> = functions
            .iter()
            .map(|f| FunctionFacts::of(f, &self.atoms))
            .collect();
        let dynamic = capture_layout::dynamic_name_resolution(&facts);
        let reachable = capture_layout::dynamic_name_scopes(&facts, &dynamic);
        let closure_reads = build_closure_reads(&facts, &reachable);
        apply_captures(&mut functions, &facts, &dynamic, &self.atoms);
        super::params::promote_builder_locals(&mut functions, &self.atoms);

        let (field_sites, superinstructions, mut scratch) = run_rewrites(
            &mut functions,
            std::mem::take(&mut self.field_sites),
            std::mem::take(&mut self.superinstructions),
        );
        lower_all_functions(
            &mut functions,
            &self.atoms,
            &self.object_sites,
            &field_sites,
            &superinstructions,
            &mut scratch,
        );
        let program = assemble_program(
            self,
            functions,
            field_sites,
            superinstructions,
            Some(closure_reads),
        );
        program.validate().map_err(|err| format!("{err:?}"))?;
        program.validated.establish();
        Ok(program)
    }
}

fn take_functions(entries: &mut Vec<Option<BcFunction>>) -> Result<Vec<BcFunction>, String> {
    if entries.is_empty() {
        return Err("program has no entry function".into());
    }
    entries
        .drain(..)
        .enumerate()
        .map(|(id, entry)| entry.ok_or_else(|| format!("function {id} was never finished")))
        .collect()
}

fn build_closure_reads(
    facts: &[FunctionFacts],
    reachable: &crate::bitset::BitSet,
) -> std::rc::Rc<crate::bytecode::ClosureReads> {
    let initializers: Vec<InstanceInitializer> = facts
        .iter()
        .map(|_| InstanceInitializer::Known(None))
        .collect();
    std::rc::Rc::new(capture_layout::closure_reads(
        facts,
        reachable,
        &initializers,
    ))
}

fn apply_captures(
    functions: &mut [BcFunction],
    facts: &[FunctionFacts],
    dynamic: &crate::bitset::BitSet,
    atoms: &CompilerAtoms<'_>,
) {
    let mut layout_inputs = capture_layout::inputs(facts, dynamic, |_| None);
    if let (Some(inputs), Some(root)) = (layout_inputs.first_mut(), functions.first())
        && !inputs.dynamic_descendant
        && !root.has_dynamic_scope_access()
        && root.binding_sites.is_empty()
    {
        inputs.split_root = true;
    }
    for (id, function) in functions.iter_mut().enumerate() {
        capture_layout::apply_function(function, id, &layout_inputs[id], atoms);
    }
}

fn run_rewrites(
    functions: &mut [BcFunction],
    fields: Vec<FieldSite>,
    supers: Vec<Superinstruction>,
) -> (Vec<FieldSite>, Vec<Superinstruction>, CompileScratch) {
    let mut field_table = SiteTable::Owned(fields);
    let mut super_table = SiteTable::Owned(supers);
    let methods: &[MethodSiteSpec] = &[];
    let mut scratch = CompileScratch::default();
    for function in functions {
        rewrite::apply(
            function,
            methods,
            &mut field_table,
            &mut super_table,
            &mut scratch,
        );
    }
    (field_table.into_vec(), super_table.into_vec(), scratch)
}

fn lower_all_functions(
    functions: &mut [BcFunction],
    atoms: &CompilerAtoms<'_>,
    object_sites: &[ObjectSite],
    field_sites: &[FieldSite],
    superinstructions: &[Superinstruction],
    scratch: &mut CompileScratch,
) {
    let methods: SiteTable<'_, MethodSiteSpec> = SiteTable::Owned(Vec::new());
    let tables = LoweringTables {
        object_sites,
        methods: &methods,
        field_sites,
        superinstructions,
        specialized: true,
        undefined_constant: 0,
    };
    for function in functions {
        rewrite::return_through_shared_returns(function);
        rewrite::express_strict_sets(function);
        function.dispatch = Compiler::dispatch_class(&function.code, &function.wide);
        let solved = lower_settled(function, &tables, |atom| atoms.get(atom), scratch);
        function.register_roots = liveness::register_roots_from(
            function,
            &methods,
            field_sites,
            superinstructions,
            solved,
        );
        function.shrink_to_fit();
    }
}

fn assemble_program(
    builder: ProgramBuilder<'_>,
    functions: Vec<BcFunction>,
    field_sites: Vec<FieldSite>,
    superinstructions: Vec<Superinstruction>,
    closure_reads: Option<std::rc::Rc<crate::bytecode::ClosureReads>>,
) -> ResidualProgram {
    let (method_sites, method_arguments) = Compiler::flatten_method_sites(builder.method_sites);
    let slots: Vec<FunctionSlot> = functions.into_iter().map(FunctionSlot::compiled).collect();
    let mut program = empty_script_program(builder.source_name, builder.atoms, builder.constants);
    program.functions = slots.into();
    program.cache_sites = SiteCount::with_capacity(builder.cache_sites, builder.cache_sites);
    program.method_sites = method_sites.into();
    program.method_arguments = method_arguments.into();
    program.field_sites = field_sites.into();
    program.object_sites = builder.object_sites.into();
    program.superinstructions = superinstructions.into();
    program.closure_reads = closure_reads;
    program
}

fn empty_script_program(
    source_name: String,
    atoms: CompilerAtoms<'_>,
    constants: Vec<Constant>,
) -> ResidualProgram {
    ResidualProgram {
        specialized: true,
        kind: ProgramKind::Script,
        module_requests: Vec::new(),
        module_imports: Vec::new(),
        module_link_plan: None,
        declared_types: None,
        source_name,
        source: None,
        atoms: atoms.table(),
        constants: constants.into(),
        functions: Vec::new().into(),
        cache_sites: SiteCount::with_capacity(0, 0),
        method_sites: Vec::new().into(),
        method_arguments: Vec::new().into(),
        field_sites: Vec::new().into(),
        object_sites: Vec::new().into(),
        regexp_literal_sites: Vec::new().into(),
        literal_templates: Vec::new().into(),
        superinstructions: Vec::new().into(),
        rewrite_ranges: Default::default(),
        replay: None,
        template_sites: 0,
        first_call_scopes: Default::default(),
        encoded_records: None,
        validated: Default::default(),
        undefined_constant: Default::default(),
        closure_reads: None,
        wasm_lazy: None,
        load_encoding: Default::default(),
    }
}
