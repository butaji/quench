//! The closed-world checker: it proves every function, field, construction and call once and
//! records the flat per-pc sites the lowering reads. Nothing here runs at program time.

mod calls;
mod fields;

use quench_runtime::bytecode::{FieldBase, FieldLookup, Op, ResidualProgram, WideInstruction};
use quench_runtime::compile::aot_facts::{AotFacts, HostOp};
use quench_runtime::staged::{Callee, DecodeContext, Invocation, Receiver};

use super::{
    ClassLayout, ConstructSite, FieldSite, FunctionPlan, Plan, UnsupportedReason, constant,
    contains,
};

/// Checks the whole program and returns its plan.
pub(super) fn check(
    program: &ResidualProgram,
    facts: &AotFacts,
    closure_globals: Vec<u32>,
) -> Result<Plan, UnsupportedReason> {
    let classes = vec![None; program.function_count()];
    let mut checker = Checker {
        program,
        facts,
        classes,
        functions: Vec::new(),
        globals: Vec::new(),
        shared_globals: Vec::new(),
        arena: false,
    };
    checker.run(&closure_globals)?;
    Ok(Plan {
        functions: checker.functions,
        globals: checker.globals,
        shared_globals: checker.shared_globals,
        closure_globals,
        arena: checker.arena,
    })
}

/// The checker's mutable tables, filled one function at a time.
struct Checker<'a> {
    program: &'a ResidualProgram,
    facts: &'a AotFacts,
    classes: Vec<Option<ClassLayout>>,
    functions: Vec<FunctionPlan>,
    globals: Vec<u32>,
    shared_globals: Vec<u32>,
    arena: bool,
}

/// A register's standalone representation.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Rep {
    Int,
    Handle,
    Closure,
    Unknown,
}

/// One bitset word and its mask.
const WORD_BITS: usize = u64::BITS as usize;
const WORD_MASK: usize = WORD_BITS - 1;

/// A bitset of register indices.
struct Registers(Vec<u64>);

impl Registers {
    fn new(count: u16) -> Self {
        Self(vec![0; (usize::from(count) + WORD_MASK) / WORD_BITS])
    }

    fn insert(&mut self, register: u16) -> bool {
        let bit = usize::from(register);
        let Some(word) = self.0.get_mut(bit / WORD_BITS) else {
            return false;
        };
        let mask = 1u64 << (bit % WORD_BITS);
        let added = *word & mask == 0;
        *word |= mask;
        added
    }

    fn contains(&self, register: u16) -> bool {
        let bit = usize::from(register);
        self.0
            .get(bit / WORD_BITS)
            .is_some_and(|word| word & (1u64 << (bit % WORD_BITS)) != 0)
    }
}

/// The per-pc sites one function's check proves.
struct Sites {
    fields: Vec<Option<FieldSite>>,
    constructs: Vec<Option<ConstructSite>>,
    calls: Vec<Option<u32>>,
    hosts: Vec<Option<HostOp>>,
}

impl Sites {
    fn new(len: usize) -> Self {
        Self {
            fields: vec![None; len],
            constructs: vec![None; len],
            calls: vec![None; len],
            hosts: vec![None; len],
        }
    }
}

impl Checker<'_> {
    /// Checks every function, then sorts and closes the global sets.
    fn run(&mut self, closure_globals: &[u32]) -> Result<(), UnsupportedReason> {
        for id in 0..self.program.function_count() as u32 {
            let (params, registers, len) = shape(self.program, id);
            let dead = self.dead_registers(id, registers);
            let mut reps = vec![Rep::Unknown; usize::from(registers)];
            let sites = self.check_function(id, len, &dead, closure_globals, &mut reps)?;
            let reset = self.allocates(id);
            if reset && self.escapes(id) {
                return Err(UnsupportedReason::Escaping { function: id });
            }
            self.functions.push(FunctionPlan {
                params,
                registers,
                reset,
                fields: sites.fields,
                constructs: sites.constructs,
                calls: sites.calls,
                hosts: sites.hosts,
            });
        }
        self.close_globals();
        Ok(())
    }

    /// Sorts the atom sets and keeps only globals the program actually names.
    fn close_globals(&mut self) {
        self.globals.sort_unstable();
        self.globals.dedup();
        for id in 1..self.program.function_count() {
            for instruction in self.program.function(id).instructions() {
                if matches!(instruction.op(), Op::LoadName | Op::StoreName) {
                    self.shared_globals.push(instruction.atom_index());
                }
            }
        }
        self.shared_globals.sort_unstable();
        self.shared_globals.dedup();
        self.shared_globals
            .retain(|atom| contains(&self.globals, *atom));
    }

    /// The registers a host object, closure or callee leaves value-less in this function.
    fn dead_registers(&self, id: u32, registers: u16) -> Registers {
        let function = self.program.function(id as usize);
        let mut dead = Registers::new(registers);
        for instruction in function.instructions() {
            if matches!(instruction.op(), Op::LoadNameCall | Op::MakeClosure) {
                dead.insert(instruction.a());
            }
            let Some(invocation) = Invocation::of(instruction, DecodeContext::of(self.program))
            else {
                continue;
            };
            if let Callee::Register(callee) = invocation.callee {
                dead.insert(callee);
                if let Receiver::Register(receiver) = invocation.receiver {
                    dead.insert(receiver);
                }
            }
        }
        self.dead_field_bases(function, &mut dead);
        dead
    }

    /// The bases of a dead member read (`console.log`'s `console`) are dead too.
    fn dead_field_bases(
        &self,
        function: &quench_runtime::bytecode::Function,
        dead: &mut Registers,
    ) {
        loop {
            let mut changed = false;
            for instruction in function.instructions() {
                if instruction.op() != Op::GetField || !dead.contains(instruction.a()) {
                    continue;
                }
                if let Some(base) =
                    field_base(self.program, instruction).and_then(|base| base.register_index())
                {
                    changed |= dead.insert(base);
                }
            }
            if !changed {
                break;
            }
        }
    }

    /// Checks one function's instructions, filling its field, construction and call sites.
    fn check_function(
        &mut self,
        id: u32,
        len: usize,
        dead: &Registers,
        closures: &[u32],
        reps: &mut [Rep],
    ) -> Result<Sites, UnsupportedReason> {
        let mut sites = Sites::new(len);
        let program = self.program;
        for (pc, instruction) in program.function(id as usize).instructions().enumerate() {
            self.check_instruction(id, pc as u32, instruction, dead, closures, reps, &mut sites)?;
        }
        Ok(sites)
    }

    /// Checks one instruction and records its effect on the register representations.
    fn check_instruction(
        &mut self,
        id: u32,
        pc: u32,
        ins: WideInstruction,
        dead: &Registers,
        closures: &[u32],
        reps: &mut [Rep],
        sites: &mut Sites,
    ) -> Result<(), UnsupportedReason> {
        match ins.op() {
            Op::LoadConst
            | Op::LoadName
            | Op::StoreName
            | Op::LoadNameCall
            | Op::MakeClosure
            | Op::LoadCapture
            | Op::Move
            | Op::LoadThis => self.check_value(id, pc, ins, dead, closures, reps),
            Op::GetField | Op::SetField | Op::SetThisField => {
                self.check_field(id, pc, ins, dead, reps, sites)
            }
            Op::Binary => {
                self.check_binary(id, pc, ins)?;
                set(reps, ins.a(), Rep::Int);
                Ok(())
            }
            Op::JumpBinaryFalse => self.check_comparison(id, pc, ins),
            Op::Jump | Op::JumpFalse | Op::JumpTrue | Op::Return => Ok(()),
            Op::Call | Op::Construct => self.check_invocation(id, pc, ins, reps, sites),
            _ => Err(UnsupportedReason::Op {
                function: id,
                pc,
                op: "an unsupported opcode",
            }),
        }
    }

    fn check_value(
        &mut self,
        id: u32,
        pc: u32,
        ins: WideInstruction,
        dead: &Registers,
        closures: &[u32],
        reps: &mut [Rep],
    ) -> Result<(), UnsupportedReason> {
        match ins.op() {
            Op::LoadConst => self.check_constant(id, pc, ins, reps)?,
            Op::LoadName => self.load_name(id, pc, ins, dead, closures, reps)?,
            Op::StoreName => self.store_name(id, pc, ins, dead, closures)?,
            Op::LoadNameCall => set(reps, ins.a(), Rep::Int),
            Op::MakeClosure | Op::LoadCapture => {
                if !dead.contains(ins.a()) {
                    return Err(UnsupportedReason::Source {
                        function: id,
                        pc,
                        what: "a closure value used as data",
                    });
                }
                set(reps, ins.a(), Rep::Closure);
            }
            Op::Move => {
                let value = rep(reps, ins.b());
                set(reps, ins.a(), value);
            }
            Op::LoadThis => set(reps, ins.a(), Rep::Handle),
            _ => {}
        }
        Ok(())
    }

    fn check_constant(
        &self,
        id: u32,
        pc: u32,
        ins: WideInstruction,
        reps: &mut [Rep],
    ) -> Result<(), UnsupportedReason> {
        constant(self.program, ins.constant_index() as u32).ok_or(UnsupportedReason::Source {
            function: id,
            pc,
            what: "a non-int32 constant",
        })?;
        set(reps, ins.a(), Rep::Int);
        Ok(())
    }
}

/// The signature and instruction count of one function.
fn shape(program: &ResidualProgram, id: u32) -> (u16, u16, usize) {
    let function = program.function(id as usize);
    (
        function.params,
        function.registers,
        function.instructions().count(),
    )
}

fn set(reps: &mut [Rep], register: u16, value: Rep) {
    if let Some(slot) = reps.get_mut(usize::from(register)) {
        *slot = value;
    }
}

fn rep(reps: &[Rep], register: u16) -> Rep {
    reps.get(usize::from(register))
        .copied()
        .unwrap_or(Rep::Unknown)
}

fn field_base(program: &ResidualProgram, instruction: WideInstruction) -> Option<FieldBase> {
    match instruction.field_lookup()? {
        FieldLookup::Atom { base, .. } => Some(base),
        FieldLookup::Site(index) => program.field_sites.get(index).map(|site| site.base),
    }
}

impl Checker<'_> {
    fn load_name(
        &mut self,
        id: u32,
        pc: u32,
        ins: WideInstruction,
        dead: &Registers,
        closures: &[u32],
        reps: &mut [Rep],
    ) -> Result<(), UnsupportedReason> {
        let atom = ins.atom_index();
        if contains(closures, atom) {
            if !dead.contains(ins.a()) {
                return Err(UnsupportedReason::Source {
                    function: id,
                    pc,
                    what: "a function value used as data",
                });
            }
            set(reps, ins.a(), Rep::Closure);
        } else if dead.contains(ins.a()) {
            set(reps, ins.a(), Rep::Closure);
        } else {
            self.globals.push(atom);
            set(reps, ins.a(), Rep::Int);
        }
        Ok(())
    }

    fn store_name(
        &mut self,
        id: u32,
        pc: u32,
        ins: WideInstruction,
        dead: &Registers,
        closures: &[u32],
    ) -> Result<(), UnsupportedReason> {
        let atom = ins.atom_index();
        if contains(closures, atom) {
            if !dead.contains(ins.a()) {
                return Err(UnsupportedReason::Source {
                    function: id,
                    pc,
                    what: "a closure stored as data",
                });
            }
            return Ok(());
        }
        self.globals.push(atom);
        Ok(())
    }

    fn check_binary(
        &self,
        id: u32,
        pc: u32,
        ins: WideInstruction,
    ) -> Result<(), UnsupportedReason> {
        use quench_runtime::vm::operations::binary_operator as op;
        let allowed = matches!(
            ins.imm(),
            op::Equality
                | op::Inequality
                | op::StrictEquality
                | op::StrictInequality
                | op::LessThan
                | op::LessEqualThan
                | op::GreaterThan
                | op::GreaterEqualThan
                | op::Addition
                | op::Subtraction
                | op::Multiplication
                | op::Remainder
                | op::ShiftLeft
                | op::ShiftRight
                | op::ShiftRightZeroFill
                | op::BitwiseOR
                | op::BitwiseXOR
                | op::BitwiseAnd
        );
        if allowed {
            Ok(())
        } else {
            Err(UnsupportedReason::Op {
                function: id,
                pc,
                op: "a non-int32 Binary",
            })
        }
    }

    fn check_comparison(
        &self,
        id: u32,
        pc: u32,
        ins: WideInstruction,
    ) -> Result<(), UnsupportedReason> {
        if ins.binary_operator_field()
            <= quench_runtime::vm::operations::binary_operator::GreaterEqualThan
        {
            Ok(())
        } else {
            Err(UnsupportedReason::Op {
                function: id,
                pc,
                op: "a non-comparison JumpBinaryFalse",
            })
        }
    }
}
