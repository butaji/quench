//! Must-alias facts between registers in one activation. Equal allocation
//! sites alone do not establish identity, even in a single basic block.
use super::{Abstract, AbstractFrame, Register, Slot};
use std::rc::Rc;

use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::staged) struct Copies(Rc<BTreeMap<Register, Rc<[Register]>>>);

impl Copies {
    /// Each member indexes the same sorted class. A singleton needs no entry.
    #[cold]
    fn replace(&mut self, members: Vec<Register>) {
        let classes = Rc::make_mut(&mut self.0);
        if let [only] = members.as_slice() {
            classes.remove(only);
            return;
        }
        let group: Rc<[Register]> = members.into();
        for &member in group.iter() {
            classes.insert(member, group.clone());
        }
    }

    #[cold]
    fn insert(&mut self, source: Register, destination: Register) {
        let mut members = self.group(&source).to_vec();
        if members.is_empty() {
            members.push(source);
        }
        members.push(destination);
        members.sort_unstable();
        self.replace(members);
    }

    pub(in crate::staged) fn forget(&mut self, register: Register) {
        if self.0.contains_key(&register) {
            self.remove(register);
        }
    }

    #[cold]
    fn remove(&mut self, register: Register) {
        let group = Rc::make_mut(&mut self.0).remove(&register).unwrap();
        self.replace(group.iter().copied().filter(|&r| r != register).collect());
    }

    /// Partition by both predecessors' class leaders. This visits each
    /// tracked register once even when many distinct objects have aliases.
    #[cold]
    pub(super) fn intersect(&mut self, other: &Self) -> bool {
        if self.0.is_empty() || Rc::ptr_eq(&self.0, &other.0) {
            return false;
        }
        let mut common = BTreeMap::new();
        for (&member, left) in self.0.iter() {
            if let Some(right) = other.0.get(&member) {
                common
                    .entry((left[0], right[0]))
                    .or_insert_with(Vec::new)
                    .push(member);
            }
        }
        let mut result = Self::default();
        for group in common.into_values().filter(|group| group.len() > 1) {
            result.replace(group);
        }
        if *self == result {
            return false;
        }
        *self = result;
        true
    }

    pub(in crate::staged) fn group(&self, register: &Register) -> &[Register] {
        self.0.get(register).map_or(&[], AsRef::as_ref)
    }
}

impl AbstractFrame {
    pub(super) fn copied(&mut self, stage: &Abstract, slot: Slot, from: Register, to: Register) {
        if from != to
            && !stage.undecided()
            && (slot.ty.is_int32()
                || !stage.sites(slot.value).is_empty()
                    && slot.ty == crate::typed_ir::Type::language(crate::ValueType::Object))
        {
            self.copies.insert(from, to);
        }
    }
}
