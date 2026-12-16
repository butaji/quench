//! The register frame every staged operation runs on, and an operation's outcome: its own file
//! so the b-jit stencil build (`quench-bjit/build.rs`) compiles the same trait the interpreter
//! and the specializers use.

use crate::bytecode::Atom;
use super::value::TypeofKind;
use super::{Edge, GatheredCall, GlobalName, LocalStep, Protocol, Stage};
use crate::bytecode::Register;
use crate::typed_ir::Type;

#[path = "register_frame/row.rs"]
mod row;
pub(crate) use row::{Effects, Row};

#[path = "register_frame/operands.rs"]
mod operands;
pub(crate) use operands::{bound_this, wasm_operand, wasm_result};
pub use operands::{
    jump_if, load_this, logical_not, read_arguments_binding, read_initialized_local, read_local,
    write_initialized_local, write_local,
};
#[path = "register_frame/values.rs"]
mod values;
pub use values::{Constant, Step, WasmRep};
#[path = "register_frame/wasm_frame.rs"]
mod wasm_frame;
pub use wasm_frame::WasmFrame;
#[path = "register_frame/environment_frame.rs"]
mod environment_frame;
pub use environment_frame::EnvironmentFrame;
#[path = "register_frame/allocation_frame.rs"]
mod allocation_frame;
pub use allocation_frame::AllocationFrame;
#[path = "register_frame/host_step_frame.rs"]
mod host_step_frame;
pub use host_step_frame::HostStepFrame;
#[cfg(not(stencil_build))]
#[path = "register_frame/slots.rs"]
mod slots;
#[cfg(not(stencil_build))]
pub use slots::{Slots, slot_define_this, slot_read, slot_write};

/// A register frame: each register's word and the static fact the stage keeps about it. A
/// stage with no register facts uses `()`.
pub trait Frame<S: Stage> {
    /// The static fact a stage keeps about a register.
    type Fact: Copy;

    /// The fact `register` currently carries.
    fn fact(&self, register: Register) -> Self::Fact;

    /// The semantic type `register` is proved to have; `None` where the stage keeps none, as the
    /// interpreter does not.
    #[inline]
    fn register_type(&self, _register: Register) -> Option<Type> {
        None
    }

    /// `register` holds a value of type `ty` along `edge` of the jump the running step ends in:
    /// a frame that keeps type facts narrows them for that edge's successor.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn refine(&mut self, _register: Register, _ty: Type, _edge: Edge) {}

    /// `register`'s word in the representation its fact names; tagged where it is tagged.
    fn read(&mut self, stage: &mut S, register: Register) -> S::Word;

    /// `register`'s tagged word (`Value::to_bits`), boxing an unboxed representation.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn tagged(&mut self, stage: &mut S, register: Register) -> S::Word {
        self.read(stage, register)
    }

    /// Define `register` with `value`, carrying `fact`.
    fn write(&mut self, stage: &mut S, register: Register, value: S::Word, fact: Self::Fact);

    /// The selected row needs no storage for this private scratch register.
    /// Forget any previous binding without emitting a write.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn discard_scratch(&mut self, _stage: &mut S, _register: Register) {}

    /// The fact a register's *tagged* word carries: a local holds the word `tagged` boxes, not
    /// the source's unboxed view, so a kept store's result is canonical where the stage can say.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn tagged_fact(&self, register: Register) -> Self::Fact {
        self.fact(register)
    }

    /// Copy `source` into `destination` with its value and every fact derived from it; the
    /// word copied.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn move_register(&mut self, stage: &mut S, destination: Register, source: Register) -> S::Word {
        let fact = self.fact(source);
        let value = self.read(stage, source);
        self.write(stage, destination, value, fact);
        value
    }

    /// The running activation's `this` word: the bound value, or `Value::DELETED` where the
    /// activation does not hold it.
    fn this(&mut self, stage: &mut S) -> S::Word;

    /// Define `destination` with the activation's `this`, carrying every fact proved of it.
    fn define_this(&mut self, stage: &mut S, destination: Register, this: S::Word);

    /// `register`'s value from `constant`, with the fact the stage keeps of it.
    fn constant(&mut self, stage: &mut S, constant: Constant) -> (S::Word, Self::Fact);

    /// Store `value` at the dense array element `index`, under the proof.
    #[inline]
    fn index_write(
        &mut self,
        _stage: &mut S,
        _index: S::Word,
        _value: S::Word,
        _proof: S::Proof,
    ) -> Option<()> {
        None
    }

    /// Whether the object `word` is an object of any kind the VM's `is_object_like` admits, for an
    /// operation that accepts an object but no primitive (`RequireIteratorResult`) and a word the
    /// direct record test does not prove. `None` where the frame keeps no such answer, the operation's
    /// miss.
    #[inline]
    fn object_like(&mut self, _stage: &mut S, _word: S::Word) -> Option<()> {
        None
    }

    /// `RequireObjectCoercible`'s miss on a `null` or `undefined` word: the frame raises the TypeError the
    /// VM's `require_object_coercible` raises, where it has a host. The default raises nothing, and the
    /// row's miss is the caller's.
    #[inline]
    fn object_coercion_failed(&mut self, _stage: &mut S, _word: S::Word) {}

    /// An exact bitwise operator's Number with no i64 representation (`number has no integer
    /// representation`): the frame raises the TypeError the VM's bitwise row raises, where it has a host.
    /// The default raises nothing, and the row leaves.
    #[inline]
    fn integer_conversion_failed(&mut self, _stage: &mut S, _number: S::Word) {}

    /// `Throw`: raises the value in `source` as the frame's completion; `None` where the frame cannot, which
    /// the general step does.
    #[inline]
    fn raise(&mut self, _stage: &mut S, _source: Register) -> Option<Self::Control> {
        None
    }

    /// `StringCaseIndex`: the index of the value in `source` among the `count` program constants from
    /// `start`, as the frame's case table answers it; `None` where the frame has none (the general step).
    #[inline]
    fn case_index(
        &mut self,
        _stage: &mut S,
        _source: Register,
        _start: u32,
        _count: u16,
    ) -> Option<(S::Word, Self::Fact)> {
        None
    }

    /// `IteratorCleanupPush`: pushes the iterator in register `iterator` with its `done` register on the
    /// running activation's cleanup stack, closed if the loop exits abruptly; `None` where the frame keeps
    /// no such stack (the general step pushes it).
    #[inline]
    fn iterator_push(
        &mut self,
        _stage: &mut S,
        _iterator: Register,
        _done: Register,
    ) -> Option<()> {
        None
    }

    /// `IteratorCleanupPop`: pops the running activation's top cleanup entry; `None` where the frame
    /// has none to pop (the general step raises it).
    #[inline]
    fn iterator_pop(&mut self, _stage: &mut S) -> Option<()> {
        None
    }

    /// Continue where no interrupt is requested; `None` leaves at the frame's miss edge.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn safepoint(&mut self, _stage: &mut S, _proof: S::Proof) -> Option<()> {
        Some(())
    }

    /// The active realm's global object word the code folded facts of (`guard::realm`); `None` where the
    /// frame does not hold the realm.
    fn realm_globals(&mut self, _stage: &mut S) -> Option<S::Word> {
        None
    }

    /// Counts a taken back edge in the loop's counter (`guard::back_edge`); `None` where the frame keeps
    /// no counter.
    fn count_edge(&mut self, _stage: &mut S) -> Option<()> {
        None
    }

    /// The heap's for-in valid-flag table, where the frame reads its live for-in states (the
    /// interpreter's lane); `None` where it does not, leaving a row that needs it to its call-out.
    #[inline]
    fn for_in_valid_flags(&mut self, _stage: &mut S) -> Option<S::Word> {
        None
    }

    /// The element store's host helper; `None` where the frame has no helper table.
    #[inline]
    fn index_set_helper(
        &mut self,
        _stage: &mut S,
        _base: S::Word,
        _key: S::Word,
        _value: S::Word,
        _proof: S::Proof,
    ) -> Option<()> {
        None
    }

    /// The VM's field-store hit (`LaneHelper::FieldSet`).
    #[inline]
    fn field_store_miss(
        &mut self,
        _stage: &mut S,
        _object: S::Word,
        _atom: Atom,
        _site: u16,
        _value: S::Word,
        _proof: S::Proof,
    ) -> Option<()> {
        None
    }

    /// Leave the function with the Number register `register`, in the representation its fact
    /// names; `None` where the frame has no numeric completion.
    #[inline]
    fn ret(&mut self, _stage: &mut S, _register: Register) -> Option<Self::Control> {
        None
    }

    /// Whether the running record returns a raw word (`staged::raw_representation`, a `WasmReturn64`):
    /// its `Return` completes through `return_raw`, not `ret`. `false` where the frame has no raw records.
    #[inline]
    fn returns_raw(&self) -> bool {
        false
    }

    /// Leave the function with the raw word of `register` (a raw return, `returns_raw`): the word is the
    /// returned value, unboxed and untagged; `None` where the frame cannot complete it, which leaves the
    /// row to its miss.
    #[inline]
    fn return_raw(&mut self, _stage: &mut S, _register: Register) -> Option<Self::Control> {
        None
    }

    /// The running activation's bound `this`, as a word and the fact the frame keeps of it; `None`
    /// where the frame holds none (an unbound `this`, or a frame that does not hold it), which leaves
    /// the row to its miss edge.
    #[inline]
    fn this_value(&mut self, _stage: &mut S) -> Option<(S::Word, Self::Fact)> {
        None
    }

    /// The function the running activation runs (its self binding's value), as a word and the fact
    /// the frame keeps of it; `None` where the frame does not hold it, leaving the read to the
    /// interpreter.
    #[inline]
    fn callee_value(&mut self, _stage: &mut S) -> Option<(S::Word, Self::Fact)> {
        None
    }

    /// A rest view's read (`Protocol::RestView`): `rest.length` (`get` false) or `rest[key]`
    /// of the values its activation kept past its first `fixed` parameters; `None` where the
    /// frame keeps none of its own or `key` is no index they hold. The row answers the value and
    /// its runner defines the destination.
    #[inline]
    fn rest_view(
        &mut self,
        _stage: &mut S,
        _get: bool,
        _fixed: usize,
        _key: Option<Register>,
    ) -> Option<(S::Word, Self::Fact)> {
        None
    }

    /// Runs `call_out`, an out-of-line step a row's words leave to the host, over the frame. A frame a row builds
    /// anew (the lane's) overrides it to run the call over a copy it writes back, so no call takes the frame's
    /// address: its fields stay values, and the optimizer drops the ones the row's own path never reads.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn out_of_line<R>(&mut self, call_out: impl FnOnce(&mut Self) -> R) -> R {
        call_out(self)
    }

    /// The `typeof` kind of the heap value `word`, which its cell decides (a string, a BigInt, a
    /// symbol, an object or a function), where the frame proves it; `None` leaves the row at the
    /// frame's miss edge, where the interpreter names it.
    #[inline]
    fn type_of(&mut self, _stage: &mut S, _word: S::Word) -> Option<TypeofKind> {
        None
    }

    /// The interned `typeof` result string of the name `name` (an index in `bytecode::TYPEOF_NAMES`,
    /// as a word), with the fact the frame keeps of it; `None` where the frame holds no such table.
    #[inline]
    fn typeof_string(&mut self, _stage: &mut S, _name: S::Word) -> Option<(S::Word, Self::Fact)> {
        None
    }

    /// SetFunctionName: name the function `function` by the program atom `name` through cache
    /// `site`, as the VM does (`Vm::set_function_name`). `None` where the frame has no host, which
    /// leaves the row to the interpreter.
    #[inline]
    fn set_function_name(
        &mut self,
        _stage: &mut S,
        _function: S::Word,
        _name: Atom,
        _site: u16,
    ) -> Option<()> {
        None
    }

    /// Read the capture `slot`, `depth` scopes out (a static operand: the walk's length), with the
    /// fact the frame keeps of it; `root` reads the root environment's projected binding (a
    /// script's global var or lexical) the walk ends at instead of a function's slots. `None`
    /// where the frame cannot (an uninitialized or shared binding, no captures), leaving the
    /// read to the interpreter.
    #[inline]
    fn capture_slot(
        &mut self,
        _stage: &mut S,
        _depth: u16,
        _slot: u16,
        _root: bool,
    ) -> Option<(S::Word, Self::Fact)> {
        None
    }

    /// Store `value`, carrying `fact` (the fact its tagged word holds, as `write` takes it), to the capture `slot`,
    /// `depth` scopes out; `None` where the binding does not take the direct store (a `const`, an uninitialized `let`).
    #[inline]
    fn store_capture(
        &mut self,
        _stage: &mut S,
        _depth: u16,
        _slot: u16,
        _value: S::Word,
        _fact: Self::Fact,
    ) -> Option<()> {
        None
    }

    /// Whether `value instanceof constructor` holds, decided by the frame's proof of the constructor's
    /// chain (the VM's published watch, or an ordinary walk that runs no guest code) or by the words
    /// alone (`object::instanceof_by_words` over the frame's record table and the constructor's proven
    /// prototype); `None` where the frame decides neither, leaving the test to the stage's walk and the VM's callout.
    #[inline]
    fn instance_of(
        &mut self,
        _stage: &mut S,
        _value: S::Word,
        _constructor: S::Word,
    ) -> Option<S::Cond> {
        None
    }

    /// Continues where register `source` holds a direct array; `None` where the frame does not
    /// decide it, leaving the row to its miss edge.
    #[inline]
    fn direct_array(&mut self, _stage: &mut S, _source: Register) -> Option<()> {
        None
    }

    /// The length of the direct array in register `source` as an int32 and its fact; `None` leaves
    /// the read to the VM.
    #[inline]
    fn array_length(&mut self, _stage: &mut S, _source: Register) -> Option<(S::Word, Self::Fact)> {
        None
    }

    /// The length of the typed array in register `source` as an int32 and its fact; `None` leaves
    /// the read to the VM.
    #[inline]
    fn typed_length(&mut self, _stage: &mut S, _source: Register) -> Option<(S::Word, Self::Fact)> {
        None
    }

    /// Appends `value` to the array in register `array` where its backing is writable and has room;
    /// `None` leaves the append to the VM, which grows it.
    #[inline]
    fn array_append(&mut self, _stage: &mut S, _array: Register, _value: S::Word) -> Option<()> {
        None
    }

    /// Where control goes: the edge the interpreter returns, or the branch a specializer
    /// emits.
    type Control;

    /// ToBoolean of `register` from the frame's facts; `None` where a value's heap cell
    /// decides it, leaving the test to the interpreter's fallback.
    fn truthiness(&mut self, stage: &mut S, register: Register) -> Option<S::Cond>;

    /// Truthiness of `register` under `rule`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn truthiness_under(
        &mut self,
        stage: &mut S,
        register: Register,
        rule: super::TruthRule,
    ) -> Option<S::Cond> {
        match rule {
            super::TruthRule::Coercive => self.truthiness(stage, register),
            super::TruthRule::NullishOrFalse => {
                let bits = self.tagged(stage, register);
                Some(super::value::nullish_or_false_truthy(stage, bits))
            }
        }
    }

    /// Continue at the jump target when `condition` holds, else after this instruction.
    fn branch(&mut self, stage: &mut S, condition: S::Cond) -> Self::Control;

    /// Continue at the jump target.
    fn jump(&mut self, stage: &mut S) -> Self::Control;

    /// Where a branch table's selector `index` (an int32 word) goes among `entries` entries: the entry
    /// it picks, the last one for any selector past the cases (`Edge::Entry`). `None` where this
    /// frame cannot decide the entry, leaving the table to the tier's own lowering.
    #[inline]
    fn branch_table(
        &mut self,
        _stage: &mut S,
        _index: S::Word,
        _entries: u32,
    ) -> Option<Self::Control> {
        None
    }

    /// The canonical boolean `condition`, with the fact this stage keeps of it.
    fn boolean(&mut self, stage: &mut S, condition: S::Cond) -> (S::Word, Self::Fact);

    /// Read local slot `slot` with the fact this stage keeps of it; `None` where this
    /// frame cannot read the activation's locals (the tier then leaves at its exact PC).
    #[inline]
    fn load_local(
        &mut self,
        _stage: &mut S,
        _slot: u16,
        _miss: Option<S::Miss>,
    ) -> Option<(S::Word, Self::Fact)> {
        None
    }

    /// Write `value` to local slot `slot`; `false` where this frame cannot write them.
    #[inline]
    fn store_local(
        &mut self,
        _stage: &mut S,
        _slot: u16,
        _value: S::Word,
        _miss: Option<S::Miss>,
    ) -> bool {
        false
    }

    /// Copy `source` into local slot `slot` with every fact it carries (`move_register`'s, into a slot): the word.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn copy_to_local(
        &mut self,
        stage: &mut S,
        slot: u16,
        source: Register,
        miss: Option<S::Miss>,
    ) -> Option<S::Word> {
        let value = self.tagged(stage, source);
        self.store_local(stage, slot, value, miss).then_some(value)
    }
}
