use super::*;
use crate::bitset::BitSet;

/// Whether a load lowers every record it keeps instead of leaving it to the record's first
/// read: in tests that compare the two (`LOWER_AT_LOAD`).
pub(super) fn lowers_at_load() -> bool {
    #[cfg(test)]
    if LOWER_AT_LOAD.with(std::cell::Cell::get) {
        return true;
    }
    false
}

#[cfg(test)]
thread_local! {
    pub(crate) static LOWER_AT_LOAD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The program tables a function's lowering reads, final once every function's rewrites
/// have added their sites: at load the compiler's, after it the finished program's.
pub(crate) struct LoweringTables<'t> {
    pub(crate) object_sites: &'t [ObjectSite],
    pub(crate) methods: &'t dyn liveness::MethodArguments,
    pub(crate) field_sites: &'t [FieldSite],
    pub(crate) superinstructions: &'t [crate::bytecode::Superinstruction],
    pub(crate) specialized: bool,
    pub(crate) undefined_constant: u32,
}

/// The largest loop-free body whose copies are coalesced. This bound is unmeasured: the copy
/// scans visit at most `copies::SCAN_LIMIT` instructions per `Move`, and the liveness and copy
/// buffers are reused from `CompileScratch`, so a loop-free body's coalescing grows with its
/// size rather than with its block lengths. The bound was picked without a measurement and
/// must be checked on octane-code-load, where a coalescing pass once cost 4.7% of the run.
/// It covers a leaf small enough for a call entry to recognise by its shape
/// (`capture_append::recognizes`), which is 16 instructions or fewer.
pub(super) const LOOP_FREE_COALESCE_INSTRUCTIONS: usize = 128;

/// Whether coalescing the copies frame-register promotion left repays its cost: a body that
/// loops runs its instructions many times and its loops' tiers read the coalesced shape, and a
/// loop-free body up to `LOOP_FREE_COALESCE_INSTRUCTIONS` is coalesced too, since its scans are
/// bounded (see that constant).
pub(super) fn coalescing_repays(function: &BcFunction) -> bool {
    rewrite::live_count(&function.code) <= LOOP_FREE_COALESCE_INSTRUCTIONS || function.loops()
}

/// The lowering passes after a function's dispatch class is settled (`settle_dispatch`):
/// numeric and plain-local specialization and frame registers. They add no table entries,
/// so they run equally at load and on a function's first read from its finished program.
/// Returns the live sets of the function as it stands when the last pass solved them and
/// rewrote nothing after (`liveness::register_roots_from` reuses them), else `None`.
pub(crate) fn lower_settled<'a>(
    function: &mut BcFunction,
    tables: &LoweringTables<'_>,
    atom_name: impl Fn(usize) -> Option<&'a str>,
    scratch: &mut CompileScratch,
) -> Option<Vec<liveness::RegisterSet>> {
    if function.dispatch == DispatchClass::Numeric {
        lower_numeric(function, tables, scratch);
    }
    let words = promote_plain_slots(function, tables, &atom_name, scratch);
    if tables.specialized {
        promote_specialized(function, tables, scratch);
    }
    let mut solved = final_rewrites_and_solve(function, tables, &atom_name, scratch);
    // The one compaction of the lowering: the passes above leave the `Nop`s their in-place
    // rewrites made, and the live sets this returns are compacted with the same map.
    rewrite::remove_nops(function, &mut solved, scratch);
    function.plain_locals = std::cell::OnceCell::from(words);
    solved
}

/// Whether a nested function's plain locals may be promoted to registers: its parameters bind
/// directly or hide their arguments, and nothing in it or around it needs its locals as they
/// would be without promotion.
pub(super) fn promotes_plain_locals(
    parent: Option<u32>,
    options: &FunctionOptions<'_>,
    direct_parameters: bool,
    hidden_parameters: bool,
    dynamic_eval: bool,
) -> bool {
    parent.is_some()
        && (direct_parameters || hidden_parameters)
        && !options.derived_constructor
        && !options.class_initializer
        && options.implicit_body.is_none()
        && options.with_depth == 0
        // A constructor runs its instance fields' initializers inline, where a function
        // one makes captures the constructor's frame as one its body makes would.
        && !options.instance_fields.is_some_and(|fields| {
            fields
                .iter()
                .any(|field| class::class_field_value(*field).is_some_and(early::expression_makes_function))
        })
        // A nested function's own parameters and locals are its own in eval code and host
        // scripts too: names it does not declare resolve as they would without promotion.
        && !dynamic_eval
}

/// A function's frame bindings as `FunctionCompiler::new` takes them: its locals in slot order,
/// those its environment holds, how many of them its parameters bind and the Annex B
/// function-in-block names that collide with its bindings.
pub(super) struct FunctionLocals {
    pub(super) locals: Vec<Atom>,
    pub(super) function_scope: BitSet,
    pub(super) parameter_local_count: usize,
    pub(super) annex_b_collisions: early::AnnexBCollisions,
}

/// The slot that materializes `arguments` in a function: its parameter-arguments slot when it has
/// one, else the binding it already declares, else a new binding it adds. `without_binding` marks a
/// field initializer or static block (or the root), which cannot name `arguments`.
pub(super) fn arguments_binding_slot(
    layout: &mut FunctionLocals,
    arguments: Atom,
    parameter_arguments_slot: Option<u16>,
    without_binding: bool,
    parameter_shadows_arguments: bool,
    has_arguments_binding: bool,
) -> Option<u16> {
    if let Some(slot) = parameter_arguments_slot {
        Some(slot)
    } else if without_binding {
        // Field initializers and static blocks cannot name `arguments` (an early error),
        // so they have no binding to materialize.
        None
    } else if parameter_shadows_arguments {
        None
    } else if has_arguments_binding {
        layout
            .locals
            .iter()
            .position(|atom| *atom == arguments)
            .map(|slot| slot as u16)
    } else {
        layout.locals.push(arguments);
        layout.function_scope.insert_growing(arguments as usize);
        Some((layout.locals.len() - 1) as u16)
    }
}

/// Starts a script's completion value: a register holding the completion its directive
/// expressions contribute, or `undefined`, which the body's statements then update.
pub(super) fn track_script_completion(
    function: &mut FunctionCompiler<'_, '_>,
    directive: Option<&StringLiteral<'_>>,
) {
    let completion = function.reg();
    // Directive expressions precede the body and contribute its initial completion.
    let initial = if let Some(directive) = directive {
        function.string_literal(directive)
    } else {
        function.literal(Constant::Undefined)
    };
    function.emit(REGISTER_MOVE, completion, initial, 0, 0);
    function.statement_completion = StatementCompletion::Track(completion);
}

/// Runs the specializing bytecode rewrites and lowering passes over a `ProgramBuilder` chunk.
pub(crate) fn optimize_program_builder(
    functions: &mut [BcFunction],
    atoms: &[std::rc::Rc<str>],
    key_rule: crate::bytecode::KeyRule,
    object_sites: &[ObjectSite],
    method_sites: &[crate::bytecode::MethodSite],
    method_arguments: &[Register],
    undefined_constant: u32,
) -> (Vec<FieldSite>, Vec<crate::bytecode::Superinstruction>) {
    let mut field_sites = SiteTable::default();
    let mut superinstructions = SiteTable::default();
    let mut scratch = CompileScratch::default();
    let methods = liveness::FlatMethods(method_sites, method_arguments);
    let preserve_returns = key_rule == crate::bytecode::KeyRule::TypedValue;
    for function in functions.iter_mut() {
        optimize_builder_function(
            function,
            atoms,
            object_sites,
            &methods,
            &mut field_sites,
            &mut superinstructions,
            &mut scratch,
            undefined_constant,
            preserve_returns,
        );
    }
    (field_sites.into_vec(), superinstructions.into_vec())
}

fn optimize_builder_function(
    function: &mut BcFunction,
    atoms: &[std::rc::Rc<str>],
    object_sites: &[ObjectSite],
    methods: &liveness::FlatMethods<'_>,
    field_sites: &mut SiteTable<'_, FieldSite>,
    superinstructions: &mut SiteTable<'_, crate::bytecode::Superinstruction>,
    scratch: &mut CompileScratch,
    undefined_constant: u32,
    preserve_returns: bool,
) {
    if function.selective_capture_slots.is_none() && function.locals_use_environment() {
        crate::bytecode::locals_to_environment(&mut function.code, &mut function.wide);
    }
    rewrite::apply_with(function, methods, field_sites, superinstructions, scratch, preserve_returns);
    if !preserve_returns {
        rewrite::return_through_shared_returns(function);
    }
    rewrite::express_strict_sets(function);
    let tables = LoweringTables {
        object_sites, methods, field_sites: field_sites.as_slice(),
        superinstructions: superinstructions.as_slice(), specialized: true, undefined_constant,
    };
    let solved = lower_settled(function, &tables, |id| atoms.get(id).map(|s| &**s), scratch);
    let (fields, supers) = (field_sites.as_slice(), superinstructions.as_slice());
    function.register_roots = liveness::register_roots_from(function, methods, fields, supers, solved);
    function.shrink_to_fit();
}
