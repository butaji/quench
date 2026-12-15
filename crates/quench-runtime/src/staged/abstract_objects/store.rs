//! The abstract object store. Reads, escape and representation proofs
//! follow the same cells. A growing cell wakes its readers.
use super::*;

enum Write {
    Initial(u32),
    Named(u32),
    Indexed(Slot),
}

impl Objects {
    /// An assignment to length can shrink an array. A nil assignment
    /// deletes an element under typed keys, exposing inherited values.
    fn may_remove(&self, atom: u32, ty: Type) -> bool {
        atom == self.length || (atom == ELEMENTS
            && self.key_rule == crate::bytecode::KeyRule::TypedValue
            && Type::UNDEFINED.is_subtype(ty))
    }


    /// Unknown-key reads and escape follow just this record's outgoing edges.
    pub(in crate::staged) fn fields(&self, site: Site) -> impl Iterator<Item = Slot> + '_ {
        self.cells_of(site).map(|(_, slot)| slot)
    }

    pub(in crate::staged) fn cells_of(&self, site: Site) -> impl Iterator<Item = (u32, Slot)> + '_ {
        self.cells
            .range((site, 0)..=(site, u32::MAX))
            .map(|(&(_, atom), &value)| (atom, value))
    }

    /// The objects of `program`, none stored yet.
    #[cold]
    pub fn of(program: &ResidualProgram) -> Self {
        let mut names: Vec<std::rc::Rc<str>> =
            program.atoms.iter().map(std::rc::Rc::from).collect();
        // The realm's own atoms a solve reads by itself: past the program's where it names none.
        let mut atom = |name: &str| match names.iter().position(|text| &**text == name) {
            Some(at) => at as u32,
            None => {
                names.push(name.into());
                (names.len() - 1) as u32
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
    pub fn named_store(&mut self, base: Slot, atom: u32, value: Slot) {
        self.store_cell(base, Write::Named(atom), value);
    }

    #[cold]
    pub(super) fn initialize_property(&mut self, base: Slot, atom: u32, value: Slot) {
        self.store_cell(base, Write::Initial(atom), value);
    }

    pub(in crate::staged) fn store_index(&mut self, base: Slot, key: Slot, value: Slot) {
        self.store_cell(base, Write::Indexed(key), value);
    }

    #[cold]
    fn store_cell(&mut self, base: Slot, write: Write, value: Slot) {
        let (atom, key) = match write {
            Write::Initial(atom) | Write::Named(atom) => (atom, None),
            Write::Indexed(key) => (ELEMENTS, Some(key)),
        };
        // A store to `null` or `undefined` raises: it writes nothing.
        if base.ty.is_subtype(Type::NULLISH) {
            return;
        }
        if !records(self, base) {
            self.release([value]);
            return;
        }
        if self.objects.may_remove(atom, value.ty) {
            self.holed(base);
        }
        let sites = self.sites(base.value).to_vec();
        for site in sites {
            if !matches!(write, Write::Initial(_)) {
                self.modified(site);
            }
            if atom == ELEMENTS {
                self.extend_border(site, key);
            }
            self.observe_writer(site, atom);
            self.grow((site, atom), value);
            if self.objects.released.contains(site as usize) {
                self.release([value]);
            }
        }
    }

    /// An assignment outside initialization revokes the original shape proof.
    fn modified(&mut self, site: Site) {
        let literal = matches!(
            self.allocation(site),
            Allocation::ObjectLiteral { .. } | Allocation::ConstArray { .. } | Allocation::Array { .. }
        );
        let special = matches!(
            self.sites[site as usize].0,
            Position::Rest(_) | Position::Intrinsic(Holder::ArrayPrototype)
        );
        if (literal || special) && self.objects.modified.insert_growing(site as usize) {
            self.changed(Location::Object(site));
        }
    }

    /// Atoms every record `record`'s sites make holds as its own from its making on: what its
    /// constructor stores before any other code reaches it (`abstract_program::receiver_prefix`).
    #[cold]
    pub(in crate::staged) fn definite_fields(&mut self, record: Slot, atoms: &[u32]) {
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
    pub fn define(&mut self, record: Slot, atom: u32, value: Slot) {
        for site in self.sites(record.value).to_vec() {
            self.objects.definite.insert((site, atom));
        }
        self.initialize_property(record, atom, value);
    }

    /// Joins `value` into the cell `key`: the program's store, so a growth re-runs its readers.
    fn grow(&mut self, key: (Site, u32), value: Slot) {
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

impl Abstract {
    /// Initial keys that can be elided only by proving every reader absent.
    pub(in crate::staged) fn private_literal(&self, site: Site) -> Option<&[u32]> {
        let Allocation::ObjectLiteral { site: shape, .. } = self.allocation(site) else {
            return None;
        };
        if !self.typed_table(site) || self.objects.released.contains(site as usize) {
            return None;
        }
        self.objects.literals.get(shape as usize).map(Vec::as_slice)
    }

    /// Populate the literal and prove whether its initial fields require no
    /// stores. Only typed tables treat a nil field as an absent key.
    #[cold]
    pub(super) fn literal(&mut self, frame: &AbstractFrame, record: Slot, site: u32, values: impl ExactSizeIterator<Item = Slot>) -> bool {
        let shape = site as usize;
        if self.objects.literals.get(shape).map(Vec::len) != Some(values.len()) {
            self.release(values);
            return false;
        }
        let mut empty = self.objects.key_rule == crate::bytecode::KeyRule::TypedValue;
        for (index, value) in values.enumerate() {
            let atom = self.objects.literals[shape][index];
            empty &= value.ty == Type::UNDEFINED;
            let published = frame.published(self, value);
            self.define(record, atom, published);
        }
        empty
    }
}
