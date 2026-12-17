//! The abstract object store. Reads, escape and representation proofs
//! follow the same cells. A growing cell wakes its readers.
use crate::bytecode::{Atom, Register};
use crate::dense_map::find_or_push;
use super::*;
use crate::staged::program_set::ProgramSet;
use quench_facts::ids::TextId;

impl Objects {
    /// Unknown-key reads and escape follow just this record's outgoing edges.
    pub(in crate::staged) fn fields(&self, site: Site) -> impl Iterator<Item = Slot> + '_ {
        self.cells_of(site).map(|(_, slot)| slot)
    }

    pub(in crate::staged) fn cells_of(&self, site: Site) -> impl Iterator<Item = (Atom, Slot)> + '_ {
        self.cells
            .range((site, Atom::from_raw(0))..=(site, Atom::from_raw(u32::MAX)))
            .map(|(&(_, atom), &value)| (atom, value))
    }

    /// The objects of the programs of `set`, none stored yet. The object sites are every file's, numbered
    /// as `ProgramSet::object_site` gives them; the key rule is the set's (`ProgramSet::new` checked it).
    #[cold]
    pub fn of(set: &ProgramSet<'_>) -> Self {
        let program = set.entry();
        let mut names: Vec<std::rc::Rc<str>> = set.names().to_vec();
        let realm = Self::realm_atoms(&mut names);
        Self {
            key_rule: program.key_rule,
            // The literal pool covers constant computed keys. Unknown keys
            // retire this proof in any_property, even through aliases.
            regexp_observed: !program.regexp_literal_sites.is_empty()
                && (set.names().iter().any(|s| matches!(&**s, "RegExp" | "globalThis" | "global" | "eval" | "Function")
                    || crate::vm::regexp::REGEXP_LEGACY_STATICS.iter().any(|(key, _)| *key == &**s))
                    || crate::vm::regexp::REGEXP_LEGACY_STATICS.iter().any(|(key, _)| set.find_text(key).is_some())),
            literals: set
                .programs()
                .flat_map(|(file, program)| {
                    program.object_sites.iter().map(move |site| {
                        site.atoms.iter().map(|&local| set.atom(file, local.raw())).collect()
                    })
                })
                .collect(),
            empty: Some(set.empty_text()),
            string_keys: crate::staged::abstract_keys::string_keys(set.texts(), program.key_rule, &mut names),
            texts: set.texts().to_vec(),
            names,
            ..realm
        }
    }

    /// The realm's own atoms a solve reads by itself, past the program's where it names none: each is interned
    /// into `names`, and the object holds them.
    #[cold]
    fn realm_atoms(names: &mut Vec<std::rc::Rc<str>>) -> Self {
        let mut atom = |name: &str| {
            let at = find_or_push(names, |text| &**text == name, || name.into());
            Atom::from_raw(at as u32)
        };
        let (prototype, length) = (atom("prototype"), atom("length"));
        let proto_atom = atom("__proto__");
        let nullish = [atom("undefined"), atom("null")];
        let value_of = atom("valueOf");
        let message = atom("message");
        Self {
            prototype,
            proto_atom,
            length,
            nullish,
            value_of,
            message,
            ..Self::default()
        }
    }

    /// The text of global text id `text`, where the id names a string.
    pub fn text_of(&self, text: TextId) -> Option<&str> {
        self.texts.get(text.index())?.as_deref()
    }

    /// The atom of the property a string key of global text id `text` names, where the key names one.
    pub fn string_key(&self, text: TextId) -> Option<Atom> {
        self.string_keys.get(text.index()).copied().flatten()
    }
}

impl Abstract {
    /// The VM's named store or definition of `value` as `atom` of `base`: joined into each site's
    /// cell (a weak update: one cell for every record of the site). A store to a record of no
    /// known site, or of a released one, releases the value.
    #[cold]
    pub fn named_store(&mut self, base: Slot, atom: Atom, value: Slot) {
        self.store_property(base, atom, value, false);
    }

    #[cold]
    pub(super) fn store_property(&mut self, base: Slot, atom: Atom, value: Slot, initial: bool) {
        if self.aliases_elements(atom) {
            self.store_cell(base, ELEMENTS, value, initial, None);
        }
        self.store_cell(base, atom, value, initial, None);
    }

    pub(in crate::staged) fn store_index(&mut self, base: Slot, key: Slot, value: Slot) {
        self.store_cell(base, ELEMENTS, value, false, Some(key));
    }

    pub(in crate::staged) fn private_literal(&self, site: Site) -> Option<&[Atom]> {
        if !self.typed_table(site) { return None }
        self.literal_keys(site)
    }

    /// Shared admission for reading, retiring and placing a private literal.
    /// Typed tables use the solver's redirect lookup. Ordinary objects need
    /// a plain prototype and data properties throughout.
    pub(in crate::staged) fn private_fields(&self, site: Site) -> Option<&[Atom]> {
        let keys = self.literal_keys(site)?;
        if !self.typed_table(site) {
            if self.objects.links.contains_key(&site) {
                if !keys.iter().all(|&key| self.objects.definite(site, key)) { return None }
                self.plain_named_literal(site)?;
            } else {
                self.plain_indexed_literal(site)?;
            }
            if !keys.iter().all(|&key| self.data_field(site, key)) {
                return None;
            }
        }
        Some(keys)
    }

    /// Storage and lifetime proofs consume the same live initializer inputs.
    pub(in crate::staged) fn literal_inputs(
        &self, site: Site,
    ) -> Option<impl Iterator<Item = (Atom, Register)> + '_> {
        let keys = self.private_fields(site)?;
        let (pair, window) = match self.allocation(site) {
            Allocation::ObjectPair { first, second, .. } if keys.len() == 2 => {
                (Some([first, second]), None)
            }
            Allocation::ObjectLiteral { window, .. } if keys.len() == usize::from(window.count) => {
                (None, Some(window))
            }
            _ => return None,
        };
        let registers = pair.into_iter().flatten().chain(window.into_iter().flat_map(|w| w.registers()));
        Some(keys.iter().copied().zip(registers))
    }

    pub(in crate::staged) fn literal_keys(&self, site: Site) -> Option<&[Atom]> {
        let (Allocation::ObjectLiteral { site: shape, .. } | Allocation::ObjectPair { site: shape, .. }) = self.allocation(site) else { return None };
        if self.objects.released.contains(site as usize) { return None }
        self.objects.literals.get(shape as usize).map(Vec::as_slice)
    }

    pub(in crate::staged) fn initially_empty_record(&self, site: Site) -> bool {
        // An empty object has no literal descriptor. Arrays still need
        // typed table semantics for ordinary indexed accesses.
        self.initially_empty_table(site) || matches!(self.sites[site as usize],
            (Position::Allocation(..), Allocation::Empty))
    }

    fn private_indexed_record(&self, site: Site) -> Option<()> {
        if self.initially_empty_record(site) {
            return (!self.objects.released.contains(site as usize)).then_some(());
        }
        self.literal_keys(site).map(|_| ())
    }

    /// An indexed assignment can invoke inherited behavior even when its
    /// receiver is private. Check the default prototype as well as redirects.
    pub(in crate::staged) fn plain_indexed_literal(&self, site: Site) -> Option<()> {
        if self.objects.links.contains_key(&site) { return None }
        self.plain_named_literal(site)
    }

    fn plain_named_literal(&self, site: Site) -> Option<()> {
        self.private_indexed_record(site)?;
        if self.objects.cells.contains_key(&(site, super::super::abstract_keys::ANY_KEY))
            || self.objects.cells.contains_key(&(site, self.objects.proto_atom)) { return None }
        if !self.typed_table(site)
            && let Some(&parent) = self.site_index.get(&Position::Intrinsic(Holder::ObjectPrototype))
            && (self.objects.released.contains(parent as usize) || self.objects.links.contains_key(&parent)
                || self.objects.cells_of(parent).next().is_some())
        {
            return None;
        }
        Some(())
    }

    #[cold]
    fn store_cell(&mut self, base: Slot, atom: Atom, value: Slot, initial: bool, key: Option<Slot>) {
        // A store to `null` or `undefined` raises: it writes nothing.
        if base.ty.is_subtype(Type::NULLISH) {
            return;
        }
        if !self.record_access(base) {
            self.release([value]);
            return;
        }
        if atom == self.objects.length {
            self.holed(base);
        }
        if atom == self.objects.proto_atom {
            self.redirected(base);
        }
        let single = self.sites(base.value).len() == 1;
        for site in self.sites(base.value).to_vec() {
            if atom == ELEMENTS || atom == super::super::abstract_keys::ANY_KEY {
                self.extend_indices(site, key, single);
            }
            self.store_site(site, (atom, value, initial));
        }
    }

    /// Writes `value` into the `atom` cell of one record of `site`: a store that grows the site's
    /// elements or its array shape marks the site modified, and a released site releases the value.
    fn store_site(&mut self, site: Site, (atom, value, initial): (Atom, Slot, bool)) {
        if !initial && self.shape_site(site) && self.objects.modified.insert_growing(site as usize) {
            self.changed(Location::Object(site));
        }
        self.observe_writer(site, atom);
        self.grow((site, atom), value);
        if self.objects.released.contains(site as usize) {
            self.release([value]);
        }
    }

    /// Whether a store to a record of `site` may change its shape: a literal, a constant or ordinary array, a rest
    /// array, or the array prototype.
    fn shape_site(&self, site: Site) -> bool {
        matches!(
            self.allocation(site),
            Allocation::ObjectLiteral { .. } | Allocation::ConstArray { .. } | Allocation::Array { .. }
        ) || matches!(
            self.sites[site as usize].0,
            Position::Rest(_) | Position::Intrinsic(Holder::ArrayPrototype)
        )
    }

    /// Atoms every record `record`'s sites make holds as its own from its making on: what its
    /// constructor stores before any other code reaches it (`abstract_program::receiver_prefix`).
    #[cold]
    pub(in crate::staged) fn definite_fields(&mut self, record: Slot, atoms: &[Atom]) {
        for site in self.sites(record.value).to_vec() {
            for &atom in atoms {
                if self.objects.initial.insert((site, atom), Initial::Defined) != Some(Initial::Defined) {
                    self.changed(Location::Object(site));
                }
            }
        }
    }

    pub(in crate::staged) fn initial_assignment(&mut self, base: Slot, site: Site, atom: Atom) {
        if self.sites(base.value) != [site] || !self.data_field(site, atom) { return }
        if self.initially_empty_table(site) {
            self.definite_fields(base, &[atom]);
        } else if self.closed() && matches!(self.allocation(site), Allocation::Empty)
            && let std::collections::hash_map::Entry::Vacant(entry) = self.objects.initial.entry((site, atom))
        {
            entry.insert(Initial::Assigned);
            self.changed(Location::Object(site));
        }
    }

    /// Repeating a read preserves its bound only if every receiver
    /// supplies an own field or uses hook-free table lookup.
    pub(in crate::staged) fn plain_field_read(&mut self, base: Slot, atom: Atom) -> bool {
        if !self.closed() { return false }
        let Some(sites) = self.local_records(base) else { return false };
        let mut own = true;
        for i in 0..sites.len() {
            let site = self.sites(base.value)[i];
            if !self.data_field(site, atom) { return false }
            own &= self.initialized_own(site, atom);
        }
        own || self.hook_free_table(base)
    }

    /// Subscribe before checking the chain, even when the program has
    /// not yet reached its first mutation of Object.prototype.
    pub(in crate::staged) fn initialized_own(&mut self, site: Site, atom: Atom) -> bool {
        match self.objects.initial.get(&(site, atom)) {
            Some(Initial::Defined) => true,
            Some(Initial::Assigned) if !self.escaped() => {
                let parent = self.holder_site(Holder::ObjectPrototype);
                self.watch(Location::Object(parent));
                self.watch_field(site, atom);
                self.plain_indexed_literal(site).is_some()
            }
            _ => false,
        }
    }

    /// A definition of `atom` on a record being made, which every record of its sites then holds.
    #[cold]
    pub fn define(&mut self, record: Slot, atom: Atom, value: Slot) {
        for site in self.sites(record.value).to_vec() {
            self.objects.initial.insert((site, atom), Initial::Defined);
        }
        self.store_property(record, atom, value, true);
    }

    /// Joins `value` into the cell `key`: the program's store, so a growth re-runs its readers.
    fn grow(&mut self, key: (Site, Atom), value: Slot) {
        let old = self.objects.cells.get(&key).copied().unwrap_or(Slot::UNSET);
        // Replaying an exact store is idempotent. Normalizing the same
        // numeric value must not spend a widening round.
        if old == value {
            return;
        }
        let mut new = old.join(self, value);
        if new == old {
            return;
        }
        if self.objects.rounds.visit(key) {
            new = new.widened(old);
        }
        self.objects.cells.insert(key, new);
        self.changed_field(key.0, key.1);
    }
}
