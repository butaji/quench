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

mod copies;
mod first_use;
mod form_stream;
mod operators;

use copies::{Copies, Read};
use first_use::{FirstUse, nesting_after};
use operators::{calls, default_value, disqualifies, numeric, numeric_value_type, union};

use wasmparser::{BinaryReaderError, BlockType, Operator, ValType};

use super::{WasmMemory, WasmSignature, WasmSignatures, WasmType};
use crate::Diagnostic;

/// Operators a leaf callee may have to be copied into each call site when
/// the interpreter runs the module: a call costs it a frame and a dispatch,
/// so copying a body pays up to this size. The budget bounds code growth per
/// call site; larger callees keep their call.
const INTERPRETED_LEAF_OPERATORS: usize = 512;
/// Keep call structure for a native backend to resolve.
const RETAIN_CALLS: usize = 0;

/// Operators up to which a module lowered for compiled code inlines leaves as the
/// interpreter does. A compiled call is cheap, but its activation still costs a frame, a
/// stack check, an interrupt check and a status test, and a copy lets Cranelift optimize the
/// leaf with its caller's values. Wasm compiles eagerly, so every copy is compiled whether it
/// runs or not; past this size the copies' compile time outweighs them on a module's first
/// runs, and larger modules keep every call.
const COMPILED_INLINING_MODULE_OPERATORS: usize = 32_768;

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Set by tests of compiled calls themselves: compiled lowering then keeps every call.
    pub static COMPILED_CALLS_KEPT_FOR_TEST: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

/// The leaf budget for a module lowered for `mode`, whose operators `module_operators`
/// counts (asked only for compiled code).
pub(super) fn leaf_budget(
    mode: crate::ExecutionMode,
    module_operators: impl FnOnce() -> usize,
) -> usize {
    match mode {
        crate::ExecutionMode::Interpreted => INTERPRETED_LEAF_OPERATORS,
        #[cfg(any(test, feature = "test-support"))]
        crate::ExecutionMode::Compiled
            if COMPILED_CALLS_KEPT_FOR_TEST.with(std::cell::Cell::get) =>
        {
            RETAIN_CALLS
        }
        crate::ExecutionMode::Compiled
            if module_operators() <= COMPILED_INLINING_MODULE_OPERATORS =>
        {
            INTERPRETED_LEAF_OPERATORS
        }
        crate::ExecutionMode::Compiled => RETAIN_CALLS,
        #[cfg(feature = "native-execution")]
        crate::ExecutionMode::NativeOnly => RETAIN_CALLS,
    }
}

/// Leaf forms a round holds at once (`LeafPlan::built_leaf`).
const BUILT_LEAVES: usize = 2048;

/// Inlining rounds. A function that only called leaves is call-free after a
/// round and may be inlined in the next, so code grows by at most this many
/// nested budgets per call site.
const INLINE_ROUNDS: usize = 2;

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

/// What receives a body's operators, in order.
pub(super) type Sink<'s, 'a> = dyn FnMut(Operator<'a>) -> Result<(), Diagnostic> + 's;

/// Why a stream ended early: its receiver needs no more operators, or reading failed.
enum Halt {
    Enough,
    Failed(Diagnostic),
}

impl From<Diagnostic> for Halt {
    fn from(diagnostic: Diagnostic) -> Self {
        Self::Failed(diagnostic)
    }
}

/// A receiver inside the plan, which may stop its stream.
type Receiver<'s, 'a> = dyn FnMut(Operator<'a>) -> Result<(), Halt> + 's;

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
    pub(super) assigned_first: Vec<bool>,
    /// The Memory32 bindings the body accesses directly, by memory index.
    pub(super) memories: Vec<bool>,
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
struct Leaf {
    params: Vec<ValType>,
    result: Option<ValType>,
    form: Form,
}

impl Leaf {
    /// Operators a copy of the leaf adds in place of its call: the parameter
    /// stores, the resets of locals not assigned first, the block, and the
    /// body (one operator per body operator, the final `end` closing the block).
    fn copy_length(&self) -> usize {
        let resets = self
            .form
            .assigned_first
            .iter()
            .filter(|assigned| !**assigned)
            .count();
        self.params.len() + 2 * resets + 1 + self.form.length
    }
}

/// The defined functions' signatures and where they start in the function index space. The
/// plan keeps its own copy: lowering adds block types to the module's signature pool.
struct Callees {
    imports: u32,
    /// Each defined function's index into `shapes`, the pool's type index.
    defined: Box<[u32]>,
    /// The shapes of the type indices defined functions have; a module has far fewer
    /// types than functions.
    shapes: Box<[Option<WasmSignature>]>,
}

impl Callees {
    fn new(signatures: &WasmSignatures) -> Self {
        let imports = signatures.function_count() - signatures.defined_count();
        let defined: Box<[u32]> = (0..signatures.defined_count())
            .map(|index| {
                signatures
                    .function_type_index(imports + index)
                    .unwrap_or(u32::MAX)
            })
            .collect();
        let mut shapes = Vec::new();
        for &ty in defined.iter().filter(|ty| **ty != u32::MAX) {
            let ty = ty as usize;
            if shapes.len() <= ty {
                shapes.resize(ty + 1, None);
            }
            if shapes[ty].is_none() {
                shapes[ty] = signatures.type_signature(ty as u32).cloned();
            }
        }
        Self {
            imports: imports as u32,
            defined,
            shapes: shapes.into(),
        }
    }

    fn defined_index(&self, function: u32) -> Option<usize> {
        let index = function.checked_sub(self.imports)? as usize;
        (index < self.defined.len()).then_some(index)
    }

    fn defined_signature(&self, index: usize) -> Option<&WasmSignature> {
        self.shapes
            .get(*self.defined.get(index)? as usize)?
            .as_ref()
    }
}

/// The module state a form's accesses are counted against.
pub(super) struct Bindings<'m> {
    pub(super) memories: &'m [WasmMemory],
    pub(super) globals: usize,
}

/// Whether a defined function is a leaf of a round, and whether that leaf calls.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LeafKind {
    None,
    CallFree,
    Calls,
}

/// One inlining round's leaves, by defined index: which functions are leaves, decided for
/// the whole module, and the forms built so far. A module that lowers its functions on
/// their first calls keeps the kinds and builds the form of a leaf its lowering copies
/// (`LeafPlan::built_leaf`), so its life holds a byte per function, not every leaf's form.
struct Round {
    kinds: Box<[LeafKind]>,
    built: std::cell::RefCell<rustc_hash::FxHashMap<u32, std::rc::Rc<Leaf>>>,
}

/// A module's inlining: the leaves of each round. A body that is not a leaf
/// in the first round never becomes one (inlining only adds operators and
/// numeric locals), so a later round considers only the previous one's leaves.
pub(super) struct LeafPlan<'m, 'a, I> {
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
            name,
            sources,
            bindings,
            signatures: std::rc::Rc::new(Callees::new(signatures)),
            rounds: std::rc::Rc::default(),
            budget,
            marker: std::marker::PhantomData,
        };
        for round in 0..INLINE_ROUNDS {
            // Only the kinds are kept: a lowering builds the forms it copies.
            let kinds = (0..sources.count())
                .map(|index| match plan.rounds.last() {
                    Some(previous) if previous.kinds[index] == LeafKind::None => Ok(LeafKind::None),
                    _ => plan.leaf(round, index, budget).map(|leaf| match leaf {
                        None => LeafKind::None,
                        Some(leaf) if leaf.form.calls => LeafKind::Calls,
                        Some(_) => LeafKind::CallFree,
                    }),
                })
                .collect::<Result<Box<[_]>, _>>()?;
            if kinds.iter().all(|kind| *kind == LeafKind::None) {
                break;
            }
            std::rc::Rc::get_mut(&mut plan.rounds)
                .expect("a plan being made shares no rounds")
                .push(Round {
                    kinds,
                    built: Default::default(),
                });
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
                    .map(|round| Round {
                        kinds: round.kinds.clone(),
                        built: Default::default(),
                    })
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
            name,
            sources,
            bindings,
            signatures: facts.signatures.clone(),
            rounds: facts.rounds.clone(),
            budget: facts.budget,
            marker: std::marker::PhantomData,
        }
    }

    fn error(&self, message: &str) -> Diagnostic {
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
        Ok(Some(Leaf {
            params,
            result,
            form,
        }))
    }

    /// The leaf `operator` calls from `caller` in `round`, if it is a call to one.
    fn leaf_call(
        &self,
        operator: &Operator<'_>,
        caller: usize,
        round: usize,
    ) -> Option<(usize, std::rc::Rc<Leaf>)> {
        let Operator::Call { function_index } = operator else {
            return None;
        };
        let callee = self.signatures.defined_index(*function_index)?;
        let calls = match *self.rounds[round].kinds.get(callee)? {
            LeafKind::None => return None,
            LeafKind::CallFree => false,
            LeafKind::Calls => true,
        };
        // A call-free body may enter any other function; a calling body only
        // its own call sites.
        ((callee == caller) == calls).then(|| (callee, self.built_leaf(round, callee)))
    }

    /// The form of `callee`, a leaf of `round`, built again from its source when this plan
    /// has not built it: the same form the module's plan decided it was a leaf by.
    fn built_leaf(&self, round: usize, callee: usize) -> std::rc::Rc<Leaf> {
        if let Some(leaf) = self.rounds[round].built.borrow().get(&(callee as u32)) {
            return leaf.clone();
        }
        let leaf = self
            .leaf(round, callee, self.budget)
            .ok()
            .flatten()
            .unwrap_or_else(|| panic!("Wasm leaf {callee} of {} does not build again", self.name));
        let leaf = std::rc::Rc::new(leaf);
        let mut built = self.rounds[round].built.borrow_mut();
        // A module's compile lowers every function, which copies most leaves: the forms
        // held at once stay bounded, and a dropped one is built again when copied again.
        if built.len() >= BUILT_LEAVES {
            built.clear();
        }
        built.insert(callee as u32, leaf.clone());
        leaf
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
        match self.stream(self.rounds.len(), index, form, &mut |operator| {
            sink(operator).map_err(Halt::Failed)
        }) {
            Ok(()) | Err(Halt::Enough) => Ok(()),
            Err(Halt::Failed(diagnostic)) => Err(diagnostic),
        }
    }
}
