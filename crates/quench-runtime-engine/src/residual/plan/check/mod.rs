//! The closed-world checker: it proves every function, field, construction and call once and
//! records the flat per-pc sites the lowering reads. Nothing here runs at program time.

mod calls;

use quench_runtime::bytecode::{Constant, FieldLookup, Op, ResidualProgram, WideInstruction};
use quench_runtime::compile::aot_facts::AotFacts;

use super::{ALIGN, FIRST_FIELD_WORD, WORD_BYTES};
use super::{ConstructSite, FunctionPlan, HostSite, Plan, UnsupportedReason, contains};

/// Checks the whole program and returns its plan.
pub(super) fn check(program: &ResidualProgram, facts: &AotFacts, closure_globals: Vec<u32>) -> Result<Plan, UnsupportedReason> {
    let fields = field_layout(program);
    let fields_len = fields.len() as u32;
    let object_bytes = align(FIRST_FIELD_WORD + WORD_BYTES * fields_len);
    let env_slots = env_slots(program);
    let mut checker = Checker { program, facts, fields, current_registers: 0, functions: Vec::new(), globals: Vec::new(), shared_globals: Vec::new(), env_reps: vec![Rep::Unknown; env_slots as usize], arena: false };
    checker.run(&closure_globals, object_bytes)?;
    Ok(Plan { functions: checker.functions, globals: checker.globals, shared_globals: checker.shared_globals, closure_globals, field_slots: checker.fields, object_bytes, env_slots, env_atoms: super::env_atoms(program), arena: true })
}

fn align(bytes: u32) -> u32 {
    (bytes + ALIGN - 1) & !(ALIGN - 1)
}

/// Every field atom and its word slot: `length` owns slot 1, then each other atom a slot from 2.
fn field_layout(program: &ResidualProgram) -> Vec<(u32, u32)> {
    let mut atoms = Vec::new();
    for id in 0..program.function_count() {
        for instruction in program.function(id).instructions() {
            collect_field_atoms(program, instruction, &mut atoms);
        }
    }
    atoms.sort_unstable();
    atoms.dedup();
    let length = atoms.iter().copied().find(|atom| program.atoms.get(*atom as usize) == Some("length"));
    let mut fields = Vec::with_capacity(atoms.len());
    if let Some(atom) = length {
        atoms.retain(|candidate| *candidate != atom);
        fields.push((atom, 1));
    }
    let first = FIRST_FIELD_WORD / WORD_BYTES;
    for (index, atom) in atoms.iter().enumerate() {
        fields.push((*atom, first + index as u32));
    }
    fields.sort_unstable_by_key(|(atom, _)| *atom);
    fields
}

fn collect_field_atoms(program: &ResidualProgram, instruction: WideInstruction, atoms: &mut Vec<u32>) {
    if !matches!(instruction.op(), Op::GetField | Op::SetField | Op::SetThisField | Op::DefineField) {
        return;
    }
    match instruction.op() {
        Op::GetField => match instruction.field_lookup() {
            Some(FieldLookup::Atom { atom, .. }) => {
                atoms.push(atom);
            }
            Some(FieldLookup::Site(index)) => {
                if let Some(site) = program.field_sites.get(index) {
                    atoms.push(site.first.0);
                    if let Some((atom, _)) = site.second {
                        atoms.push(atom);
                    }
                }
            }
            None => {}
        },
        _ => {
            atoms.push(instruction.atom_index());
        }
    }
}

/// The largest environment slot a capture or env-local instruction names.
fn env_slots(program: &ResidualProgram) -> u32 {
    let mut slots = 0;
    for id in 0..program.function_count() {
        for instruction in program.function(id).instructions() {
            let slot = match instruction.op() {
                Op::LoadCapture | Op::StoreCapture => Some(u32::from(instruction.capture_slot())),
                Op::LoadEnvLocal | Op::StoreEnvLocal => Some(instruction.local_slot() as u32),
                _ => None,
            };
            if let Some(slot) = slot {
                slots = slots.max(slot + 1);
            }
        }
    }
    slots
}

fn field_atom(program: &ResidualProgram, instruction: WideInstruction) -> Option<u32> {
    match instruction.op() {
        Op::GetField => match instruction.field_lookup()? {
            FieldLookup::Atom { atom, .. } => Some(atom),
            FieldLookup::Site(index) => {
                let site = program.field_sites.get(index)?;
                Some(site.second.map_or(site.first.0, |(atom, _)| atom))
            }
        },
        _ => Some(instruction.atom_index()),
    }
}

/// The checker's mutable tables, filled one function at a time.
struct Checker<'a> {
    program: &'a ResidualProgram,
    facts: &'a AotFacts,
    fields: Vec<(u32, u32)>,
    current_registers: u16,
    functions: Vec<FunctionPlan>,
    globals: Vec<u32>,
    shared_globals: Vec<u32>,
    env_reps: Vec<Rep>,
    arena: bool,
}

/// A register's standalone representation, for the print choice and the arena-escape proof.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Rep {
    Int,
    String,
    /// An object this function allocated, in its own arena region.
    Allocated,
    /// A handle that arrived from a caller, a global or a field.
    Incoming,
    /// A function object.
    Function,
    Unknown,
}

/// What checking one function changes besides its sites.
#[derive(Default)]
struct State {
    allocates: bool,
    escapes: bool,
}

/// The per-pc sites one function's check proves.
struct Sites {
    constructs: Vec<Option<ConstructSite>>,
    calls: Vec<Option<super::CallSite>>,
    hosts: Vec<Option<HostSite>>,
}

impl Sites {
    fn new(len: usize) -> Self {
        Self { constructs: vec![None; len], calls: vec![None; len], hosts: vec![None; len] }
    }
}

impl Checker<'_> {
    fn run(&mut self, closures: &[u32], object_bytes: u32) -> Result<(), UnsupportedReason> {
        let mut allocates = Vec::new();
        let mut escapes = Vec::new();
        for id in 0..self.program.function_count() as u32 {
            let (params, registers, locals, len) = shape(self.program, id);
            self.current_registers = registers;
            let mut reps = vec![Rep::Incoming; usize::from(registers + locals)];
            let mut state = State::default();
            let sites = self.check_function(id, len, closures, &mut reps, &mut state, object_bytes)?;
            allocates.push(state.allocates);
            escapes.push(state.escapes);
            self.functions.push(FunctionPlan { params, registers, locals, reset: false, constructs: sites.constructs, calls: sites.calls, hosts: sites.hosts });
        }
        self.mark_regions(&allocates, &escapes);
        self.close_globals();
        Ok(())
    }

    /// A reset region is an allocating function no other allocating function calls (the entry is
    /// outside every region): its allocations cannot outlive its return, so one cursor restore frees them.
    fn mark_regions(&mut self, allocates: &[bool], escapes: &[bool]) {
        let callers = self.callers();
        for (id, function) in self.functions.iter_mut().enumerate() {
            let assigned = callers[id].iter().any(|caller| *caller != 0 && allocates[*caller as usize]);
            function.reset = id != 0 && allocates[id] && !escapes[id] && !assigned;
        }
    }

    fn callers(&self) -> Vec<Vec<u32>> {
        let mut callers = vec![Vec::new(); self.functions.len()];
        for (caller, function) in self.functions.iter().enumerate() {
            for site in function.calls.iter().flatten() {
                if let Some(target) = site.target {
                    callers[target as usize].push(caller as u32);
                }
                for target in &site.set {
                    callers[*target as usize].push(caller as u32);
                }
            }
            for site in function.constructs.iter().flatten() {
                if let Some(class) = site.class {
                    callers[class as usize].push(caller as u32);
                }
            }
        }
        callers
    }

    fn close_globals(&mut self) {
        self.globals.sort_unstable();
        self.globals.dedup();
        for id in 1..self.program.function_count() {
            for instruction in self.program.function(id).instructions() {
                if matches!(instruction.op(), Op::LoadName | Op::StoreName) {
                    self.shared_globals.push(instruction.atom_index());
                }
                if matches!(instruction.op(), Op::LoadCapture | Op::StoreCapture | Op::LoadEnvLocal | Op::StoreEnvLocal) {
                    let slot = if matches!(instruction.op(), Op::LoadCapture | Op::StoreCapture) { u32::from(instruction.capture_slot()) } else { instruction.local_slot() as u32 };
                    if let Some(atom) = self.program.function(0).local_atoms.get(slot as usize) {
                        self.shared_globals.push(*atom);
                    }
                }
            }
        }
        self.shared_globals.sort_unstable();
        self.shared_globals.dedup();
        self.shared_globals.retain(|atom| contains(&self.globals, *atom));
    }

    fn check_function(&mut self, id: u32, len: usize, closures: &[u32], reps: &mut [Rep], state: &mut State, object_bytes: u32) -> Result<Sites, UnsupportedReason> {
        let mut sites = Sites::new(len);
        let program = self.program;
        for (pc, instruction) in program.function(id as usize).instructions().enumerate() {
            self.check_instruction(id, pc as u32, instruction, closures, reps, &mut sites, state, object_bytes)?;
        }
        Ok(sites)
    }

    fn check_instruction(&mut self, id: u32, pc: u32, ins: WideInstruction, closures: &[u32], reps: &mut [Rep], sites: &mut Sites, state: &mut State, _object_bytes: u32) -> Result<(), UnsupportedReason> {
        if self.check_read(id, pc, ins, closures, reps, state)? {
            return Ok(());
        }
        if self.check_env(id, pc, ins, reps, state)? {
            return Ok(());
        }
        if self.check_memory(id, pc, ins, reps, sites, state)? {
            return Ok(());
        }
        if self.check_control(id, pc, ins, reps, sites, state)? {
            return Ok(());
        }
        Err(UnsupportedReason::Op { function: id, pc, op: "an unsupported opcode" })
    }

    fn check_read(&mut self, id: u32, pc: u32, ins: WideInstruction, closures: &[u32], reps: &mut [Rep], state: &mut State) -> Result<bool, UnsupportedReason> {
        match ins.op() {
            Op::LoadConst => self.check_constant(id, pc, ins, reps)?,
            Op::LoadGlobalLexical => self.check_lexical_load(id, pc, ins, reps)?,
            Op::StoreGlobalLexical => self.check_lexical_store(id, pc, ins, reps, state)?,
            Op::LoadName | Op::LoadNameCall | Op::LoadNameTypeof => self.check_name(id, pc, ins, closures, reps)?,
            Op::Move => set(reps, ins.a(), rep(reps, ins.b())),
            Op::LoadThis => set(reps, ins.a(), Rep::Incoming),
            Op::MakeClosure => set(reps, ins.a(), Rep::Function),
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn check_env(&mut self, id: u32, pc: u32, ins: WideInstruction, reps: &mut [Rep], state: &mut State) -> Result<bool, UnsupportedReason> {
        match ins.op() {
            Op::StoreName => self.check_store_name(id, pc, ins, reps, state)?,
            Op::LoadCapture | Op::LoadEnvLocal => self.check_capture_load(id, pc, ins, reps)?,
            Op::StoreCapture | Op::StoreEnvLocal => self.check_capture_store(id, pc, ins, reps, state)?,
            Op::LoadLocalPlain => self.check_local_load(id, pc, ins, reps)?,
            Op::StoreLocalPlain => self.check_local_store(id, pc, ins, reps, state)?,
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn check_memory(&mut self, id: u32, pc: u32, ins: WideInstruction, reps: &mut [Rep], sites: &mut Sites, state: &mut State) -> Result<bool, UnsupportedReason> {
        match ins.op() {
            Op::Call | Op::Construct => self.check_invocation(id, pc, ins, reps, sites, state)?,
            Op::GetField => self.check_get_field(id, pc, ins, reps)?,
            Op::SetField | Op::SetThisField => self.check_set_field(id, pc, ins, reps, state)?,
            Op::GetIndex => set(reps, ins.a(), Rep::Unknown),
            Op::SetIndex => self.check_field_store(ins.a(), Some(ins.b()), reps, state),
            Op::DefineArrayElement | Op::DefineField => self.check_define_element(id, pc, ins, reps, state)?,
            Op::MakeArray | Op::MakeObject | Op::MakeObject2 | Op::MakeObjectLiteral => {
                set(reps, ins.result_register(), Rep::Allocated);
                state.allocates = true;
                self.arena = true;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn check_control(&mut self, id: u32, pc: u32, ins: WideInstruction, reps: &mut [Rep], _sites: &mut Sites, state: &mut State) -> Result<bool, UnsupportedReason> {
        let _ = (id, pc);
        match ins.op() {
            Op::Binary | Op::NumericAdd | Op::IncDec | Op::Unary | Op::ToNumeric => set(reps, ins.a(), Rep::Int),
            Op::StringConcat => set(reps, ins.a(), Rep::String),
            Op::Return => self.check_store(ins.a(), reps, state),
            Op::Jump | Op::JumpFalse | Op::JumpTrue | Op::JumpBinaryFalse | Op::Nop | Op::Throw => {}
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn check_lexical_load(&mut self, id: u32, pc: u32, ins: WideInstruction, reps: &mut [Rep]) -> Result<(), UnsupportedReason> {
        let slot = ins.imm();
        let atom = self.program.function(0).global_lexical_atoms().get(slot as usize).copied().ok_or(UnsupportedReason::Source { function: id, pc, what: "a lexical index the script does not name" })?;
        self.globals.push(atom);
        set(reps, ins.result_register(), Rep::Incoming);
        Ok(())
    }

    fn check_lexical_store(&mut self, id: u32, pc: u32, ins: WideInstruction, reps: &mut [Rep], state: &mut State) -> Result<(), UnsupportedReason> {
        let slot = ins.imm();
        let atom = self.program.function(0).global_lexical_atoms().get(slot as usize).copied().ok_or(UnsupportedReason::Source { function: id, pc, what: "a lexical index the script does not name" })?;
        self.globals.push(atom);
        self.check_store(ins.a(), reps, state);
        Ok(())
    }

    fn check_constant(&self, id: u32, pc: u32, ins: WideInstruction, reps: &mut [Rep]) -> Result<(), UnsupportedReason> {
        let constant = self.program.constants.get(ins.constant_index()).ok_or(UnsupportedReason::Source { function: id, pc, what: "an unknown constant" })?;
        let value = match constant {
            Constant::Number(_) | Constant::Null | Constant::Undefined | Constant::Boolean(_) => Rep::Int,
            Constant::String(_) => Rep::String,
            _ => {
                return Err(UnsupportedReason::Source { function: id, pc, what: "a constant outside the subset" });
            }
        };
        set(reps, ins.a(), value);
        Ok(())
    }

    fn check_name(&mut self, id: u32, pc: u32, ins: WideInstruction, closures: &[u32], reps: &mut [Rep]) -> Result<(), UnsupportedReason> {
        if ins.op() == Op::LoadNameTypeof {
            return Err(UnsupportedReason::Op { function: id, pc, op: "LoadNameTypeof" });
        }
        let atom = ins.atom_index();
        if contains(closures, atom) {
            set(reps, ins.a(), Rep::Function);
        } else {
            self.globals.push(atom);
            set(reps, ins.a(), Rep::Incoming);
        }
        Ok(())
    }

    fn check_store_name(&mut self, id: u32, pc: u32, ins: WideInstruction, reps: &mut [Rep], state: &mut State) -> Result<(), UnsupportedReason> {
        let _ = (id, pc);
        self.globals.push(ins.atom_index());
        self.check_store(ins.a(), reps, state);
        Ok(())
    }

    fn check_capture_load(&mut self, id: u32, pc: u32, ins: WideInstruction, reps: &mut [Rep]) -> Result<(), UnsupportedReason> {
        if ins.op() == Op::LoadCapture && ins.capture_depth() != 0 {
            return Err(UnsupportedReason::Source { function: id, pc, what: "a capture at a non-zero depth" });
        }
        let slot = if ins.op() == Op::LoadCapture { ins.capture_slot() } else { ins.local_slot() as u16 };
        if let Some(atom) = self.env_atom(id, slot) {
            self.globals.push(atom);
            set(reps, ins.a(), Rep::Incoming);
            return Ok(());
        }
        set(reps, ins.a(), rep(&self.env_reps, slot));
        Ok(())
    }

    fn check_capture_store(&mut self, id: u32, pc: u32, ins: WideInstruction, reps: &mut [Rep], state: &mut State) -> Result<(), UnsupportedReason> {
        if ins.op() == Op::StoreCapture && ins.capture_depth() != 0 {
            return Err(UnsupportedReason::Source { function: id, pc, what: "a capture at a non-zero depth" });
        }
        let slot = if ins.op() == Op::StoreCapture { ins.capture_slot() } else { ins.local_slot() as u16 };
        let value = rep(reps, ins.a());
        self.check_store(ins.a(), reps, state);
        if let Some(atom) = self.env_atom(id, slot) {
            self.globals.push(atom);
            return Ok(());
        }
        if let Some(target) = self.env_reps.get_mut(usize::from(slot)) {
            *target = value;
        }
        Ok(())
    }

    fn check_local_load(&self, id: u32, pc: u32, ins: WideInstruction, reps: &mut [Rep]) -> Result<(), UnsupportedReason> {
        let _ = (id, pc);
        let value = rep(reps, ins.local_slot() as u16 + self.registers());
        set(reps, ins.a(), value);
        Ok(())
    }

    fn check_local_store(&self, id: u32, pc: u32, ins: WideInstruction, reps: &mut [Rep], state: &mut State) -> Result<(), UnsupportedReason> {
        let _ = (id, pc);
        let value = rep(reps, ins.a());
        if let Some(target) = reps.get_mut(usize::from(ins.local_slot() as u16 + self.registers())) {
            *target = value;
        }
        self.check_store(ins.a(), reps, state);
        Ok(())
    }

    fn check_get_field(&self, id: u32, pc: u32, ins: WideInstruction, reps: &mut [Rep]) -> Result<(), UnsupportedReason> {
        let atom = field_atom(self.program, ins).ok_or(UnsupportedReason::Field { function: id, pc })?;
        let offset = self.fields.binary_search_by_key(&atom, |(atom, _)| *atom).ok().map(|i| self.fields[i].1);
        if offset.is_none() {
            return Err(UnsupportedReason::Field { function: id, pc });
        }
        let value = if offset == Some(1) { Rep::Int } else { Rep::Unknown };
        set(reps, ins.a(), value);
        Ok(())
    }

    fn check_set_field(&self, id: u32, pc: u32, ins: WideInstruction, reps: &mut [Rep], state: &mut State) -> Result<(), UnsupportedReason> {
        let atom = field_atom(self.program, ins).ok_or(UnsupportedReason::Field { function: id, pc })?;
        if self.fields.binary_search_by_key(&atom, |(atom, _)| *atom).is_err() {
            return Err(UnsupportedReason::Field { function: id, pc });
        }
        let base = if ins.op() == Op::SetThisField { None } else { Some(ins.b()) };
        self.check_field_store(ins.a(), base, reps, state);
        Ok(())
    }

    fn check_define_element(&self, id: u32, pc: u32, ins: WideInstruction, reps: &mut [Rep], state: &mut State) -> Result<(), UnsupportedReason> {
        let _ = (id, pc);
        self.check_field_store(ins.a(), Some(ins.b()), reps, state);
        Ok(())
    }

    /// Marks a value leaving this function's region: stored in an incoming object, a global or a return.
    fn check_field_store(&self, value: u16, base: Option<u16>, reps: &[Rep], state: &mut State) {
        if rep(reps, value) != Rep::Allocated {
            return;
        }
        if base.is_none_or(|base| rep(reps, base) != Rep::Allocated) {
            state.escapes = true;
        }
    }

    fn check_store(&self, value: u16, reps: &[Rep], state: &mut State) {
        if rep(reps, value) == Rep::Allocated {
            state.escapes = true;
        }
    }

    fn registers(&self) -> u16 {
        self.current_registers
    }

    /// The global an env slot names: a script slot in the entry, its own slot in the entry itself.
    fn env_atom(&self, id: u32, slot: u16) -> Option<u32> {
        (id == 0 || self.program.function(id as usize).parent == Some(0)).then(|| self.program.function(0).local_atoms.get(usize::from(slot)).copied()).flatten()
    }
}

fn shape(program: &ResidualProgram, id: u32) -> (u16, u16, u16, usize) {
    let function = program.function(id as usize);
    (function.params, function.registers, function.locals, function.instructions().count())
}

fn set(reps: &mut [Rep], register: u16, value: Rep) {
    if let Some(slot) = reps.get_mut(usize::from(register)) {
        *slot = value;
    }
}

fn rep(reps: &[Rep], register: u16) -> Rep {
    reps.get(usize::from(register)).copied().unwrap_or(Rep::Unknown)
}
