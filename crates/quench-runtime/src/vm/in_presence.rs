//! What `key in object` answered of a receiver layout, remembered where the steady case decides it
//! (`Vm::plain_in`): the presence of a named key along a chain of ordinary objects is a function of the receiver's
//! shape and prototype link and of the prototypes' layouts, so a code that guards the first and depends on the
//! second answers `in` with no lookup (`Heap::Held` of the boolean). The memo is the site feedback of a compile:
//! one entry per receiver shape and key, direct-mapped, derived from shapes, so shape compaction clears it. An entry
//! holds a dependent on its chain's layouts, which clears the entry at the layout change that breaks it.

use crate::vm::cache_dependents::ClearOnRetire;
use super::*;
use crate::heap::Object;
use quench_edge::ShapeId;

/// Entries of `Vm::in_presences`: a power of two, enough for the receiver shapes and keys a program's `in`s test.
pub(crate) const IN_PRESENCES: usize = 64;

/// The entries of `Vm::in_presences`, each with the dependent that clears it.
pub(crate) type InPresenceTable = [Option<(InPresence, Rc<ClearOnRetire>)>; IN_PRESENCES];

/// What `key in object` answered for receivers of one exact shape and prototype link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InPresence {
    pub(crate) atom: Atom,
    pub shape: ShapeId,
    pub link: u32,
    pub present: bool,
    /// The exact shape of the receiver's prototype (its own where it has none): the holder whose values a code holding
    /// the answer subscribes to (`heap::record_prototype_values`).
    pub holder: u32,
    /// The prototypes from `link` to the chain's end, all the answer read: a code holding it holds their layouts
    /// (`Heap::record_prototype_chain`).
    pub depth: u8,
}

/// The `Vm::in_presences` entry a receiver of `shape` asked about `atom` takes.
fn presence_index(shape: ShapeId, atom: Atom) -> usize {
    (shape ^ atom) as usize % IN_PRESENCES
}

impl Vm {
    /// Remembers that `key in object` for the key `atom` was `present`, where `object` is a direct object of a
    /// layout a shape names exactly and so is each prototype on its chain (a dictionary's layout is its own).
    pub(super) fn remember_presence(&mut self, object: Value, atom: Atom, present: bool) {
        let Some(receiver) = self.heap.object_record(object) else {
            return;
        };
        let (shape, link, proto) = (
            receiver.exact_shape(),
            receiver.proto_link().bits(),
            receiver.proto(),
        );
        if self.shape_is_dictionary(receiver.shape()) {
            return;
        }
        let index = presence_index(shape, atom);
        if self.presence_memoized(index, (atom, shape, link, present)) {
            return;
        }
        let Some((holder, depth)) = self.presence_chain(proto, shape) else {
            return;
        };
        let dependent = ClearOnRetire::clearing(&self.proof.in_presences, move |entries| {
            entries.borrow_mut()[index] = None;
        });
        if !self.hold_chain(proto, depth, &dependent) {
            return;
        }
        let answer = InPresence {
            atom,
            shape,
            link,
            present,
            holder,
            depth,
        };
        self.proof.in_presences.borrow_mut()[index] = Some((answer, dependent));
    }

    /// Whether the memo entry at `index` already holds the answer `(atom, shape, link, present)`.
    fn presence_memoized(&self, index: usize, answer: (Atom, u32, u32, bool)) -> bool {
        self.proof.in_presences.borrow()[index]
            .as_ref()
            .is_some_and(|(entry, _)| {
                (entry.atom, entry.shape, entry.link, entry.present) == answer
            })
    }

    /// The holder, depth and cell of an answer about a receiver of `shape` whose prototype is
    /// `proto`. Every link to the chain's end is a record a shape names exactly, so the chain's
    /// cell covers all the answer read; marking a link that was no prototype yet changes no layout.
    fn presence_chain(
        &mut self,
        proto: Value,
        shape: ShapeId,
    ) -> Option<(u32, u8, crate::heap::ChainCell)> {
        let holder = self
            .heap
            .object_record(proto)
            .map_or(shape, Object::exact_shape);
        let depth = self.plain_chain_depth(proto)?;
        Some((holder, depth))
    }

    /// The number of prototypes from `proto` to the chain's end, where none is a dictionary; `None`
    /// where one is or the chain is too long to count.
    fn plain_chain_depth(&self, proto: Value) -> Option<u8> {
        let mut current = proto;
        let mut depth = 0u8;
        while !current.is_null() {
            let data = self.heap.object_record(current)?;
            if self.shape_is_dictionary(data.shape()) {
                return None;
            }
            current = data.proto();
            depth = depth.checked_add(1)?;
        }
        Some(depth)
    }

    /// What `key in object` answered for the key `atom` where exactly one receiver layout answered it and its answer
    /// still holds (its entry is not cleared): the fact a code may hold under the dependency on the prototypes'
    /// values and layouts.
    pub fn presence_fact(&self, atom: Atom) -> Option<InPresence> {
        let entries = self.proof.in_presences.borrow();
        let mut answers = entries
            .iter()
            .flatten()
            .filter(|(entry, _)| entry.atom == atom);
        let only = answers.next().map(|(entry, _)| *entry)?;
        let unique = answers.next().is_none();
        unique.then_some(only)
    }
}
