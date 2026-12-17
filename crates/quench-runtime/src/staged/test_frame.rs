//! The one register frame the staged tests run over. `TestFrame<'p, F>` holds a register file
//! and the static fact `F` each register carries; every callout the tests exercise is answered
//! from `Hooks`, which is data, and every callout a test did not name defaults off (the trait's
//! own default). What the callouts were asked is recorded in `Record`, reached through `Deref`.
//!
//! The frame answers over every interpreter stage: the callout families whose traits need no
//! arena (`Frame`, calls, names, host steps, allocation, Number operands) for `Concrete<A>`, and
//! the arena-bound ones (`PropertyFrame`, `ElementFrame`, `NumericFrame`) for `Concrete<Arenas>`.
//! The callouts are implemented in the submodules: `callouts` (property, element and call
//! callouts) and `scope` (names, environment, globals, host steps, Number operands, allocation).

use quench_rows::ShapeId;
use super::elements::DenseView;
use super::plan::{CallEntry, NativeId};
use super::Domain;
use super::typed_elements::TypedView;
use super::property::{FieldPlan, PlanSource, StorePlan};
use super::*;
use crate::Value;
use crate::bytecode::{Atom, FieldLookup, Operand, Register};
use crate::heap::Heap;
use crate::typed_ir::Type;
use std::ops::{Deref, DerefMut};

mod callouts;
mod scope;
pub(crate) use scope::window_values;

/// The status a native or direct callee returns with unless a test says otherwise.
pub(crate) const RETURNED: u32 = 3;

/// The plans a test site holds: the read of its lookup and the store of its cache site.
pub(crate) struct SitePlans {
    pub read: FieldPlan<'static>,
    pub store: StorePlan<'static>,
}

impl PlanSource for Option<&SitePlans> {
    fn field_plan(&self, _lookup: FieldLookup) -> Option<FieldPlan<'_>> {
        self.map(|plans| plans.read)
    }
    fn store_plan(&self, _site: u16) -> Option<StorePlan<'_>> {
        self.map(|plans| plans.store)
    }
}

/// How a frame answers `ret` (`Frame::ret`): declines, or leaves at an edge, after checking the
/// word is a Number for `Number`.
#[derive(Clone, Copy, Default)]
pub(crate) enum Ret {
    #[default]
    Declines,
    Leaves(Edge),
    Number(Edge),
}

/// How a frame answers the proof that a register holds a Number (`ArithFrame::prove_number`).
#[derive(Default, PartialEq, Eq)]
pub(crate) enum NumberProof {
    #[default]
    Declines,
    Number,
    Always,
}

/// The word of a Number operand in the representation its fact names: the int32 word and the
/// binary64 word a `Words` frame reads a register as.
#[derive(Clone, Copy)]
pub(crate) struct NumberWords<F> {
    /// The int32 word of an operand whose word is `word` as `fact` names it.
    pub int: fn(F, u64) -> u64,
    /// The binary64 word of an operand whose word is `word` as `fact` names it.
    pub number: fn(F, u64) -> u64,
}

/// How a frame reads its Number operands (`ArithFrame::int_operand`, `number_operand`).
#[derive(Clone, Copy)]
pub(crate) enum Numbers<F> {
    /// Each operand is checked against its own value: an int32 or a binary64 word, or a miss.
    Checked,
    /// Each operand is read in the representation its register's fact names.
    Words(NumberWords<F>),
    /// A binary64 operand is its register's raw word, which the frame proved a Number.
    Raw,
}

impl<F> Default for Numbers<F> {
    fn default() -> Self {
        Numbers::Checked
    }
}

/// What a test frame answers, as data. The default answers nothing: each callout family is switched
/// on by the field that names it.
#[derive(Default)]
pub(crate) struct Hooks<F: Copy> {
    /// The fact a register carries, and the facts of an int32, a binary64 and a boolean answer.
    pub fact: F,
    pub int_fact: F,
    pub number_fact: F,
    /// The fact a tagged Number carries, where the frame keeps Numbers tagged.
    pub tagged_number_fact: Option<F>,
    /// The word and fact a constant answers, where they are not the value's own bits with `fact`.
    pub constant_fact: Option<fn(Value) -> (u64, F)>,
    /// The word a register keeps for a write of `fact`, where it is canonical per fact.
    pub canonical: Option<fn(F, u64) -> u64>,
    pub numbers: Numbers<F>,
    /// Whether `int_result` boxes an int32 result as a tagged Int32 (the element frame's).
    pub boxed_ints: bool,
    pub prove: NumberProof,
    /// `int32_operand` reads a Number operand by ToInt32 (the comparison frame's).
    pub to_int32: bool,
    /// `general_operators` and the operator decisions (`general_decision`) the frame answers.
    pub general: bool,
    pub decides: bool,
    pub answer: Option<bool>,
    /// `stable_prototype`, and whether an IsHTMLDDA object is excluded (`html_dda_possible`).
    pub prototype: Option<u64>,
    pub no_html_dda: bool,
    /// The static type the property rows read of a value (`PropertyFrame::value_fact`), `Type::ANY`
    /// where none is named.
    pub value_type: Option<Type>,
    /// The semantic type each register is proved to have (`Frame::register_type`).
    pub types: Vec<Option<Type>>,
    /// The activation's `this`, `Value::DELETED` where none is named.
    pub this: Option<u64>,
    /// Whether `truthiness` decides by the value's immediate or heap cell.
    pub truthiness: bool,
    /// The edge every branch takes, where fixed; `None` branches by the condition.
    pub fixed_branch: Option<Edge>,
    pub ret: Ret,
    /// Whether the names, environment, global and host-step callouts exist at all.
    pub names: bool,
    /// Whether those callouts and the host callouts answer; a decline leaves each to its miss.
    pub answers: bool,
    /// The environment record's storage word.
    pub storage: Option<u64>,
    /// The immutable and held values a global name resolves to, and the value a global read answers.
    pub immutable: Option<Value>,
    pub held: Option<Value>,
    pub global_value: Option<Value>,
    /// The keys `for_in_next` yields, last first.
    pub keys: Vec<u64>,
    /// Whether the VM's property callouts (`field_get_host` and kin, `index_get_host`) answer.
    pub host: bool,
    /// Whether an array store's barrier gate answers (`array_store_gate`).
    pub store_gate: bool,
    /// Whether the array record table exists (`array_records`, `addition_records`).
    pub records: bool,
    /// The index-free chain word (`index_free_chain`).
    pub chain: Option<u64>,
    /// The proved dense view (`proved_view`) and the typed view (`kept_view`).
    pub span: Option<DenseView<u64>>,
    pub typed_view: Option<TypedView<u64>>,
    /// The shape the frame claims it proved of every owner (`proven_shape`).
    pub proven: Option<ShapeId>,
    /// Whether the call callouts exist at all (the invoke frame's).
    pub calls: bool,
    /// The direct entry every call site takes (`call_entry`), the VM's helper where none is named.
    pub entry: Option<CallEntry>,
    /// The call records a method site decodes its argument list with (`call_list`).
    pub call_records: Option<Vec<Register>>,
    /// The words of a plan's constant list (`call_constants`).
    pub constants: Vec<u64>,
    /// The method a receiver's property rows load (`call_method`), and the field a `this` path reads
    /// (`hoisted`).
    pub method: Option<u64>,
    pub field: Option<u64>,
    /// The status a native callee returns with (`call_native`), `RETURNED` where none is named.
    pub native_status: Option<u32>,
    /// The words of the activation's capture slots (`capture_slot`, `store_capture`).
    pub slots: Vec<u64>,
}

/// The one Number representation the registers hold by default, for facts that have none to name.
impl Default for Domain {
    fn default() -> Self {
        Domain::Int32
    }
}

/// What the callouts were asked, in order, and what they answered: recorded by every callout and
/// read by the tests through `TestFrame`'s `Deref`.
#[derive(Default)]
pub(crate) struct Record {
    /// The names of the host callouts and gates that ran, in order.
    pub log: Vec<&'static str>,
    /// How often the frame's plans were read (`PropertyFrame::plans`).
    pub plan_reads: std::cell::Cell<usize>,
    pub refined: Vec<(Register, Type, Edge)>,
    pub returned: Option<u64>,
    pub settled: Option<u64>,
    pub linked: bool,
    pub helper: Option<u64>,
    pub loaded: Option<(u64, u32, u32)>,
    pub natives: Vec<(NativeId, u64, Vec<u64>)>,
    pub entered: Vec<u64>,
    /// The binary operators and comparison decisions the frame was asked for.
    pub binaries: Vec<GeneralBinary>,
    pub observations: Vec<OperandObservation>,
    /// The operand pairs each observation was made over.
    pub observed_pairs: Vec<[Operand; 2]>,
    pub proved: Vec<ShapeId>,
    pub environment_writes: Vec<(u16, u64)>,
    pub global_writes: Vec<(u16, u64, bool)>,
    pub protocols: Vec<(Protocol, [Option<Register>; 2])>,
    pub global_names: Vec<(GlobalName, Option<Register>)>,
    pub local_steps: Vec<(LocalStep, Option<Register>)>,
    pub gathered_calls: Vec<GatheredCall>,
    pub deletes: Vec<(Register, Register, bool)>,
    pub property_keys: Vec<Register>,
}

/// The interpreter's frame over `registers`: it keeps no facts, proves a Number where the word is one,
/// and a heap value's truthiness reads its cell in `heap`.
pub(crate) fn concrete(registers: Vec<u64>, heap: Option<&Heap>) -> TestFrame<'_> {
    TestFrame::with(
        registers,
        Hooks {
            truthiness: true,
            prove: NumberProof::Number,
            ..Default::default()
        },
    )
    .with_heap(heap)
}

/// The test register frame over `F`-facted registers. Each register's word is raw (`Value::to_bits`
/// or a plain number); `facts` holds the fact each was written with.
pub(crate) struct TestFrame<'p, F: Copy = ()> {
    pub registers: Vec<u64>,
    pub facts: Vec<F>,
    /// The words a `call_room` admits a direct call's window into.
    pub stack: Vec<u64>,
    pub heap: Option<&'p Heap>,
    pub plans: Option<&'p SitePlans>,
    pub hooks: Hooks<F>,
    record: Record,
}

impl<'p> TestFrame<'p, ()> {
    /// A frame over `registers` that answers nothing and keeps no facts.
    pub fn new(registers: Vec<u64>) -> Self {
        Self::with(registers, Hooks::default())
    }
}

impl<'p, F: Copy> TestFrame<'p, F> {
    /// A frame over `registers` answering as `hooks` say.
    pub fn with(registers: Vec<u64>, hooks: Hooks<F>) -> Self {
        Self {
            facts: vec![hooks.fact; registers.len()],
            registers,
            stack: vec![0; 8],
            heap: None,
            plans: None,
            hooks,
            record: Record::default(),
        }
    }

    /// The frame with the heap whose cells decide truthiness and allocations.
    pub fn with_heap(mut self, heap: Option<&'p Heap>) -> Self {
        self.heap = heap;
        self
    }

    /// The word of `register`.
    pub fn word(&self, register: Register) -> u64 {
        self.registers[usize::from(register)]
    }

    /// The word of `operand` when it is a register, which a Number operand always is here.
    pub fn operand_word(&self, operand: Operand) -> Option<u64> {
        operand.register_index().map(|register| self.word(register))
    }

    /// Sets `register`'s word, keeping its fact.
    pub fn put(&mut self, register: Register, word: u64) {
        self.registers[usize::from(register)] = word;
    }

    /// The index of the capture slot a depth-0 access takes: in range, and holding no internal marker.
    fn bound_slot(&self, depth: u16, slot: u16) -> Option<usize> {
        let at = usize::from(slot);
        let bound = self
            .hooks
            .slots
            .get(at)
            .is_some_and(|word| !Value::from_bits(*word).is_internal_marker());
        (depth == 0 && bound).then_some(at)
    }

    /// Whether the callouts of the names family answer (`names` and `answers`).
    pub fn live(&self) -> bool {
        self.hooks.names && self.hooks.answers
    }

    /// Logs a host callout named `name`, answering as the frame's `answers` says, where the host
    /// callouts are on (`host`); `false` where they are off.
    pub fn host_call(&mut self, name: &'static str) -> bool {
        if !self.hooks.host {
            return false;
        }
        self.log.push(name);
        self.hooks.answers
    }
}

impl<F: Copy> Deref for TestFrame<'_, F> {
    type Target = Record;
    fn deref(&self) -> &Record {
        &self.record
    }
}

impl<F: Copy> DerefMut for TestFrame<'_, F> {
    fn deref_mut(&mut self) -> &mut Record {
        &mut self.record
    }
}

impl<'p, F: Copy, A: Copy> Frame<Concrete<A>> for TestFrame<'p, F> {
    type Fact = F;
    type Control = Edge;

    fn fact(&self, _register: Register) -> F {
        self.hooks.fact
    }

    fn register_type(&self, register: Register) -> Option<Type> {
        self.hooks.types.get(usize::from(register)).copied().flatten()
    }

    fn refine(&mut self, register: Register, ty: Type, edge: Edge) {
        self.refined.push((register, ty, edge));
    }

    fn read(&mut self, _stage: &mut Concrete<A>, register: Register) -> u64 {
        self.word(register)
    }

    fn write(&mut self, _stage: &mut Concrete<A>, register: Register, value: u64, fact: F) {
        let word = self.hooks.canonical.map_or(value, |canonical| canonical(fact, value));
        self.put(register, word);
        self.facts[usize::from(register)] = fact;
    }

    fn this(&mut self, _stage: &mut Concrete<A>) -> u64 {
        self.hooks.this.unwrap_or(Value::DELETED.to_bits())
    }

    fn define_this(&mut self, _stage: &mut Concrete<A>, destination: Register, this: u64) {
        self.put(destination, this);
    }

    fn constant(&mut self, _stage: &mut Concrete<A>, constant: Constant) -> (u64, F) {
        match self.hooks.constant_fact {
            Some(answer) => answer(constant.value),
            None => (constant.value.to_bits(), self.hooks.fact),
        }
    }

    fn truthiness(&mut self, _stage: &mut Concrete<A>, register: Register) -> Option<bool> {
        if !self.hooks.truthiness {
            return None;
        }
        let heap = self.heap;
        let value = Value::from_bits(self.word(register));
        value
            .truthiness()
            .or_else(|| heap?.string_units(value).map(|units| !units.is_empty()))
    }

    fn branch(&mut self, _stage: &mut Concrete<A>, condition: bool) -> Edge {
        match self.hooks.fixed_branch {
            Some(edge) => edge,
            None if condition => Edge::Target,
            None => Edge::Following,
        }
    }

    fn jump(&mut self, _stage: &mut Concrete<A>) -> Edge {
        Edge::Target
    }

    fn boolean(&mut self, _stage: &mut Concrete<A>, condition: bool) -> (u64, F) {
        (Value::boolean(condition).to_bits(), self.hooks.fact)
    }

    fn ret(&mut self, _stage: &mut Concrete<A>, register: Register) -> Option<Edge> {
        let value = self.word(register);
        match self.hooks.ret {
            Ret::Declines => None,
            Ret::Leaves(edge) => {
                self.returned = Some(value);
                Some(edge)
            }
            Ret::Number(edge) => {
                Value::from_bits(value).as_number()?;
                self.returned = Some(value);
                Some(edge)
            }
        }
    }

    fn capture_slot(
        &mut self,
        _stage: &mut Concrete<A>,
        depth: u16,
        slot: u16,
        root: bool,
    ) -> Option<(u64, F)> {
        let at = self.bound_slot(depth, slot)?;
        (!root).then(|| (self.hooks.slots[at], self.hooks.fact))
    }

    fn store_capture(
        &mut self,
        _stage: &mut Concrete<A>,
        depth: u16,
        slot: u16,
        value: u64,
        _fact: F,
    ) -> Option<()> {
        let at = self.bound_slot(depth, slot)?;
        self.hooks.slots[at] = value;
        Some(())
    }
}
