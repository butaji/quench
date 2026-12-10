//! One residual function's Cranelift code (`lower`): a block per reached instruction, its
//! registers as variables of the kind each holds there (`kinds`), and on every edge the
//! widening its target's kinds ask for (an int32 that joins a Number). The instruction rows
//! are split by what they lower: `step` (the row and hand-written arms), `control` (jumps,
//! returns and handlers), `values` (register reads and writes), `conform` (joins), `arguments`,
//! `numbers`, `calls`, `stack` (growing arrays) and `text` (captured pieces).
use super::kinds::{self, Context, FunctionKinds, Val};
use super::lower::{Edge, Key, Module, Variables, EDGES};
use quench_layers::engine::closed_code::{self as code, frontend::FunctionBuilder, ir};
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::WideInstruction;
use quench_runtime::staged::Operation;

#[path = "emit/arguments.rs"]
mod arguments;
#[path = "emit/calls.rs"]
mod calls;
#[path = "emit/conform.rs"]
mod conform;
#[path = "emit/control.rs"]
mod control;
#[path = "emit/numbers.rs"]
mod numbers;
#[path = "emit/stack.rs"]
mod stack;
#[path = "emit/step.rs"]
mod step;
#[path = "emit/text.rs"]
mod text;
#[path = "emit/values.rs"]
mod values;

/// A value as the code holds it: nothing for a value the build knows, a number of a rank, or
/// an argument's bytes and length (a null pointer for `undefined`).
#[derive(Clone, Copy)]
pub(super) enum Held {
    Known,
    Number(ir::Value, u8),
    Bytes(ir::Value, ir::Value),
    /// An object's address, or 0 for `null`.
    Pointer(ir::Value),
    /// A boolean byte.
    Boolean(ir::Value),
}

pub(super) struct Emitter<'a, 'f> {
    pub(super) module: &'a Module<'a>,
    pub(super) data: &'a mut crate::aot::replay::Data,
    pub(super) b: &'a mut FunctionBuilder<'f>,
    pub(super) index: u32,
    pub(super) kinds: &'a FunctionKinds,
    pub(super) code: Vec<WideInstruction>,
    pub(super) registers: usize,
    pub(super) blocks: Vec<Option<ir::Block>>,
    /// How many reached instructions enter each pc (`register_emit::entries`).
    pub(super) entries: Vec<u32>,
    /// The instruction a fused branch consumed (`register_emit::value_flow`): no predecessor reaches it, so it is not emitted.
    pub(super) skipped: Option<usize>,
    pub(super) vars: Variables,
    /// The fields of `this` a store makes available to the reads after it (`field_cache`).
    pub(super) fields: super::field_cache::FieldCache,
    /// Whether a call was emitted at a pc the field table does not kill at (`note_call`); the function then fails.
    pub(super) call_unkilled: bool,
    pub(super) edges: Vec<Option<ir::FuncRef>>,
    /// What `after` hands `kinds::transfer` to gather, which the lowering drops.
    scratch: std::cell::RefCell<kinds::Out>,
    /// The pc of the instruction being lowered: a call there is protected where a handler's range holds it.
    pub(super) at: usize,
    provenance: Provenance,
    /// The loops emitted twice (`loop_copy`), and the copy whose fast span is being emitted.
    pub(super) copies: Vec<super::loop_copy::Copy>,
    pub(super) active: Option<usize>,
    /// The function's block a row's failed check restarts the run from (`trap_block`), once made.
    pub(super) trap_block: Option<ir::Block>,
    /// The pcs of the program's entry that may run more than once (inside a loop), where it is the function emitted:
    /// any other pc of it runs once per program (`object_emit::arena_object`). `None` for every other function.
    pub(super) repeated: Option<quench_runtime::bitset::BitSet>,
}

/// Where a residual's instructions came from (the pure-win certificate, measured on the output): lowered by
/// their staged row (`closed::step`), folded away by a Static fact (`decided`), or by a hand-written arm.
/// The hand-written lowerings are counted by opcode name, so the report names what is left to derive.
#[derive(Clone, Debug, Default)]
pub(crate) struct Provenance {
    pub(crate) row: usize,
    pub(crate) folded: usize,
    pub(crate) hand: std::collections::BTreeMap<&'static str, usize>,
}

impl std::ops::AddAssign for Provenance {
    fn add_assign(&mut self, other: Self) {
        self.row += other.row;
        self.folded += other.folded;
        for (op, count) in other.hand {
            *self.hand.entry(op).or_default() += count;
        }
    }
}

impl<'a, 'f> Emitter<'a, 'f> {
    pub(super) fn new(
        module: &'a Module<'a>,
        data: &'a mut crate::aot::replay::Data,
        b: &'a mut FunctionBuilder<'f>,
        index: u32,
        kinds: &'a FunctionKinds,
    ) -> Result<Self, String> {
        let bodies = &module.analysis.bodies;
        let code: Vec<WideInstruction> = bodies.code(index).to_vec();
        let blocks = entry_blocks(b, kinds, &block_leaders(module, index, &code));
        let copies = super::loop_copy::build(b, &blocks, super::loop_version::plan(module, kinds));
        Ok(Self {
            module,
            data,
            b,
            index,
            kinds,
            entries: super::register_emit::entries(&code, &kinds.states),
            fields: field_table(module, index, kinds, &code),
            vars: variables(module, &code),
            repeated: (index == module.analysis.entry).then(|| super::loop_access::in_loops(&code)),
            registers: bodies.registers(index),
            scratch: scratch(module),
            call_unkilled: false,
            edges: vec![None; EDGES.len()],
            provenance: Provenance::default(),
            at: 0,
            skipped: None,
            copies,
            active: None,
            trap_block: None,
            blocks,
            code,
        })
    }

    /// Emits the function and finishes its builder: where its instructions came from.
    pub(super) fn run(mut self) -> Result<Provenance, String> {
        let entry = self.b.create_block();
        self.b.append_block_params_for_function_params(entry);
        self.b.switch_to_block(entry);
        self.parameters(entry)?;
        self.prologue()?;
        self.emit_instructions()?;
        for copy in 0..self.copies.len() {
            self.emit_copy(copy)?;
        }
        if self.call_unkilled {
            return Err(format!(
                "function {} calls where its field table does not kill",
                self.index
            ));
        }
        self.b.seal_all_blocks();
        Ok(self.provenance)
    }

    /// What every path reads on entry: each forwarded field's variable, the entry's edges, a region's arena mark and the
    /// environment record; then the jump to the first instruction's block.
    fn prologue(&mut self) -> Result<(), String> {
        // Every forwarded field's variable is defined on entry, so no path reads it undefined.
        for atom in self.fields.atoms().to_vec() {
            let var = self.vars.get(self.b, Key::Field(atom));
            let zero = code::constant(self.b, self.module.pointer, 0);
            self.b.def_var(var, zero);
        }
        if self.index == self.module.analysis.entry {
            self.entry_edges();
        }
        if self.kinds.regions.function {
            let mark = self.edge_call(Edge::ArenaMark, &[])[0];
            let var = self.vars.get(self.b, Key::Mark(None));
            self.b.def_var(var, mark);
        }
        self.environment_record()?;
        let first = self.edge_block(None, 0).ok_or("an empty function")?;
        code::jump(self.b, first, &[]);
        Ok(())
    }

    /// Lowers each reached instruction in its block, in order; one a fused branch consumed is skipped.
    fn emit_instructions(&mut self) -> Result<(), String> {
        for pc in 0..self.code.len() {
            if !self.kinds.states.reached(pc) || self.skipped == Some(pc) {
                continue;
            }
            if let Some(block) = self.blocks[pc] {
                self.enter_block(block, pc);
            }
            // A refusal names where it is, unless the row that refused named it already.
            self.instruction(pc)
                .map_err(|refusal| match refusal.contains(" pc ") {
                    true => refusal,
                    false => format!("{refusal} ({})", self.site(pc)),
                })?;
        }
        Ok(())
    }

    pub(super) fn state(&self, pc: usize) -> Result<Vec<Val>, String> {
        self.kinds
            .states
            .get(pc)
            .map(std::borrow::Cow::into_owned)
            .ok_or_else(|| format!("the unreached instruction {pc} of function {}", self.index))
    }

    /// What `kinds` reads beside an instruction of this function.
    pub(super) fn context(&self) -> Context<'_> {
        let analysis = &self.module.analysis;
        Context {
            program: self.module.program,
            bodies: &analysis.bodies,
            functions: &analysis.functions,
            registers: self.registers,
            function: self.index,
            this: &self.kinds.this,
            facts: &analysis.facts,
        }
    }

    /// The kinds after the instruction at `pc` (`kinds::transfer`).
    pub(super) fn after(&self, pc: usize) -> Result<Vec<Val>, String> {
        let mut state = self.state(pc)?;
        let mut scratch = self.scratch.borrow_mut();
        scratch.calls.clear();
        kinds::transfer(
            &self.context(),
            pc,
            (
                self.code[pc],
                Operation::<u64, ()>::of(self.code[pc].split_return().0).as_ref(),
            ),
            &mut state,
            &self.kinds.relations[pc],
            &mut scratch,
        )?;
        Ok(state)
    }

    /// Where a refusal at `pc` is: the function's index and its origin's name, then `pc`.
    pub(super) fn site(&self, pc: usize) -> String {
        let program = self.module.program;
        let origin = self.module.analysis.bodies.origin(self.index);
        let name = program
            .function(origin)
            .name
            .and_then(|atom| program.atoms.get(atom as usize))
            .map_or("<anonymous>", |name| name.as_ref());
        format!("function {} {name} pc {pc}", self.index)
    }
}

/// The leaders of `code` (`leaders`), and each handler's target among them: a handler's block is entered by the throwing
/// calls its range protects.
fn block_leaders(module: &Module<'_>, index: u32, code: &[WideInstruction]) -> BitSet {
    let mut leaders = leaders(code);
    for handler in &module
        .program
        .function(module.analysis.bodies.origin(index))
        .handlers
    {
        leaders.checked_insert(handler.target as usize);
    }
    leaders
}

/// Which instructions start a block: the first, and each a jump reaches other than by falling
/// through from an instruction that only falls through.
fn leaders(code: &[WideInstruction]) -> BitSet {
    let mut leaders = BitSet::new(code.len());
    leaders.checked_insert(0);
    for (pc, instruction) in code.iter().enumerate() {
        let mut targets = Vec::new();
        quench_runtime::bytecode::for_each_instruction_successor(pc, *instruction, |next| {
            targets.push(next)
        });
        if targets != [pc + 1] {
            for next in targets.into_iter().filter(|next| *next < code.len()) {
                leaders.insert(next);
            }
        }
    }
    leaders
}

/// The block of each reached leader of the function, which the emitter enters by its pc.
fn entry_blocks(
    b: &mut FunctionBuilder<'_>,
    kinds: &FunctionKinds,
    leaders: &BitSet,
) -> Vec<Option<ir::Block>> {
    (0..leaders.len())
        .map(|pc| (kinds.states.reached(pc) && leaders.contains(pc)).then(|| b.create_block()))
        .collect()
}

/// The fields of `this` a store makes available to the reads after it, for a function whose `this` is an object and
/// whose handlers catch (`FieldCache::of`).
fn field_table(
    module: &Module<'_>,
    index: u32,
    kinds: &FunctionKinds,
    code: &[WideInstruction],
) -> super::field_cache::FieldCache {
    let this_object = matches!(kinds.this, Val::Object(_) | Val::Ref(_));
    let catches = !module
        .program
        .function(module.analysis.bodies.origin(index))
        .handlers
        .is_empty();
    super::field_cache::FieldCache::of(code, &kinds.states, this_object, catches)
}

/// The variables of a function: the sites of its growing arrays (`facts.grown`) and its innermost loops.
fn variables(module: &Module<'_>, code: &[WideInstruction]) -> Variables {
    let grown = module
        .analysis
        .facts
        .grown
        .iter()
        .map(|(site, _)| *site)
        .collect();
    Variables::new(
        module.pointer,
        grown,
        super::loop_access::innermost_loops(code),
    )
}

/// The scratch `after` gathers a transfer's calls and facts into, starting from the program's facts.
fn scratch(module: &Module<'_>) -> std::cell::RefCell<kinds::Out> {
    std::cell::RefCell::new(kinds::Out {
        calls: Vec::new(),
        facts: module.analysis.facts.clone(),
    })
}

/// Whether `kind` is `undefined` or `null` alone, which an `Optional` holds as its absent word
/// (`closed_code::ABSENT_INT32`), a `NumberOptional` as NaN.
pub(super) fn absent(kind: &Val) -> bool {
    matches!(kind, Val::Undefined | Val::Null | Val::Nullish(None))
}

/// Whether a slot of kind `have` takes `want`'s word at a join (`Emitter::conform`): a closure, or `null`, joined into
/// a closure set; `undefined` joined into an object kind; an absent value into an optional; a constant boolean into
/// a boolean; a string into a string value; any boxable kind into a dynamic word.
fn conformed(have: &Val, want: &Val) -> bool {
    have != want
        && (matches!(want, Val::Closures(..) | Val::Dynamic(..))
            || (*have == Val::Undefined && want.holds_undefined())
            || (want.may_be_absent() && absent(have))
            || matches!((have, want), (Val::Bool(_), Val::Boolean))
            || (*want == Val::Str && have.string()))
}
