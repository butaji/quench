//! The site-wide join includes later writes and previous loop iterations.
//! Recover an initializer only on the straight path from its own allocation.
use super::{Abstract, Access, Effect, FieldLookup, Op, Reaching, Register, Slot, Snapshot, Store, WideInstruction, views};
use super::super::fresh::exact_int;

impl Reaching {
    #[cold]
    pub(in crate::staged) fn initial(
        &self, stage: &Abstract, owner: u32, context: crate::staged::DecodeContext<'_>, pc: usize, code: &[WideInstruction], rows: &[Option<Snapshot>],
    ) -> Option<(Register, Slot)> {
        let row = rows.get(pc)?.as_ref()?;
        let Effect::Field { base, atom, access: Access::Read(dst, _) } = row.effect? else { return None };
        let site = views::single(stage, base)?;
        let start = super::allocation(stage, site, owner, self.start..pc)?;
        let make = code[start];
        // A nested read can select the original child before a later
        // replacement widens its fields through a cycle. Keep the joined
        // receiver for indexed writes and their lifetime checks.
        if matches!(make.op(), Op::MakeObject2 | Op::MakeObjectLiteral)
            && code.get(pc + 1).is_some_and(|read| read.op() == Op::GetField && read.register_b() == dst)
            && let Some((store, _)) = Store::literal_child(stage, start, make, rows[start].as_ref()?, row)
            && store.matches(stage, code[pc], row).is_some() {
            for at in start + 1..pc {
                let ins = code[at];
                let before = rows[at].as_ref()?;
                if ins.op() == Op::JumpBinaryFalse && matches!(before.effect, Some(Effect::Branch(false))) {
                    continue
                }
                if ins.written_registers().any(|r| r == make.register_a()) { return None }
                if at == start + 1 && Store::literal_scalar(stage, at, code, rows).is_some() { continue }
                if matches!(ins.op(), Op::GetField | Op::LoadConst | Op::Move) {
                    untouched(stage, at, ins, before, make.register_a())?;
                    continue
                }
                crate::staged::abstract_flow::IntegerArithmetic::read(ins, before, context)?;
            }
            return Some((dst, store.value))
        }
        let receiver = receiver(make, code[pc])?;
        Store::private_field(stage, site, atom)?;
        // Walk to the nearest definition. A later sibling write and an
        // indexed store can both reach reads in the same block.
        for i in (start + 1..pc).rev() {
            let before = rows[i].as_ref()?;
            if Store::field_write(code[i].op()) {
                let store = Store::prove(stage, i, code[i], before)?;
                return Some((store.matches(stage, code[pc], row)?, store.value));
            }
            untouched(stage, i, code[i], before, receiver)?;
        }
        Some((dst, initializer(stage.literal_keys(site)?, atom, make, rows[start].as_ref()?)?))
    }
}

fn receiver(make: WideInstruction, read: WideInstruction) -> Option<Register> {
    if make.op() != Op::MakeObject2 { return None }
    let FieldLookup::Atom { base, .. } = read.field_lookup()? else { return None };
    let reg = base.register_index()?;
    (make.defined_register()? == reg).then_some(reg)
}

fn initializer(keys: &[super::Atom], atom: super::Atom, make: WideInstruction, row: &Snapshot) -> Option<Slot> {
    let &[a, b] = keys else { return None };
    if a == b { return None }
    let reg = if atom == a { make.register_b() } else { (atom == b).then_some(make.register_c())? };
    let value = row.slots[reg.index()];
    exact_int(value)?;
    Some(value)
}

#[cold]
fn untouched(stage: &Abstract, pc: usize, ins: WideInstruction, row: &Snapshot, receiver: Register) -> Option<()> {
    if ins.returns_from_frame() { return None }
    if Store::preserves(receiver, stage, ins, row) { return Some(()) }
    if ins.written_registers().any(|reg| reg == receiver) { return None }
    match (ins.op(), row.effect) {
        (Op::GetField, Some(Effect::Field { base, atom, access: Access::Read(..) })) =>
            Store::private_field(stage, views::single(stage, base)?, atom),
        (Op::SetIndex, _) => Store::indexed(stage, pc, ins, row).map(|_| ()),
        _ => None,
    }
}
