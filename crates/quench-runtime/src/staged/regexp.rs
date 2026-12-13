//! Native code for a regexp program over an ASCII subject, written over the shared machine
//! traits (`staged::machine`): one block per instruction, its row (`quench_regexp`'s
//! `machine::step`) specialized to it, and backtracking as a pop of the native stack and a jump
//! table to the frame's resume block. It runs the steps of `Program::run` exactly; the
//! interpreter stays the one source of meaning, and a program or search the code cannot finish
//! keeps it. Any projection that has the shared machine traits instantiates it
//! (`emit_search`).
use super::machine::Staged;
use super::machine::{Binary, Lane, MachineAccess, MachineFlow, MachineVariables, Relation, Unary};
use quench_bjit::regexp::{
    RESUME_CHOICE, RESUME_GREEDY, RESUME_GREEDY_BACK, RESUME_LAZY, RESUME_LAZY_BACK,
    RESUME_LOOK_FAIL,
};
use quench_regexp::backtrack::matcher::{
    Admission, admits, ascii_units_are_words, assertion_holds, takes_unit, word_assertion_given,
};
use quench_regexp::backtrack::native::{
    NATIVE_FAIL, NATIVE_FRAME_WORDS, NATIVE_OVERFLOW, NativePlan, NativeRestarts,
};
use quench_regexp::backtrack::{Inst, UnitTest};
use smallvec::SmallVec;
use tables::PcTables;

mod look;
mod machine;
mod repeats;
mod stage;
mod tables;

/// The jump-table targets and resume blocks kept inline on the stack; a larger program spills.
const INLINE_RESUMES: usize = 8;
const WORD: i32 = std::mem::size_of::<usize>() as i32;
const FRAME_BYTES: i64 = (NATIVE_FRAME_WORDS * std::mem::size_of::<usize>()) as i64;
/// Frame ids below `FIRST_RESUME` are the frames the backtrack block handles itself.
const RESTORE: i64 = 0;
const BARRIER: i64 = 1;
const FIRST_RESUME: i64 = 2;
/// The words of a frame after its id: two operands.
const FIRST_OPERAND: i32 = WORD;
const SECOND_OPERAND: i32 = 2 * WORD;
/// The parameters of a native search (`NativeFn`).
pub const PARAMETERS: usize = 8;
/// An address of register `n` is `n << REGISTER_SHIFT` bytes on.
const REGISTER_SHIFT: i64 = 3;

/// How a resume frame continues: the frame's id names one of these.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Resume {
    /// A choice point at an instruction, with the position in the frame's last word.
    Choice(u32),
    /// A greedy repeat that gives back a unit, floor and position in the frame.
    Greedy(u32),
    /// A lazy repeat that takes a unit, ceiling and position in the frame.
    Lazy(u32),
    /// A backward greedy repeat that gives back a unit, ceiling and position in the frame.
    GreedyBack(u32),
    /// A backward lazy repeat that takes a unit, floor and position in the frame.
    LazyBack(u32),
    /// The mark of the lookahead at this pc, its position in the frame's first word: the
    /// backtrack reached it, so the body found no match.
    LookFail(u32),
}

impl Resume {
    /// The resume's kind code (`quench_bjit::regexp`'s `RESUME_*`) and its pc.
    fn kind_and_pc(self) -> (u8, u32) {
        match self {
            Resume::Choice(pc) => (RESUME_CHOICE, pc),
            Resume::Greedy(pc) => (RESUME_GREEDY, pc),
            Resume::Lazy(pc) => (RESUME_LAZY, pc),
            Resume::GreedyBack(pc) => (RESUME_GREEDY_BACK, pc),
            Resume::LazyBack(pc) => (RESUME_LAZY_BACK, pc),
            Resume::LookFail(pc) => (RESUME_LOOK_FAIL, pc),
        }
    }
}

/// What the emitter is written over: a machine with memory, blocks and mutable locals. Every
/// machine that has them is one (`emit_machine` gives the function builder all three).
pub trait RegexpMachine: MachineAccess + MachineFlow + MachineVariables {}

impl<M: MachineAccess + MachineFlow + MachineVariables> RegexpMachine for M {}

struct Emit<'a, M: RegexpMachine> {
    b: &'a mut M,
    /// The flags every access carries: the function's trusted memory.
    flags: M::Flags,
    plan: &'a NativePlan,
    bytes: M::Word,
    length: M::Word,
    registers: M::Word,
    stack_end: M::Word,
    /// The last start a search that moves on by itself tries, and where it writes the start
    /// of its match (`NativeFn`).
    last: M::Word,
    found: M::Word,
    position: M::Variable,
    top: M::Variable,
    /// The start of the run, for a search that moves on by itself.
    start: M::Variable,
    /// The per-pc tables of the program (`PcTables`).
    tables: PcTables<M>,
    backtrack: M::Block,
    overflow: M::Block,
    resumes: SmallVec<[(Resume, M::Block); INLINE_RESUMES]>,
}

/// The native search of `plan` built into `machine`, from the entry block `entry` that holds
/// the search's `PARAMETERS` (`NativeFn`), every access carrying `flags`. The caller's driver
/// (the shared builder start) seals and finalizes it.
pub fn emit_search<M: RegexpMachine>(
    plan: &NativePlan,
    machine: &mut M,
    flags: M::Flags,
    entry: M::Block,
    parameters: [M::Word; PARAMETERS],
) {
    let mut emit = Emit::start(plan, machine, flags, entry, parameters);
    for (pc, inst) in plan.insts.iter().enumerate() {
        emit.b.enter_open(Staged::WITNESS, emit.tables.instructions[pc]);
        emit.instruction(pc as u32, *inst);
    }
    emit.finish();
}

impl<'a, M: RegexpMachine> Emit<'a, M> {
    fn start(
        plan: &'a NativePlan,
        b: &'a mut M,
        flags: M::Flags,
        entry: M::Block,
        parameters: [M::Word; PARAMETERS],
    ) -> Self {
        let [
            bytes,
            length,
            position_in,
            registers,
            stack,
            stack_end,
            last,
            found,
        ] = parameters;
        let (position, top, start) = Self::enter_cursors(b, entry, position_in, stack);
        let tables = PcTables::new(plan, b);
        Self {
            flags,
            plan,
            bytes,
            length,
            registers,
            stack_end,
            last,
            found,
            position,
            top,
            start,
            tables,
            backtrack: b.new_block(Staged::WITNESS),
            overflow: b.new_block(Staged::WITNESS),
            resumes: SmallVec::new(),
            b,
        }
        .enter_search()
    }

    /// Enters `entry`, where the cursors of a search are defined: the position, the stack top and
    /// the start of the run.
    fn enter_cursors(
        b: &mut M,
        entry: M::Block,
        position_in: M::Word,
        stack: M::Word,
    ) -> (M::Variable, M::Variable, M::Variable) {
        b.enter_open(Staged::WITNESS, entry);
        let (position, top, start) = (
            b.declare_variable(Staged::WITNESS, Lane::I64),
            b.declare_variable(Staged::WITNESS, Lane::I64),
            b.declare_variable(Staged::WITNESS, Lane::I64),
        );
        b.define_variable(Staged::WITNESS, position, position_in);
        b.define_variable(Staged::WITNESS, top, stack);
        // A search that moves on by itself has no entry offset (`Program::native_restarts`).
        b.define_variable(Staged::WITNESS, start, position_in);
        (position, top, start)
    }

    /// Pushes the barrier that ends the search's first run, then enters the first instruction.
    fn enter_search(mut self) -> Self {
        let barrier = self.constant(BARRIER);
        let zero = self.constant(0);
        self.push_frame(barrier, zero, zero);
        self.b
            .goto(Staged::WITNESS, self.tables.instructions[self.plan.entry as usize], &[]);
        self
    }

    fn constant(&mut self, value: i64) -> M::Word {
        self.b.raw_const(Staged::WITNESS, Lane::I64, value)
    }

    fn position(&mut self) -> M::Word {
        self.b.read_variable(Staged::WITNESS, self.position)
    }

    fn set_position(&mut self, value: M::Word) {
        self.b.define_variable(Staged::WITNESS, self.position, value);
    }

    fn top(&mut self) -> M::Word {
        self.b.read_variable(Staged::WITNESS, self.top)
    }

    fn next(&mut self, pc: u32) {
        self.b.goto(Staged::WITNESS, self.tables.instructions[pc as usize + 1], &[]);
    }

    fn goto(&mut self, pc: u32) {
        self.b.goto(Staged::WITNESS, self.tables.instructions[pc as usize], &[]);
    }

    fn fail(&mut self) {
        self.b.goto(Staged::WITNESS, self.backtrack, &[]);
    }

    /// Branches to `then` when `condition` holds, else `otherwise`.
    fn branch(&mut self, condition: M::Word, then: M::Block, otherwise: M::Block) {
        self.b.branch_if(Staged::WITNESS, condition, (then, &[]), (otherwise, &[]));
    }

    fn compare(&mut self, relation: Relation, left: M::Word, right: M::Word) -> M::Word {
        self.b.raw_compare(Staged::WITNESS, relation, left, right)
    }

    fn compare_constant(&mut self, relation: Relation, value: M::Word, constant: i64) -> M::Word {
        self.b.raw_compare_imm(Staged::WITNESS, relation, value, constant)
    }

    fn register(&mut self, index: u32) -> M::Word {
        self.b
            .raw_load(Staged::WITNESS, Lane::I64, self.flags, self.registers, index as i32 * WORD)
    }

    fn store_register(&mut self, index: u32, value: M::Word) {
        self.b.raw_store(Staged::WITNESS,
            Lane::I64,
            self.flags,
            (value, false),
            self.registers,
            index as i32 * WORD,
        );
    }

    /// Pushes a frame `(id, first, second)`, returning from the search at once where the
    /// stack is full.
    fn push_frame(&mut self, id: M::Word, first: M::Word, second: M::Word) {
        let top = self.top();
        let after = self.b.raw_binary_imm(Staged::WITNESS, Binary::Add, top, FRAME_BYTES);
        let fits = self.compare(Relation::UnsignedLessEqual, after, self.stack_end);
        let stored = self.b.new_block(Staged::WITNESS);
        self.branch(fits, stored, self.overflow);
        self.b.enter_open(Staged::WITNESS, stored);
        let flags = self.flags;
        self.b.raw_store(Staged::WITNESS, Lane::I64, flags, (id, false), top, 0);
        self.b
            .raw_store(Staged::WITNESS, Lane::I64, flags, (first, false), top, FIRST_OPERAND);
        self.b
            .raw_store(Staged::WITNESS, Lane::I64, flags, (second, false), top, SECOND_OPERAND);
        self.b.define_variable(Staged::WITNESS, self.top, after);
    }

    fn push_resume(&mut self, resume: Resume, first: M::Word, second: M::Word) {
        let id = self.resume_id(resume);
        let id = self.constant(id);
        self.push_frame(id, first, second);
    }

    /// The id of a resume, with its block, made once.
    fn resume_id(&mut self, resume: Resume) -> i64 {
        let slot = self.resume_slot(resume);
        let index = match self.tables.resume_slots[slot] {
            Some(index) => index,
            None => {
                let block = self.b.new_block(Staged::WITNESS);
                self.resumes.push((resume, block));
                let index = self.resumes.len() - 1;
                self.tables.resume_slots[slot] = Some(index);
                index
            }
        };
        FIRST_RESUME + index as i64
    }

    /// The resume's slot in `resume_slots`: its kind's run of slots, then its pc within it.
    fn resume_slot(&self, resume: Resume) -> usize {
        let (kind, pc) = resume.kind_and_pc();
        usize::from(kind) * self.plan.insts.len() + pc as usize
    }

    /// The backtrack block: pops a frame and goes where its id says; then each resume block.
    fn finish(&mut self) {
        let overflow = self.overflow;
        self.b.enter_open(Staged::WITNESS, overflow);
        let overflowed = self.constant(NATIVE_OVERFLOW as i64);
        self.b.leave(Staged::WITNESS, &[overflowed]);
        let (restore, barrier) = (self.b.new_block(Staged::WITNESS), self.b.new_block(Staged::WITNESS));
        self.b.enter_open(Staged::WITNESS, self.backtrack);
        let top = self.top();
        let top = self.b.raw_binary_imm(Staged::WITNESS, Binary::Add, top, -FRAME_BYTES);
        self.b.define_variable(Staged::WITNESS, self.top, top);
        let id = self.b.raw_load(Staged::WITNESS, Lane::I64, self.flags, top, 0);
        self.dispatch(id, restore, barrier);
        self.b.enter_open(Staged::WITNESS, restore);
        self.restore_frame(top);
        self.b.enter_open(Staged::WITNESS, barrier);
        self.restart();
        // The resume blocks stay listed: a resume pushes frames of its own kind, which name
        // their ids from the list (`resume_id`), so it never grows here.
        let listed = self.resumes.len();
        for index in 0..listed {
            let (resume, block) = self.resumes[index];
            self.b.enter_open(Staged::WITNESS, block);
            self.resume(resume);
        }
        debug_assert_eq!(self.resumes.len(), listed, "no resume made another");
    }

    /// The barrier: the run from this start failed. The caller finds the next start, or the
    /// code moves to the next position past it that the start set admits (`Program::next_start`)
    /// and runs from there, failing past `last`.
    fn restart(&mut self) {
        let admission = match self.plan.restarts {
            NativeRestarts::Caller => None,
            NativeRestarts::Every => Some(None),
            NativeRestarts::Admitted(admission) => Some(Some(admission)),
        };
        let Some(admission) = admission else {
            let failed = self.constant(NATIVE_FAIL as i64);
            self.b.leave(Staged::WITNESS, &[failed]);
            return;
        };
        let (next, exhausted, run) = (self.b.new_block(Staged::WITNESS), self.b.new_block(Staged::WITNESS), self.b.new_block(Staged::WITNESS));
        if let Some(test) = self.plan.restart_skip {
            self.skip_taken_units(test);
        }
        self.b.goto(Staged::WITNESS, next, &[]);
        self.b.enter_open(Staged::WITNESS, next);
        let start = self.b.read_variable(Staged::WITNESS, self.start);
        let start = self.b.raw_binary_imm(Staged::WITNESS, Binary::Add, start, 1);
        self.b.define_variable(Staged::WITNESS, self.start, start);
        let past = self.compare(Relation::UnsignedGreater, start, self.last);
        let candidate = self.b.new_block(Staged::WITNESS);
        self.branch(past, exhausted, candidate);
        self.b.enter_open(Staged::WITNESS, candidate);
        match admission {
            None => self.b.goto(Staged::WITNESS, run, &[]),
            Some(admission) => {
                let admitted = admits(self, admission, start);
                self.branch(admitted, run, next);
            }
        }
        self.b.enter_open(Staged::WITNESS, exhausted);
        let failed = self.constant(NATIVE_FAIL as i64);
        self.b.leave(Staged::WITNESS, &[failed]);
        self.b.enter_open(Staged::WITNESS, run);
        self.run_from_start(admission, next);
    }

    /// Runs from the restart's start, `admission` having admitted it: past its leading
    /// assertions, which fail on to `next` with no frame of their own to undo, and above a
    /// new barrier.
    fn run_from_start(&mut self, admission: Option<Admission<UnitTest>>, next: M::Block) {
        let start = self.b.read_variable(Staged::WITNESS, self.start);
        // The start set may say whether the unit at the start is a word unit, which leaves
        // `\b` and `\B` only the unit before it to read.
        let word = match admission {
            Some(Admission {
                units: UnitTest::Set(set),
                at_end,
                ..
            }) => ascii_units_are_words(self.plan.masks[set as usize])
                .filter(|word| !(*word && at_end)),
            _ => None,
        };
        let mut entry = self.plan.entry;
        while let Some(Inst::Assert(test)) = self.plan.insts.get(entry as usize) {
            let given = word.and_then(|word| word_assertion_given(self, *test, start, word));
            let holds = given.unwrap_or_else(|| assertion_holds(self, *test, start));
            let held = self.b.new_block(Staged::WITNESS);
            self.branch(holds, held, next);
            self.b.enter_open(Staged::WITNESS, held);
            entry += 1;
        }
        self.b
            .raw_store(Staged::WITNESS, Lane::I64, self.flags, (start, false), self.found, 0);
        self.set_position(start);
        let barrier = self.constant(BARRIER);
        let zero = self.constant(0);
        self.push_frame(barrier, zero, zero);
        self.goto(entry);
    }

    /// Moves the failed start to the end of the units its leading atomic repeat took
    /// (`Program::next_candidate`), whose next position the restart tries.
    fn skip_taken_units(&mut self, test: UnitTest) {
        let (scan, step, done) = (self.b.new_block(Staged::WITNESS), self.b.new_block(Staged::WITNESS), self.b.new_block(Staged::WITNESS));
        self.b.goto(Staged::WITNESS, scan, &[]);
        self.b.enter_open(Staged::WITNESS, scan);
        let at = self.b.read_variable(Staged::WITNESS, self.start);
        let takes = takes_unit(self, test, at);
        self.branch(takes, step, done);
        self.b.enter_open(Staged::WITNESS, step);
        let after = self.b.raw_binary_imm(Staged::WITNESS, Binary::Add, at, 1);
        self.b.define_variable(Staged::WITNESS, self.start, after);
        self.b.goto(Staged::WITNESS, scan, &[]);
        self.b.enter_open(Staged::WITNESS, done);
    }

    /// Jumps by `id` to the restore block, the barrier block or a resume block.
    fn dispatch(&mut self, id: M::Word, restore: M::Block, barrier: M::Block) {
        let mut targets = SmallVec::<[M::Block; INLINE_RESUMES]>::new();
        targets.extend([restore, barrier]);
        targets.extend(self.resumes.iter().map(|(_, block)| *block));
        // No frame has another id; the search is given back to the interpreter if one did.
        let table = self.b.jump_table(Staged::WITNESS, &targets, (self.overflow, &[]));
        let selector = self.b.raw_unary(Staged::WITNESS, Unary::Narrow(Lane::I32), id);
        self.b.dispatch(Staged::WITNESS, selector, table);
    }

    /// A restore frame: its register gets its old value back, and the backtrack goes on.
    fn restore_frame(&mut self, frame: M::Word) {
        self.write_back(frame);
        self.fail();
    }

    /// The register a restore entry at `frame` names gets its old value back.
    fn write_back(&mut self, frame: M::Word) {
        let flags = self.flags;
        let register = self.b.raw_load(Staged::WITNESS, Lane::I64, flags, frame, FIRST_OPERAND);
        let value = self.b.raw_load(Staged::WITNESS, Lane::I64, flags, frame, SECOND_OPERAND);
        let offset = self
            .b
            .raw_binary_imm(Staged::WITNESS, Binary::ShiftLeft, register, REGISTER_SHIFT);
        let address = self.b.raw_binary(Staged::WITNESS, Binary::Add, self.registers, offset);
        self.b
            .raw_store(Staged::WITNESS, Lane::I64, flags, (value, false), address, 0);
    }
}
