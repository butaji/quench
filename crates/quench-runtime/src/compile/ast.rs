use super::*;
use crate::bitset::BitSet;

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

/// What a function's compiler opens over: its frame bindings, its scopes and its promoted locals.
pub(super) struct FunctionFrame<'s> {
    pub(super) locals: Vec<Atom>,
    pub(super) function_scope: BitSet,
    pub(super) annex_b_collisions: super::early::AnnexBCollisions,
    pub(super) scopes: super::capture_scope::ScopeChain,
    pub(super) function_id: u32,
    pub(super) super_flags: (bool, bool),
    pub(super) async_function: bool,
    pub(super) generator: bool,
    pub(super) parameter_arguments_slot: Option<u16>,
    pub(super) parameter_local_count: usize,
    pub(super) with_depth: u16,
    pub(super) promoted_local_slots: &'s [u16],
    pub(super) clobbered_local_slots: &'s [u16],
}

/// The registers a function's code uses: its next and highest registers, the temporaries' floor,
/// the `undefined` register and where each local lives.
pub(super) struct RegisterState {
    pub(super) next_reg: Register,
    pub(super) max_reg: Register,
    pub(super) local_slots: Rc<FxHashMap<Atom, u16>>,
    pub(super) local_registers: Vec<Option<Register>>,
    /// Promoted locals written inside an expression (`x[++i]`): a read of one that an
    /// enclosing operation holds while evaluating later operands takes a copy, since those
    /// operands may write the register first.
    pub(super) clobbered_locals: Vec<bool>,
    /// The lowest register `release_temporaries` frees down to: registers below it hold
    /// values an enclosing construct reads across its body's statements.
    pub(super) temporary_floor: Register,
    pub(super) shared_undefined: SharedUndefined,
}

impl RegisterState {
    fn new(owner: &mut Compiler<'_>, frame: &FunctionFrame<'_>) -> Self {
        let locals = &frame.locals;
        let promoted_local_slots = frame.promoted_local_slots;
        reject_past_slot_limit(owner, locals);
        let local_slots = Rc::new(local_slot_entries(locals).collect());
        let local_registers = promoted_local_registers(owner, locals.len(), promoted_local_slots);
        let mut clobbered_locals = vec![false; locals.len()];
        for &slot in frame.clobbered_local_slots {
            if let Some(clobbered) = clobbered_locals.get_mut(usize::from(slot)) {
                *clobbered = true;
            }
        }
        // The register after the promoted locals holds `undefined` for plain-call receivers.
        let shared_undefined = promoted_local_slots.len() as Register;
        let local_register_count = shared_undefined + 1;
        Self {
            next_reg: local_register_count,
            max_reg: local_register_count,
            local_slots,
            local_registers,
            clobbered_locals,
            temporary_floor: local_register_count,
            shared_undefined: SharedUndefined::unused(shared_undefined),
        }
    }
}

/// The `super` bindings a function's code compiles under (`configure_function`).
#[derive(Default)]
pub(super) struct SuperState {
    /// The function is a static method, whose `super` names its class.
    pub(super) static_: bool,
    pub(super) home: bool,
    pub(super) home_atom: Option<Atom>,
    /// `super()` binds `this` in this function (`super_call_binds_this`).
    pub(super) call_binds_this: bool,
}

impl SuperState {
    fn new((static_, home): (bool, bool)) -> Self {
        Self {
            static_,
            home,
            ..Self::default()
        }
    }
}

/// The parameters a function's code is compiled against.
#[derive(Default)]
pub(super) struct ParameterState {
    pub(super) context: bool,
    pub(super) eval_arguments_error: bool,
    pub(super) arguments_slot: Option<u16>,
    pub(super) local_count: usize,
}

impl ParameterState {
    fn new(frame: &FunctionFrame<'_>) -> Self {
        Self {
            arguments_slot: frame.parameter_arguments_slot,
            local_count: frame.parameter_local_count,
            ..Self::default()
        }
    }
}

/// The for-in and iteration state the function's loops keep.
#[derive(Default)]
pub(super) struct IterationState {
    pub(super) closures: Vec<IteratorClosure>,
    pub(super) close_ranges: Vec<(u32, u32)>,
    pub(super) close_exclusions: Vec<Vec<(u32, u32)>>,
}

/// The lexical scopes of the function and the bindings below them.
pub(super) struct LexicalState {
    pub(super) scopes: Vec<LexicalScope>,
    /// `LexicalNames::bindings`' length when this function began: those below are enclosing
    /// functions'.
    pub(super) base: u32,
    pub(super) pushes: usize,
}

impl LexicalState {
    fn new(base: u32) -> Self {
        Self {
            scopes: Vec::new(),
            base,
            pushes: 0,
        }
    }
}

/// The control-flow state of expressions and handlers the function is compiling.
#[derive(Default)]
pub(super) struct PendingFlow {
    /// The start of the last left-nested `+` chain found not to join dynamic parts to a leading
    /// string literal; the chains below it, which start at the same place, miss too.
    pub(super) chain_miss: Option<u32>,
    pub(super) packed_domain_error: bool,
    pub(super) optional_chain_end_edges: Option<Vec<usize>>,
    pub(super) finally_contexts: Vec<FinallyContext>,
}

/// The bytecode records the function's handlers, bindings and clones leave.
#[derive(Default)]
pub(super) struct BytecodeRecords {
    pub(super) handlers: Vec<crate::bytecode::Handler>,
    pub(super) binding_sites: Vec<crate::bytecode::BindingSite>,
    pub(super) clone_plans: environment_clones::ClonePlans,
}

/// How the function's scope and eval context are compiled.
pub(super) struct ScopeModes {
    pub(super) dynamic_eval: bool,
    /// The `var x = arguments;` alias whose reads read the `arguments` binding
    /// (`early::arguments_alias`); its declaration then stores nothing.
    pub(super) arguments_alias: Option<String>,
    pub(super) inherited_with_depth: u16,
}

impl ScopeModes {
    fn new(with_depth: u16) -> Self {
        Self {
            dynamic_eval: false,
            arguments_alias: None,
            inherited_with_depth: with_depth,
        }
    }
}

/// The per-function bookkeeping that is keyed by the function's declarations.
pub(super) struct Bookkeeping {
    pub(super) disposal_scopes: Vec<DisposalScope>,
    /// For each base name `hidden_local` was asked for, the suffix its next local takes:
    /// a function with many blocks, loops or classes asks for the same name once per
    /// construct, and probing every earlier name's spelling made its compile quadratic.
    pub(super) hidden_local_suffixes: FxHashMap<Atom, u32>,
    /// The key this function's TypeScript declarations are recorded under
    /// (`DeclaredTypes::declared_local`): `u32::MAX` at the top level, a nested function's source
    /// span start; `None` for a function without a source span, whose locals have none.
    pub(super) declared_key: Option<u32>,
    /// The leading constant fields `emit_instance_fields` defined first thing
    /// (`bytecode::ConstantField`), which a base class constructor's record keeps.
    pub(super) constant_fields: Vec<crate::bytecode::ConstantField>,
}

impl Bookkeeping {
    fn new() -> Self {
        Self {
            disposal_scopes: vec![DisposalScope::default()],
            hidden_local_suffixes: FxHashMap::default(),
            declared_key: None,
            constant_fields: Vec::new(),
        }
    }
}

pub(super) struct FunctionCompiler<'a, 'b> {
    pub(super) locals: Vec<Atom>,
    pub(super) code: Vec<Instr>,
    pub(super) wide: Vec<WideInstruction>,
    pub(super) source_positions: crate::bytecode::SourcePositionsBuilder,
    /// The source offset the instructions being emitted come from.
    current_source_position: Option<u32>,
    pub(super) regs: RegisterState,
    /// The for-in loops whose bodies are being compiled, innermost last: the identifier each
    /// lists (`for (k in o)`), its key binding's and its state's hidden local, so a read `o[k]` in
    /// the body is the enumerated read (`Op::GetEnumerated`), whose row guards that `o` and `k` are
    /// still the loop's.
    pub(super) enumerations: Vec<Enumeration>,
    /// The expression being compiled is the last operand its consumer evaluates, which
    /// then executes at once; a clobbered local read there may alias its register.
    pub(super) last_operand: bool,
    function_scope: BitSet,
    annex_b_collisions: super::early::AnnexBCollisions,
    pub(super) scopes: super::capture_scope::ScopeChain,
    pub(super) function_id: u32,
    /// `Compiler::private_name_references` when this function began, so a later count
    /// shows that it or a function it encloses names a private member.
    private_name_references: u64,
    pub(super) records: BytecodeRecords,
    controls: Vec<ControlTarget>,
    pub(super) pending: PendingFlow,
    pub(super) iterations: IterationState,
    pub(super) lexical: LexicalState,
    pub(super) supers: SuperState,
    pub(super) parameters: ParameterState,
    pub(super) modes: ScopeModes,
    pub(super) this_override: Option<Register>,
    pub(super) class_initializer: bool,
    pub(super) statement_completion: StatementCompletion,
    /// What capture scopes and lexical slot sets are derived from (`capture::CaptureMemos`).
    capture_memo: capture::CaptureMemos,
    /// The literal singletons initialized so far: closures created from here on read each
    /// as its constant (`CaptureScope::folds`).
    capture_folds: super::capture_scope::CaptureFolds,
    /// The declarations of this function's literal singletons (`early::literal_singleton_vars`),
    /// by their binding's source position.
    pub(super) literal_singletons: Vec<u32>,
    pub(super) bookkeeping: Bookkeeping,
    pub(super) strict: bool,
    pub(super) async_function: bool,
    pub(super) generator: bool,
    pub(super) with_depth: u16,
    pub(super) owner: &'a mut Compiler<'b>,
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
    pub(super) fn new(owner: &'a mut Compiler<'b>, frame: FunctionFrame<'_>) -> Self {
        let regs = RegisterState::new(owner, &frame);
        Self {
            code: vec![],
            wide: vec![],
            source_positions: Default::default(),
            current_source_position: None,
            parameters: ParameterState::new(&frame),
            locals: frame.locals,
            regs,
            enumerations: Vec::new(),
            last_operand: false,
            function_scope: frame.function_scope,
            annex_b_collisions: frame.annex_b_collisions,
            scopes: frame.scopes,
            function_id: frame.function_id,
            private_name_references: owner.private_name_references,
            records: Default::default(),
            controls: vec![],
            pending: Default::default(),
            iterations: Default::default(),
            lexical: LexicalState::new(owner.names.lexical.end()),
            supers: SuperState::new(frame.super_flags),
            modes: ScopeModes::new(frame.with_depth),
            this_override: None,
            class_initializer: false,
            statement_completion: StatementCompletion::Ignored,
            capture_memo: Default::default(),
            capture_folds: std::rc::Rc::new([]),
            literal_singletons: Vec::new(),
            bookkeeping: Bookkeeping::new(),
            strict: false,
            async_function: frame.async_function,
            generator: frame.generator,
            with_depth: frame.with_depth,
            owner,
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
