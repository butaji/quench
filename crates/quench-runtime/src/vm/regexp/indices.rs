//! RegExp builtins: the `indices` array of a match with the `d` flag.

use super::*;

impl Vm {
    pub(super) fn regexp_indices_array(
        &mut self,
        matched: &quench_regexp::Match,
        named: &[(String, Option<Range<usize>>)],
    ) -> Result<Value, JsError> {
        let entries = std::iter::once(Some(matched.range.clone()))
            .chain(matched.captures.iter().cloned())
            .map(|range| self.regexp_index_pair(range))
            .collect::<Vec<_>>();
        let indices = self.core.heap.alloc_array(crate::heap::ArrayObject::new(
            Self::empty_object(self.prototypes.array_proto),
            entries,
        ));
        let groups = if !named.is_empty() {
            let groups = self.core.heap.alloc_object(Self::empty_object(Value::NULL));
            for (name, range) in named {
                let atom = self.intern_atom(name);
                let pair = self.regexp_index_pair(range.clone());
                self.set_property(groups, atom, pair)?;
            }
            groups
        } else {
            Value::UNDEFINED
        };
        let groups_atom = self.intern_atom("groups");
        self.set_property(indices, groups_atom, groups)?;
        Ok(indices)
    }

    pub(super) fn regexp_index_pair(&mut self, range: Option<Range<usize>>) -> Value {
        let Some(range) = range else {
            return Value::UNDEFINED;
        };
        let pair = [
            Value::number(range.start as f64),
            Value::number(range.end as f64),
        ];
        self.core.heap.alloc_array(crate::heap::ArrayObject::new(
            Self::empty_object(self.prototypes.array_proto),
            pair,
        ))
    }
}
