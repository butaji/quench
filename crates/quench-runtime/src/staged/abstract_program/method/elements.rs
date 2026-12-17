//! An indexed effect can leave a method only through a proven child of
//! its receiver. Site equality alone does not establish that ownership.
use super::{Abstract, Access, Atom, Body, Effect, InitialRead, Op, Register, ResidualProgram, Site, Slot, Snapshot, Solved, Store, WideInstruction, views};
use crate::staged::abstract_objects::Position;
use crate::typed_ir::IntRange;
use super::leaf::Definition;
use crate::staged::induction::{IndexedValue, UnitWrites};

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Element {
    pub(super) producer: u32,
    pub(super) definition: Definition,
    pub(super) parent: Site,
    pub(super) field: Atom,
    pub(super) store: Store,
}

impl Element {
    #[cold]
    pub(super) fn prove(stage: &Abstract, program: &ResidualProgram, body: &Solved, pc: usize,
        ins: WideInstruction, row: &Snapshot) -> Option<Self> {
        let store = Store::indexed(stage, pc, ins, row)?;
        let base = ins.register_b();
        let f = program.function(body.source as usize);
        let def = (0..pc).rev().find(|&at| f.instruction_at(at).written_registers().any(|r| r == base))?;
        let load = f.instruction_at(def);
        let entry = body.entries.first()?.as_ref()?;
        let read = InitialRead::prove(stage, load, body.before[def].as_ref()?, &entry.stored)?;
        if read.dst != base || read.site == store.site { return None }
        // A write after loading the base could redirect the caller's path.
        for prior in body.before[def + 1..pc].iter().flatten() {
            if matches!(prior.effect, Some(Effect::Field { atom, access: Access::Store(_), .. }) if atom == read.atom) {
                return None
            }
        }
        Some(Self { producer: read.producer, definition: Definition::Entry, parent: read.site, field: read.atom, store })
    }

    /// A call is an allocation edge only when its exact result supplies the
    /// private field. A site can name multiple invocations of the builder.
    #[cold]
    pub(super) fn assigned(&self, stage: &Abstract, program: &ResidualProgram, body: &Solved,
        quiet: &super::quiet::Quiet<'_>) -> Option<()> {
        let Position::Allocation(..) = stage.sites[self.store.site as usize].0 else { return None };
        if body.allocation_pc(stage, self.store.site).is_some() { return self.owned(stage, program, body) }
        let f = program.function(body.source as usize);
        let store = body.before[..self.store.pc].iter().rposition(|row| {
            matches!(row.as_ref().and_then(|r| r.effect),
                Some(Effect::Field { atom, access: Access::Store(_), .. }) if atom == self.field)
        })?;
        let pc = store.checked_sub(1)?;
        let Some(Effect::Direct(id)) = body.before[pc].as_ref()?.effect else { return None };
        let call = f.instruction_at(pc);
        if call.op() != Op::Call || body.leaders.contains(store) || !quiet.builds(id as usize) { return None }
        let child = call.defined_register()?;
        self.initial_store(stage, body, store, child)
    }

    #[cold]
    pub(super) fn owned(&self, stage: &Abstract, program: &ResidualProgram, body: &Solved) -> Option<()> {
        let at = body.allocation_pc(stage, self.store.site)?;
        let f = program.function(body.source as usize);
        let child = allocated(f.instruction_at(at as usize))?;
        for pc in at as usize + 1..body.before.len() {
            let ins = f.instruction_at(pc);
            body.before[pc].as_ref()?;
            if body.leaders.contains(pc) { return None }
            if super::Update::is_store(ins.op()) {
                return self.initial_store(stage, body, pc, child);
            }
            if ins.op() == Op::MakeObjectLiteral {
                return self.initial_literal(stage, ins, body.normal_result(pc, ins, ins.defined_register()?)?, child);
            }
            if ins.op() != Op::LoadConst || ins.defined_register()? == child { return None }
        }
        None
    }

    #[cold]
    fn initial_store(&self, stage: &Abstract, body: &Solved, pc: usize, child: Register) -> Option<()> {
        let row = body.before[pc].as_ref()?;
        // The fresh allocation must supply the final definition too.
        for later in body.before[pc + 1..].iter().flatten() {
            if let Some(Effect::Field { atom, access: Access::Store(_), .. }) = later.effect
                && atom == self.field { return None }
        }
        let Effect::Field { base, atom, access: Access::Store(src) } = row.effect? else { return None };
        (src == child && atom == self.field && views::single(stage, base)? == self.parent).then_some(())
    }

    #[cold]
    fn initial_literal(&self, stage: &Abstract, ins: WideInstruction, parent: super::Slot, child: Register) -> Option<()> {
        let keys = stage.literal_keys(self.parent)?;
        let index = keys.iter().position(|&k| k == self.field)?;
        if keys[index + 1..].contains(&self.field) { return None }
        (views::single(stage, parent)? == self.parent && ins.register_b().index() + index == child.index()).then_some(())
    }

    pub(super) fn projection(&self, stage: &Abstract, ins: WideInstruction, row: &Snapshot, receiver: Register) -> Option<Register> {
        let (atom, dst) = Store::receiver_read(stage, ins, row, receiver, self.parent)?;
        (self.field == atom).then_some(dst)
    }

    #[cold]
    pub(super) fn consumer(&self, stage: &Abstract, source: &Body<'_>, body: &Solved, load: usize, child: Register)
        -> Option<IndexedRead> {
        for pc in load + 1..source.code.len() {
            let ins = source.code[pc];
            if body.leaders.contains(pc) || ins.returns_from_frame() { return None }
            if ins.op() == Op::LoadConst && ins.defined_register()? != child { continue }
            if ins.operand_b().register_index()? != child { return None }
            self.store.matches(stage, ins, body.before[pc].as_ref()?)?;
            return Some(IndexedRead { element: *self, load, read: pc });
        }
        None
    }
}

/// Only the matching indexed consumer can authorize retirement of its parent load.
pub(super) struct IndexedRead {
    element: Element,
    load: usize,
    read: usize,
}

impl IndexedRead {
    pub(super) fn end(&self) -> usize { self.read }

    pub(super) fn retire(self, stage: &Abstract, readers: &mut super::super::Readers,
        pair: (&ResidualProgram, &Body<'_>), body: &mut Solved, index: usize) -> Option<()> {
        let Self { element, load, read } = self;
        let (program, source) = pair;
        let child = source.code[load].defined_register()?;
        if source.code[read].defined_register() != Some(child)
            && !source.dead_at(program, body.source, read + 1, child) { return None }
        element.store.forward(stage, readers, pair, body, (index, read))?;
        body.before[load].as_mut()?.effect = Some(Effect::Virtual);
        readers.retire_read(element.parent, element.field, (index, load));
        Some(())
    }
}

fn allocated(ins: WideInstruction) -> Option<Register> {
    if ins.op() != Op::MakeObjectLiteral { return None }
    ins.defined_register()
}

/// Straight-line write through an own data field. This proof says the
/// parent survives unchanged. Dropping the write also requires no readers.
pub(super) struct ChildWrite<C = Site> {
    pub(super) parent: Site,
    pub(super) atom: Atom,
    pub(super) child: C,
    register: Register,
    key: Option<(Atom, Register)>,
    payload: IndexedValue<(), Register>,
}

impl ChildWrite {
    pub(super) fn path(stage: &Abstract, code: &[WideInstruction], rows: &[Option<Snapshot>]) -> Option<Self> {
        ChildWrite::<Slot>::targets(stage, code, rows)?.unique(stage)
    }

    pub(super) fn prove(stage: &Abstract, code: &[WideInstruction], rows: &[Option<Snapshot>]) -> Option<Self> {
        ChildWrite::<Slot>::checked(stage, code, rows)?.unique(stage)
    }

    pub(super) fn key_field(&self) -> Option<Atom> {
        self.key.map(|(field, _)| field)
    }
}

impl ChildWrite<Slot> {
    fn unique(self, stage: &Abstract) -> Option<ChildWrite> {
        let child = views::single(stage, self.child)?;
        Some(ChildWrite { parent: self.parent, atom: self.atom, child, register: self.register,
            key: self.key, payload: self.payload })
    }

    /// The key can read a second own field. Establish independence before
    /// visiting the write so the induction range also reaches its operand.
    fn targets(stage: &Abstract, code: &[WideInstruction], rows: &[Option<Snapshot>]) -> Option<Self> {
        let [load, setup @ .., store] = code else { return None };
        if load.op() != Op::GetField || store.op() != Op::SetIndex
            || code.iter().any(|i| i.returns_from_frame() || i.writes_current_this() || super::clobbers_receiver(stage, *i))
        { return None }
        let Effect::Field { base, atom, access: Access::Read(register, _) } = rows[0].as_ref()?.effect? else { return None };
        let parent = views::single(stage, base)?;
        Store::own_literal(stage, parent, atom)?;
        let next = rows.get(1)?.as_ref()?;
        let child = next.slots[register.index()];
        if store.register_b() != register { return None }
        if views::plain_indexed(stage, child)?.contains(&parent) { return None }
        let (key, constants) = match setup {
            [read, rest @ ..] if read.op() == Op::GetField => {
                let Effect::Field { base, atom: field, access: Access::Read(dst, _) } = next.effect? else { return None };
                if field == atom || views::single(stage, base)? != parent
                    || dst == register || dst != store.register_c() { return None }
                Store::own_literal(stage, parent, field)?;
                (Some((field, dst)), rest)
            }
            _ => (None, setup),
        };
        // A repeated read is a value identity only for the same own
        // field of the same unclobbered receiver, never by site alone.
        let payload = if let [value] = constants && value.op() == Op::GetField {
            use crate::bytecode::{FieldBase, FieldLookup};
            let (field, key_reg) = key?;
            let dst = value.defined_register()?;
            if dst != store.register_a() || [key_reg, register].contains(&dst) { return None }
            for ins in [setup[0], *value] {
                let FieldLookup::Atom { base, atom, .. } = ins.field_lookup()? else { return None };
                let receiver = if stage.bare.is_some() { base.register_index()?.index() == 0 }
                    else { base == FieldBase::THIS };
                if !receiver || atom != field { return None }
            }
            IndexedValue::Key
        } else if constants.is_empty() && key.is_some() {
            let arg = store.register_a();
            // The register is already evaluated. Only a method summary
            // needs to bind it to a particular formal parameter.
            if [register, store.register_c()].contains(&arg) { return None }
            IndexedValue::Argument(arg)
        } else {
            for ins in constants {
                let dst = ins.defined_register()?;
                if ins.op() != Op::LoadConst || dst == register || key.is_some_and(|(_, r)| r == dst) {
                    return None;
                }
            }
            IndexedValue::Constant(())
        };
        Some(Self { parent, atom, child, register, key, payload })
    }

    /// Both field preservation and dead-store elimination need the same
    /// checked write. Only the latter must additionally exclude observers.
    pub(super) fn ending_at(stage: &Abstract, code: &[WideInstruction], rows: &[Option<Snapshot>],
        pc: usize) -> Option<(usize, Self)> {
        let ins = code[pc];
        let last = code[..pc].iter().rposition(|i| i.op() != Op::LoadConst)?;
        let last = if last >= 2 && code[last].op() == Op::GetField
            && code[last].register_a() == ins.register_a()
            && code[last - 1].op() == Op::GetField
            && code[last - 1].register_a() == ins.register_c() { last - 1 } else { last };
        let start = if last > 0 && code[last].op() == Op::GetField
            && code[last].register_a() == ins.register_c() { last - 1 } else { last };
        Some((start, Self::addressed(stage, &code[start..=pc], &rows[start..=pc])?))
    }

    fn checked(stage: &Abstract, code: &[WideInstruction], rows: &[Option<Snapshot>]) -> Option<Self> {
        Self::with_argument(stage, code, rows, |key| key.ty.is_int32(),
            |value| value.ty.is_int32().then_some(()))
    }

    /// A store of an already evaluated record has the same address and
    /// observers as a scalar store. Keep its producer and any aliases live.
    fn addressed(stage: &Abstract, code: &[WideInstruction], rows: &[Option<Snapshot>]) -> Option<Self> {
        Self::with_argument(stage, code, rows, |key| stage.plain_element_key(key.ty), |value| {
            if !value.ty.is_int32() { views::objects(stage, value)?; }
            Some(())
        })
    }

    /// The interpreter can refine an exact numeric key to a field.
    /// Recheck that key against the current shape, then apply the same
    /// payload proof used for a general element.
    fn stored(stage: &Abstract, ins: WideInstruction, row: &Snapshot) -> Option<(Slot, Slot)> {
        match row.effect? {
            Effect::Element { base, write: Some(value), .. } => Some((base, value)),
            Effect::Field { base, .. } => Some((base, Store::plain_write(stage, ins, row, None)?.1)),
            _ => None,
        }
    }

    fn with_argument(stage: &Abstract, code: &[WideInstruction], rows: &[Option<Snapshot>],
        accepts_key: impl FnOnce(Slot) -> bool, argument: impl FnOnce(Slot) -> Option<()>) -> Option<Self> {
        let path = Self::targets(stage, code, rows)?;
        let pc = code.len() - 1;
        let row = rows[pc].as_ref()?;
        // A range proves a nonthrowing integer key, but cannot forward
        // one particular element. Exact forwarding stays with Store.
        let child = match path.key {
            Some((_, key)) => {
                let (base, value) = Self::stored(stage, code[pc], row)?;
                if !accepts_key(row.slots[key.index()]) { return None }
                match path.payload {
                    IndexedValue::Constant(()) => { super::super::fresh::exact_int(value)?; }
                    IndexedValue::Argument(_) => argument(value)?,
                    IndexedValue::Key => {
                        let Effect::Field { base, atom, access: Access::Read(..) } = rows[pc-1].as_ref()?.effect? else { return None };
                        if atom != path.key?.0 || views::single(stage, base)? != path.parent || !value.ty.is_int32() { return None }
                    }
                }
                base
            }
            _ => {
                let site = Store::indexed(stage, pc, code[pc], row)?.site;
                return (views::single(stage, path.child)? == site).then_some(path);
            }
        };
        (path.child == child).then_some(path)
    }
}

/// A missing element is harmless only when lookup cannot invoke a hook.
/// Key conversion must not run guest code or throw.
pub(super) fn plain_read(stage: &Abstract, read: WideInstruction, row: &Snapshot) -> Option<Register> {
    if !stage.closed() || stage.escaped() || read.op() != Op::GetIndex || read.returns_from_frame() {
        return None
    }
    let Effect::Element { base, write: None, .. } = row.effect? else { return None };
    let receiver = read.operand_b().register_index()?;
    let key = read.operand_c().register_index()?;
    if row.slots[receiver.index()] != base || !stage.plain_element_key(row.slots[key.index()].ty) { return None }
    views::plain_indexed(stage, base)?;
    Some(receiver)
}

/// A copy can read its own destination or another version's destination.
/// Start with plain transfers whose temporary dies at the store. Remove
/// transfers with an outside reader until the remaining set is closed.
/// No effects or subscriptions change while proving the group.
fn unread_copies(stage: &Abstract, program: &ResidualProgram, context: super::DecodeContext<'_>, solution: &super::Solution)
    -> std::collections::BTreeMap<(usize, usize), Site>
{
    use crate::staged::abstract_objects::ELEMENTS;
    let mut copies = std::collections::BTreeMap::new();
    for (index, body) in solution.solved.iter().enumerate() {
        let Some(body) = body else { continue };
        let Some(source) = &solution.bodies[body.source as usize] else { continue };
        for (pc, pair) in source.code.windows(2).enumerate().skip(1) {
            let (read, write) = (pair[0], pair[1]);
            if read.op() != Op::GetIndex || write.op() != Op::SetIndex
                || body.leaders.contains(pc + 1) || pc + 2 >= source.code.len()
                || read.defined_register() != Some(write.register_a())
            { continue }
            let Some(row) = &body.before[pc] else { continue };
            let Some(target) = &body.before[pc + 1] else { continue };
            if plain_read(stage, read, row).is_none()
                || !source.dead_at(program, body.source, pc + 2, write.register_a())
            { continue }
            let Some((site, _)) = Store::plain_write(stage, write, target, None) else { continue };
            if solution.readers.observers(site, ELEMENTS).next().is_some()
                || Store::published_cell(stage, body, &source.code, pc + 1).is_some()
                || Sweep::prove(body, super::guard::Prefix { code: &source.code, context }, pc + 1)
                    .is_some()
            {
                copies.insert((index, pc), site);
            }
        }
    }
    loop {
        let live: Vec<_> = copies.iter().filter_map(|(&point, &site)| {
            let readers = &solution.readers;
            (readers.observers(site, ELEMENTS).next().is_some()
                && !readers.reads_covered(site, ELEMENTS, |at| copies.contains_key(&at)))
                .then_some(point)
        }).collect();
        if live.is_empty() { return copies }
        for point in live { copies.remove(&point); }
    }
}

// Keep live operand producers. Only the plain write and dead reads vanish. Whole-object observers and aliases subscribe to the same site.
#[cold]
pub(in crate::staged::abstract_program) fn discard_unread(stage: &mut Abstract, program: &ResidualProgram, context: super::DecodeContext<'_>, solution: &mut super::Solution) {
    use crate::staged::abstract_objects::ELEMENTS;
    // Release forwarded readers before testing writes in any body.
    for (index, body) in solution.solved.iter_mut().enumerate() {
        let Some(body) = body else { continue };
        let Some(source) = &solution.bodies[body.source as usize] else { continue };
        for pc in 1..source.code.len() {
            let read = source.code[pc];
            let Some(row) = body.before[pc].as_ref() else { continue };
            // A silent transfer consumes no register in the residual.
            // Check liveness on its selected edge, including fallthrough.
            if read.op() == Op::JumpBinaryFalse && !body.leaders.contains(pc)
                && let Some(next) = super::guard::successor(context, read, row, pc)
                && (pc + 1..source.code.len()).contains(&next)
                && !stage.escaped()
            {
                // A guard can consume a path of field reads. Walk backward
                // only across reads already proved removable, stopping at
                // a live result, an observable lookup or an incoming edge.
                for load in (0..pc).rev() {
                    let ins = source.code[load];
                    if ins.op() != Op::GetField || ins.returns_from_frame()
                        || body.leaders.contains(load + 1) { break }
                    let Some(Effect::Field { base, atom, access: Access::Read(dst, _) }) =
                        body.before[load].as_ref().and_then(|r| r.effect) else { break };
                    let Some(parent) = views::single(stage, base) else { break };
                    if !source.dead_at(program, body.source, next, dst) { break }
                    // Preserve the private-record proof for delegated owners.
                    // A missing Lua key can otherwise expose an __index hook.
                    let private = Store::own_literal(stage, parent, atom).is_some()
                        && views::single(stage, body.before[load + 1].as_ref().unwrap().slots[dst.index()])
                            .is_some_and(|child| stage.plain_indexed_literal(child).is_some());
                    if !private && (stage.objects.links.contains_key(&parent)
                        || !stage.plain_field_read(base, atom)) { break }
                    body.before[load].as_mut().unwrap().effect = Some(Effect::Virtual);
                    solution.readers.retire_read(parent, atom, (index, load));
                }
                continue
            }
            let (receiver, cell) = match (read.op(), row.effect) {
                (Op::GetIndex, Some(Effect::Element { write: None, .. })) => {
                    let Some(reg) = plain_read(stage, read, row) else { continue };
                    let Some(dst) = read.defined_register() else { continue };
                    let next = pc + 1;
                    if next >= source.code.len() { continue }
                    if !source.dead_at(program, body.source, next, dst) { continue }
                    body.before[pc].as_mut().unwrap().effect = Some(Effect::Virtual);
                    (reg, ELEMENTS)
                }
                (Op::GetIndex, Some(Effect::Constant(_))) => (read.register_b(), ELEMENTS),
                (Op::GetIndex, Some(Effect::Sum(sum))) => {
                    // The inverse step has no remaining consumer. Reuse its
                    // numeric row for the forwarded sum and its temporary
                    // for the read, preserving the original result register.
                    let Some(key) = read.operand_c().register_index() else { continue };
                    let offset = source.code[pc - 1];
                    if offset.op() != Op::Binary || offset.defined_register() != Some(key)
                        || body.leaders.contains(pc) || !source.dead_at(program, body.source, pc + 1, key)
                        || !matches!(body.before[pc - 1].as_ref(), Some(r) if r.effect.is_none()) { continue }
                    let Some(result) = body.normal_result(pc, read, read.register_a()) else { continue };
                    if !result.ty.is_int32() { continue }
                    body.before[pc - 1].as_mut().unwrap().effect = Some(Effect::Sum(sum));
                    let read_row = body.before[pc].as_mut().unwrap();
                    read_row.slots[key.index()] = result;
                    read_row.effect = Some(Effect::Alias(key));
                    (read.register_b(), ELEMENTS)
                }
                (Op::GetIndex, Some(Effect::Alias(src))) if src != read.register_b()
                    && (read.operand_c().register_index() == Some(src)
                        || views::objects(stage, row.slots[src.index()]).is_some()) => (read.register_b(), ELEMENTS),
                (Op::GetField, Some(Effect::Constant(_))) => {
                    let Some(crate::bytecode::FieldLookup::Atom { base, atom, .. }) = read.field_lookup() else { continue };
                    let Some(reg) = base.register_index() else { continue };
                    (reg, atom)
                }
                _ => continue,
            };
            let row = body.before[pc].as_ref().unwrap();
            let Some(children) = views::objects(stage, row.slots[receiver.index()]) else { continue };
            if cell != ELEMENTS && !matches!(children, [child] if Store::own_literal(stage, *child, cell).is_some()) { continue }
            for &child in children {
                solution.readers.retire_read(child, cell, (index, pc));
            }
            if pc < 2 { continue }
            let load = if pc >= 3 && cell == ELEMENTS && source.code[pc-1].op() == Op::Binary
                && source.code[pc-2].op() == Op::GetField
            {
                let load = if source.code[pc-2].defined_register() == Some(receiver) { pc - 2 } else { pc - 3 };
                if (load+1..pc).any(|at| crate::staged::meaning_residual::reads_register(source.code[at], receiver)
                    || source.code[at].written_registers().any(|r| r == receiver)) { continue }
                load
            } else if source.code[pc - 1].op() == Op::LoadConst {
                if source.code[pc - 1].defined_register() == Some(receiver) { continue }
                pc - 2
            } else { pc - 1 };
            let Some(Effect::Field { base, atom, access: Access::Read(dst, _) }) =
                body.before[load].as_ref().and_then(|r| r.effect) else { continue };
            let Some(parent) = views::single(stage, base) else { continue };
            if dst == receiver && source.code[load].op() == Op::GetField
                && Store::own_literal(stage, parent, atom).is_some()
                && !(load + 1..=pc).any(|at| body.leaders.contains(at))
                && source.dead_at(program, body.source, pc + 1, dst)
            {
                body.before[load].as_mut().unwrap().effect = Some(Effect::Virtual);
                solution.readers.retire_read(parent, atom, (index, load));
            }
        }
    }
    // Forwarded reads no longer observe the storage. Decide all remaining
    // transfers together before removing any of their subscriptions.
    for ((index, pc), _) in unread_copies(stage, program, context, solution) {
        let body = solution.solved[index].as_mut().unwrap();
        let row = body.before[pc].as_mut().unwrap();
        let Some(Effect::Element { base, .. }) = row.effect else { unreachable!() };
        for &site in stage.sites(base.value) {
            solution.readers.retire_read(site, ELEMENTS, (index, pc));
        }
        row.effect = Some(Effect::Virtual);
        body.before[pc + 1].as_mut().unwrap().effect = Some(Effect::Virtual);
    }
    for (index, body) in solution.solved.iter_mut().enumerate() {
        let Some(body) = body else { continue };
        let Some(source) = &solution.bodies[body.source as usize] else { continue };
        for (pc, ins) in source.code.iter().enumerate() {
            if ins.op() != Op::SetIndex { continue }
            let Some((start, write)) = ChildWrite::ending_at(stage, &source.code, &body.before, pc) else { continue };
            let load = pc + 4;
            if start + 3 == pc && load < source.code.len()
                && let Some(child) = views::single(stage, write.child)
                && let Some((_, slot)) = Readback::forward(stage, &source.code, &body.before, &body.leaders, load)
                && let Some(value) = super::super::fresh::exact_int(slot)
                && let Some((field, _)) = write.key
                && matches!(body.before[load].as_ref().and_then(|r| r.effect), Some(Effect::Element { write: None, .. }))
                && (load-2..load).all(|at| source.dead_at(program, body.source, load + 1, source.code[at].register_a()))
            {
                for (at, atom) in [(load-2, write.atom), (load-1, field)] {
                    body.before[at].as_mut().unwrap().effect = Some(Effect::Virtual);
                    solution.readers.retire_read(write.parent, atom, (index, at));
                }
                body.before[load].as_mut().unwrap().effect = Some(Effect::Constant(value));
                solution.readers.retire_read(child, ELEMENTS, (index, load));
            }
            if (start+1..=pc).any(|at| body.leaders.contains(at))
                || stage.sites(write.child.value).iter().any(|&site| solution.readers.observers(site, ELEMENTS).next().is_some())
                || !source.dead_at(program, body.source, pc + 1, write.register)
            { continue }
            if let Some((field, _)) = write.key {
                for at in start + 1..pc {
                    let input = source.code[at];
                    if input.op() == Op::GetField && source.dead_at(program, body.source, pc + 1, input.register_a()) {
                        body.before[at].as_mut().unwrap().effect = Some(Effect::Virtual);
                        solution.readers.retire_read(write.parent, field, (index, at));
                    }
                }
            }
            body.before[start].as_mut().unwrap().effect = Some(Effect::Virtual);
            body.before[pc].as_mut().unwrap().effect = Some(Effect::Virtual);
            solution.readers.retire_read(write.parent, write.atom, (index, start));
        }
    }
}

/// A repeated own-field path identifies the same element even when its
/// integer key varies between visits. The entire interval must be straight
/// line and the child must be distinct from the receiver supplying the key.
pub(in crate::staged) struct Readback {
    pub(in crate::staged) destination: Register,
    pub(in crate::staged) value: WideInstruction,
}

impl Readback {
    pub(in crate::staged) fn at(code: &[WideInstruction], at: usize) -> Option<Self> {
        use crate::bytecode::{FieldBase, FieldLookup};
        let rows = code.get(at.checked_sub(4)?..at + 4)?;
        let &[base, key, value, store, left, child, index, read] = rows else { return None };
        if value.op() != Op::LoadConst || store.op() != Op::SetIndex || read.op() != Op::GetIndex
            || rows.iter().any(|i| i.returns_from_frame() || i.writes_current_this())
        { return None }
        if base.op() != Op::GetField || key.op() != Op::GetField { return None }
        let FieldLookup::Atom { base: owner, .. } = base.field_lookup()? else { return None };
        if owner != FieldBase::THIS {
            let r = owner.register_index()?;
            if rows.iter().flat_map(|i| i.written_registers()).any(|dst| dst == r) { return None }
        }
        for (ins, atom) in [(base, base.atom_index()), (key, key.atom_index()), (left, key.atom_index()),
            (child, base.atom_index()), (index, key.atom_index())] {
            if ins.op() != Op::GetField { return None }
            let FieldLookup::Atom { base, atom: name, .. } = ins.field_lookup()? else { return None };
            if base != owner || name != atom { return None }
        }
        let input = [base.register_a(), key.register_a(), value.register_a()];
        let output = [child.register_a(), index.register_a(), read.register_a()];
        let distinct = |[a,b,c]: [_; 3]| a != b && a != c && b != c;
        if input != [store.register_b(), store.register_c(), store.register_a()]
            || !distinct(input) || !distinct(output) || output.contains(&left.register_a())
            || read.register_b() != output[0] || read.operand_c().register_index()? != output[1]
        { return None }
        Some(Self { destination: read.register_a(), value })
    }

    pub(in crate::staged) fn forward(stage: &Abstract, code: &[WideInstruction], rows: &[Option<Snapshot>],
        leaders: &crate::bitset::BitSet, pc: usize) -> Option<(Register, Slot)> {
        let at = pc.checked_sub(3)?;
        let read = Self::at(code, at)?;
        if (at-3..=pc).any(|i| leaders.contains(i)) { return None }
        ChildWrite::prove(stage, &code[at-4..at], &rows[at-4..at])?;
        let value = rows[at-1].as_ref()?.slots[read.value.register_a().index()];
        super::super::fresh::exact_int(value)?;
        Some((read.destination, value))
    }
}

/// Every normal return has written the same function of the key through this own
/// field. A later visit may repeat the key, but cannot change the value.
#[derive(Clone, PartialEq)]
pub(super) struct FirstWrite {
    parent: Site,
    field: Atom,
    key: Atom,
    child: Coverage,
    value: IndexedValue<Slot, Register>,
    run: Option<UnitWrites>,
}

/// A replacement before a common store preserves the last write only.
/// Earlier keys may have been discarded with their old storage.
#[derive(Clone, PartialEq)]
enum Coverage {
    Stable(Site),
    Last(Slot),
}

/// What survives between the incoming state and the final indexed store.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PrefixProof {
    Unknown,
    EntryKey,
    // No preceding operations can replace the child or overwrite an element.
    AppendOnly,
    // The replacement preserves every index in this interval on both sides of the guard.
    Copied(IntRange, Option<ChildBound>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct ChildBound {
    atom: Atom,
    min: i64,
    change: Option<GuardedChange>,
}

/// If the child stays, its bound covers the tested field. If replaced,
/// the builder changes that very same bound by at least this delta.
#[derive(Clone, Copy, PartialEq, Eq)]
struct GuardedChange {
    tested: Atom,
    delta: i64,
}

/// Every execution reaching publication has copied at least this interval.
/// The lowest possible bound gives the common prefix of all unit sweeps.
struct Sweep {
    entry: usize,
    limit: Option<(Register, usize)>,
    covered: IntRange,
    publish: usize,
}

/// On the taken edge of a negated greater-than test the left operand
/// is bounded by the right. Callers prove both inputs are integers.
fn upper_bound(test: WideInstruction, context: super::DecodeContext<'_>) -> Option<(Register, Register)> {
    use crate::staged::{Comparison, Operation};
    use crate::vm::operations::NumberRelation;
    let Operation::CompareJump { comparison: Comparison::Relation {
        relation: NumberRelation::GreaterThan, .. }, left, right, negate: true } =
        Operation::<(), ()>::decode(test, context)? else { return None };
    Some((left.register_index()?, right.register_index()?))
}

impl Sweep {
    /// A guarded replacement establishes a lower bound on both exits.
    /// Keeping the child implies its bound is at least the tested cursor.
    /// Publishing the builder result gives the bound of its actual input.
    /// Import the minimum only at the next invocation on the same owner.
    fn bound(&self, stage: &Abstract, calls: &super::Calls, body: &Solved,
        path: super::guard::Prefix<'_>, parent: Site, field: Atom, target: Site,
        program: &ResidualProgram) -> Option<ChildBound> {
        use super::super::reaching::Forward;
        let (limit, before) = self.limit?;
        let code = path.code;
        let rows = &body.before;
        let (branch, test) = path.prior(rows).find(|(_, op)| op.op() != Op::GetField)?;
        let (cursor, bound) = upper_bound(test, path.context)?;
        if test.jump_target() as usize != self.publish + 1 || branch < 3
            || self.publish + 3 != code.len() || branch >= self.entry { return None }
        let receiver = Register::from_raw(0);
        let (tested, dst) = Store::receiver_read(stage, code[branch-3], rows[branch-3].as_ref()?, receiver, parent)?;
        if dst != cursor || code[branch-2..branch].iter().any(|i| i.register_a() == cursor)
            || bound != code[branch-1].register_a() { return None }
        let owner = super::FieldBase::register(receiver);
        let child = super::guard::ChildPath::read(program, &code[branch-2..branch], owner)?;
        if child.parent != field || stage.aliases_elements(child.key) { return None }
        let load = (0..before).rev().find(|&pc| code[pc].written_registers().any(|r| r == limit))?;
        if load <= branch + 1 || code[load].register_a() != limit
            || super::guard::ChildPath::read(program, &code[load-1..=load], owner)? != child { return None }
        // No other path to publication or mutation of the incoming child.
        let buffer = code[self.publish].register_a();
        let (make, _, input) = Forward::payload(stage, target, Some(child.key), buffer,
            branch+1..self.entry, rows, code, path.context, Some(&calls.proofs))?;
        if code[branch+1..self.entry].iter().enumerate().any(|(i, ins)|
            crate::bytecode::jump_edge(*ins).is_some() || (ins.op() == Op::Call && branch+1+i != make))
            || code[self.entry..self.publish].iter().any(|ins| ins.written_registers().any(|r| r == buffer))
        { return None }
        let kept = rows[branch].as_ref()?.slots[cursor.index()].ty.int_range()?;
        let installed = rows[make].as_ref()?.slots[input.index()].ty.int_range()?;
        let change = (|| {
            // The same nested field must feed the arithmetic directly.
            // The selected arm above excludes intervening stores and calls.
            let op = make.checked_sub(1)?;
            if op < branch + 3
                || super::guard::ChildPath::read(program, &code[op-2..op], owner)? != child { return None }
            let arithmetic = crate::staged::abstract_flow::IntegerArithmetic::read(
                code[op], rows[op].as_ref()?, path.context)?;
            let delta = arithmetic.minimum_change(code[op-1].register_a(), input)?;
            Some(GuardedChange { tested, delta })
        })();
        Some(ChildBound { atom: child.key, min: kept.min.min(installed.min), change })
    }


    fn prove(body: &Solved, path: super::guard::Prefix<'_>, pc: usize) -> Option<Self> {
        use crate::staged::{counted_loop::{CountedLoop, LoopPhase}, induction};
        let code = path.code;
        let rows = &body.before;
        let load = pc.checked_sub(2)?;
        let read = code[pc - 1];
        let write = code[pc];
        if read.op() != Op::GetIndex || write.op() != Op::SetIndex
            || read.defined_register()? != write.register_a()
            || code[load].defined_register()? != read.operand_b().register_index()? { return None }
        let key = read.operand_c().register_index()?;
        let target = write.register_b();
        if write.register_c() != key || key == target || code[load].op() != Op::GetField
            || code[load..=pc].iter().any(|ins| ins.written_registers().any(|r| r == key || r == target))
        { return None }
        let exact = super::super::fresh::exact_int;
        let (entry, publish, first, last, limit) = match code.get(pc + 1)?.op() {
            Op::CountedLoopStep => {
                let entry = load.checked_sub(2)?;
                let prep = CountedLoop::decode(code[entry])?;
                let step = CountedLoop::decode(code[pc + 1])?;
                let window = prep.window;
                let init = code[entry + 1];
                if prep.phase != LoopPhase::Prep || step.window != window
                    || step.phase != (LoopPhase::Step { register: key })
                    || prep.target as usize != pc + 2 || step.target as usize != load
                    || init.op() != Op::Move || init.register_a() != key || init.register_b() != window.counter()
                    || window.registers().iter().any(|&r| r == target || r == key
                        || code[load..=pc].iter().any(|ins| ins.written_registers().any(|dst| dst == r)))
                { return None }
                let slots = &rows[entry].as_ref()?.slots;
                let first = exact(slots[window.counter().index()])?.as_int()?;
                let limit = slots[window.limit().index()].ty.int_range()?;
                if exact(slots[window.step().index()])?.as_int()? != 1 || limit.min < i64::from(first) {
                    return None
                }
                (entry, pc + 2, first, limit.min, Some((window.limit(), entry)))
            }
            Op::IncDec => {
                let test = load.checked_sub(1)?;
                let back = *code.get(pc + 2)?;
                if back.op() != Op::Jump || code[test].op() != Op::JumpBinaryFalse
                    || code[test].jump_target() as usize != pc + 3 { return None }
                let head = back.jump_target() as usize;
                let entry = head.checked_sub(1)?;
                if head > test { return None }
                let init = code[entry];
                let (counter, bound, strict) = induction::bounds(code[test])?;
                if counter != key || init.op() != Op::LoadConst || init.register_a() != key
                    || induction::unit_increment(code[pc + 1], key).is_none()
                    || code[head..test].iter().any(|ins| ins.op() != Op::GetField
                        || ins.written_registers().any(|r| r == target || r == key))
                { return None }
                let first = path.context.constant(init.constant_index())?.immediate()?.as_int()?;
                let limit = rows[test].as_ref()?.slots[bound.index()].ty.int_range()?;
                if limit.min < i64::from(first) + i64::from(strict) { return None }
                (entry, pc + 3, first, limit.min - i64::from(strict), (!strict).then_some((bound, test)))
            }
            _ => return None,
        };
        // No outside edge may bypass initialization or enter at publication.
        if code[..entry].iter().copied().filter_map(crate::bytecode::jump_edge)
            .any(|to| (entry + 1..=publish).contains(&to)) { return None }
        let store = *code.get(publish)?;
        if !matches!(store.op(), Op::SetField | Op::SetFieldStrict) || store.register_a() != target {
            return None
        }
        let covered = IntRange { min: i64::from(first), max: last }.intersect(IntRange::FULL)?;
        Some(Self { covered, publish, entry, limit })
    }
}

impl PrefixProof {
    /// The entry-key proof has already excluded calls with effects and
    /// checked every selected read. Require the only writes to transfer
    /// a cell unchanged and publish its destination on the same path.
    fn copied(calls: &super::Calls, program: &ResidualProgram, stage: &Abstract, body: &Solved, path: super::guard::Prefix<'_>,
        parent: Site, field: Atom) -> Option<Self> {
        let rows = &body.before;
        let code = path.code;
        let mut writes = path.prior(rows).filter(|(_, ins)|
            matches!(ins.op(), Op::SetIndex | Op::SetField | Op::SetFieldStrict));
        let (pc, write) = writes.next()?;
        let (next, publish) = writes.next()?;
        if writes.next().is_some() || publish.register_b().index() != 0 || write.op() != Op::SetIndex { return None }
        let (target, sweep) = if next == pc + 1 {
            (Store::published_cell(stage, body, code, pc)?, None)
        } else {
            let sweep = Sweep::prove(body, path, pc)?;
            if next != sweep.publish { return None }
            (Store::plain_write(stage, write, rows[pc].as_ref()?, None)?.0, Some(sweep))
        };
        let Effect::Field { base, atom, .. } = rows[next].as_ref()?.effect? else { return None };
        if target == parent || views::single(stage, base)? != parent || atom != field { return None }
        let read = pc.checked_sub(1)?;
        let row = rows[read].as_ref()?;
        let buffer = plain_read(stage, code[read], row)?;
        if code[read].defined_register()? != write.register_a() { return None }
        let load = code[..read].iter().rposition(|ins| ins.written_registers().any(|r| r == buffer))?;
        if (load + 1..=pc).any(|at| body.leaders.contains(at)) { return None }
        let (key, dst) = Store::receiver_read(stage, code[load], rows[load].as_ref()?,
            Register::from_raw(0), parent)?;
        if key != field || dst != buffer { return None }
        if let Some(sweep) = sweep {
            if load + 2 != pc { return None }
            let bound = sweep.bound(stage, calls, body, path, parent, field, target, program);
            return Some(Self::Copied(sweep.covered, bound))
        }
        let exact = super::super::fresh::exact_int;
        let index = exact(row.slots[code[read].operand_c().register_index()?.index()])?.as_int()?;
        let stored = exact(rows[pc].as_ref()?.slots[write.register_c().index()])?.as_int()?;
        (index == stored).then_some(Self::Copied(IntRange::singleton(index), None))
    }
}

/// A single invocation can establish its final element without proving
/// that older elements survived a change of storage.
#[derive(Clone, PartialEq)]
pub(super) enum Writes {
    Counted(FirstWrite),
    Last { parent: Site, field: Atom, key: Atom, prefix: PrefixProof, value: IndexedValue<Slot, Register>, step: UnitWrites },
}

impl Writes {
    /// The normal tail accessed a plain buffer and then wrote only
    /// the distinct cursor field. Retain the type, never a site identity.
    pub(super) fn buffer(&self, site: Site) -> Option<super::ArgumentField<super::super::Type>> {
        let Self::Last { parent, field, key, .. } = *self else { return None };
        (site == parent && field != key).then_some(super::ArgumentField {
            site, atom: field, value: super::super::Type::language(crate::ValueType::Object),
        })
    }


    // Only a single additive update of the same receiver field can
    // extend an initial write to a contiguous prefix.
    fn progression(set: &crate::staged::program_set::ProgramSet<'_>, body: &Solved, at: usize, end: usize) -> Option<UnitWrites> {
        use crate::staged::{NumberOperation, Operation};
        use crate::vm::operations::CheckedInt32Stage;
        let (program, local) = set.function(body.source);
        let f = program.function(local as usize);
        if !(3..=4).contains(&end.checked_sub(at)?) { return None }
        let [read, arithmetic, write] = [at, at + 1, at + 2].map(|pc| f.instruction_at(pc));
        if read.op() != Op::GetField || (end == at + 4 && f.instruction_at(at + 3).op() != Op::LoadConst)
            || !matches!(write.op(), Op::SetField | Op::SetFieldStrict | Op::SetThisFieldStrict) { return None }
        let crate::bytecode::FieldLookup::Atom { base, .. } = read.field_lookup()? else { return None };
        match (base, write.op()) {
            (crate::bytecode::FieldBase::THIS, Op::SetThisFieldStrict) => {}
            (_, Op::SetField | Op::SetFieldStrict) if base.register_index()?.index() == 0 && write.register_b().index() == 0 => {}
            _ => return None,
        }
        let Operation::Number(NumberOperation::Arithmetic(add)) =
            Operation::<u64, ()>::decode_generic(arithmetic)? else { return None };
        if !add.operation.is_additive() || add.left.register_index()? != read.register_a()
            || write.register_a() != add.destination { return None }
        let rhs = set.context(body.source).constant(usize::from(add.right.constant_index()?))?.immediate()?.as_int()?;
        let input = body.before[at + 1].as_ref()?.slots[read.register_a().index()].ty.int_range()?;
        if !input.fits_int32() || input.max >= i64::from(i32::MAX) { return None }
        UnitWrites::prove(add.operation.apply(&mut CheckedInt32Stage, 0, rhs)?)
    }

    pub(super) fn prove(calls: &super::Calls, stage: &mut Abstract, set: &crate::staged::program_set::ProgramSet<'_>, body: &Solved) -> Option<Self> {
        use crate::bytecode::{FieldBase, FieldLookup};
        use super::Stored;
        let entry = body.entries.first()?.as_ref()?;
        let (program, local) = set.function(body.source);
        let f = program.function(local as usize);
        if !f.handlers.is_empty() || body.exits.abrupt.is_some() || !body.edge_checks.is_empty()
            || f.kind.is_async() || f.kind.is_generator() || body.before.len() < 5 { return None }
        if !entry.stored.iter().any(|s| matches!(s, Stored::CountedReceiver { .. })) {
            if !entry.stored.iter().any(|s| matches!(s, Stored::ArgumentField(field) if field.value.is_int32())) { return None }
            // Only the last write survives an arbitrary replacement. All normal
            // exits must pass through the same uninterrupted store and step.
            let (write, end) = super::post::return_tail(set, body)?;
            let at = write.checked_sub(2)?;
            let start = at.checked_sub(3)?;
            let code = [start, start + 1, start + 2].map(|pc| f.instruction_at(pc));
            // A last write carries the actual parameter, including object
            // identity. The unit progression below still requires an integer.
            let path = ChildWrite::<Slot>::addressed(stage, &code, &body.before[start..at])?;
            let key = path.key?.0;
            if !entry.stored.iter().any(|s| matches!(*s, Stored::ArgumentField(field)
                if field.site == path.parent && field.atom == key && field.value.is_int32())) { return None }
            let receiver = Register::from_raw(0);
            for pc in start..=end {
                body.before[pc].as_ref()?;
                if pc > start && body.leaders.contains(pc) { return None }
            }
            for (pc, field) in [(start, path.atom), (start + 1, key), (at, key)] {
                let (atom, _) = Store::receiver_read(stage, f.instruction_at(pc), body.before[pc].as_ref()?, receiver, path.parent)?;
                if atom != field { return None }
            }
            let Effect::Field { atom, access: Access::Store(_), .. } = body.before[at+2].as_ref()?.effect? else { return None };
            if atom != key { return None }
            let (_, value) = ChildWrite::<Slot>::stored(stage, code[2], body.before[at-1].as_ref()?)?;
            let value = if super::super::fresh::exact_int(value).is_some() {
                IndexedValue::Constant(value)
            } else {
                let IndexedValue::Argument(arg) = path.payload else { return None };
                // A parameter is an origin only until its first assignment.
                if arg.index() >= f.fixed_parameters() || f.rest || f.arguments_slot.is_some()
                    || f.instructions().take(at).any(|ins| ins.written_registers().any(|r| r == arg)) { return None }
                IndexedValue::Argument(arg)
            };
            // The key need not still be the incoming field. Reuse the
            // field-read proof, including its checks on every loop edge.
            let prefix: Vec<_> = f.instructions().take(start + 2).collect();
            let path_to_key = super::guard::Prefix { code: &prefix, context: set.context(body.source) };
            let prefix = if super::argument_read(calls, stage, path_to_key, &body.before, &entry.stored).is_none() {
                PrefixProof::Unknown
            } else if path_to_key.prior(&body.before).all(|(_, ins)| ins.op() == Op::GetField) {
                // The entry-key proof checked these reads for side effects.
                // Only decided, silent transfers disappear from this path.
                PrefixProof::AppendOnly
            } else {
                PrefixProof::copied(calls, program, stage, body, path_to_key, path.parent, path.atom)
                    .unwrap_or(PrefixProof::EntryKey)
            };
            return Some(Self::Last { parent: path.parent, field: path.atom, key, prefix, value,
                step: Self::progression(set, body, at, end)? })
        }
        let start = super::EntryPath::start(stage, set.context(body.source), &body.before, f.instructions())?;
        if body.before.len().checked_sub(start)? < 5 { return None }
        let join = if (0..4).any(|i| f.instruction_at(start + i).op() == Op::JumpBinaryFalse) {
            let code: Vec<_> = f.instructions().collect();
            let proof = calls.guarded_store(stage, &code, start, body.before[start].as_ref()?,
                &entry.stored, set, body.source)?;
            let join = proof.replacement_join?;
            if proof.update <= join || body.before.len().checked_sub(join)? < 5 { return None }
            Some(join)
        } else { None };
        let start = join.unwrap_or(start);
        let prefix = [0, 1, 2, 3].map(|offset| f.instruction_at(start + offset));
        let len = if prefix[2].op() == Op::SetIndex { 3 } else { 4 };
        let at = start + len;
        let path = ChildWrite::<Slot>::checked(stage, &prefix[..len], &body.before[start..at])?;
        let child = match join {
            Some(_) if matches!(path.payload, IndexedValue::Key) => Coverage::Last(path.child),
            Some(_) => return None,
            None => Coverage::Stable(views::single(stage, path.child)?),
        };
        if let IndexedValue::Argument(arg) = path.payload
            && (arg.index() != usize::from(stage.bare.is_some())
                || arg.index() >= f.fixed_parameters() || f.rest || f.arguments_slot.is_some()) { return None }
        let key = path.key?.0;
        for ins in &prefix[..2] {
            let FieldLookup::Atom { base, .. } = ins.field_lookup()? else { return None };
            if stage.bare.is_some() {
                if base.register_index()?.index() != 0 { return None }
            } else if base != FieldBase::THIS { return None }
        }
        let Effect::Element { write: Some(value), .. } = body.before[at - 1].as_ref()?.effect? else { return None };
        for pc in at..body.before.len() {
            let ins = f.instruction_at(pc);
            let row = body.before[pc].as_ref()?;
            if body.leaders.contains(pc) { return None }
            match (ins.op(), row.effect) {
                (Op::Return, _) if pc + 1 == body.before.len() =>
                    return Some(Self::Counted(FirstWrite { parent: path.parent, field: path.atom, key, child,
                        value: path.payload.map(|()| value), run: Self::progression(set, body, at, pc) })),
                (Op::Binary | Op::LoadConst, None) => {}
                (Op::GetField | Op::SetField | Op::SetThisFieldStrict, Some(Effect::Field { base, atom, .. }))
                    if atom == key && views::single(stage, base)? == path.parent => {}
                _ => return None,
            }
        }
        None
    }
}

/// On this summary's normal path, the return is argument zero's child
/// indexed by argument one. An unresolved upper bound is an obligation
/// on the actual caller, discharged before selecting the reaching store.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct IndexedResult {
    field: Atom,
    limit: Option<Atom>,
}

impl IndexedResult {
    pub(super) fn prove(stage: &mut Abstract, set: &crate::staged::program_set::ProgramSet<'_>,
        body: &Solved) -> Option<Self> {
        use crate::bytecode::FieldLookup;
        let f = set.record(body.source);
        if f.fixed_parameters() != 2 || f.parameter_registers.is_some() || f.rest
            || f.arguments_slot.is_some() || !f.handlers.is_empty() || !body.edge_checks.is_empty()
            || f.kind.is_async() || f.kind.is_generator() || f.kind.is_class_constructor() { return None }
        let mut path = super::guard::selected(set.context(body.source), &body.before, f.instructions());
        let mut child = None;
        let mut nested = None;
        let mut required = None;
        while let Some((pc, ins)) = path.next() {
            let row = body.before[pc].as_ref()?;
            if ins.op() == Op::JumpBinaryFalse && required.is_none() {
                let (index, bound) = upper_bound(ins, set.context(body.source))?;
                let (parent, key, dst) = nested?;
                if index.index() != 1 || bound != dst || !row.slots[index.index()].ty.is_int32()
                    || !row.slots[bound.index()].ty.is_int32() || row.effect.is_some()
                    || ins.jump_target() as usize != pc + 3 { return None }
                // The out-of-range arm returns immediately. Only inspect
                // the in-range path and never reuse a skipped definition.
                let (load, value) = path.next()?;
                let (end, ret) = path.next()?;
                if load != pc + 1 || end != pc + 2 || value.op() != Op::LoadConst
                    || ret.op() != Op::Return { return None }
                required = Some((parent, key));
                child = None;
                continue
            }
            if ins.op() == Op::GetIndex {
                let (atom, register) = child?;
                if required.is_some_and(|(parent, _)| parent != atom) { return None }
                if ins.returns_from_frame() || ins.operand_b().register_index()? != register
                    || ins.operand_c().register_index()?.index() != 1 { return None }
                let (end, ret) = path.next()?;
                body.before[end].as_ref()?;
                return (ret.op() == Op::Return && !ret.returns_no_values()
                    && ret.register_a() == ins.register_a()).then_some(Self {
                        field: atom, limit: required.map(|(_, key)| key),
                    })
            }
            // Keep both parameters intact. A field used by a guard may
            // itself be nested, but must never invoke guest code or trap.
            if ins.op() != Op::GetField || ins.returns_from_frame() || ins.register_a().index() < 2 {
                return None
            }
            let FieldLookup::Atom { base, atom, .. } = ins.field_lookup()? else { return None };
            let source = base.register_index()?;
            if !stage.plain_field_read(row.slots[source.index()], atom) { return None }
            nested = child.and_then(|(parent, dst)| (source == dst).then_some((parent, atom, ins.register_a())));
            child = (source.index() == 0).then_some((atom, ins.register_a()));
        }
        None
    }
}

/// One proven write, addressed by the actual receiver and argument window.
/// Inline reads and reads through a pure accessor use the same reaching definition.
struct Append {
    parent: Site,
    field: Atom,
    key: Atom,
    prefix: PrefixProof,
    value: IndexedValue<Slot, Register>,
    pc: usize,
    window: super::RegisterWindow,
    last: Option<i32>,
}

/// A computed key is compared with its initializer by the caller.
/// A literal can also identify an interior store by its unit offset.
enum AppendKey {
    Initial,
    Literal(i32),
    // The final guard needs a lower bound on the preceding child.
    Checked { index: i32, atom: Atom, minimum: i64 },
}

impl Append {
    fn select(&mut self, calls: &super::Calls, stage: &mut Abstract, context: super::DecodeContext<'_>,
        code: &[WideInstruction], rows: &[Option<Snapshot>], receiver: Register, index: i32) -> Option<()> {
        if self.prefix != PrefixProof::Unknown && self.last == Some(index) { return Some(()) }
        self.reaching(calls, stage, context, code, rows, receiver, AppendKey::Literal(index))?;
        Some(())
    }

    fn reaching<'a>(&mut self, calls: &'a super::Calls, stage: &mut Abstract, context: super::DecodeContext<'_>,
        code: &[WideInstruction], rows: &'a [Option<Snapshot>], receiver: Register, query: AppendKey)
        -> Option<super::Initializer<'a>> {
        let Self { parent, field, key: expected, mut prefix, mut pc, .. } = *self;
        if prefix == PrefixProof::Unknown { return None }
        let make = code[..pc].iter().rposition(|i| i.written_registers().any(|r| r == receiver))?;
        let init = super::Initializer::reaching(calls, stage, make, code[make], rows[make].as_ref()?,
            rows[make+1].as_ref()?, receiver, parent)?;
        let initial = |stage: &mut Abstract| {
            super::super::fresh::exact_int(init.field(stage, parent, expected)?)?.as_int()
        };
        // Count candidate calls, then validate each one against the same
        // receiver, field and unit progression. No history allocation.
        let prior = code[make+1..pc].iter().enumerate().rev().filter(|(_, op)| op.op() == Op::Call);
        let mut skip = match query {
            AppendKey::Initial => prior.clone().count(),
            AppendKey::Literal(index) | AppendKey::Checked { index, .. } => {
                let offset = usize::try_from(index.checked_sub(initial(stage)?)?).ok()?;
                prior.clone().count().checked_sub(offset)?
            }
        };
        let final_pc = pc;
        if matches!(query, AppendKey::Checked { .. }) && prior.clone().next().is_none() { return None }
        for (previous, _) in prior {
            let prior = calls.append_at(stage, context, code, rows, pc, receiver, parent)?;
            if prior.pc != make + 1 + previous || prior.field != field || prior.key != expected
                || prior.prefix == PrefixProof::Unknown { return None }
            // The offset check and unit progression prove that the tested
            // cursor covers index. Discharge the replacement arm against
            // the immediately preceding invocation, never an older child.
            if pc == final_pc && let AppendKey::Checked { atom, minimum, .. } = query {
                let PrefixProof::Copied(_, Some(bound)) = prior.prefix else { return None };
                if bound.atom != atom || bound.min < minimum { return None }
            }
            // Only stores after the selected write must preserve its payload.
            // Earlier stores still have to establish its incoming cursor.
            if skip != 0 {
                match prefix {
                    PrefixProof::AppendOnly => {}
                    PrefixProof::Copied(mut covered, bound) => {
                        if let (Some(next), PrefixProof::Copied(_, Some(prev))) = (bound, prior.prefix)
                            && prev.atom == next.atom {
                            covered.max = covered.max.max(prev.min);
                        }
                        let wanted = match query {
                            AppendKey::Initial => initial(stage)?,
                            AppendKey::Literal(key) | AppendKey::Checked { index: key, .. } => key,
                        };
                        if !covered.contains(IntRange::singleton(wanted)) { return None }
                    }
                    _ => return None,
                }
            }
            (pc, prefix) = (prior.pc, prior.prefix);
            if skip != 0 {
                skip -= 1;
                if skip == 0 { *self = prior }
            }
        }
        if !(make+1..pc).all(|at| code[at].op() == Op::MakeClosure
                || rows[at].as_ref().is_some_and(|r| Store::preserves_argument(receiver, stage, code[at], r)))
        { return None }
        Some(init)
    }

    fn payload(self, stage: &Abstract, context: super::DecodeContext<'_>,
        code: &[WideInstruction], rows: &[Option<Snapshot>]) -> Option<(Slot, Effect)> {
        let Self { pc, window, value, .. } = self;
        let super::RegisterWindow { base: first, count } = window;
        match value {
            IndexedValue::Constant(slot) => Some((slot, Effect::Constant(super::super::fresh::exact_int(slot)?))),
            IndexedValue::Argument(arg) if arg.raw() < count => {
                let input = first.offset(arg.raw());
                let slot = rows[pc].as_ref()?.slots[input.index()];
                if views::objects(stage, slot).is_some() {
                    // The invocation window may already have been reused.
                    // Follow its actual moves to a surviving caller register.
                    let mut source = input;
                    for at in (0..pc).rev() {
                        let ins = code[at];
                        if !ins.written_registers().any(|r| r == source) { continue }
                        if ins.op() != Op::Move || rows[at].as_ref()?.effect.is_some() { break }
                        source = ins.register_b();
                        if code[at..code.len()-1].iter().all(|i| !i.written_registers().any(|r| r == source))
                            && rows.last()?.as_ref()?.slots[source.index()] == slot
                        {
                            return Some((slot, Effect::Alias(source)))
                        }
                    }
                    return None
                }
                if !slot.ty.is_int32() { return None }
                let sum = super::super::ExactSum::preserved(context, &code[..code.len()-1], rows, pc, input)?;
                Some((slot, Effect::Sum(sum)))
            }
            _ => None,
        }
    }
}

impl super::Calls {
    fn append_at(&self, stage: &mut Abstract, context: super::DecodeContext<'_>,
        code: &[WideInstruction], rows: &[Option<Snapshot>], load: usize, receiver: Register, site: Site) -> Option<Append> {
        let (summary, pc, window) = self.argument_post(stage, context, code, rows, load, receiver, site)?;
        let Writes::Last { parent, field, key: expected, prefix, value, step: _ } =
            *summary.writes.as_ref()? else { return None };
        if parent != site { return None }
        // Writes::Last proves that the indexed store and final unit
        // increment use this same field on every normal exit.
        let last = summary.result.and_then(|post| {
            if post.site != parent || post.atom != expected || post.value.min != post.value.max {
                return None
            }
            i32::try_from(post.value.min).ok()?.checked_sub(1)
        });
        Some(Append { parent, field, key: expected, prefix, value, pc, window, last })
    }

    /// Apply a solved projection to this edge's actual argument window.
    #[cold]
    pub(in crate::staged) fn indexed_result(&self, stage: &mut Abstract, target: u32,
        context: super::DecodeContext<'_>, code: &[WideInstruction], rows: &[Option<Snapshot>],
        call: super::Invocation) -> Option<(Slot, Effect)> {
        use crate::staged::{Arguments, Callee, Receiver};
        let IndexedResult { field: atom, limit } = self.updates.get(target as usize)?.indexed?;
        let Arguments::Window { first, count: 2 } = call.arguments else { return None };
        let (&ins, before) = code.split_last()?;
        if ins.op() != Op::Call || call.forwards || call.returns || !stage.closed() || stage.escaped()
            || !matches!(call.callee, Callee::Register(_))
            || !matches!(call.receiver, Receiver::Undefined | Receiver::Register(_)) { return None }
        let slots = &rows.last()?.as_ref()?.slots;
        let owner = slots[first.index()];
        let site = views::single(stage, owner)?;
        if !stage.plain_field_read(owner, atom) { return None }
        let key = super::super::fresh::exact_int(slots[first.offset(1).index()])?.as_int()?;
        let mut receiver = first;
        for (pc, op) in before.iter().enumerate().rev() {
            if op.op() == Op::Call { break }
            if op.written_registers().any(|r| r == receiver) {
                if op.op() != Op::Move || rows[pc].as_ref()?.effect.is_some() { return None }
                receiver = op.register_b();
            }
        }
        let mut write = self.append_at(stage, context, code, rows, before.len(), receiver, site)?;
        if write.field != atom { return None }
        let obligation = if let Some(limit) = limit {
            let PrefixProof::Copied(_, Some(bound)) = write.prefix else { return None };
            if bound.atom != limit { return None }
            if i64::from(key) > bound.min {
                let change = bound.change?;
                if change.tested != write.key { return None }
                Some(AppendKey::Checked { index: key, atom: limit,
                    minimum: i64::from(key).checked_sub(change.delta)? })
            } else { None }
        } else { None };
        if let Some(query) = obligation {
            write.reaching(self, stage, context, code, rows, receiver, query)?;
        } else {
            write.select(self, stage, context, code, rows, receiver, key)?;
        }
        let (slot, effect @ Effect::Alias(_)) = write.payload(stage, context, code, rows)? else { return None };
        Some((slot, effect))
    }

    /// Only an uninterrupted move chain identifies the same instance.
    /// A matching allocation site alone may describe several calls.
    pub(super) fn argument_post(&self, stage: &mut Abstract, context: super::DecodeContext<'_>, code: &[WideInstruction],
        rows: &[Option<Snapshot>], load: usize, receiver: Register, site: Site) -> Option<(&super::Summary, usize, super::RegisterWindow)> {
        use crate::staged::{Arguments, Invocation};
        let pc = code[..load].iter().rposition(|ins| ins.op() == Op::Call)?;
        let Effect::Direct(id) = rows[pc].as_ref()?.effect? else { return None };
        let summary = self.updates.get(id as usize)?;
        let call = Invocation::of(code[pc], context)?;
        let Arguments::Window { first, count } = call.arguments else { return None };
        if count == 0 || call.forwards || views::single(stage, rows[pc].as_ref()?.slots[first.index()])? != site { return None }
        let mut source = first;
        for at in (0..pc).rev() {
            if source == receiver { break }
            let ins = code[at];
            if ins.written_registers().any(|r| r == receiver) { return None }
            if ins.written_registers().any(|r| r == source) {
                if ins.op() != Op::Move || rows[at].as_ref()?.effect.is_some() { return None }
                source = ins.register_b();
            }
        }
        if source != receiver || code[pc].written_registers().any(|r| r == receiver) { return None }
        for at in pc+1..load {
            if !Store::preserves_argument(receiver, stage, code[at], rows[at].as_ref()?) { return None }
        }
        Some((summary, pc, super::RegisterWindow { base: first, count }))
    }

    #[cold]
    pub(in crate::staged) fn argument_result(&self, stage: &mut Abstract, context: super::DecodeContext<'_>,
        code: &[WideInstruction], rows: &[Option<Snapshot>]) -> Option<(Register, Slot)> {
        let (&read, prefix) = code.split_last()?;
        let crate::bytecode::FieldLookup::Atom { base, .. } = read.field_lookup()? else { return None };
        let receiver = base.register_index()?;
        let row = rows.last()?.as_ref()?;
        let site = super::receiver_site(stage, row)?;
        let (summary, pc, _) = self.argument_post(stage, context, code, rows, prefix.len(), receiver, site)?;
        if let Some(buffer) = summary.writes.as_ref().and_then(|writes| writes.buffer(site))
            && let Some((atom, dst)) = Store::receiver_read(stage, read, row, receiver, site)
            && atom == buffer.atom
        {
            return Some((dst, buffer.read_buffer(stage, row.slots[receiver.index()])?))
        }
        let super::ArgumentField { site: owner, atom: key, value: range } = summary.result?;
        if site != owner { return None }
        Store::private_field(stage, site, key)?;
        let value = Slot::of_ints(range);
        let dst = Store::returned(pc, site, key, receiver, value).matches(stage, read, row)?;
        Some((dst, value))
    }

    /// Match the initial key or inverse unit step on the same argument. Equal sites
    /// alone cannot identify an instance, so follow the actual move.
    #[cold]
    pub(in crate::staged) fn argument_element(&self, stage: &mut Abstract, context: super::DecodeContext<'_>,
        code: &[WideInstruction], rows: &[Option<Snapshot>]) -> Option<(Slot, Effect)> {
        use crate::staged::{NumberOperation, Operation};
        use crate::bytecode::FieldLookup;
        use crate::vm::operations::CheckedInt32Stage;
        let at = code.len().checked_sub(3)?;
        let &[key, offset, read] = &code[at..] else { return None };
        let child = plain_read(stage, read, rows.last()?.as_ref()?)?;
        let seeded = key.defined_register() == Some(child);
        let load = if seeded { at } else { at.checked_sub(1)? };
        let base = code[load];
        let FieldLookup::Atom { base: owner, .. } = base.field_lookup()? else { return None };
        let receiver = owner.register_index()?;
        let site = super::receiver_site(stage, rows[load].as_ref()?)?;
        let mut write = self.append_at(stage, context, code, rows, load, receiver, site)?;
        let Append { field, key: expected, .. } = write;
        if Store::receiver_read(stage, base, rows[load].as_ref()?, receiver, site)? != (field, child)
            || child == receiver { return None }
        if seeded {
            if offset.defined_register()? == child
                || read.operand_c().register_index()? != offset.defined_register()? { return None }
            let index = offset.defined_register()?;
            // A literal denotes its exact integer at both uses. A computed
            // key instead needs the same surviving operands. Neither proof
            // follows from two overlapping ranges.
            match offset.op() {
                Op::LoadConst if rows[at + 1].as_ref()?.effect.is_none() => {
                    let key = super::super::fresh::exact_int(rows[at+2].as_ref()?.slots[index.index()])?.as_int()?;
                    write.select(self, stage, context, code, rows, receiver, key)?;
                }
                Op::Binary => {
                    let init = write.reaching(self, stage, context, code, rows, receiver, AppendKey::Initial)?;
                    let super::Initializer::Local(make, _) = init else { return None };
                    let input = Store::unique_input(stage, site, expected)?;
                    let sum = |before, reg| super::super::ExactSum::preserved(context, &code[..at+2], rows, before, reg);
                    if sum(make, input)? != sum(at+2, index)? { return None }
                }
                _ => return None,
            }
        } else {
            let (atom, counter) = Store::receiver_read(stage, key, rows[load+1].as_ref()?, receiver, site)?;
            let Operation::Number(NumberOperation::Arithmetic(sub)) = Operation::<u64, ()>::decode_generic(offset)? else { return None };
            if atom != expected || counter == child || !sub.operation.is_additive()
                || sub.left.register_index()? != counter || sub.destination == child
                || read.operand_c().register_index()? != sub.destination { return None }
            let rhs = context.constant(usize::from(sub.right.constant_index()?))?.immediate()?.as_int()?;
            if sub.operation.apply(&mut CheckedInt32Stage, 0, rhs)? != -1 { return None }
        }
        write.payload(stage, context, code, rows)
    }

    pub(in crate::staged) fn covered_element(&self, stage: &mut Abstract, id: u32, origin: super::Stored,
        receiver: Register, limit: (Register, i64), code: &[WideInstruction], rows: &[Option<Snapshot>]) -> Option<(Slot, Effect)> {
        let super::Stored::CountedReceiver { producer, site, counter_start, .. } = origin else { return None };
        let Writes::Counted(fact) = self.updates[id as usize].writes.as_ref()? else { return None };
        if fact.parent != site || stage.escaped() { return None }
        stage.watch(super::super::readers::Location::InitialFields(producer));
        let initial = self.fresh[producer as usize].as_ref()?;
        let first = views::single(stage, initial.field(stage, site, fact.field)?)?;
        let seed = super::super::fresh::exact_int(initial.field(stage, site, fact.key)?)?;
        let load = *code.first()?;
        let read = *code.last()?;
        let (atom, child) = Store::receiver_read(stage, load, rows[0].as_ref()?, receiver, site)?;
        if atom != fact.field || read.register_b() != child { return None }
        let row = rows.last()?.as_ref()?;
        let Effect::Element { base, write: None, .. } = row.effect? else { return None };
        match fact.child {
            Coverage::Stable(child) if first == child && views::single(stage, base)? == child => {}
            Coverage::Last(targets) if code.len() == 2 && base == targets
                && stage.sites(targets.value).contains(&first) => {}
            _ => return None,
        }
        let key = read.operand_c().register_index()?;
        match code {
            [_, literal, _] if literal.op() == Op::LoadConst && literal.defined_register()? == key
                && key != child && super::super::fresh::exact_int(row.slots[key.index()])? == seed => {}
            [_, _] if key == limit.0 && fact.run?.last_offset(i64::from(seed.as_int()?), limit.1)? == 0 => {}
            _ => return None,
        }
        let payload = fact.value.bind(|_| Some((fact.run?, seed.as_int()?, counter_start?)))?;
        payload.map(|value| {
            Some((value, Effect::Constant(super::super::fresh::exact_int(value)?)))
        }).at(|| {
            let slot = row.slots[key.index()];
            slot.ty.is_int32().then_some((slot, Effect::Alias(key)))
        })
    }
}
