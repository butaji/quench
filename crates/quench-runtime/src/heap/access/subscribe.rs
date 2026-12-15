//! The slot and shape facts a native reader subscribes to, forwarded to the value arena that
//! owns their reader tables, and the prototype chains it read through, held in the dependency
//! table by their prototypes' subjects.

use quench_edge::ShapeId;

use crate::code_dependencies::{DependentCode, PrototypeChain, SlotDependency};
use crate::heap::{Heap, INHERITED_FIELD_CACHE_MAX_DEPTH, ProtoLink};
use crate::value::Value;
use std::rc::Rc;
#[cfg(test)]
use crate::code_dependencies::DependentCode;

/// The subjects of one chain's prototypes, nearest first (`Heap::chain_subjects`).
pub(crate) type ChainSubjects = smallvec::SmallVec<[u32; INHERITED_FIELD_CACHE_MAX_DEPTH]>;

impl Heap {
    pub fn subscribe_shape(&mut self, shape: ShapeId, code: &Rc<dyn DependentCode>) -> bool {
        self.properties.subscribe_shape(shape, code)
    }

    /// The slot's observation and its shape's departures together (tests of both tables).
    #[cfg(test)]
    pub(crate) fn subscribe_slot(
        &mut self,
        dependency: SlotDependency,
        code: &Rc<dyn DependentCode>,
    ) -> bool {
        self.properties.subscribe_slot(dependency, code)
    }

    /// The stamp of a slot's observation without its shape's departures: the code guards the shape it embeds at each
    /// use (`ValueArena::record_slot_observation`).
    pub fn record_slot_observation(&self, dependency: SlotDependency) -> Option<quench_rows::Stamp> {
        self.properties.record_slot_observation(dependency)
    }

    /// The stamp that observes a departure from `shape` (`ValueArena::record_shape`).
    pub fn record_shape(&self, shape: ShapeId) -> Option<quench_rows::Stamp> {
        self.properties.record_shape(shape)
    }

    /// The subjects of the `depth` prototypes from `prototype`, each marked a prototype first;
    /// `None` where one is no object or has no subject, so no subject names that chain.
    pub(crate) fn chain_subjects(&mut self, prototype: Value, depth: u8) -> Option<ChainSubjects> {
        let mut subjects = ChainSubjects::new();
        let mut link = prototype;
        for _ in 0..depth {
            self.mark_prototype(link);
            let object = self.object(link)?;
            subjects.push(object.watched_subject(&self.extras_arena)?);
            link = object.proto();
        }
        Some(subjects)
    }

    /// Makes `code` retire when a prototype of `chain` changes its layout or dies, or at an event
    /// no prototype names (`Dependencies::hold_layouts`). A chain no subject names (a link that is
    /// no watched object) falls back to every prototype's layout
    /// (`heap::subscribe_prototype_layouts`). `false` where a reader table is full.
    pub fn subscribe_prototype_chain(
        &mut self,
        chain: PrototypeChain,
        code: &Rc<dyn DependentCode>,
    ) -> bool {
        match self.chain_subjects(ProtoLink::from_bits(chain.link).prototype(), chain.depth) {
            Some(subjects) => self.dependencies.hold_layouts(&subjects, code),
            None => crate::heap::subscribe_prototype_layouts(code),
        }
    }

    /// The stamps that make the code retire when a prototype of `chain` changes its layout or dies (`subscribe_prototype_chain`,
    /// as stamps for code a memo holds). Chains are walked before any other fact is recorded: a walk can mark a new
    /// prototype and advance a layout's generation.
    pub(crate) fn record_prototype_chain(&mut self, chain: PrototypeChain) -> quench_rows::Stamps {
        use crate::code_dependencies::{self as deps, space};
        let mut stamps = quench_rows::Stamps::default();
        match self.chain_subjects(ProtoLink::from_bits(chain.link).prototype(), chain.depth) {
            Some(subjects) => stamps.extend(
                subjects.iter().map(|subject| deps::current_stamp(quench_rows::Dep::owner(space::LAYOUT, *subject))),
            ),
            None => stamps.push(crate::heap::record_prototype_layouts()),
        }
        stamps
    }
}
