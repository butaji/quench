//! Visiting the roots an object's extras hold: its boxed value, realm, value keys, stack data and sparse values.

use super::*;

impl Object {
    /// Visit internal primitive data, private-name homes and captured stack roots.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn visit_extras_roots(&self, extras: &impl ExtrasRead, visit: impl FnMut(Value)) {
        if self.has_extras() {
            self.visit_extras_values(extras, visit)
        }
    }

    #[inline(never)]
    fn visit_extras_values(&self, extras: &impl ExtrasRead, mut visit: impl FnMut(Value)) {
        let Some(rare) = self.rare(extras) else {
            return;
        };
        if let Some(value) = rare.boxed_primitive {
            visit(value);
        }
        if let Some(realm) = rare.function_realm {
            visit(realm);
        }
        if let Some(ref value_keys) = rare.value_keys {
            value_keys.visit_roots(&mut visit);
        }
        match rare.stack_data.as_deref() {
            Some(StackData::Captured { records, .. }) => {
                for record in records {
                    record.visit_roots(&mut visit);
                }
            }
            Some(StackData::CallSite(record)) => {
                record.visit_roots(&mut visit);
            }
            Some(StackData::Formatted(value)) => visit(*value),
            None => {}
        }
        for &value in rare.sparse.iter().flat_map(|sparse| sparse.values.values()) {
            visit(value);
        }
    }

}
