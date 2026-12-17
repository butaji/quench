//! Calls to small leaf functions are inlined into the caller's operator
//! stream as it is lowered. A call becomes: the arguments stored into fresh
//! caller locals, the callee's other locals reset to their defaults, and the
//! callee body as a block of the callee's result type, in which `return`
//! branches to that block. Wasm's structured control keeps every relative
//! depth inside the body valid, because the block stands where the callee's
//! function label stood. Traps, memory and global accesses keep their meaning
//! in the caller's instance; only the activation (and so the call depth that
//! exhausts the stack) disappears.
//!
//! A function that calls may be copied only into its own call sites: a
//! recursion unfolds by one level per round, the copy's own calls staying
//! calls, so the recursion still runs and still exhausts the stack, only at
//! a greater depth (the limit is the implementation's to choose).
//!
//! No round holds operators. Each round inlines the bodies as the previous
//! round left them, so a body's form after `k` rounds is a stream: the form
//! after `k - 1` rounds with each of round `k - 1`'s leaf calls replaced by
//! that leaf's own form after `k - 1` rounds. What lowering and the next
//! round need to know of a form (its locals, first writes, accesses, length
//! and calls) follows from the previous form and the copies one pass over it
//! makes, so only that pass reads it, and every read of a body or of a leaf
//! it copies comes from the frontend's source again.

mod bounded;
mod built_leaves;
mod callees;
mod form_stream;
mod leaves;
mod operators;
mod sinks;

use crate::wasm::unsupported::WasmUnsupported;
use built_leaves::BuiltLeaves;
pub(super) use callees::Bindings;
use callees::Callees;
use operators::{
    calls, default_value, disqualifies, nesting_after, numeric, numeric_value_type, union,
};
use sinks::{Halt, Receiver, Sink};

use wasmparser::{BinaryReaderError, BlockType, Operator, ValType};

use super::{WasmMemory, WasmSignature, WasmSignatures, WasmType};
use crate::Diagnostic;
use crate::bitset::BitSet;

/// Operators a leaf callee may have to be copied into each call site: a call costs a frame
/// and a dispatch, so copying a body pays up to this size. The budget bounds code growth per
/// call site; larger callees keep their call.
const INTERPRETED_LEAF_OPERATORS: usize = 512;
/// Keep call structure for a native backend to resolve.
const RETAIN_CALLS: usize = 0;

/// Operators up to which a module inlines its leaves, in every mode. A compiled call is cheap,
/// but its activation still costs a frame, a stack check, an interrupt check and a status test,
/// and a copy lets Cranelift optimize the leaf with its caller's values. Wasm compiles eagerly,
/// so every copy is compiled whether it runs or not; past this size the copies' compile time
/// outweighs them on a module's first runs, and larger modules keep every call.
const INLINING_MODULE_OPERATORS: usize = 32_768;

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Set by tests of calls themselves: lowering then keeps every call.
    pub static COMPILED_CALLS_KEPT_FOR_TEST: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

/// The leaf budget of a module, whose operators `module_operators` counts: leaves are inlined
/// unless the module is over the size limit, whatever the execution mode.
pub(super) fn leaf_budget(module_operators: impl FnOnce() -> usize) -> usize {
    #[cfg(any(test, feature = "test-support"))]
    if COMPILED_CALLS_KEPT_FOR_TEST.with(std::cell::Cell::get) {
        return RETAIN_CALLS;
    }
    if module_operators() <= INLINING_MODULE_OPERATORS {
        INTERPRETED_LEAF_OPERATORS
    } else {
        RETAIN_CALLS
    }
}

/// Leaf forms a round holds at once (`LeafPlan::built_leaf`).
const BUILT_LEAVES: usize = 2048;

/// Bound self-expansion separately from acyclic leaf composition.
const SELF_ROUNDS: usize = 2;
/// The operators that reset one local to its default: the default value and its store.
const LOCAL_RESET_OPERATORS: usize = 2;

/// A frontend operator stream that can be read again for every pass.
pub(super) trait Operators<'a>:
    Clone + IntoIterator<Item = Result<Operator<'a>, BinaryReaderError>>
{
}

impl<'a, T> Operators<'a> for T where
    T: Clone + IntoIterator<Item = Result<Operator<'a>, BinaryReaderError>>
{
}

/// A defined function as the frontend gave it: its declared locals and its operators.
pub(super) struct Source<I> {
    pub(super) locals: Vec<ValType>,
    pub(super) operators: I,
}

/// The defined functions a plan reads: each body's declared locals and operators, read
/// again for every pass. A module lowered at once holds them as sources; one that lowers
/// its functions on their first calls reads them from its kept code bytes.
pub(super) trait SourceTable<'a, I> {
    fn count(&self) -> usize;
    fn locals(&self, index: usize) -> Result<Vec<ValType>, Diagnostic>;
    fn operators(&self, index: usize) -> Result<I, Diagnostic>;
}

impl<'a, I: Clone> SourceTable<'a, I> for Vec<Source<I>> {
    fn count(&self) -> usize {
        self.len()
    }

    fn locals(&self, index: usize) -> Result<Vec<ValType>, Diagnostic> {
        Ok(self[index].locals.clone())
    }

    fn operators(&self, index: usize) -> Result<I, Diagnostic> {
        Ok(self[index].operators.clone())
    }
}

/// Declared locals whose first textual use is a `local.set`/`local.tee` at
/// function-body nesting: straight-line body code runs in order, so every read
/// of such a local follows that write. Observes a body's operators in order.
pub(super) struct FirstUse {
    params: u16,
    assigned: BitSet,
    seen: BitSet,
    nesting: usize,
}

impl FirstUse {
    pub(super) fn new(params: u16, declared: usize) -> Self {
        Self {
            params,
            assigned: BitSet::new(declared),
            seen: BitSet::new(declared),
            nesting: 0,
        }
    }

    pub(super) fn observe(&mut self, operator: &Operator<'_>) {
        if let Operator::LocalGet { local_index }
        | Operator::LocalSet { local_index }
        | Operator::LocalTee { local_index } = operator
            && let Some(index) = (*local_index as usize).checked_sub(usize::from(self.params))
            && self.seen.checked_insert(index) == Some(true)
            && self.nesting == 0
            && !matches!(operator, Operator::LocalGet { .. })
        {
            self.assigned.insert(index);
        }
        self.nesting = nesting_after(self.nesting, operator);
    }

    pub(super) fn finish(self) -> BitSet {
        self.assigned
    }
}

/// A body's form after some rounds, as lowering and the next round need it.
pub(super) struct Form {
    /// The locals after the parameters.
    pub(super) locals: Vec<ValType>,
    /// How many locals stood when each round started (the first count is the
    /// declared locals). A round's copies add their locals after these. The
    /// counts end with the last round that changes the body.
    counts: Vec<usize>,
    /// Per local, whether its first use is a write at function-body nesting
    /// (`FirstUse`).
    pub(super) assigned_first: BitSet,
    /// The Memory32 bindings the body accesses directly, by memory index.
    pub(super) memories: BitSet,
    /// The globals the body reads or writes, ascending.
    pub(super) globals: Vec<u32>,
    length: usize,
    calls: bool,
    disqualified: bool,
}

impl Form {
    /// The rounds that change the body.
    fn rounds(&self) -> usize {
        self.counts.len() - 1
    }
}

/// A callee that can replace its call sites in its round, in its form as the round starts.
enum Leaf {
    /// The operand already on the stack is exactly the result.
    Identity,
    Body(LeafBody),
}

struct LeafBody {
    params: Vec<ValType>,
    result: Option<ValType>,
    form: Form,
}

impl LeafBody {
    /// Operators a copy of the leaf adds in place of its call: the parameter
    /// stores, the resets of locals not assigned first, the block, and the
    /// body (one operator per body operator, the final `end` closing the block).
    fn copy_length(&self) -> usize {
        let resets = self
            .form
            .assigned_first
            .flags()
            .filter(|assigned| !assigned)
            .count();
        self.params.len() + LOCAL_RESET_OPERATORS * resets + 1 + self.form.length
    }
}

/// Whether a defined function is a leaf of a round, and whether that leaf calls.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LeafKind {
    None,
    CallFree,
    Calls,
    /// A positional forwarding chain ending at a call-free definition.
    Forward(u32),
}

/// One inlining round's leaves, by defined index: which functions are leaves, decided for
/// the whole module, and the forms built so far. A module that lowers its functions on
/// their first calls keeps the kinds and builds the form of a leaf its lowering copies
/// (`LeafPlan::built_leaf`), so its life holds a slot per function, not every leaf's form.
struct Round {
    kinds: Box<[LeafKind]>,
    built: std::cell::RefCell<BuiltLeaves>,
}

impl Round {
    fn new(kinds: Box<[LeafKind]>) -> Self {
        let built = std::cell::RefCell::new(BuiltLeaves::new(kinds.len()));
        Self { kinds, built }
    }
}

/// A module's inlining: the leaves of each round. A body that is not a leaf
/// in the first round never becomes one (inlining only adds operators and
/// numeric locals), so a later round considers only the previous one's leaves.
pub(super) struct LeafPlan<'m, 'a, I> {
    pub(super) isolated: Option<usize>,
    name: &'m str,
    sources: &'m dyn SourceTable<'a, I>,
    bindings: Bindings<'m>,
    signatures: std::rc::Rc<Callees>,
    rounds: std::rc::Rc<Vec<Round>>,
    budget: usize,
    marker: std::marker::PhantomData<Operator<'a>>,
}

/// What a `LeafPlan` decided, apart from the sources it reads: kept by a module that lowers
/// its functions on their first calls (`LeafPlan::resume`), which inline as the plan did.
#[derive(Clone)]
pub(super) struct PlanFacts {
    signatures: std::rc::Rc<Callees>,
    rounds: std::rc::Rc<Vec<Round>>,
    budget: usize,
}

impl<'m, 'a, I: Operators<'a>> LeafPlan<'m, 'a, I> {
    pub(super) fn new(
        name: &'m str,
        sources: &'m dyn SourceTable<'a, I>,
        bindings: Bindings<'m>,
        signatures: &WasmSignatures,
        budget: usize,
    ) -> Result<Self, Diagnostic> {
        let mut plan = Self {
            isolated: None,
            name,
            sources,
            bindings,
            signatures: std::rc::Rc::new(Callees::new(signatures)),
            rounds: std::rc::Rc::default(),
            budget,
            marker: std::marker::PhantomData,
        };
        // Only newly call-free bodies can expose more leaves. Bound the
        // depth of the lazy stream as well as the size of each copy.
        let depth = budget.checked_ilog2().unwrap_or(0) as usize;
        for round in 0..depth.max(SELF_ROUNDS) {
            // Only the kinds are kept: a lowering builds the forms it copies.
            let mut kinds = (0..sources.count())
                .map(|index| match plan.rounds.last() {
                    Some(previous) if previous.kinds[index] == LeafKind::None => Ok(LeafKind::None),
                    _ => plan.leaf(round, index, budget).map(|leaf| match leaf {
                        None => LeafKind::None,
                        Some(Leaf::Body(leaf)) if leaf.form.calls => {
                            if round == 0 && leaf.form.length == leaf.params.len() + 2 {
                                plan.forwarded(index, leaf.params.len()).map_or(LeafKind::Calls, LeafKind::Forward)
                            } else {
                                LeafKind::Calls
                            }
                        }
                        Some(_) => LeafKind::CallFree,
                    }),
                })
                .collect::<Result<Box<[_]>, _>>()?;
            if kinds.iter().all(|kind| *kind == LeafKind::None) {
                break;
            }
            if round == 0 {
                LeafKind::resolve_forwards(&mut kinds);
            }
            if round >= SELF_ROUNDS {
                let previous = &plan.rounds[round - 1].kinds;
                if !kinds.iter().zip(previous.iter()).any(|(&now, &old)| {
                    now == LeafKind::CallFree && old == LeafKind::Calls
                }) {
                    break;
                }
            }
            let complete = !kinds.contains(&LeafKind::Calls);
            std::rc::Rc::get_mut(&mut plan.rounds)
                .expect("a plan being made shares no rounds")
                .push(Round::new(kinds));
            if complete { break }
        }
        Ok(plan)
    }

    /// The plan's decisions, for `resume`: which functions are leaves of each round, without
    /// the forms this plan built.
    pub(super) fn facts(&self) -> PlanFacts {
        PlanFacts {
            signatures: self.signatures.clone(),
            rounds: std::rc::Rc::new(
                self.rounds
                    .iter()
                    .map(|round| Round::new(round.kinds.clone()))
                    .collect(),
            ),
            budget: self.budget,
        }
    }

    /// The plan `facts` were taken from, reading the same bodies from `sources`.
    pub(super) fn resume(
        name: &'m str,
        sources: &'m dyn SourceTable<'a, I>,
        bindings: Bindings<'m>,
        facts: &PlanFacts,
    ) -> Self {
        Self {
            isolated: None,
            name,
            sources,
            bindings,
            signatures: facts.signatures.clone(),
            rounds: facts.rounds.clone(),
            budget: facts.budget,
            marker: std::marker::PhantomData,
        }
    }

    fn error(&self, message: WasmUnsupported) -> Diagnostic {
        Diagnostic::unsupported(self.name, message)
    }

    /// The defined function at `index` as a leaf of `round`, in its form when the round
    /// starts.
    fn leaf(&self, round: usize, index: usize, budget: usize) -> Result<Option<Leaf>, Diagnostic> {
        let Some(signature) = self.signatures.defined_signature(index) else {
            return Ok(None);
        };
        let params = signature
            .params
            .iter()
            .map(numeric_value_type)
            .collect::<Option<Vec<_>>>();
        let result = match signature.results.as_slice() {
            [] => Some(None),
            [result] => numeric_value_type(result).map(Some),
            _ => None,
        };
        let (Some(params), Some(result)) = (params, result) else {
            return Ok(None);
        };
        let form = self.form(round, index, Some(budget))?;
        if form.length > budget || form.disqualified || !form.locals.iter().all(numeric) {
            return Ok(None);
        }
        // Only erase the call itself. Argument evaluation, including traps
        // and other effects, stays in the caller's stream.
        if let [parameter] = params.as_slice()
            && result == Some(*parameter)
            && form.length == 2 && form.rounds() == 0
        {
            let mut ops = self.sources.operators(index)?.into_iter();
            if matches!(ops.next(), Some(Ok(Operator::LocalGet { local_index: 0 })))
                && matches!(ops.next(), Some(Ok(Operator::End)))
                && ops.next().is_none()
            {
                return Ok(Some(Leaf::Identity));
            }
        }
        Ok(Some(Leaf::Body(LeafBody { params, result, form })))
    }

    /// The body at defined `index` as it is lowered, after every round.
    pub(super) fn lowered(&self, index: usize) -> Result<Form, Diagnostic> {
        self.form(self.rounds.len(), index, None)
    }

    /// Streams the body at defined `index` as it is lowered, given its `lowered` form.
    pub(super) fn lower(
        &self,
        index: usize,
        form: &Form,
        sink: &mut Sink<'_, 'a>,
    ) -> Result<(), Diagnostic> {
        if self.isolated == Some(index) && form.length <= 128 {
            let mut rows = Vec::with_capacity(form.length);
            self.stream(self.rounds.len(), index, form, &mut |op| {
                rows.push(op);
                Ok(())
            }).map_err(|halt| match halt {
                Halt::Failed(err) => err,
                Halt::Enough => unreachable!(),
            })?;
            if bounded::isolated(&rows, self.bindings.memories, sink)? {
                return Ok(());
            }
        }
        let mut stream = bounded::Stream::default();
        match self.stream(self.rounds.len(), index, form, &mut |operator| {
            stream.push(operator, self.bindings.memories, sink).map_err(Halt::Failed)
        }) {
            Ok(()) | Err(Halt::Enough) => stream.flush(sink),
            Err(Halt::Failed(diagnostic)) => Err(diagnostic),
        }
    }
}

/// What the first pass over a body finds in it as declared.
struct Read {
    length: usize,
    calls: bool,
    disqualified: bool,
    first_use: FirstUse,
    memories: BitSet,
    globals: Vec<u32>,
}

impl Default for Read {
    fn default() -> Self {
        Self {
            length: 0,
            calls: false,
            disqualified: false,
            first_use: FirstUse::new(0, 0),
            memories: BitSet::default(),
            globals: Vec::new(),
        }
    }
}

impl Read {
    fn observe(&mut self, bindings: &Bindings<'_>, operator: &Operator<'_>) {
        self.length += 1;
        self.calls |= calls(operator);
        self.disqualified |= disqualifies(operator);
        self.first_use.observe(operator);
        if let Some(memory) = super::memory::direct_access_memory(bindings.memories, operator) {
            self.memories.insert(memory);
        }
        if let Operator::GlobalGet { global_index } | Operator::GlobalSet { global_index } =
            operator
            && (*global_index as usize) < bindings.globals
            && let Err(position) = self.globals.binary_search(global_index)
        {
            self.globals.insert(position, *global_index);
        }
    }
}

/// What one round's pass over a body copies.
#[derive(Default)]
struct Copies {
    /// The round copied a leaf, the body itself among them.
    any: bool,
    itself: bool,
    /// Operators, locals (with their first writes) and accesses the copies add.
    length: usize,
    erased: usize,
    locals: Vec<ValType>,
    assigned_first: BitSet,
    memories: BitSet,
    globals: Vec<u32>,
    /// A call the round keeps, and whether a later round may copy into the body.
    kept_calls: bool,
    later: bool,
}

impl Copies {
    /// A copy of `leaf` at a call site, at function-body nesting when `top`: the copy's
    /// parameter stores and resets are the first uses of its locals, and a local the leaf
    /// assigns first is first used inside the copy's block.
    fn copy(&mut self, itself: bool, leaf: &Leaf, top: bool) {
        self.any = true;
        let Leaf::Body(leaf) = leaf else {
            self.erased += 1;
            return;
        };
        self.itself |= itself;
        // Only a body's own copy brings calls along: a leaf copied elsewhere is call-free.
        self.later |= itself;
        self.length += leaf.copy_length() - 1;
        self.locals
            .extend(leaf.params.iter().chain(&leaf.form.locals).copied());
        self.assigned_first
            .extend_flags(std::iter::repeat_n(top, leaf.params.len()));
        self.assigned_first.extend_flags(
            leaf.form
                .assigned_first
                .flags()
                .map(|assigned| !assigned && top),
        );
        self.memories.grow(leaf.form.memories.len());
        self.memories.union_with(&leaf.form.memories);
        union(&mut self.globals, &leaf.form.globals);
    }
}
