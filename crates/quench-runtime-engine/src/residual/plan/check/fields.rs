//! Field sites, flat class layouts and the arena-escape proof. A field's owner and offset are
//! proved once here; lowering emits one load or store at that offset.

use quench_runtime::bytecode::{FieldLookup, Op, ResidualProgram, WideInstruction};
use quench_runtime::staged::{Arguments, DecodeContext, Invocation};
use quench_runtime::typed_ir::Type;

use super::super::{ClassLayout, FieldLayout, FieldSite, UnsupportedReason};
use super::{Checker, Rep, Sites, rep, set};

/// The class layout's tag word, field word and alignment.
const TAG_BYTES: u32 = 4;
const FIELD_BYTES: u32 = 4;
const ALIGN: u32 = 8;

impl Checker<'_> {
    pub(super) fn check_field(
        &mut self,
        id: u32,
        pc: u32,
        ins: WideInstruction,
        dead: &super::Registers,
        reps: &mut [Rep],
        sites: &mut Sites,
    ) -> Result<(), UnsupportedReason> {
        if ins.op() == Op::SetThisField {
            let Some(class) = self.facts.function_facts(id).this_class() else {
                return Err(UnsupportedReason::Field { function: id, pc });
            };
            sites.fields[pc as usize] = Some(self.site(class, ins.atom_index())?);
            return Ok(());
        }
        if ins.op() == Op::GetField {
            return self.check_get_field(id, pc, ins, dead, reps, sites);
        }
        let Some(class) = self.facts.function_facts(id).field_owner(pc) else {
            return Err(UnsupportedReason::Field { function: id, pc });
        };
        sites.fields[pc as usize] = Some(self.site(class, ins.atom_index())?);
        Ok(())
    }

    fn check_get_field(
        &mut self,
        id: u32,
        pc: u32,
        ins: WideInstruction,
        dead: &super::Registers,
        reps: &mut [Rep],
        sites: &mut Sites,
    ) -> Result<(), UnsupportedReason> {
        let Some(class) = self.facts.function_facts(id).field_owner(pc) else {
            if dead.contains(ins.a()) {
                set(reps, ins.a(), Rep::Closure);
                return Ok(());
            }
            return Err(UnsupportedReason::Field { function: id, pc });
        };
        let atom =
            field_atom(self.program, ins).ok_or(UnsupportedReason::Field { function: id, pc })?;
        let site = self.site(class, atom)?;
        set(
            reps,
            ins.a(),
            if site.handle { Rep::Handle } else { Rep::Int },
        );
        sites.fields[pc as usize] = Some(site);
        Ok(())
    }

    /// The field site of `atom` in `class`, building the class's layout on first use.
    pub(super) fn site(&mut self, class: u32, atom: u32) -> Result<FieldSite, UnsupportedReason> {
        let layout = self.class_layout(class)?;
        let index = layout
            .fields
            .binary_search_by_key(&atom, |field| field.atom)
            .map_err(|_| UnsupportedReason::Field {
                function: class,
                pc: atom,
            })?;
        let field = layout.fields[index];
        Ok(FieldSite {
            offset: field.offset,
            handle: field.handle,
        })
    }

    pub(super) fn class_layout(&mut self, class: u32) -> Result<ClassLayout, UnsupportedReason> {
        if let Some(layout) = self.classes.get(class as usize).and_then(Option::as_ref) {
            return Ok(layout.clone());
        }
        let fields = self.facts.layout(class).to_vec();
        let mut layout = ClassLayout {
            size: 0,
            fields: Vec::with_capacity(fields.len()),
        };
        for (index, (atom, ty)) in fields.iter().enumerate() {
            let offset = TAG_BYTES + FIELD_BYTES * index as u32;
            let handle = handle_type(*ty).ok_or(UnsupportedReason::Field {
                function: class,
                pc: *atom,
            })?;
            if !handle && !ty.is_subtype(Type::INT32) {
                return Err(UnsupportedReason::Field {
                    function: class,
                    pc: *atom,
                });
            }
            layout.fields.push(FieldLayout {
                atom: *atom,
                offset,
                handle,
            });
        }
        layout.fields.sort_unstable_by_key(|field| field.atom);
        layout.size = (TAG_BYTES + FIELD_BYTES * fields.len() as u32 + ALIGN - 1) & !(ALIGN - 1);
        if let Some(slot) = self.classes.get_mut(class as usize) {
            *slot = Some(layout.clone());
        }
        Ok(layout)
    }

    /// Whether a constructed object can leave `id`'s arena scope: returned, stored in a global, a
    /// field, or passed to another function. The scope saves and restores the cursor only when none can.
    pub(super) fn escapes(&self, id: u32) -> bool {
        let mut reps =
            vec![Rep::Unknown; usize::from(self.program.function(id as usize).registers)];
        for (pc, ins) in self
            .program
            .function(id as usize)
            .instructions()
            .enumerate()
        {
            if self.escapes_here(ins, &reps) || self.escapes_call(ins, &reps) {
                return true;
            }
            self.set_rep(id, pc as u32, ins, &mut reps);
        }
        false
    }

    /// Whether this instruction returns, stores or otherwise leaks a handle.
    fn escapes_here(&self, ins: WideInstruction, reps: &[Rep]) -> bool {
        matches!(
            ins.op(),
            Op::SetField | Op::SetThisField | Op::StoreName | Op::Return
        ) && handle(rep(reps, ins.a()))
    }

    /// Whether this call passes a handle to a function that could store it.
    fn escapes_call(&self, ins: WideInstruction, reps: &[Rep]) -> bool {
        if ins.op() != Op::Call {
            return false;
        }
        let Some(invocation) = Invocation::of(ins, DecodeContext::of(self.program)) else {
            return false;
        };
        let Arguments::Window { first, count } = invocation.arguments else {
            return false;
        };
        (first..first + count).any(|register| handle(rep(reps, register)))
    }

    /// Records the representation the instruction defines.
    fn set_rep(&self, id: u32, pc: u32, ins: WideInstruction, reps: &mut [Rep]) {
        match ins.op() {
            Op::Construct | Op::LoadThis => set(reps, ins.a(), Rep::Handle),
            Op::GetField => {
                let handle = self
                    .functions
                    .get(id as usize)
                    .and_then(|function| function.field(pc))
                    .is_some_and(|site| site.handle);
                set(reps, ins.a(), if handle { Rep::Handle } else { Rep::Int });
            }
            Op::LoadConst | Op::LoadName | Op::LoadNameCall | Op::Binary | Op::Call => {
                set(reps, ins.a(), Rep::Int)
            }
            Op::Move => {
                let value = rep(reps, ins.b());
                set(reps, ins.a(), value);
            }
            Op::MakeClosure | Op::LoadCapture => set(reps, ins.a(), Rep::Closure),
            _ => {}
        }
    }
}

fn handle(rep: Rep) -> bool {
    matches!(rep, Rep::Handle | Rep::Unknown)
}

/// Whether `ty` is an object field's handle, or `false` for an int32 field; `None` for a field the
/// standalone subset cannot store.
fn handle_type(ty: Type) -> Option<bool> {
    if ty.is_subtype(Type::INT32) {
        return Some(false);
    }
    let nullish = Type::language(quench_runtime::ValueType::Null)
        .join(Type::language(quench_runtime::ValueType::Undefined));
    ty.is_subtype(Type::DIRECT_OBJECT_FAMILY.join(nullish))
        .then_some(true)
}

fn field_atom(program: &ResidualProgram, instruction: WideInstruction) -> Option<u32> {
    match instruction.field_lookup()? {
        FieldLookup::Atom { atom, .. } => Some(atom),
        FieldLookup::Site(index) => {
            let site = program.field_sites.get(index)?;
            Some(site.second.map_or(site.first.0, |(atom, _)| atom))
        }
    }
}
