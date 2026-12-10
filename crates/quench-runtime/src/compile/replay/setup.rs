//! The compiler a replay of one function runs in: its atoms, source and table cursors.
use super::*;

/// The atoms of a finished program as the prefix of a replay, which adds none.
pub(super) struct ReplayAtoms<'p> {
    pub(super) table: &'p crate::bytecode::AtomTable,
    pub(super) index: &'p ProgramAtomIndex,
    pub(super) specialized: bool,
}

impl super::super::atoms::AtomPrefix for ReplayAtoms<'_> {
    fn len(&self) -> usize {
        self.table.len()
    }

    fn name(&self, atom: Atom) -> &str {
        &self.table[atom as usize]
    }

    fn find(&self, name: &str) -> Option<Atom> {
        self.index.find(self.table, name)
    }

    fn table(&self) -> crate::bytecode::AtomTable {
        self.table.clone()
    }

    fn specialized(&self) -> bool {
        self.specialized
    }
}

/// The source a replay of one function parses: its span wrapped as the call needs, and the
/// shift that puts the parsed spans back at the source's offsets.
pub(super) struct ReplaySnippet {
    pub(super) wrapped: String,
    pub(super) delta: u32,
}

pub(super) fn parse_wrapped<'a>(
    allocator: &'a oxc_allocator::Allocator,
    wrapped: &'a str,
    source_type: oxc_span::SourceType,
) -> Result<oxc_parser::ParserReturn<'a>, String> {
    let parsed = super::super::annex_b_targets::parse_program(allocator, wrapped, source_type);
    if parsed.stack_exhausted || !parsed.diagnostics.is_empty() {
        return Err(format!(
            "the function's source does not parse alone: {}",
            parsed
                .diagnostics
                .first()
                .map_or_else(String::new, ToString::to_string)
        ));
    }
    Ok(parsed)
}

/// A compiler replaying one function of the program, over the program's atoms.
pub(super) fn replay_compiler<'a>(
    program: &'a crate::bytecode::ResidualProgram,
    replay: &ProgramReplay,
    text: &'a str,
    atoms: &'a ReplayAtoms<'a>,
) -> super::super::Compiler<'a> {
    let mode = if replay.specialized {
        super::super::SpecializationMode::Enabled
    } else {
        super::super::SpecializationMode::Disabled
    };
    super::super::Compiler::new(
        &program.source_name,
        text,
        mode,
        atoms,
        FxHashMap::default(),
    )
}

/// Points a replay compiler at the function's parsed source and the program's type and atom facts.
pub(super) fn configure_replay<'p>(
    compiler: &mut super::super::Compiler<'p>,
    program: &'p crate::bytecode::ResidualProgram,
    replay: &'p ProgramReplay,
    parsed: &oxc_ast::ast::Program<'_>,
    (delta, start, end): (u32, u32, u32),
) {
    compiler.script.source_comments = parsed
        .comments
        .iter()
        .map(|comment| {
            let mut span = comment.span;
            ShiftSpans(delta).shift(&mut span);
            span
        })
        .collect();
    // The function compiles again with the declarations the load found in it and the program's
    // top-level type names, as a first-call chunk does (`FirstCallWindow::declared`), so its
    // annotations and JSDoc declare what they declared at load (`typescript::declared_parameters`).
    if let Some(declared) = program.declared_types.as_deref() {
        compiler.script.declared_types = declared.within(start, end);
        compiler.type_names.clone_from(&declared.type_names);
    }
    compiler.source_type = replay.source_type;
    compiler.root_strict = replay.root_strict;
    compiler.script.module_goal = replay.module_goal;
    compiler.sites.constant_index = ConstantIndex::Replay {
        hashes: replay
            .views
            .constants
            .get_or_init(|| constant_hashes(&program.constants)),
        constants: &program.constants,
    };
}

/// Points a replay compiler at the program's tables: each site table reads the entries the
/// function's replay continues from, and the function table reads the function's record.
pub(super) fn configure_sites<'p>(
    compiler: &mut super::super::Compiler<'p>,
    program: &'p crate::bytecode::ResidualProgram,
    id: u32,
    replay: &'p ProgramReplay,
) {
    compiler.constants = SiteTable::replay(&program.constants, 0);
    // A replay reads method sites from the program (`Compiler::method_arguments`).
    compiler.sites.method_sites = SiteTable::replay(&[], 0);
    compiler.replays.replay_program = Some(program);
    compiler.sites.field_sites = SiteTable::replay(&program.field_sites, 0);
    compiler.sites.object_sites = SiteTable::replay(&program.object_sites, 0);
    compiler.sites.regexp_literal_sites = SiteTable::replay(&program.regexp_literal_sites, 0);
    compiler.sites.literal_templates = SiteTable::replay(&program.literal_templates, 0);
    compiler.sites.superinstructions = SiteTable::replay(&program.superinstructions, 0);
    compiler.functions = FunctionTable::Replay {
        program: &program.functions,
        target: id,
        next: 0,
        record: None,
    };
    compiler.replays.replay_target = Some((id, &replay.exits));
    compiler.sites.name_shared_sites =
        super::super::NameSharedSites::Replay(&replay.name_shared_sites);
}

/// The record of the replayed function, lowered and with its captures and rewrites applied.
pub(super) fn finish_replayed<'p>(
    compiler: &mut super::super::Compiler<'p>,
    program: &'p crate::bytecode::ResidualProgram,
    id: u32,
    function_replay: &FunctionReplay,
) -> Result<crate::bytecode::Function, String> {
    use super::super::{Constant, capture_layout, liveness};
    let mut function = std::mem::take(&mut compiler.functions)
        .into_replayed()
        .ok_or("the replay made no record")?;
    function.arguments_slot = function_replay.arguments_slot;
    capture_layout::apply_function(
        &mut function,
        id as usize,
        &function_replay.layout,
        &compiler.atoms,
    );
    compiler.rewrite_replayed(program, id, function_replay.rewrite, &mut function);
    let undefined_constant = compiler.constant(Constant::Undefined);
    let solved = compiler.lower_function(&mut function, undefined_constant);
    function.register_roots = liveness::register_roots_from(
        &function,
        compiler.method_arguments(),
        compiler.sites.field_sites.as_slice(),
        compiler.sites.superinstructions.as_slice(),
        solved,
    );
    function.shrink_to_fit();
    Ok(function)
}
