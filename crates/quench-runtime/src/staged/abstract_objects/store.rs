//! The abstract object store. Reads, escape and representation proofs
//! follow the same cells. A growing cell wakes its readers.
use crate::bytecode::Atom;
use super::*;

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

    /// The objects of `program`, none stored yet.
    #[cold]
    pub fn of(program: &ResidualProgram) -> Self {
        let mut names: Vec<std::rc::Rc<str>> =
            program.atoms.iter().map(std::rc::Rc::from).collect();
        // The realm's own atoms a solve reads by itself: past the program's where it names none.
        let mut atom = |name: &str| match names.iter().position(|text| &**text == name) {
            Some(at) => Atom::from_raw(at as u32),
            None => {
                names.push(name.into());
                Atom::from_raw((names.len() - 1) as u32)
            }
        };
        let (prototype, length) = (atom("prototype"), atom("length"));
        let nullish = [atom("undefined"), atom("null")];
        let value_of = atom("valueOf");
        Self {
            key_rule: program.key_rule,
            literals: (&program.object_sites)
                .into_iter()
                .map(|site| site.atoms.to_vec())
                .collect(),
            prototype,
            length,
            nullish,
            value_of,
            string_keys: crate::staged::abstract_keys::string_keys(program, &mut names),
            names,
            ..Self::default()
        }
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
        // A store to `null` or `undefined` raises: it writes nothing.
        if base.ty.is_subtype(Type::NULLISH) {
            return;
        }
        if !records(self, base) {
            self.release([value]);
            return;
        }
        if atom == self.objects.length {
            self.holed(base);
        }
        let sites = self.sites(base.value).to_vec();
        for site in sites {
            if !initial
                && (matches!(self.allocation(site), Allocation::ObjectLiteral { .. } | Allocation::ConstArray { .. } | Allocation::Array { .. })
                    || matches!(self.sites[site as usize].0, Position::Rest(_) | Position::Intrinsic(Holder::ArrayPrototype)))
                && self.objects.modified.insert_growing(site as usize)
            {
                self.changed(Location::Object(site));
            }
            self.grow((site, atom), value);
            if self.objects.released.contains(site as usize) {
                self.release([value]);
            }
        }
    }

    /// Atoms every record `record`'s sites make holds as its own from its making on: what its
    /// constructor stores before any other code reaches it (`abstract_program::receiver_prefix`).
    #[cold]
    pub(in crate::staged) fn definite_fields(&mut self, record: Slot, atoms: &[Atom]) {
        for site in self.sites(record.value).to_vec() {
            for &atom in atoms {
                if self.objects.definite.insert((site, atom)) {
                    self.changed(Location::Object(site));
                }
            }
        }
    }

    /// A definition of `atom` on a record being made, which every record of its sites then holds.
    #[cold]
    pub fn define(&mut self, record: Slot, atom: Atom, value: Slot) {
        for site in self.sites(record.value).to_vec() {
            self.objects.definite.insert((site, atom));
        }
        self.store_property(record, atom, value, true);
    }

    /// Joins `value` into the cell `key`: the program's store, so a growth re-runs its readers.
    fn grow(&mut self, key: (Site, Atom), value: Slot) {
        let old = self.objects.cells.get(&key).copied().unwrap_or(Slot::UNSET);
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
