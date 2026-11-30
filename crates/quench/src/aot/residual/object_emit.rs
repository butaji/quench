//! Objects of methods, booleans and array literals in a residual function (`emit`): a method
//! is a Static closure of the class's prototype, so its call is a direct call with the receiver
//! as `this`; a comparison's value is a byte; an array literal is its words, each read at the
//! index the build fixes (`ops::static_index`) with no bounds test.
use super::emit::{Emitter, Held};
use super::heap::FIELD_BYTES;
use super::kinds::{self, Val, RANK_NUMBER};
use super::lower::{Edge, Key};
use super::ops::{self, int_condition};
use quench_runtime::bytecode::{Op, RegisterWindow, WideInstruction};
use quench_runtime::cranelift_codegen::ir::{self, InstBuilder, MemFlagsData};

/// Bytes of the stack slot an argument's length is read from: the length is a 64-bit count.
const LENGTH_SLOT_BYTES: u32 = 8;
/// The alignment of that slot as a power of two: 2^3 bytes, a 64-bit word.
const LENGTH_SLOT_ALIGN_SHIFT: u8 = 3;
/// The alignment of an object in a frame slot as a power of two: a word, its fields' unit.
const WORD_ALIGN_SHIFT: u8 = 3;

impl Emitter<'_, '_> {
    /// `process.argv[index]`: the edge row's bytes and length.
    pub(super) fn argument(&mut self, state: &[Val], instruction: WideInstruction) -> Result<Held, String> {
        let (Held::Number(index, rank), _) = self.operand(state, instruction.operand_c())? else { return Err("an argument index that is no number".into()) };
        let index = self.widen(index, rank, RANK_NUMBER);
        let pointer = self.module.pointer;
        let slot = self.b.create_sized_stack_slot(ir::StackSlotData::new(ir::StackSlotKind::ExplicitSlot, LENGTH_SLOT_BYTES, LENGTH_SLOT_ALIGN_SHIFT));
        let length_at = self.b.ins().stack_addr(pointer, slot, 0);
        let entry = self.module.entry_path.clone();
        let entry_length = self.b.ins().iconst(pointer, entry.len() as i64);
        let entry = self.data.address(self.b, entry, pointer);
        let bytes = self.edge_call(Edge::Argument, &[index, length_at, entry, entry_length])[0];
        let length = self.b.ins().load(pointer, ir::MemFlagsData::trusted(), length_at, 0);
        Ok(Held::Bytes(bytes, length))
    }


    /// A `JumpFalse` or `JumpTrue` on a boolean: to its target where the test fails, else on.
    pub(super) fn branch(&mut self, pc: usize, state: &[Val], instruction: WideInstruction) -> Result<(), String> {
        if let Some(only) = self.decided(pc, instruction) {
            return self.jump(pc, only);
        }
        let kind = kinds::register(state, instruction.register_a())?;
        let Held::Boolean(value) = self.read(usize::from(instruction.register_a()), &kind) else { return Err("a branch on no boolean".into()) };
        let (on, taken) = (self.b.create_block(), self.b.create_block());
        if instruction.op() == Op::JumpFalse { self.b.ins().brif(value, on, &[], taken, &[]); } else { self.b.ins().brif(value, taken, &[], on, &[]); }
        self.b.switch_to_block(on);
        self.jump(pc, pc + 1)?;
        self.b.switch_to_block(taken);
        self.jump(pc, instruction.jump_target() as usize)
    }

    /// A comparison's value: its condition as a byte.
    pub(super) fn compare_value(&mut self, operator: u32, left: Held, right: Held) -> Held {
        let (Held::Number(a, ra), Held::Number(c, rc)) = (left, right) else { return Held::Known };
        let rank = ra.max(rc);
        let (a, c) = (self.widen(a, ra, rank), self.widen(c, rc, rank));
        Held::Boolean(if rank == RANK_NUMBER { self.b.ins().fcmp(ops::float_condition(operator), a, c) } else { self.b.ins().icmp(int_condition(operator), a, c) })
    }

    /// The function's object `this`.
    pub(super) fn this(&mut self) -> Held {
        if !self.kinds.this.is_pointer() { return Held::Known; }
        let var = self.vars.get(self.b, Key::This);
        Held::Pointer(self.b.use_var(var))
    }

    /// An array literal's words.
    pub(super) fn make_array(&mut self, pc: usize, instruction: WideInstruction) -> Held {
        Held::Pointer(self.allocate(pc, (instruction.imm() as usize).max(1) * FIELD_BYTES))
    }

    /// `bytes` for the object the instruction at `pc` builds. A function that owns its objects
    /// (`heap::mark_regions`: none outlives its return) and builds this one at most once per
    /// entry keeps it in its frame (lifetime = the activation, no arena call), whose address is
    /// one `lea` at each use rather than a register held across calls; others take the arena.
    pub(super) fn allocate(&mut self, pc: usize, bytes: usize) -> ir::Value {
        if self.kinds.region && self.built_once(pc) {
            let slot = self.b.create_sized_stack_slot(ir::StackSlotData::new(ir::StackSlotKind::ExplicitSlot, bytes as u32, WORD_ALIGN_SHIFT));
            return self.b.ins().stack_addr(self.module.pointer, slot, 0);
        }
        let size = self.b.ins().iconst(self.module.pointer, bytes as i64);
        self.edge_call(Edge::ArenaAllocate, &[size])[0]
    }

    /// The address of element `index` of the array literal at `site`, and the element's kind.
    fn element_at(&mut self, array: ir::Value, site: (u32, u32), index: usize) -> Result<(ir::Value, Val), String> {
        let kind = self.module.analysis.facts.element(site, index).cloned().ok_or("an element no definition wrote")?;
        Ok((self.b.ins().iadd_imm_s(array, (index * FIELD_BYTES) as i64), kind))
    }

    /// A `DefineArrayElement`: one store at its fixed index.
    pub(super) fn define_element(&mut self, state: &[Val], instruction: WideInstruction) -> Result<(), String> {
        let Val::Array(function, pc) = kinds::register(state, instruction.register_b())? else { return Err("an element of no array".into()) };
        let Held::Pointer(array) = self.read(usize::from(instruction.register_b()), &Val::Array(function, pc)) else { return Err("an array without its words".into()) };
        let (address, element) = self.element_at(array, (function, pc), instruction.imm() as usize)?;
        let kind = kinds::register(state, instruction.register_a())?;
        let value = match (self.read(usize::from(instruction.register_a()), &kind), element.rank()) {
            (Held::Number(value, from), Some(rank)) => self.widen(value, from, rank),
            (Held::Pointer(value), None) if element.is_pointer() => value,
            _ => return Err(format!("an element of {kind:?} in an array of {element:?}")),
        };
        self.b.ins().store(MemFlagsData::trusted(), value, address, 0);
        if let Some(key) = self.element_key((function, pc), instruction.imm() as usize, &element) {
            let var = self.vars.get(self.b, key);
            self.b.def_var(var, value);
        }
        Ok(())
    }

    /// The variable an element of the array literal at `site` stays in, where this function builds
    /// the literal at most once per entry: residual arrays are never written after their
    /// definitions, so a read of the element is the value defined (Static binding), no load.
    fn element_key(&self, site: (u32, u32), index: usize, element: &Val) -> Option<Key> {
        let rank = element.rank().or_else(|| element.is_pointer().then_some(super::lower::POINTER_ELEMENT))?;
        (site.0 == self.index && self.built_once(site.1 as usize)).then_some(Key::Element(site.1, index, rank))
    }

    /// Whether no path from the instruction at `pc` comes back to it.
    fn built_once(&self, pc: usize) -> bool {
        let code = self.module.analysis.bodies.code(self.index);
        let (mut seen, mut work) = (vec![false; code.len()], vec![pc]);
        while let Some(at) = work.pop() {
            let mut next = Vec::new();
            quench_runtime::bytecode::for_each_instruction_successor(at, code[at], |to| next.push(to));
            for to in next.into_iter().filter(|to| *to < code.len()) {
                if to == pc { return false; }
                if !std::mem::replace(&mut seen[to], true) { work.push(to); }
            }
        }
        true
    }

    /// `GetIndex`: an argument of `process.argv`, or an array literal's element at its fixed index.
    pub(super) fn index(&mut self, state: &[Val], instruction: WideInstruction) -> Result<Held, String> {
        let Ok(Val::Array(function, pc)) = kinds::operand(&self.context(), state, instruction.operand_b()) else { return self.argument(state, instruction) };
        let register = usize::from(instruction.operand_b().register_index().ok_or("an array in no register")?);
        let Held::Pointer(array) = self.read(register, &Val::Array(function, pc)) else { return Err("an array without its words".into()) };
        let Some(index) = ops::static_index(&self.context(), instruction.operand_c()) else {
            let Ok(Val::Masked(mask)) = kinds::operand(&self.context(), state, instruction.operand_c()) else { return Err("an element at an index the build does not know".into()) };
            let element = super::union::masked_element(&self.context(), (function, pc), mask)?;
            let index = instruction.operand_c().register_index().ok_or("a masked index in no register")?;
            return self.masked_element(array, index, &element, state);
        };
        let (address, element) = self.element_at(array, (function, pc), index)?;
        if let Some(key) = self.element_key((function, pc), index, &element) {
            let var = self.vars.get(self.b, key);
            let value = self.b.use_var(var);
            return Ok(match element.rank() { Some(rank) => Held::Number(value, rank), None => Held::Pointer(value) });
        }
        self.load_word(address, &element)
    }

    /// The word at `address` as a value of `kind`.
    pub(super) fn load_word(&mut self, address: ir::Value, kind: &Val) -> Result<Held, String> {
        let ty = match kind.rank() {
            Some(rank) => super::lower::rank_type(rank),
            None if kind.is_pointer() => self.module.pointer,
            None => return Err(format!("a read of a word of {kind:?}")),
        };
        let value = self.b.ins().load(ty, MemFlagsData::trusted(), address, 0);
        Ok(match kind.rank() { Some(rank) => Held::Number(value, rank), None => Held::Pointer(value) })
    }

    /// A call of a known closure, the receiver register `receiver` its `this`: an object's address
    /// where the callee reads an object `this`.
    pub(super) fn call_method(&mut self, state: &[Val], function: u32, receiver: u16, window: RegisterWindow) -> Result<Held, String> {
        let this = match kinds::register(state, receiver) {
            Ok(kind) if kind.is_pointer() => match self.read(usize::from(receiver), &kind) { Held::Pointer(value) => Some(value), _ => None },
            _ => None,
        };
        self.call_function(state, function, this, window)
    }
}
