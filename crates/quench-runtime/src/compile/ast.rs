use super::*;

mod array_literal;
mod call;
mod capture;
mod completion;
mod destructure;
mod disposal;
pub(in crate::compile) use completion::StatementCompletion;
mod environment_clones;
mod expression;
pub(crate) use expression::fuses_with_jump_operator;

mod instruction_emission;
mod iteration;
mod literal_template;
mod object;
mod object_site_literals;
mod optional;
mod parameter_bindings;
mod register_allocation;
mod scope_stack;
mod settling_analysis;
mod statement;
#[quench_macros::test_visible]
mod static_constants;
mod super_ops;
mod try_statement;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ControlKind {
    Loop,
    Switch,
    Label,
}

struct ControlTarget {
    kind: ControlKind,
    label: Option<Atom>,
    with_depth: u16,
    breaks: Vec<usize>,
    continues: Vec<usize>,
    break_destinations: Vec<Rc<std::cell::Cell<Option<u32>>>>,
    continue_destinations: Vec<Rc<std::cell::Cell<Option<u32>>>>,
}

#[derive(Clone, Copy)]
struct IteratorClosure {
    iterator: Atom,
    asynchronous: bool,
    control_depth: usize,
}

struct LexicalScope {
    /// Its bindings' positions in `LexicalNames::bindings`.
    bindings: std::ops::Range<u32>,
    /// Whether its initialized `const` bindings keep their static values; not where control can
    /// enter past a declaration (a switch's cases), so no read folds (`static_constants`).
    folds_constants: bool,
    catch_parameter: bool,
    pub(super) with_depth: u16,
    /// Its capture layer as of the unslotted epoch (`capture::CaptureMemos`).
    capture_layer: Option<(u32, Rc<super::capture_scope::CaptureLayer>)>,
    /// Its bindings' local slots as of the same epoch (`ClonePlans::scope_slots`).
    slots: Option<(u32, u32)>,
}

/// One binding a lexical scope declares (`LexicalNames`).
struct LexicalBinding {
    source: Atom,
    target: Atom,
    kind: LexicalBindingKind,
    /// Its static value once its `const` initialization ran, in a scope that folds constants.
    constant: Option<Constant>,
    /// Its scope's index in its function's `lexical_scopes`.
    scope: u32,
    /// The binding of `source` that was innermost before it, innermost again once it closes.
    shadowed: Option<u32>,
}

/// The lexical bindings of the function compilers open on a compilation, innermost scope last,
/// and each name's innermost binding among them (deep binding): resolving a name reads its slot
/// instead of searching the scopes, and closing a scope restores the bindings it shadowed.
#[derive(Default)]
pub(super) struct LexicalNames {
    bindings: Vec<LexicalBinding>,
    innermost: crate::dense_map::DenseMap<u32>,
}

pub(super) struct FinallyContext {
    control_depth: usize,
    iterator_depth: usize,
    return_atom: Atom,
    return_edges: Vec<usize>,
    abrupt_edges: Vec<FinallyAbrupt>,
}

#[derive(Clone)]
pub(super) struct FinallyAbrupt {
    edge: usize,
    control: usize,
    destination: Rc<std::cell::Cell<Option<u32>>>,
    continue_edge: bool,
}

/// The function-wide `undefined` register, the receiver of plain calls. Reserved after the
/// promoted locals; frame entry sets it once it is used.
#[derive(Clone, Copy)]
struct SharedUndefined {
    register: Register,
    used: bool,
}

impl SharedUndefined {
    /// The shared `undefined` register at `register`, not yet read by any call.
    fn unused(register: Register) -> Self {
        Self {
            register,
            used: false,
        }
    }
}

/// A for-in loop whose body is being compiled (`FunctionCompiler::enumerations`).
pub(super) struct Enumeration {
    pub(super) object: String,
    pub(super) key: String,
    pub(super) state: Atom,
}

pub(super) struct FunctionCompiler<'a, 'b> {
    pub(super) owner: &'a mut Compiler<'b>,
    pub(super) locals: Vec<Atom>,
    pub(super) code: Vec<Instr>,
    pub(super) wide: Vec<WideInstruction>,
    pub(super) source_positions: crate::bytecode::SourcePositionsBuilder,
    /// The source offset the instructions being emitted come from.
    current_source_position: Option<u32>,
    pub(super) next_reg: Register,
    pub(super) max_reg: Register,
    pub(super) local_slots: Rc<FxHashMap<Atom, u16>>,
    local_registers: Vec<Option<Register>>,
    /// Promoted locals written inside an expression (`x[++i]`): a read of one that an
    /// enclosing operation holds while evaluating later operands takes a copy, since those
    /// operands may write the register first.
    clobbered_locals: Vec<bool>,
    /// The for-in loops whose bodies are being compiled, innermost last: the identifier each
    /// lists (`for (k in o)`), its key binding's and its state's hidden local, so a read `o[k]` in
    /// the body is the enumerated read (`Op::GetEnumerated`), whose row guards that `o` and `k` are
    /// still the loop's.
    pub(super) enumerations: Vec<Enumeration>,
    /// The expression being compiled is the last operand its consumer evaluates, which
    /// then executes at once; a clobbered local read there may alias its register.
    pub(super) last_operand: bool,
    /// The lowest register `release_temporaries` frees down to: registers below it hold
    /// values an enclosing construct reads across its body's statements.
    temporary_floor: Register,
    shared_undefined: SharedUndefined,
    function_scope: FxHashSet<Atom>,
    annex_b_collisions: super::early::AnnexBCollisions,
    pub(super) scopes: super::capture_scope::ScopeChain,
    pub(super) function_id: u32,
    /// `Compiler::private_name_references` when this function began, so a later count
    /// shows that it or a function it encloses names a private member.
    private_name_references: u64,
    pub(super) handlers: Vec<crate::bytecode::Handler>,
    pub(super) binding_sites: Vec<crate::bytecode::BindingSite>,
    pub(super) clone_plans: environment_clones::ClonePlans,
    controls: Vec<ControlTarget>,
    /// The start of the last left-nested `+` chain found not to join dynamic parts to a leading
    /// string literal; the chains below it, which start at the same place, miss too.
    pub(super) chain_miss: Option<u32>,
    iterator_closures: Vec<IteratorClosure>,
    pub(super) iterator_close_ranges: Vec<(u32, u32)>,
    iterator_close_exclusions: Vec<Vec<(u32, u32)>>,
    pub(super) finally_contexts: Vec<FinallyContext>,
    packed_domain_error: bool,
    pub(super) super_static: bool,
    pub(super) super_home: bool,
    pub(super) super_home_atom: Option<Atom>,
    pub(super) async_function: bool,
    pub(super) generator: bool,
    pub(super) this_override: Option<Register>,
    pub(super) class_initializer: bool,
    pub(super) optional_chain_end_edges: Option<Vec<usize>>,
    pub(super) with_depth: u16,
    inherited_with_depth: u16,
    pub(super) strict: bool,
    pub(super) dynamic_eval: bool,
    /// The `var x = arguments;` alias whose reads read the `arguments` binding
    /// (`early::arguments_alias`); its declaration then stores nothing.
    pub(super) arguments_alias: Option<String>,
    parameter_context: bool,
    pub(super) parameter_eval_arguments_error: bool,
    pub(super) parameter_arguments_slot: Option<u16>,
    pub(super) statement_completion: StatementCompletion,
    pub(super) parameter_local_count: usize,
    pub(super) super_call_binds_this: bool,
    lexical_scopes: Vec<LexicalScope>,
    /// `LexicalNames::bindings`' length when this function began: those below are enclosing
    /// functions'.
    lexical_base: u32,
    lexical_scope_pushes: usize,
    /// What capture scopes and lexical slot sets are derived from (`capture::CaptureMemos`).
    capture_memo: capture::CaptureMemos,
    disposal_scopes: Vec<DisposalScope>,
    /// For each base name `hidden_local` was asked for, the suffix its next local takes:
    /// a function with many blocks, loops or classes asks for the same name once per
    /// construct, and probing every earlier name's spelling made its compile quadratic.
    hidden_local_suffixes: FxHashMap<Atom, u32>,
    /// The declarations of this function's literal singletons (`early::literal_singleton_vars`),
    /// by their binding's source position.
    pub(super) literal_singletons: Vec<u32>,
    /// The literal singletons initialized so far: closures created from here on read each
    /// as its constant (`CaptureScope::folds`).
    capture_folds: super::capture_scope::CaptureFolds,
    /// The key this function's TypeScript declarations are recorded under
    /// (`DeclaredTypes::declared_local`): `u32::MAX` at the top level, a nested function's source
    /// span start; `None` for a function without a source span, whose locals have none.
    pub(super) declared_key: Option<u32>,
    /// The leading constant fields `emit_instance_fields` defined first thing
    /// (`bytecode::ConstantField`), which a base class constructor's record keeps.
    pub(super) constant_fields: Vec<crate::bytecode::ConstantField>,
}

#[derive(Default)]
pub(super) struct DisposalScope {
    stack: Option<Atom>,
    asynchronous: bool,
}

/// The register each promoted local slot takes, in slot order; a slot outside the table or a
/// register past the register range is rejected.
fn promoted_local_registers(
    owner: &mut Compiler<'_>,
    local_count: usize,
    promoted_local_slots: &[u16],
) -> Vec<Option<Register>> {
    let mut local_registers = vec![None; local_count];
    for (register, slot) in promoted_local_slots.iter().copied().enumerate() {
        let Some(location) = local_registers.get_mut(usize::from(slot)) else {
            owner.reject(Span::default(), "promoted local is outside the local table");
            continue;
        };
        let Ok(register) = Register::try_from(register) else {
            owner.reject(Span::default(), "too many promoted local registers");
            continue;
        };
        *location = Some(register);
    }
    local_registers
}

/// Rejects a function whose locals do not fit the local-slot limit.
fn reject_past_slot_limit(owner: &mut Compiler<'_>, locals: &[Atom]) {
    if locals.len() > usize::from(u16::MAX) {
        owner.reject(Span::default(), "function exceeds the local-slot limit");
    }
}

/// The `(local, slot)` pairs of `locals`: each local's slot is its position.
fn local_slot_entries(locals: &[Atom]) -> impl Iterator<Item = (Atom, u16)> + '_ {
    locals
        .iter()
        .enumerate()
        .map(|(slot, atom)| (*atom, slot as u16))
}

impl<'a, 'b> FunctionCompiler<'a, 'b> {
    pub(super) fn new(
        owner: &'a mut Compiler<'b>,
        locals: Vec<Atom>,
        function_scope: FxHashSet<Atom>,
        annex_b_collisions: super::early::AnnexBCollisions,
        scopes: super::capture_scope::ScopeChain,
        function_id: u32,
        super_flags: (bool, bool),
        async_function: bool,
        generator: bool,
        parameter_arguments_slot: Option<u16>,
        parameter_local_count: usize,
        with_depth: u16,
        promoted_local_slots: &[u16],
        clobbered_local_slots: &[u16],
    ) -> Self {
        reject_past_slot_limit(owner, &locals);
        let local_slots = Rc::new(local_slot_entries(&locals).collect());
        let local_registers = promoted_local_registers(owner, locals.len(), promoted_local_slots);
        let mut clobbered_locals = vec![false; locals.len()];
        for &slot in clobbered_local_slots {
            if let Some(clobbered) = clobbered_locals.get_mut(usize::from(slot)) {
                *clobbered = true;
            }
        }
        // The register after the promoted locals holds `undefined` for plain-call receivers.
        let shared_undefined = promoted_local_slots.len() as Register;
        let local_register_count = shared_undefined + 1;
        let private_name_references = owner.private_name_references;
        let lexical_base = owner.names.lexical.end();
        Self {
            owner,
            locals,
            code: vec![],
            wide: vec![],
            source_positions: Default::default(),
            current_source_position: None,
            next_reg: local_register_count,
            max_reg: local_register_count,
            local_slots,
            local_registers,
            clobbered_locals,
            enumerations: Vec::new(),
            last_operand: false,
            temporary_floor: local_register_count,
            shared_undefined: SharedUndefined::unused(shared_undefined),
            function_scope,
            annex_b_collisions,
            scopes,
            function_id,
            private_name_references,
            handlers: vec![],
            binding_sites: vec![],
            clone_plans: Default::default(),
            controls: vec![],
            chain_miss: None,
            iterator_closures: vec![],
            iterator_close_ranges: vec![],
            iterator_close_exclusions: vec![],
            finally_contexts: vec![],
            packed_domain_error: false,
            super_static: super_flags.0,
            super_home: super_flags.1,
            super_home_atom: None,
            async_function,
            generator,
            this_override: None,
            class_initializer: false,
            optional_chain_end_edges: None,
            with_depth,
            inherited_with_depth: with_depth,
            strict: false,
            dynamic_eval: false,
            arguments_alias: None,
            parameter_context: false,
            parameter_eval_arguments_error: false,
            parameter_arguments_slot,
            statement_completion: StatementCompletion::Ignored,
            parameter_local_count,
            super_call_binds_this: false,
            lexical_scopes: Vec::new(),
            lexical_base,
            lexical_scope_pushes: 0,
            capture_memo: Default::default(),
            disposal_scopes: vec![DisposalScope::default()],
            hidden_local_suffixes: FxHashMap::default(),
            literal_singletons: Vec::new(),
            capture_folds: std::rc::Rc::new([]),
            declared_key: None,
            constant_fields: Vec::new(),
        }
    }
}

/// How a right side evaluates relative to a read of the name it is assigned to
/// (`FunctionCompiler::name_settling`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Settling {
    /// It runs no guest code.
    Pure,
    /// It reads the name before any guest code runs.
    Read,
    /// Guest code may run before any read of the name.
    Effect,
}
