//! Shape-transition labels for the profiling trace, compiled only with the memory profile.

use super::*;

impl Vm {
    /// Traces a transition `append_shape` makes, when the shape channel is on: which transitions keep
    /// missing the cached child index, by key. A shape a repeated operation re-creates names the key
    /// that fails to dedupe.
    #[cfg(feature = "profile-memory")]
    pub(super) fn trace_shape_transition(&self, transition: &ShapeTransition) {
        if crate::trace::Channel::Shapes.on() {
            let label = self.shape_transition_label(transition);
            shape_trace::record(label);
        }
    }

    /// The label `append_shape` traces for a transition, by its key.
    #[cfg(feature = "profile-memory")]
    pub(super) fn shape_transition_label(&self, transition: &ShapeTransition) -> String {
        match transition {
            ShapeTransition::Add { key, .. } => self.add_key_label(key),
            ShapeTransition::Delete { key, .. } => self.delete_key_label(key),
            ShapeTransition::Descriptor { slot, .. } => format!("Descriptor:{slot}"),
            ShapeTransition::Dictionary { .. } => "Dictionary".to_owned(),
            ShapeTransition::Root => "Root".to_owned(),
            ShapeTransition::Vacant => "Vacant".to_owned(),
            ShapeTransition::FunctionName { .. } => "FunctionName".to_owned(),
            ShapeTransition::FunctionNameReconfigured => "FunctionNameReconfigured".to_owned(),
            ShapeTransition::FunctionLengthReconfigured => "FunctionLengthReconfigured".to_owned(),
            ShapeTransition::Constructed { .. } => "Constructed".to_owned(),
        }
    }

    /// The label of a deleted key in `shape_transition_label`.
    #[cfg(feature = "profile-memory")]
    pub(super) fn delete_key_label(&self, key: &property_key::PropertyKey) -> String {
        match key {
            property_key::PropertyKey::String(atom) => format!("Delete:{}", self.atom_name(*atom)),
            _ => "Delete:<nonstring>".to_owned(),
        }
    }

    /// The label of an added key in `shape_transition_label`.
    #[cfg(feature = "profile-memory")]
    pub(super) fn add_key_label(&self, key: &property_key::PropertyKey) -> String {
        match key {
            property_key::PropertyKey::String(atom) => format!("Add:{}", self.atom_name(*atom)),
            property_key::PropertyKey::Symbol(_) => "Add:<symbol>".to_owned(),
            property_key::PropertyKey::Private(..) => "Add:<private>".to_owned(),
        }
    }
}
