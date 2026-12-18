//! The compiled function record: its fields, rare fields and header.

use super::*;
use quench_stack::lazy::{Block, Fresh, Lazy};
use std::convert::Infallible;

#[quench_macros::test_visible]
#[derive(Clone, Debug, Default)]
pub struct Function {
    pub parent: Option<u32>,
    pub name: Option<Atom>,
    /// The name NamedEvaluation gives an anonymous function definition at a statically
    /// named position (`const f = () => {}`): its closures are made with it, as
    /// SetFunctionName would name them right after creation.
    pub inferred_name: Option<Atom>,
    /// How the body runs and whether `new` may call the function (`FunctionKind`).
    pub kind: FunctionKind,
    pub self_binding_slot: Option<u16>,
    /// The function's source text as a range of the program's `source`, which
    /// `Function.prototype.toString` reads on demand.
    pub source_span: Option<SourceSpan>,
    pub params: u16,
    pub length: u16,
    pub parameter_end_pc: u32,
    pub(crate) parameter_atoms: crate::heap::ThinBoxSlice<Atom>,
    pub rest: bool,
    /// A base class constructor's leading constant fields (`ConstantField`): the public fields
    /// its first instructions define, in order, each with the primitive its initializer is;
    /// empty for every other function.
    pub(crate) constant_fields: crate::heap::ThinBoxSlice<ConstantField>,
    /// Lexical HomeObject captured by methods and arrows containing `super`.
    pub super_home_atom: Option<Atom>,
    /// An ordinary function expression whose `prototype` no program text observes until a
    /// callee's legacy `caller` reaches it (`compile::call_only`): its closures make none
    /// at creation.
    pub prototype_unobservable: bool,
    /// A parameter's direct `eval` declares `arguments`, which the call raises a SyntaxError for
    /// (`Vm::step`'s `Call`); the function otherwise activates as any other.
    pub parameter_eval_arguments_error: bool,
    /// A mapped `arguments` binding whose mapping nothing can observe: nothing in the body
    /// rebinds a parameter, and it only reads `arguments.length` and `arguments[key]` or
    /// passes the object on after its last parameter reference
    /// (`compile::early::FixedRegisterLocalFacts::arguments_mapping_unobserved`). No
    /// parameter is written, and none is read after an element could be, so the object
    /// keeps the mapped layout without parameter links (`arguments_alias_parameters`).
    pub unaliased_arguments: bool,
    /// `function f(...rest)` compiled with no parameters, `rest` naming its `arguments` binding
    /// (`compile::rest_alias`): the binding materializes as the rest array, not an arguments object.
    pub rest_alias: bool,
    pub arguments_slot: Option<u16>,
    pub simple_parameters: bool,
    pub strict: bool,
    pub locals: u16,
    pub local_atoms: crate::heap::ThinBoxSlice<Atom>,
    /// Names visible through this function's captured declarative environment.
    pub(crate) environment_atoms: crate::heap::ThinBoxSlice<Atom>,
    /// Source local slots owned by a closure environment when this activation
    /// escapes. `None` retains legacy whole-frame promotion; `Some` is the
    /// selective layout, including an empty set for closure-only activations.
    pub selective_capture_slots: Option<crate::heap::ThinBoxSlice<u16>>,
    /// The local slots of the function declarations this nested function's body declares at its top level, which
    /// no store writes (`capture_layout::inputs`): a closure that captures one holds its identity fixed.
    pub(crate) declared_functions: crate::heap::ThinBoxSlice<u16>,
    /// The depth-0 capture slots of this function whose value is a never-written declaration of its parent
    /// (`declared_functions` of the parent): a body that calls one by its identity checks it once at entry.
    pub declared_captures: crate::heap::ThinBoxSlice<u16>,
    /// Binding slots assigned stable frame registers by lowering.
    pub local_registers: crate::heap::ThinBoxSlice<LocalRegister>,
    /// The function was created while an enclosing `with` scope was active,
    /// so unresolved names in descendants can still observe its outer locals.
    pub inherited_with_scope: bool,
    pub(crate) lexical_atoms: crate::heap::ThinBoxSlice<Atom>,
    /// Bindings a dynamic name lookup in this function can see.
    pub(crate) name_bindings: NameBindings,
    /// Lexical projections at eval calls and dynamic name operations.
    pub binding_sites: crate::heap::ThinBoxSlice<BindingSite>,
    pub(crate) source_positions: SourcePositions,
    /// The plan of each CloneEnv instruction.
    pub environment_clones: EnvironmentClones,
    pub code: Vec<Instr>,
    pub wide: Vec<WideInstruction>,
    pub registers: u16,
    pub dispatch: DispatchClass,
    /// Fixed-width view of `code`, derived once the function proves hot.
    pub(crate) decoded: HotDecoding,
    /// The `plain_local_slots` words of the final code: stored by `compile::lower_settled` from its
    /// proof, else derived on the first read (`plain_local`). The binary codec writes them for a
    /// lowered record. Read on every interpreter local operand, so it stays inline rather than
    /// behind `caches`.
    pub(crate) plain_locals: PlainLocals,
    /// The lazily derived booleans (`LazyFlag`), each a known bit and a value bit; never serialized.
    pub(crate) lazy_flags: std::cell::Cell<u32>,
    /// The caches a call or a collection fills, boxed by the first fill (`caches`); never serialized.
    pub(crate) caches: Lazy<Fresh<Box<FunctionCaches>>>,
    /// Lazily derived `call_plan`; never serialized.
    /// `CallPlan::to_bits`, packed: the plan's flags are one word, not a byte each.
    pub(crate) call_plan: std::cell::OnceCell<u16>,
    pub handlers: crate::heap::ThinBoxSlice<Handler>,
    pub register_roots: RegisterRoots,
    /// A register that holds `undefined` for the whole activation, set at frame entry and
    /// never written by code: the receiver of plain calls.
    pub undefined_register: Option<Register>,
    /// First register of the parameters when the body keeps its locals in
    /// registers; activation then writes arguments there, not into locals.
    pub parameter_registers: Option<Register>,
    /// The value every register holds when an activation starts.
    pub initial_register: InitialRegister,
    /// The parts few functions set (`FunctionRare`), behind one pointer: `None` for most.
    pub(crate) rare: Option<Box<FunctionRare>>,
}

/// The parts of a function record that few functions set, boxed together so each other
/// function pays one pointer for all of them (`Function::rare`).
#[derive(Clone, Debug, Default)]
pub(crate) struct FunctionRare {
    /// The language types (`typed_ir::Type::language` bits) each parameter's TypeScript
    /// annotation declares, by argument index; empty where none declares one. A seed, not a
    /// proof: a tier that relies on one checks it once where the argument enters
    /// (`compile::typescript::declared_parameters`).
    pub(crate) declared_parameters: crate::heap::ThinBoxSlice<u16>,
    /// What a Script or eval body declares in the global scope; `None` for every other
    /// function, which declares nothing there.
    pub(crate) global_declarations: Option<Box<GlobalDeclarations>>,
    /// Instance-element initialization run when this derived constructor binds `this`.
    pub(crate) instance_initializer: Option<u32>,
}

impl FunctionRare {
    /// The rare parts, boxed only when one is set.
    #[inline]
    pub(crate) fn boxed(self) -> Option<Box<Self>> {
        let empty = self.declared_parameters.is_empty()
            && self.global_declarations.is_none()
            && self.instance_initializer.is_none();
        (!empty).then(|| Box::new(self))
    }
}

// Every compiled function keeps one record for the program's life (a fastify server holds
// about 4,400), so each word here is a per-function cost of an idle process: lists fixed
// once compiled sit behind thin slices. `code`, `wide` and `source_positions` stay as the
// compiler builds them: its passes rewrite them, and its rewrite loop measured slower when
// their layout changed.
// `declared_parameters` (8 bytes) carries TypeScript parameter types into the fact store.
// `constant_fields` (8 bytes) carries a base class's constant fields to its receiver's allocation.
const _: () = assert!(size_of::<Function>() <= 384);

/// The facts about a function that are read before its first call: when its closure is
/// made, by `IsConstructor` and brand checks, by `Function.prototype.toString`, and by an
/// enclosing activation that asks whether a closure it makes is an arrow. A projection of
/// the compiled record (`FunctionHeader::of`), so a slot answers them without its body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)] // AUDIT(TOD-2540 #70) open work order (do it, then delete this comment; never delete it unfixed): Derive this header's 13 copied Function fields from the one field-list macro instead of copying them by hand.
pub struct FunctionHeader {
    pub(crate) parent: Option<u32>,
    pub name: Option<Atom>,
    pub inferred_name: Option<Atom>,
    pub(crate) source_span: Option<SourceSpan>,
    pub(crate) length: u16,
    pub(crate) dispatch: DispatchClass,
    pub(crate) kind: FunctionKind,
    pub prototype_unobservable: bool,
    pub(crate) inherited_with_scope: bool,
}

impl FunctionHeader {
    pub(crate) fn of(function: &Function) -> Self {
        Self {
            parent: function.parent,
            name: function.name,
            inferred_name: function.inferred_name,
            source_span: function.source_span,
            length: function.length,
            dispatch: function.dispatch,
            kind: function.kind,
            prototype_unobservable: function.prototype_unobservable,
            inherited_with_scope: function.inherited_with_scope,
        }
    }

    /// `stub`'s shared record as this header's own: the program's stubs of one kind differ in
    /// nothing else (`compile::first_call::template`).
    pub(super) fn own(self, stub: super::function_slots::StubRecord) -> Function {
        let mut template = std::rc::Rc::unwrap_or_clone(stub.template);
        template.name_bindings = stub.name_bindings;
        template.declared_captures = stub.declared_captures;
        template.parent = self.parent;
        template.name = self.name;
        template.inferred_name = self.inferred_name;
        template.source_span = self.source_span;
        template.length = self.length;
        template.kind = self.kind;
        template
    }
}

/// A slot's `FunctionHeader` in 24 bytes, not 48: each optional word is stored with
/// `u32::MAX` for none (no program reaches that many functions, atoms or source bytes), and
/// the kind and two flags share one byte. `FunctionSlot::header` unpacks it, field by field where
/// the caller reads one.
#[derive(Clone, Copy, Debug)]
pub(super) struct PackedHeader {
    pub(super) parent: u32,
    pub(super) name: u32,
    pub(super) inferred_name: u32,
    pub(super) span_start: u32,
    pub(super) span_end: u32,
    pub(super) length: u16,
    pub(super) dispatch: DispatchClass,
    pub(super) flags: u8,
}

const _: () = assert!(size_of::<PackedHeader>() == 24);
// The compiled code of a first-call stub takes one word (`FunctionSlot::compiled`).
const _: () = assert!(size_of::<FunctionSlot>() == 64);

pub(super) const NO_WORD: u32 = u32::MAX;

/// A function's `plain_local_slots` words, derived on the first read unless its lowering or a
/// snapshot stored them (`Function::plain_local`).
pub(crate) type PlainLocals = Lazy<PlainLocalWords>;

pub(crate) struct PlainLocalWords;

impl Block for PlainLocalWords {
    type Source = ();
    type Ready = crate::heap::ThinBoxSlice<u64>;
    type Ctx<'c> = (&'c Function, &'c [Superinstruction]);
    type Error = Infallible;

    fn materialize((): &(), (function, superinstructions): Self::Ctx<'_>) -> Result<Self::Ready, Infallible> {
        Ok(function.plain_local_slots(superinstructions).words().to_vec().into())
    }
}
