//! A pure index descriptor makes the same link as Vm::attach_descriptor.
//! Only a proven, immutable table redirect can disappear. An ordinary
//! property read still needs its own proof that the link was installed.
use crate::bytecode::{Atom, Register};
use super::super::Invocation;
use super::super::abstract_frame::Effect;
use super::*;

/// The receiver's must fact. The actual parent is joined across all installs.
const LINK: Atom = Atom::from_raw(u32::MAX - 3);

impl AbstractFrame {
    #[cold]
    pub(super) fn set_descriptor(
        &mut self,
        stage: &mut Abstract,
        program: &ResidualProgram,
        site: &Invocation,
        args: &[Slot],
        (callee, index): (Slot, &str),
    ) -> Option<(Effect, Slot)> {
        let [target, descriptor] = args else {
            return None;
        };
        // The call producing the target has not returned: nothing is installed or released yet.
        if target.ty == Type::NEVER {
            return Some((Effect::PendingCall, Slot::UNSET));
        }
        let source = site.arguments.registers(&program.method_arguments).next()?;
        let receiver = stage.plain_table(*target)?;
        let (meta, parent) = stage.index_descriptor(*descriptor, index)?;
        if parent.ty == Type::NEVER {
            // The call producing the parent has not returned yet. A load
            // through this edge must wait for that summary too.
            stage.install(receiver, meta, Slot::UNSET);
            self.mark_copies(stage, source, LINK);
            return Some((Effect::Callee(callee), Slot::UNSET));
        }
        self.link_parent(stage, source, receiver, parent, Some(meta))
    }

    /// Only a fresh literal can take a prototype without an extensibility
    /// check. The direct native must return that same object.
    pub(in crate::staged) fn literal_prototype(
        &mut self, stage: &mut Abstract, (caller, function): (u32, &crate::bytecode::Function),
        site: &Invocation, callee: Slot, args: &[Slot],
    ) -> Option<(Effect, Slot)> {
        let [target, parent] = args else { return None };
        let super::super::Arguments::Window { first, count: 2 } = site.arguments else { return None };
        if !stage.closed() || !stage.prototype_setter(callee)
            || !function.instruction_at(self.at.1 as usize).returns_from_frame() { return None }
        let receiver = stage.plain_table(*target)?;
        let Position::Allocation(owner, at) = stage.sites[receiver as usize].0 else { return None };
        if owner != caller || at >= self.at.1 || stage.typed_table(receiver) { return None }
        stage.literal_keys(receiver)?;
        // The receiver must still be the newly allocated value. Loading
        // the parent may neither expose it nor enter through another edge.
        use crate::bytecode::Op;
        let make = function.instruction_at(at as usize);
        if make.defined_register()? != first || !matches!(make.op(), Op::MakeObjectLiteral | Op::MakeObject2) {
            return None
        }
        let end = self.at.1 as usize;
        for pc in at as usize + 1..=end {
            if !crate::bytecode::entered_only_by_fallthrough(function, pc) { return None }
            if pc == end { break }
            let ins = function.instruction_at(pc);
            if !matches!(ins.op(), Op::Move | Op::LoadCapture | Op::LoadEnvLocal | Op::LoadConst)
                || ins.returns_from_frame() || ins.written_registers().any(|r| r == first) { return None }
        }
        let prototype = stage.plain_table(*parent)?;
        stage.plain_indexed_literal(prototype)?;
        self.link_parent(stage, first, receiver, *parent, None)
    }

    fn link_parent(&mut self, stage: &mut Abstract, source: Register, receiver: Site,
        parent: Slot, descriptor: Option<Site>) -> Option<(Effect, Slot)> {
        let prototypes = stage.plain_tables(parent)?;
        // Re-linking a receiver would need versioned facts, unless the parent is the same one.
        if stage.objects.links.get(&receiver).is_some_and(|&old| old != parent) {
            return None;
        }
        // A prototype may delegate further, but a chain that returns to the receiver is refused.
        if stage.reaches(prototypes, receiver)? {
            return None;
        }
        match descriptor {
            Some(meta) => stage.install(receiver, meta, parent),
            None => stage.inherit_link(receiver, parent),
        }
        self.mark_copies(stage, source, LINK);
        Some((Effect::Alias(source), self.slot(source)))
    }

    #[cold]
    pub(in crate::staged) fn mark_copies(
        &mut self,
        stage: &mut Abstract,
        register: Register,
        atom: Atom,
    ) {
        stage.mark_field(&mut self.slots[register.index()].value, atom);
        for &copy in self.copies.group(&register) {
            if copy != register {
                stage.mark_field(&mut self.slots[copy.index()].value, atom);
            }
        }
    }
}

impl Abstract {
    pub(in crate::staged) fn prototype_setter(&self, callee: Slot) -> bool {
        callee.ty == Type::language(ValueType::Function)
            && matches!(self.sites(callee.value), &[id] if matches!(self.sites[id as usize].0,
                Position::Native(Native::ObjectSetPrototypeOf)))
    }

    /// Typed lookup stops at the end of the explicit descriptor chain.
    /// Only program tables have this rule. Host and realm objects retain
    /// their own declarations even when represented by an empty record.
    pub(in crate::staged) fn typed_table(&self, site: Site) -> bool {
        let (position, allocation) = self.sites[site as usize];
        matches!(position, Position::Allocation(..)) && self.table_literal(allocation)
    }

    /// A fresh typed table starts with no keys regardless of which
    /// storage the front end reserved for the first assignment.
    pub(in crate::staged) fn initially_empty_table(&self, site: Site) -> bool {
        self.typed_table(site) && self.allocation(site).empty_kind().is_some()
    }

    /// Literal storage belongs to the constructing summary in every
    /// key model. Closure sites still identify the lexical environment.
    pub(in crate::staged) fn allocation_owner(&self, allocation: Allocation, source: u32, summary: u32) -> u32 {
        if Self::record_literal(allocation) { summary } else { source }
    }

    pub(super) fn table_literal(&self, allocation: Allocation) -> bool {
        self.typed_keys() && Self::record_literal(allocation)
    }

    fn record_literal(allocation: Allocation) -> bool {
        matches!(
            allocation,
            Allocation::Empty
                | Allocation::ObjectPair { .. }
                | Allocation::ObjectLiteral { .. }
                | Allocation::Array { .. }
        )
    }

    /// An unreleased typed table has either no descriptor or a pure index
    /// redirect. Every other descriptor install releases its receiver.
    /// A later escape must revisit comparisons even if no field was read.
    pub(in crate::staged) fn hook_free_table(&mut self, slot: Slot) -> bool {
        if self.escaped() || !records(self, slot) {
            return false;
        }
        for i in 0..self.sites(slot.value).len() {
            let site = self.sites(slot.value)[i];
            self.watch(Location::Structure(site));
            if !self.typed_table(site) || self.objects.released.contains(site as usize) {
                return false;
            }
        }
        true
    }

    pub(in crate::staged) fn local_record(&mut self, slot: Slot) -> Option<Site> {
        if self.sites(slot.value).len() != 1 { return None }
        let &[site] = self.local_records(slot)? else { return None };
        Some(site)
    }

    /// Structural proofs that don't need unique identity must hold at
    /// every possible allocation. Watch release at each of those sites.
    pub(in crate::staged) fn local_records(&mut self, slot: Slot) -> Option<&[Site]> {
        if self.escaped() || slot.ty != Type::language(ValueType::Object) {
            return None;
        }
        let len = self.sites(slot.value).len();
        if len == 0 { return None }
        for i in 0..len {
            let site = self.sites(slot.value)[i];
            self.watch(Location::Structure(site));
            if self.objects.released.contains(site as usize)
                || !matches!(self.sites[site as usize].0, Position::Allocation(..)) {
                return None;
            }
        }
        Some(self.sites(slot.value))
    }

    fn plain_table(&mut self, slot: Slot) -> Option<Site> {
        let site = self.local_record(slot)?;
        self.plain_site(site)
    }

    /// Every site a parent may name, each a plain table. The redirect joins the lookups of all of
    /// them, so a parent that is the join of several modules still resolves soundly.
    fn plain_tables(&mut self, slot: Slot) -> Option<Vec<Site>> {
        if self.escaped() || slot.ty != Type::language(ValueType::Object) {
            return None;
        }
        let sites = self.sites(slot.value).to_vec();
        let mut plain = Vec::with_capacity(sites.len());
        for site in sites {
            self.watch(Location::Structure(site));
            if self.objects.released.contains(site as usize)
                || !matches!(self.sites[site as usize].0, Position::Allocation(..))
            {
                return None;
            }
            plain.push(self.plain_site(site)?);
        }
        (!plain.is_empty()).then_some(plain)
    }

    /// Whether the delegation chain from `starts` returns to `receiver`. `None` where a link of the
    /// chain is not yet a known plain table: the install then has to wait for that summary.
    fn reaches(&mut self, starts: Vec<Site>, receiver: Site) -> Option<bool> {
        let mut stack = starts;
        let mut visited = Vec::new();
        while let Some(site) = stack.pop() {
            if site == receiver {
                return Some(true);
            }
            if visited.contains(&site) {
                continue;
            }
            visited.push(site);
            if let Some(&link) = self.objects.links.get(&site) {
                stack.extend(self.plain_tables(link)?);
            }
        }
        Some(false)
    }

    /// Initial data fields do not change the semantics of installing
    /// a redirect. Only a missing own field can use the parent.
    fn plain_site(&mut self, site: Site) -> Option<Site> {
        let allocation = self.allocation(site);
        match allocation {
            Allocation::ObjectLiteral { .. } | Allocation::ObjectPair { .. } => Some(site),
            Allocation::Empty |
            Allocation::Array { .. } |
            Allocation::ArrayOf { .. } |
            Allocation::RegExp { .. } |
            Allocation::ConstArray { .. } |
            Allocation::Closure { .. } |
            Allocation::Template { .. } |
            Allocation::Concat { .. } => allocation.empty_kind().map(|_| site),
        }
    }

    /// Vm::sequence_border reads text and raw table storage without
    /// invoking guest code. An unknown descriptor can instead call a
    /// length hook with the receiver and return any word.
    pub(in crate::staged) fn sequence_type(&mut self, operand: Slot) -> Type {
        if operand.ty == Type::NEVER {
            return Type::NEVER;
        }
        if operand.ty == Type::language(ValueType::String) {
            return Type::NUMBER;
        }
        if let Some(site) = self.plain_table(operand)
            && !self.objects.links.contains_key(&site)
        {
            self.watch_field(site, ELEMENTS);
            if !self.objects.cells.contains_key(&(site, super::super::abstract_keys::ANY_KEY))
                && let Some(indices) = self.objects.indices.get(&site)
            {
                return indices.border;
            }
            return Type::NUMBER;
        }
        self.release([operand]);
        Type::ANY
    }

    fn index_descriptor(&mut self, slot: Slot, index: &str) -> Option<(Site, Slot)> {
        let site = self.local_record(slot)?;
        self.watch(Location::Object(site));
        let Allocation::ObjectLiteral { site: shape, .. } = self.allocation(site) else {
            return None;
        };
        let &[key] = self.objects.literals.get(shape as usize)?.as_slice() else {
            return None;
        };
        if self.objects.modified.contains(site as usize)
            || &**self.objects.names.get(key.index())? != index
        {
            return None;
        }
        Some((site, self.own(site, key)))
    }

    /// The literal's sole field lives in the abstract link. Its identity can
    /// still be observed, so it keeps an address. A runtime read without a
    /// folded answer cannot obtain a sealed place for the omitted field.
    pub(in crate::staged) fn static_descriptor(&mut self, site: Site) -> bool {
        if !matches!(self.allocation(site), Allocation::ObjectLiteral { .. }) {
            return false;
        }
        self.watch(Location::Structure(site));
        self.objects.descriptors.contains(site as usize)
            && !self.objects.modified.contains(site as usize)
            && !self.objects.released.contains(site as usize)
    }

    fn install(&mut self, site: Site, descriptor: Site, parent: Slot) {
        if self.objects.descriptors.insert_growing(descriptor as usize) {
            self.changed(Location::Object(descriptor));
        }
        self.inherit_link(site, parent);
    }

    /// All prototype writes grow the same link. Replacing it with ANY would
    /// discard known targets that construction adds back on the next solve.
    pub(in crate::staged) fn inherit_link(&mut self, site: Site, parent: Slot) {
        let old = self
            .objects
            .links
            .get(&site)
            .copied()
            .unwrap_or(Slot::UNSET);
        let new = old.join(self, parent);
        if new != old || !self.objects.links.contains_key(&site) {
            self.objects.links.insert(site, new);
            self.changed(Location::Object(site));
            if self.objects.released.contains(site as usize) {
                self.release([parent]);
            }
        }
    }

    /// A store of `__proto__` replaces the records' chains through the legacy setter, which the
    /// solve does not model: their links read any value from here on.
    pub(super) fn redirected(&mut self, base: Slot) {
        for index in 0..self.sites(base.value).len() {
            let site = self.sites(base.value)[index];
            self.inherit_link(site, Slot::ANY);
        }
    }

    /// A missing own cell may use an inherited closure. Dynamic inherited
    /// data would need an actual parent address, so leave it unresolved.
    pub(super) fn delegated_load(
        &mut self,
        base: Slot,
        site: Site,
        atom: Atom,
        stored: &[super::super::abstract_bindings::Stored],
        seen: &mut Vec<Site>,
    ) -> Slot {
        let Some(parent) = self.objects.links.get(&site).copied() else {
            return self.site_load(site, atom, seen, stored);
        };
        if !matches!(self.sites[site as usize].0, Position::Allocation(..)) {
            return self.site_load(site, atom, seen, stored);
        }
        let own = self.own(site, atom);
        if self.objects.released.contains(site as usize) || !self.has_field(base.value, LINK) {
            return Slot::ANY;
        }
        if parent.ty == Type::NEVER {
            return Slot::UNSET;
        }
        if !self.typed_table(site) {
            // A present JS property shadows its prototype even when undefined.
            return self.site_load(site, atom, seen, stored);
        }
        self.inherited_field(own, parent, atom, stored, seen)
    }

    fn inherited_field(
        &mut self,
        own: Slot,
        parent: Slot,
        atom: Atom,
        stored: &[super::super::abstract_bindings::Stored],
        seen: &mut Vec<Site>,
    ) -> Slot {
        let Some(tables) = self.plain_tables(parent) else {
            return Slot::ANY;
        };
        let mut read = Slot::UNSET;
        for at in tables {
            let one = self.inherited_at(own, parent, at, atom, stored, seen);
            read = read.join(self, one);
        }
        read
    }

    /// The lookup through one site of the parent. The join over all of the parent's sites is sound
    /// because each site's answer is a sound answer for that site's records.
    fn inherited_at(
        &mut self,
        own: Slot,
        parent: Slot,
        at: Site,
        atom: Atom,
        stored: &[super::super::abstract_bindings::Stored],
        seen: &mut Vec<Site>,
    ) -> Slot {
        // Lua reads the own cell first and consults the chain only where it is nil.
        let (kept, may_fall_through) = Self::split_own(own);
        if !may_fall_through {
            return kept;
        }
        let read = self.inherited_lookup(parent, at, atom, stored, seen);
        if kept == Slot::UNSET { read } else { kept.join(self, read) }
    }

    /// The part of an own cell that is not nil, and whether the chain may answer. A cell that is
    /// definitely nil, or absent, falls through entirely. A maybe-nil cell keeps its non-nil part.
    fn split_own(own: Slot) -> (Slot, bool) {
        if own == Slot::UNSET || own.ty == Type::NEVER || own.ty.is_subtype(Type::NULLISH) {
            return (Slot::UNSET, true);
        }
        if own.ty.meet(Type::NULLISH) == Type::NEVER {
            return (own, false);
        }
        let ty = own.ty.meet(Type::NULLISH.complement_languages());
        (Slot { value: own.value, ty }, true)
    }

    /// The lookup through `at` when the receiver's own cell is nil.
    fn inherited_lookup(
        &mut self,
        parent: Slot,
        at: Site,
        atom: Atom,
        stored: &[super::super::abstract_bindings::Stored],
        seen: &mut Vec<Site>,
    ) -> Slot {
        // A prototype that delegates further: its own cell shadows its link, and a missing one reads
        // through the rest of the chain. site_load walks that chain and watches every site it consults.
        if self.objects.links.contains_key(&at) {
            return self.site_load(at, atom, seen, stored);
        }
        let inherited = self.own(at, atom);
        // A missing key on a terminal typed table contributes only nil.
        // Reading the parent cell above also watches later writes, including
        // unknown keys. No parent address is needed for this lookup.
        if self.typed_table(at) && inherited == Slot::UNSET {
            return undefined();
        }
        if super::super::abstract_program::closure(self, inherited).is_none() {
            return Slot::ANY;
        }
        if self
            .initialized_field(parent.value, at, atom, stored)
            .is_none()
        {
            // The closure may not have been installed yet. Include the
            // ordinary lookup miss so only a proven target becomes Direct.
            return self.site_load(at, atom, seen, stored);
        }
        inherited
    }
}

/// A border can never exceed the greatest positive key written to an
/// initially empty table. Round outward to powers of two so a loop
/// writing at its own length plus one reaches a fixed point quickly.
fn border(key: Option<Slot>) -> Option<Type> {
    use crate::typed_ir::IntRange;
    let key = key?.integer_range()?.max.max(0);
    let bound = u32::try_from(key).ok()?.checked_next_power_of_two()?;
    let max = i64::from(i32::try_from(bound).ok()?);
    Some(Type::int(IntRange { min: 0, max }))
}

/// Numeric writes to an initially empty typed table. The border widens
/// independently of the proof that every writer targets the same cell.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Indices {
    border: Type,
    only: Option<i64>,
}

fn exact_index(key: Slot) -> Option<i64> {
    let range = key.integer_range()?;
    (range.min == range.max).then_some(range.min)
}

impl Abstract {
    pub(super) fn extend_indices(&mut self, site: Site, key: Option<Slot>, single: bool) {
        if !self.initially_empty_table(site) {
            return;
        }
        let old = self.objects.indices.get(&site).copied();
        let only = key.and_then(exact_index).filter(|&i| {
            single && old.is_none_or(|prior| prior.only == Some(i))
        });
        let bound = old.map_or(Type::NEVER, |prior| prior.border);
        let new = Indices { border: bound.join(border(key).unwrap_or(Type::NUMBER)), only };
        if old != Some(new) {
            self.objects.indices.insert(site, new);
            if old.and_then(|indices| indices.only) != only {
                self.changed(Location::Structure(site));
            }
            self.changed_field(site, ELEMENTS);
        }
    }

    pub(in crate::staged) fn single_element(&self, site: Site) -> Option<i64> {
        self.objects.indices.get(&site)?.only
    }

    /// A second key, an ambiguous writer or a wildcard retires every
    /// dependent access, even if the value type and border stay unchanged.
    pub(in crate::staged) fn index_field(&mut self, base: Slot, key: Slot) -> Option<Atom> {
        let index = exact_index(key)?;
        let site = self.local_record(base)?;
        // local_record subscribes to the key shape. Only a read
        // observes the cell value through read_field.
        (self.single_element(site)? == index && !self.objects.links.contains_key(&site))
            .then_some(ELEMENTS)
    }
}

impl Abstract {
    pub(in crate::staged) fn initially_absent(&mut self, base: Slot, site: Site, atom: Atom) -> bool {
        if self.private_literal(site).is_none() { return false }
        let Some(parent) = self.objects.links.get(&site).copied() else { return true };
        self.has_field(base.value, LINK) && self.plain_table(parent).is_some_and(|at| {
            !self.objects.links.contains_key(&at) && self.own(at, atom) == Slot::UNSET
        })
    }
}
