//! Bind a fresh instance to a direct invocation. Only the argument actually
//! receiving the instance can import its initial fields at method entry.
use quench_edge::Lattice;
use super::{Atom, Body, DecodeContext, ResidualProgram, Slot, Solution, Solved, observers, quiet, reaching::Store};
use crate::staged::abstract_bindings::{ArgumentField, CallOrigins};
use super::{Abstract, Calls, Effect, Stored, views};
use crate::bytecode::{FieldBase, FieldLookup, Op, Register, RegisterWindow, WideInstruction};
use crate::staged::{Arguments, Invocation, Receiver};
use crate::staged::abstract_frame::{Access, Snapshot};
use crate::staged::abstract_stage::Site;

pub(in crate::staged) struct Origin {
    lookup: usize,
    producer: u32,
    pc: usize,
    site: Site,
    receiver: Register,
}

mod elements;
pub(in crate::staged) use elements::Readback;
pub(super) use elements::discard_unread;
mod post;
pub(super) use post::Summary;
pub(in crate::staged) use post::Post;
use elements::Element;

const SETUP: usize = 3;

/// The receiver occupies the first argument in a bare call and a separate
/// register otherwise. Each remaining argument must have its own inert
/// definition, in order, without replacing any part of the method binding.
fn payload(stage: &Abstract, call: Invocation) -> Option<impl ExactSizeIterator<Item = Register>> {
    let Arguments::Window { first, count } = call.arguments else { return None };
    let mut args = RegisterWindow { base: first, count }.registers();
    if stage.bare.is_some() { args.next()?; }
    Some(args)
}

fn constants(args: impl Iterator<Item = Register>, code: &[WideInstruction], rows: &[Option<Snapshot>],
    first: usize, protected: [Register; 3]) -> Option<()> {
    for (at, dst) in (first..).zip(args) {
        let ins = code[at];
        if ins.op() != Op::LoadConst || ins.defined_register()? != dst
            || protected.contains(&dst) || rows.get(at)?.as_ref()?.effect.is_some() { return None }
    }
    Some(())
}

fn receiver_site(stage: &Abstract, row: &Snapshot) -> Option<Site> {
    let Effect::Field { base, access: Access::Read(..), .. } = row.effect? else { return None };
    views::single(stage, base)
}

impl Origin {
    #[cold]
    pub(in crate::staged) fn bind(
        stage: &Abstract, code: &[WideInstruction], rows: &[Option<Snapshot>],
        leaders: &crate::bitset::BitSet, pc: usize, invocation: Invocation,
    ) -> Option<Self> {
        let start = pc.checked_sub(payload(stage, invocation)?.len() + SETUP)?;
        Self::bind_after(stage, code, rows, leaders, start, start, pc, invocation)
    }

    fn bind_after(
        stage: &Abstract, code: &[WideInstruction], rows: &[Option<Snapshot>],
        leaders: &crate::bitset::BitSet, start: usize, after: usize, pc: usize, invocation: Invocation,
    ) -> Option<Self> {
        let args = payload(stage, invocation)?;
        let lookup_pc = pc.checked_sub(args.len() + 1)?;
        if (after + 1..=pc).any(|i| leaders.contains(i)) || code[pc].op() != Op::Call { return None }
        let [copy, lookup] = code.get(after + 1..=lookup_pc)? else { return None };
        let (copy, lookup) = (*copy, *lookup);
        let make = code[start];
        let Effect::Direct(producer) = rows.get(start)?.as_ref()?.effect? else { return None };
        let receiver = Self::resolve(stage, make, copy, lookup, invocation)?;
        let protected = [receiver, copy.defined_register()?, lookup.defined_register()?];
        constants(args, code, rows, lookup_pc + 1, protected)?;
        let row = rows.get(lookup_pc)?.as_ref()?;
        let site = receiver_site(stage, row)?;
        // Ordinary factories may bind only an own data method. A prototype
        // lookup could invoke user code between construction and the call.
        if stage.bare.is_none() && make.op() == Op::Call {
            let Effect::Field { atom, .. } = row.effect? else { return None };
            Store::own_literal(stage, site, atom)?;
        }
        Some(Self { lookup: lookup_pc, producer, pc: start, site, receiver })
    }

    /// The lookup is repeated on each visit. Only the matching direct call
    /// may consume its bound, and the method must leave the lookup key alone.
    pub(in crate::staged) fn counted(
        stage: &Abstract, code: &[WideInstruction], rows: &[Option<Snapshot>],
        make: usize, pc: usize, invocation: Invocation, prior: u32, counter_start: Option<i32>,
    ) -> Option<Stored> {
        let mut args = payload(stage, invocation)?;
        if args.len() != usize::from(counter_start.is_some()) { return None }
        let Effect::Direct(producer) = rows[make].as_ref()?.effect? else { return None };
        let at = pc.checked_sub(1 + args.len())?;
        let lookup = code[at];
        let copy = code[at - 1];
        let receiver = Self::resolve(stage, code[make], copy, lookup, invocation)?;
        if let Some(dst) = args.next() {
            let bind = code[pc - 1];
            if bind.op() != Op::Move || bind.returns_from_frame() || bind.defined_register()? != dst
                || [receiver, copy.defined_register()?, lookup.defined_register()?].contains(&dst) { return None }
        }
        let row = rows[at].as_ref()?;
        let site = receiver_site(stage, row)?;
        let Effect::Field { atom: method, .. } = row.effect? else { return None };
        Some(Stored::CountedReceiver { site, producer, method, prior, counter_start })
    }

    fn resolve(stage: &Abstract, make: WideInstruction, copy: WideInstruction, lookup: WideInstruction, invocation: Invocation) -> Option<Register> {
        let receiver = make.defined_register()?;
        if copy.op() != Op::Move || copy.register_b() != receiver || lookup.op() != Op::GetField { return None }
        let alias = copy.defined_register()?;
        let method = lookup.defined_register()?;
        if [alias, receiver].contains(&method) || super::closed::register_call(invocation)? != method { return None }
        let FieldLookup::Atom { base, .. } = lookup.field_lookup()? else { return None };
        if ![receiver, alias].contains(&base.register_index()?) { return None }
        Self::argument(stage, make, invocation, alias)?;
        Some(receiver)
    }

    fn argument(stage: &Abstract, make: WideInstruction, call: Invocation, alias: Register) -> Option<()> {
        if stage.bare.is_some() {
            let Arguments::Window { first, count: 1.. } = call.arguments else { return None };
            (make.op() == Op::Call && first == alias).then_some(())
        } else {
            (matches!(make.op(), Op::Construct | Op::Call) && call.receiver == Receiver::Register(alias)).then_some(())
        }
    }

    pub(in crate::staged) fn fact(self) -> Stored {
        Stored::Receiver(self.site, self.producer)
    }
}

mod guard;
mod leaf;
pub(in crate::staged) use leaf::nested;
pub(in crate::staged) use guard::EntryPath;

/// The origin is stable before the producer has a summary. Subscribe at
/// the consumer so later refinement never gets lost at the entry join.
pub(in crate::staged) fn entry(
    calls: &Calls, stage: &mut Abstract, path: guard::Prefix<'_>, rows: &[Option<Snapshot>], stored: &[Stored],
) -> Option<(Register, Slot)> {
    if let Some(read) = argument_read(calls, stage, path, rows, stored) { return Some(read) }
    let (ins, prefix) = path.code.split_last()?;
    let field = InitialRead::prove(stage, *ins, rows.get(prefix.len())?.as_ref()?, stored)?;
    if let leaf::Definition::Assigned(child) = field.definition(stage, path, rows, stored, &calls.proofs)? {
        return Some((field.dst, child))
    }
    stage.watch(super::readers::Location::InitialFields(field.producer));
    let fresh = calls.fresh[field.producer as usize].as_ref()?;
    let slot = fresh.field(stage, field.site, field.atom)?;
    if let Some(child) = views::single(stage, slot) {
        Store::private_field(stage, field.site, field.atom)?;
        stage.plain_indexed_literal(child)?;
        return Some((field.dst, slot));
    }
    let read = super::fresh::Initial {
        site: field.site, atom: field.atom, base: field.base, dst: field.dst, slot,
    };
    Some((field.dst, read.value(stage)?))
}

struct InitialRead {
    producer: u32,
    site: Site,
    atom: Atom,
    base: Slot,
    dst: Register,
}

#[cold]
fn clobbers_receiver(stage: &Abstract, ins: WideInstruction) -> bool {
    stage.bare.is_some() && ins.written_registers().any(|r| r.index() == 0)
}

impl InitialRead {
    #[cold]
    fn preserves(&self, stage: &Abstract, pc: usize, ins: WideInstruction, rows: &[Option<Snapshot>], stored: &[Stored], proofs: &quiet::Proofs) -> Option<()> {
        let row = rows[pc].as_ref()?;
        if ins.returns_from_frame() || ins.writes_current_this() || clobbers_receiver(stage, ins) { return None }
        match (ins.op(), row.effect) {
            (Op::Call | Op::LoadCapture, _) if proofs.preserves(ins, row) => Some(()),
            (Op::GetField, _) if leaf::silent(stage, row) => Some(()),
            (Op::GetField, _) => {
                let read = Self::prove(stage, ins, row, stored)?;
                Store::private_field(stage, read.site, read.atom)
            }
            (Op::LoadConst, None) => Some(()),
            (Op::MakeObjectLiteral, None) => {
                let slot = rows.get(pc + 1)?.as_ref()?.slots[ins.defined_register()?.index()];
                stage.plain_indexed_literal(views::single(stage, slot)?)
            }
            (Op::SetIndex, _) => {
                let write = Store::indexed(stage, pc, ins, row)?;
                (write.site != self.site).then_some(())
            }
            _ => None,
        }
    }

    #[cold]
    fn prove(stage: &Abstract, ins: WideInstruction, row: &Snapshot, stored: &[Stored]) -> Option<Self> {
        let (base, atom, dst) = Self::receiver(stage, ins, row)?;
        let site = views::single(stage, base)?;
        let producer = leaf::producer(stored, site)?;
        Some(Self { producer, site, atom, base, dst })
    }

    fn receiver(stage: &Abstract, ins: WideInstruction, row: &Snapshot) -> Option<(Slot, Atom, Register)> {
        let Effect::Field { base, atom, access: Access::Read(dst, _) } = row.effect? else { return None };
        let FieldLookup::Atom { base: operand, .. } = ins.field_lookup()? else { return None };
        if stage.bare.is_some() {
            if operand.register_index()?.index() != 0 { return None }
        } else if operand != FieldBase::THIS { return None }
        Some((base, atom, dst))
    }
}

pub(in crate::staged) struct GuardedStore {
    replacement_join: Option<usize>,
    pub(in crate::staged) update: usize,
    pub(in crate::staged) bound: Option<(usize, Slot)>,
}

impl Calls {
    /// Establish independence before either branch has been visited.
    /// An early return may skip the update. A replacement may change
    /// the sibling, but must reach the same counter update on either arm.
    pub(in crate::staged) fn guarded_store(
        &self, stage: &mut Abstract, code: &[WideInstruction], entry: usize, row: &Snapshot,
        stored: &[Stored], set: &crate::staged::program_set::ProgramSet<'_>, source: u32,
    ) -> Option<GuardedStore> {
        use crate::staged::{Comparison, Operation};
        let guard = *code.get(entry)?;
        if guard.op() != Op::GetField { return None }
        let context = set.context(source);
        let branch = entry + code[entry..].iter().take(4).position(|ins| ins.op() != Op::GetField)?;
        let test = code[branch];
        if test.op() != Op::JumpBinaryFalse { return None }
        let Effect::Field { base, atom, access: Access::Read(dst, _) } = row.effect? else { return None };
        let site = views::single(stage, base)?;
        let (producer, method) = stored.iter().find_map(|fact| match *fact {
            Stored::CountedReceiver { site: at, producer, method, .. } if site == at => Some((producer, method)),
            _ => None,
        })?;
        let FieldLookup::Atom { base: owner, .. } = guard.field_lookup()? else { return None };
        let Operation::CompareJump { comparison: Comparison::Relation { .. }, left, right, .. } =
            Operation::<(), ()>::decode(test, context)? else { return None };
        if left.register_index()? != dst
            || dst.index() <= usize::from(stage.bare.is_some()) { return None }
        let start = test.jump_target() as usize;
        let arm = match code.get(branch + 1..start)? {
            [ret] if ret.op() == Op::Return => None,
            [load, ret] if load.op() == Op::LoadConst && ret.op() == Op::Return => None,
            arm => Some(arm),
        };
        let [load, key, store, ..] = code.get(start..)? else { return None };
        if load.op() != Op::GetField || code[entry..start + 3].iter()
            .any(|ins| ins.writes_current_this() || clobbers_receiver(stage, *ins)) { return None }
        let FieldLookup::Atom { base: parent, atom: field, .. } = load.field_lookup()? else { return None };
        if parent != owner { return None }
        let indexed = field != atom;
        let update = if indexed {
            if key.op() != Op::GetField { return None }
            let FieldLookup::Atom { base: receiver, atom: index, .. } = key.field_lookup()? else { return None };
            let (store, update) = if store.op() == Op::GetField {
                let FieldLookup::Atom { base, atom: value, .. } = store.field_lookup()? else { return None };
                let write = code.get(start + 3)?;
                if base != owner || value != atom || write.register_a() != store.register_a()
                    || [load.register_a(), key.register_a()].contains(&store.register_a()) { return None }
                (write, start + 4)
            } else { (store, start + 3) };
            if receiver != owner || index != atom || store.op() != Op::SetIndex
                || store.register_b() != load.register_a() || store.register_c() != key.register_a()
                || store.register_b() == store.register_c() { return None }
            update
        } else {
            match (owner, store.op()) {
                (FieldBase::THIS, Op::SetThisFieldStrict) => {}
                (_, Op::SetField) if owner.register_index()? == store.register_b()
                    && store.register_b().index() == 0 => {}
                _ => return None,
            }
            if key.op() != Op::Binary || store.atom_index() != atom { return None }
            Store::own_literal(stage, site, atom)?;
            start
        };
        // A fused path and a pair of reads identify the same child.
        let reads = &code[entry + 1..branch];
        let program = set.function(source).0;
        let path = if let Some(last) = reads.last() {
            if set.programs().count() != 1 || right.register_index()? != last.register_a()
                || reads.iter().any(|r| r.register_a() == dst
                    || r.register_a().index() <= usize::from(stage.bare.is_some())) { return None }
            let path = guard::ChildPath::read(program, reads, owner)?;
            if let Some(arm) = arm {
                if path.parent == method { return None }
                path.replacement(stage, stored, source, program, context, arm, owner)?;
            }
            Some(path)
        } else {
            if arm.is_some() { return None }
            context.constant(usize::from(right.constant_index()?))?.immediate()?.as_int()?;
            None
        };
        let child_field = if indexed { Some(field) } else { path.map(|p| p.parent) };
        let bound = if let Some(field) = child_field {
            if field == atom { return None }
            Store::own_literal(stage, site, field)?;
            stage.watch(super::readers::Location::InitialFields(producer));
            let fresh = self.fresh[producer as usize].as_ref()?;
            let storage = fresh.field(stage, site, field)?;
            let child = views::single(stage, storage)?;
            stage.plain_indexed_literal(child)?;
            if child == site { return None }
            if let Some(guard::ChildPath { parent, key }) = path {
                // A JS integer property can alias the indexed write.
                if parent != field || (indexed && set.function(source).0.atoms.get(key.index())?.parse::<i32>().is_ok()) { return None }
                leaf::own(stage, storage, key)?;
                let value = stage.read_field(storage, key, &[]);
                super::fresh::exact_int(value)?;
                arm.is_none().then_some((branch - 1, value))
            } else { None }
        } else { None };
        Some(GuardedStore { update, bound, replacement_join: arm.map(|_| start) })
    }

    pub(in crate::staged) fn counted_seed(
        &self, stage: &mut Abstract, ctx: DecodeContext<'_>, prefix: &[WideInstruction], rows: &[Option<Snapshot>], stored: &[Stored],
    ) -> Option<(Slot, u32)> {
        let row = rows.last()?.as_ref()?;
        let Effect::Field { base, atom, access: Access::Read(..) } = row.effect? else { return None };
        let site = views::single(stage, base)?;
        let (producer, prior) = stored.iter().find_map(|fact| match *fact {
            Stored::CountedReceiver { site: at, producer, method, prior, .. }
                if site == at && method != atom => Some((producer, prior)),
            _ => None,
        })?;
        Store::own_literal(stage, site, atom)?;
        stage.watch(super::readers::Location::InitialFields(producer));
        let fresh = self.fresh[producer as usize].as_ref()?;
        if prefix.get(1).is_some_and(|i| i.op() == Op::JumpBinaryFalse) {
            let (init, join) = update::Transfer::prefix(stage, prefix, rows, &quiet::Quiet::live(ctx, &self.proofs))?;
            if init.update().site != site || join != prefix.len() || init.initialized(stage, fresh)? == atom { return None }
        } else if !prefix.is_empty() {
            let write = if rows.len() <= prefix.len() {
                let path = elements::ChildWrite::path(stage, prefix, rows)?;
                if path.key_field()? != atom { return None }
                path
            } else {
                elements::ChildWrite::prove(stage, prefix, rows)?
            };
            if write.parent != site || write.atom == atom
                || views::single(stage, fresh.field(stage, site, write.atom)?)? != write.child
            { return None }
        }
        let seed = fresh.field(stage, site, atom)?;
        super::fresh::exact_int(seed)?;
        Some((seed, prior))
    }
}

mod update;
pub(super) use update::Update;

mod projections;

struct Summaries<'a> {
    updates: &'a [Option<update::Transfer>],
    results: &'a [Option<observers::PrivateResult>],
    fresh: &'a [Option<super::fresh::Fresh>],
}

struct Chain<'a> {
    origin: Origin,
    method: Atom,
    pc: usize,
    update: &'a Update,
    initial: Option<&'a super::fresh::Fresh>,
}

impl<'a> Chain<'a> {
    fn prove(stage: &mut Abstract, ctx: DecodeContext<'_>, body: &Solved, source: &Body<'_>,
        pc: usize, facts: &Summaries<'a>) -> Option<Self> {
        let Effect::Direct(id) = body.before[pc].as_ref()?.effect? else { return None };
        let transfer = facts.updates[id as usize].as_ref()?;
        let update = transfer.update();
        let call = Invocation::of(source.code[pc], ctx)?;
        let origin = Origin::bind(stage, &source.code, &body.before, &body.leaders, pc, call)?;
        if update.element.is_some_and(|e| e.producer != origin.producer) { return None }
        let result = facts.results[origin.producer as usize].as_ref()?;
        if origin.site != update.site { return None }
        let initial = facts.fresh[origin.producer as usize].as_ref();
        if !origin.private(stage, body, result, initial) { return None }
        let Effect::Field { atom: method, .. } = body.before[origin.lookup].as_ref()?.effect? else { return None };
        let mut end = pc;
        if matches!(transfer, update::Transfer::Initialize { .. }) {
            if transfer.initialized(stage, initial?)? == method { return None }
            // The first call installs a non-null child. Further bindings of
            // the same method on this receiver leave that child untouched.
            let width = pc - origin.pc;
            while let Some(next) = end.checked_add(width)
                && let Some(Effect::Direct(target)) = body.before.get(next).and_then(Option::as_ref).and_then(|r| r.effect)
                && target == id
                && let Some(call) = Invocation::of(source.code[next], ctx)
                && let Some(bound) = Origin::bind_after(stage, &source.code, &body.before,
                    &body.leaders, origin.pc, end, next, call)
                && bound.site == origin.site
                && let Some(Effect::Field { atom, .. }) = body.before[bound.lookup].as_ref()?.effect
                && atom == method
            {
                end = next;
            }
            if end == pc { return None }
        }
        Some(Self { origin, method, pc: end, update, initial })
    }

    fn private_uses(&self, program: &ResidualProgram, source: &Body<'_>, body: &Solved, read: usize) -> Option<()> {
        let pc = self.pc;
        if !source.dead_at(program, body.source, read + 1, self.origin.receiver)
            && source.code[read].defined_register() != Some(self.origin.receiver) { return None }
        for ins in &source.code[self.origin.pc + 1..=pc] {
            let reg = ins.defined_register()?;
            if ins.returns_from_frame() || reg == self.origin.receiver
                || !source.dead_at(program, body.source, pc + 1, reg) { return None }
        }
        Some(())
    }

    fn apply(self, stage: &Abstract, program: &ResidualProgram, source: &Body<'_>, body: &mut Solved,
        readers: &mut super::Readers, index: usize) -> Option<()> {
        // Either write may be unobserved. Require a proven consumer for
        // at least one, then prove the receiver dies at the last such read.
        let projections::Reads { named: reads, indexed: path } = self.projections(stage, program, source, body)?;
        let named = reads.last().map(super::nested::Projection::end);
        let last = path.as_ref().map(elements::IndexedRead::end).or(named)?;
        self.private_uses(program, source, body, last)?;
        if let Some(child) = path {
            child.retire(stage, readers, (program, source), body, index)?;
        }
        for read in reads { read.retire(readers, body, index); }
        self.retire(stage, body, readers, index);
        Some(())
    }

    fn retire(&self, stage: &Abstract, body: &mut Solved, readers: &mut super::Readers, index: usize) {
        for at in self.origin.pc..=self.pc {
            let row = body.before[at].as_mut().unwrap();
            if matches!(row.effect, Some(Effect::Field { .. })) {
                readers.retire_lookup(stage, self.origin.site, self.method, (index, at));
            }
            row.effect = Some(Effect::Virtual);
        }
    }
}

impl Origin {
    fn private(&self, stage: &Abstract, body: &Solved, result: &observers::PrivateResult, initial: Option<&super::fresh::Fresh>) -> bool {
        match result {
            observers::PrivateResult::Builder => matches!(initial,
                Some(super::fresh::Fresh::Literal(site, _)) if *site == self.site),
            observers::PrivateResult::Literal(site) => *site == self.site,
            observers::PrivateResult::Constructed(init) => init.owns(stage, body.source, self.pc),
        }
    }
}

#[cold]
pub(super) fn fold(stage: &mut Abstract, program: &ResidualProgram, ctx: DecodeContext<'_>, solution: &mut Solution) {
    for index in 0..solution.solved.len() {
        update::Transfer::discard(stage, program, ctx, solution, index);
    }
    let quiet = quiet::Quiet::new(stage, program, ctx, &solution.solved);
    let updates = summaries(stage, program, solution, &quiet);
    if updates.iter().all(Option::is_none) { return }
    let results = observers::PrivateResult::summaries(stage, program, ctx, &solution.solved, &quiet);
    let facts = Summaries { updates: &updates, results: &results, fresh: &solution.fresh };
    let mut changed = false;
    for (index, body) in solution.solved.iter_mut().enumerate() {
        let Some(body) = body else { continue };
        let Some(source) = &solution.bodies[body.source as usize] else { continue };
        for pc in SETUP..source.code.len() {
            if source.code[pc].op() == Op::GetField {
                changed |= projections::counted(stage, program, ctx, source, body, &facts, &mut solution.readers, index, pc).is_some();
                continue;
            }
            let Some(chain) = Chain::prove(stage, ctx, body, source, pc, &facts) else { continue };
            changed |= chain.apply(stage, program, source, body, &mut solution.readers, index).is_some();
        }
    }
    if changed { solution.retain_called(stage); }
}

#[cold]
fn summaries(stage: &Abstract, program: &ResidualProgram, solution: &Solution, quiet: &quiet::Quiet<'_>) -> Vec<Option<update::Transfer>> {
    solution.solved.iter().map(|b| {
        let body = b.as_ref()?;
        let Some(update) = Update::prove(stage, program, body, quiet, &solution.proofs) else {
            let source = solution.bodies[body.source as usize].as_ref()?;
            return update::Transfer::conditional(stage, program, body, &source.code, quiet);
        };
        if let Some(element) = update.element && matches!(element.definition, leaf::Definition::Entry) {
            element.owned(stage, program, solution.solved.get(element.producer as usize)?.as_ref()?)?;
        }
        Some(update::Transfer::Once(update))
    }).collect()
}

/// Only local initializers have registers in the caller. A returned
/// literal contributes values from the exact producer's normal exit.
enum Initializer<'a> {
    Local(usize, &'a Snapshot),
    Returned(&'a super::fresh::Fresh),
}

impl<'a> Initializer<'a> {
    fn reaching(calls: &'a Calls, stage: &mut Abstract, at: usize, ins: WideInstruction, row: &'a Snapshot,
        after: &Snapshot, receiver: Register, site: Site) -> Option<Self> {
        if ins.returns_from_frame() || ins.defined_register()? != receiver
            || views::single(stage, after.slots[receiver.index()])? != site { return None }
        match (ins.op(), row.effect) {
            (Op::MakeObject2 | Op::MakeObjectLiteral, None) => Some(Self::Local(at, row)),
            (op, Some(Effect::Direct(id))) if super::fresh::Fresh::literal_call(op, row) => {
                stage.watch(super::readers::Location::InitialFields(id));
                let fresh @ super::fresh::Fresh::Literal(..) = calls.fresh.get(id as usize)?.as_ref()? else { return None };
                Some(Self::Returned(fresh))
            }
            _ => None,
        }
    }

    fn field(&self, stage: &Abstract, site: Site, atom: Atom) -> Option<Slot> {
        let reg = Store::unique_input(stage, site, atom)?;
        match self {
            Self::Local(_, row) => Some(row.slots[reg.index()]),
            Self::Returned(fresh) => fresh.field(stage, site, atom),
        }
    }
}

impl Origin {
    /// Follow the actual argument to its latest definition in this block.
    /// A call kills the old value. Only its normal result may seed another edge.
    #[cold]
    pub(in crate::staged) fn argument_fields(
        calls: &Calls, stage: &mut Abstract, code: &[WideInstruction], rows: &[Option<Snapshot>],
        leaders: &crate::bitset::BitSet, pc: usize, call: Invocation, context: DecodeContext<'_>,
    ) -> Option<CallOrigins> {
        let Arguments::Window { first, count } = call.arguments else { return None };
        if count == 0 || code[pc].op() != Op::Call || call.forwards { return None }
        let site = views::single(stage, rows[pc].as_ref()?.slots[first.index()])?;
        let mut source = first;
        for at in (0..pc).rev() {
            if leaders.contains(at + 1) { return None }
            let ins = code[at];
            let row = rows[at].as_ref()?;
            if ins.defined_register() == Some(source) {
                if ins.op() == Op::Move && row.effect.is_none() {
                    source = ins.register_b();
                    continue;
                }
                let init = Initializer::reaching(calls, stage, at, ins, row, rows[at + 1].as_ref()?, source, site)?;
                // Each uniquely initialized field has its own identity.
                // The callee selects by atom, independently of literal order.
                let fields = stage.literal_inputs(site)?.filter_map(|(atom, _)| {
                    let value = init.field(stage, site, atom)?.ty;
                    // A nil initializer describes the literal input. Lookup
                    // through its parent is checked at the consuming read.
                    if value.is_int32() {
                        Store::argument_field(stage, site, atom)?;
                    } else if value != super::Type::UNDEFINED
                        && value != super::Type::language(crate::ValueType::Null) {
                        return None
                    }
                    Some(Stored::ArgumentField(ArgumentField { site, atom, value }))
                }).collect::<CallOrigins>();
                return (!fields.is_empty()).then_some(fields);
            } else if ins.op() == Op::Call {
                let start = (0..=at).rev().find(|&i| leaders.contains(i)).unwrap_or(0);
                let (summary, _, _) = calls.argument_post(stage, context, &code[start..=at],
                    &rows[start..=at], at + 1 - start, source, site)?;
                let field = summary.result?;
                if field.site != site { return None }
                Store::argument_field(stage, site, field.atom)?;
                let mut fields: CallOrigins = smallvec::smallvec![field.into_entry()];
                if let Some(buffer) = summary.writes.as_ref().and_then(|writes| writes.buffer(site)) {
                    fields.push(Stored::ArgumentField(buffer));
                }
                return Some(fields)
            } else if ins.op() == Op::SetField && ins.register_b() == source && at > 0
                && !leaders.contains(at) && stage.initially_empty_table(site)
            {
                // A single-field table may be built as an empty allocation
                // followed immediately by the defining write.
                let make = code[at - 1];
                if make.defined_register()? != source
                    || !matches!(rows[at - 1].as_ref()?.effect, Some(Effect::EmptyRecord(id)) if id == site)
                    || !matches!(make.op(), Op::MakeArray | Op::MakeObject) { return None }
                let Effect::Field { base, atom, access: Access::Store(input) } = row.effect? else { return None };
                if views::single(stage, base)? != site { return None }
                Store::argument_field(stage, site, atom)?;
                let range = row.slots[input.index()].ty.int_range()?;
                return range.fits_int32().then(|| smallvec::smallvec![ArgumentField { site, atom, value: range }.into_entry()])
            } else if matches!(ins.op(), Op::MakeObject2 | Op::MakeObjectLiteral) && row.effect.is_none() {
                // A different literal initializes only its own fields.
                // Its input expressions still have to preserve this argument.
                let dst = ins.defined_register()?;
                let other = views::single(stage, rows[at + 1].as_ref()?.slots[dst.index()])?;
                if other == site { return None }
                stage.plain_indexed_literal(other)?;
            } else if ins.op() == Op::Binary {
                // Evaluating another argument preserves this input only
                // when both operands are already integers and cannot trap.
                crate::staged::abstract_flow::IntegerArithmetic::read(ins, row, context)?.checked_inputs()?;
            } else if ins.op() != Op::MakeClosure && !Store::preserves_argument(source, stage, ins, row) {
                return None
            }
        }
        None
    }
}

impl ArgumentField<super::Type> {
    fn read_buffer(self, stage: &mut Abstract, base: Slot) -> Option<Slot> {
        Store::own_literal(stage, self.site, self.atom)?;
        if !stage.plain_field_read(base, self.atom) { return None }
        let mut value = stage.named_load(base, self.atom);
        value.ty = value.ty.meet(self.value);
        views::plain_indexed(stage, value)?;
        Some(value)
    }
}

/// Read the original argument only while every operation before the read
/// preserves that particular cell. Other fields may have been replaced.
fn argument_read(
    calls: &Calls, stage: &mut Abstract, path: guard::Prefix<'_>, rows: &[Option<Snapshot>], stored: &[Stored],
) -> Option<(Register, Slot)> {
    let (&read, prefix) = path.code.split_last()?;
    let row = rows[prefix.len()].as_ref()?;
    let FieldLookup::Atom { base, .. } = read.field_lookup()? else { return None };
    let receiver = base.register_index()?;
    if receiver.index() != 0 { return None }
    let site = views::single(stage, row.slots[receiver.index()])?;
    let (atom, dst) = Store::receiver_read(stage, read, row, receiver, site)?;
    let value = stored.iter().find_map(|fact| match *fact {
        Stored::ArgumentField(field) if site == field.site && atom == field.atom => Some(field.value),
        _ => None,
    })?;
    Store::private_field(stage, site, atom)?;
    if value == super::Type::language(crate::ValueType::Object) {
        // Decided guards and ordinary reads leave the buffer installed.
        for (pc, ins) in path.prior(rows) {
            if ins.op() != Op::GetField || ins.register_a() == receiver || ins.returns_from_frame() { return None }
            let Effect::Field { base, atom, access: Access::Read(..) } = rows[pc].as_ref()?.effect? else { return None };
            if !stage.plain_field_read(base, atom) { return None }
        }
        let buffer = ArgumentField { site, atom, value };
        return Some((dst, buffer.read_buffer(stage, row.slots[receiver.index()])?))
    }
    let Some(range) = value.int_range() else {
        if !prefix.is_empty() { return None }
        let initial = super::fresh::Initial {
            site, atom, dst, base: row.slots[receiver.index()], slot: Slot::of_type(value),
        };
        return Some((dst, initial.value(stage)?))
    };
    let quiet = quiet::Quiet::live(path.context, &calls.proofs);
    // After an unresolved branch, inspect the entire remaining prefix.
    // A selected transfer cannot skip a possible second entry.
    use crate::staged::counted_loop::{CountedLoop, LoopPhase};
    let mut required = false;
    let mut checked = 0..0;
    let mut counted = None;
    for (pc, ins) in path.prior(rows) {
        if checked.end != pc {
            if required { return None }
            checked.start = pc;
        }
        checked.end = pc + 1;
        let before = rows[pc].as_ref()?;
        if ins.written_registers().any(|r| r == receiver) { return None }
        match (ins.op(), before.effect) {
            (Op::GetField, Some(Effect::Field { base, atom, access: Access::Read(..) })) => {
                // A sibling may point at either the original or the replacement.
                // Both reads must be ordinary, but their addresses need not agree.
                if !stage.plain_field_read(base, atom) {
                    for &owner in views::objects(stage, base)? {
                        Store::private_field(stage, owner, atom)?;
                    }
                }
            }
            (Op::SetField | Op::SetFieldStrict, Some(Effect::Field { base, atom: key, access: Access::Store(_) }))
                if key != atom && views::single(stage, base)? == site => Store::own_literal(stage, site, key)?,
            (Op::GetIndex, _) => {
                elements::plain_read(stage, ins, before)?;
            }
            (Op::SetIndex, _) => {
                // An ordinary integer cell on a separate buffer cannot
                // change a named field of the argument.
                if !matches!(Store::plain_write(stage, ins, before, None), Some((target, _)) if target != site) {
                    let (_, write) = elements::ChildWrite::ending_at(stage, path.code, rows, pc)?;
                    if write.parent != site { return None }
                }
            }
            (Op::CountedLoopPrep | Op::CountedLoopStep, None) => {
                // Every row of the repeated interval must pass the same
                // preservation check. A skipped arm could hide a mutation.
                let edge = CountedLoop::decode(ins)?;
                match edge.phase {
                    LoopPhase::Prep => {
                        if counted.is_some() || edge.target as usize > prefix.len() { return None }
                        let w = edge.window;
                        if ![w.counter(), w.limit(), w.step()].iter()
                            .all(|r| before.slots[r.index()].ty.is_int32()) { return None }
                        counted = Some((pc, edge));
                        required = true;
                    }
                    LoopPhase::Step { .. } => {
                        let (start, prep) = counted.take()?;
                        if prep.window != edge.window || prep.target as usize != pc + 1
                            || !(start + 1..=pc).contains(&(edge.target as usize)) { return None }
                    }
                }
            }
            // A repeated interval preserves the cell by composition only
            // when every row back to the header has been checked.
            (Op::Jump, None) if checked.contains(&(ins.jump_target() as usize)) => {}
            (Op::IncDec, None) if before.slots[ins.register_b().index()].ty.is_int32() => {}
            (Op::JumpBinaryFalse, None) if ins.jump_target() as usize > pc => {
                required = true;
                for operand in [ins.operand_b(), ins.operand_c()] {
                    if !before.slots[operand.register_index()?.index()].ty.is_int32() { return None }
                }
            }
            (Op::Binary, None) => {
                crate::staged::abstract_flow::IntegerArithmetic::read(ins, before, path.context)?;
            }
            _ if quiet::local(ins, before) || quiet.admits(pc, ins, before) => {}
            _ => return None,
        }
    }
    if counted.is_some() || (required && checked.end != prefix.len()) { return None }
    Some((dst, Slot::of_ints(range)))
}
