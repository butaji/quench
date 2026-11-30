//! Objects of methods, booleans and array literals in a residual function (`emit`): a method
//! is a Static closure of the class's prototype, so its call is a direct call with the receiver
//! as `this`; a comparison's value is a byte; an array literal is its words, each read at the
//! index the build fixes (`ops::static_index`) with no bounds test.
use super::emit::{Emitter, Held};
use super::heap::FIELD_BYTES;
use super::kinds::{self, Val, RANK_NUMBER};
use super::lower::{Edge, Key};
use super::ops;
use quench_runtime::bytecode::{RegisterWindow, WideInstruction};
use quench_layers::engine::closed::{self, ClosedPlans, ElementAt, ElementWrite};
use quench_runtime::cranelift_codegen::ir::{self, InstBuilder};
use quench_runtime::staged::{sealed, Allocation};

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


    /// The function's object `this`.
    pub(super) fn this(&mut self) -> Held {
        if !self.kinds.this.is_pointer() { return Held::Known; }
        let var = self.vars.get(self.b, Key::This);
        Held::Pointer(self.b.use_var(var))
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
    fn element_at(&self, site: (u32, u32), index: usize) -> Result<(usize, Val), String> {
        let kind = self.module.analysis.facts.element(site, index).cloned().ok_or("an element no definition wrote")?;
        Ok((index * FIELD_BYTES, kind))
    }

    /// The plan of an array literal's row (`closed::ClosedPlans`): the words its allocation takes (an
    /// arena block, or a stack slot where the function builds it at most once), or the sealed place and
    /// kept variable of the element a definition writes. A literal row that allocates nothing defines an element.
    pub(super) fn literal_plan(&mut self, pc: usize, state: &[Val], instruction: WideInstruction) -> Result<ClosedPlans, String> {
        match Allocation::decode(instruction, &[]) {
            Some((_, Allocation::Array { length, .. })) => {
                let allocated = self.allocate(pc, (length as usize).max(1) * FIELD_BYTES);
                return Ok(ClosedPlans { allocated: Some(allocated), ..ClosedPlans::default() });
            }
            Some(_) => return Ok(ClosedPlans::default()),
            None => {}
        }
        let Val::Array(function, at) = kinds::register(state, instruction.register_b())? else { return Err("an element of no array".into()) };
        let (offset, element) = self.element_at((function, at), instruction.imm() as usize)?;
        let kind = kinds::register(state, instruction.register_a())?;
        let widen = match (kind.rank(), element.rank()) {
            (Some(from), Some(to)) => from != to,
            (None, None) if kind.is_pointer() && element.is_pointer() => false,
            _ => return Err(format!("an element of {kind:?} in an array of {element:?}")),
        };
        let kept = self.element_key((function, at), instruction.imm() as usize, &element).map(|key| self.vars.get(self.b, key));
        Ok(ClosedPlans { element_write: Some(ElementWrite { place: place(offset, &element)?, widen, kept }), ..ClosedPlans::default() })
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

    /// The plan of an indexed read of an array literal at the index the build fixes (`ops::static_index`): the
    /// variable it stays in, or its sealed word. Any other read has none (`index`).
    pub(super) fn element_plan(&mut self, state: &[Val], instruction: WideInstruction) -> Result<ClosedPlans, String> {
        let Ok(Val::Array(function, pc)) = kinds::operand(&self.context(), state, instruction.operand_b()) else { return Ok(ClosedPlans::default()) };
        let Some(index) = ops::static_index(&self.context(), instruction.operand_c()) else { return Ok(ClosedPlans::default()) };
        let (offset, element) = self.element_at((function, pc), index)?;
        let at = match self.element_key((function, pc), index, &element) {
            Some(key) => {
                let var = self.vars.get(self.b, key);
                let rep = super::register_emit::rep_of(match element.rank() { Some(rank) => Held::Number(self.b.use_var(var), rank), None => Held::Pointer(self.b.use_var(var)) });
                ElementAt::Known(rep.0.ok_or("an element of no word")?, rep.1)
            }
            None => ElementAt::Sealed(place(offset, &element)?),
        };
        Ok(ClosedPlans { element_read: Some(at), ..ClosedPlans::default() })
    }

    /// `GetIndex` its plan leaves: an argument of `process.argv`, or an array literal's element at an index masked
    /// into its length (a union of the elements' kinds).
    pub(super) fn index(&mut self, state: &[Val], instruction: WideInstruction) -> Result<Held, String> {
        let Ok(Val::Array(function, pc)) = kinds::operand(&self.context(), state, instruction.operand_b()) else { return self.argument(state, instruction) };
        let register = usize::from(instruction.operand_b().register_index().ok_or("an array in no register")?);
        let Held::Pointer(array) = self.read(register, &Val::Array(function, pc)) else { return Err("an array without its words".into()) };
        let Ok(Val::Int(range)) = kinds::operand(&self.context(), state, instruction.operand_c()) else { return Err("an element at an index the build does not know".into()) };
        let mask = ops::masked(range)?;
        let element = super::union::masked_element(&self.context(), (function, pc), mask)?;
        let index = instruction.operand_c().register_index().ok_or("a masked index in no register")?;
        self.masked_element(array, index, &element, state)
    }

    /// The word at byte `offset` of the sealed record or array at `record`, as a value of `kind`
    /// (`staged::sealed::read` at its place).
    pub(super) fn load_word(&mut self, record: ir::Value, offset: usize, kind: &Val) -> Result<Held, String> {
        let value = closed::field_read(self.b, record, place(offset, kind)?);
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

/// The place of a word of `kind` at byte `offset`: the representation its kind names.
pub(super) fn place(offset: usize, kind: &Val) -> Result<sealed::Place, String> {
    let held = match kind.rank() {
        Some(kinds::RANK_INT32) => sealed::Held::Int32,
        Some(_) => sealed::Held::Float64,
        None if kind.is_pointer() => sealed::Held::Word,
        None => return Err(format!("a word of {kind:?}")),
    };
    Ok(sealed::Place { offset: offset as i32, held })
}
