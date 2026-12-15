//! The general EnumerableOwnProperties: each own string key's enumerability and value through [[Get]].

use super::*;

impl Vm {
    /// The general EnumerableOwnProperties of `object` (boxed first): each own string key's
    /// enumerability and value through [[Get]]. The plain body (`plain_enumerable_own_properties`)
    /// is tried by the caller before this, so this is the fallback for what it declines.
    #[quench_macros::test_visible]
    pub(in crate::vm) fn enumerable_own_properties(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        kind: EnumerableOwnPropertyKind,
    ) -> Result<Value, JsError> {
        let object = self.box_object(object)?;
        let object = self.heap.root(object);
        let mut keys = Vec::new();
        let mut properties = Vec::new();
        let outcome = self.enumerable_own_rooted(p, object, kind, &mut keys, &mut properties);
        for root in keys.into_iter().chain(properties) {
            self.heap.release_root(root);
        }
        self.heap.release_root(object);
        outcome
    }

    /// `enumerable_own_properties` with the object rooted: each enumerable own string key adds its
    /// entry, in key order, to the array returned. The key and entry roots are left in `keys` and
    /// `properties` for the caller.
    pub(super) fn enumerable_own_rooted(
        &mut self,
        p: &ResidualProgram,
        object: crate::heap::RootId,
        kind: EnumerableOwnPropertyKind,
        keys: &mut Vec<crate::heap::RootId>,
        properties: &mut Vec<crate::heap::RootId>,
    ) -> Result<Value, JsError> {
        *keys = self
            .object_own_key_values(p, self.heap.root_value(object).unwrap())?
            .into_iter()
            .map(|key| self.heap.root(key))
            .collect();
        for key in keys.iter() {
            let property = self.heap.root_value(*key).unwrap();
            if !self.heap.is_string(property) {
                continue;
            }
            let enumerable =
                self.own_property_enumerable(p, self.heap.root_value(object).unwrap(), property)?;
            if enumerable != Some(true) {
                continue;
            }
            let item = self.enumerable_item(p, object, *key, kind)?;
            let property = self.enumerable_entry(kind, *key, item);
            properties.push(self.heap.root(property));
        }
        Ok(self.entries_array(properties))
    }

    /// A new array of the values of the rooted `properties`, in order.
    pub(super) fn entries_array(&mut self, properties: &[crate::heap::RootId]) -> Value {
        let elements = properties
            .iter()
            .map(|root| self.heap.root_value(*root).unwrap())
            .collect::<Vec<_>>();
        self.heap.alloc_new_array(
            Self::empty_object(self.proto.array),
            elements,
        )
    }

    /// The value `kind` takes from the key `key` of the rooted `object`: the key itself for `Key`,
    /// else the value read through [[Get]].
    pub(super) fn enumerable_item(
        &mut self,
        p: &ResidualProgram,
        object: crate::heap::RootId,
        key: crate::heap::RootId,
        kind: EnumerableOwnPropertyKind,
    ) -> Result<Value, JsError> {
        match kind {
            EnumerableOwnPropertyKind::Key => Ok(self.heap.root_value(key).unwrap()),
            EnumerableOwnPropertyKind::Value | EnumerableOwnPropertyKind::KeyValue => self
                .get_index(
                    p,
                    self.heap.root_value(object).unwrap(),
                    self.heap.root_value(key).unwrap(),
                ),
        }
    }

    /// The entry `kind` makes of the rooted key `key` and its `item`: a two-element `[key, item]`
    /// array for `KeyValue`, else the `item` itself.
    pub(super) fn enumerable_entry(
        &mut self,
        kind: EnumerableOwnPropertyKind,
        key: crate::heap::RootId,
        item: Value,
    ) -> Value {
        match kind {
            EnumerableOwnPropertyKind::KeyValue => {
                self.heap.alloc_new_array(
                    Self::empty_object(self.proto.array),
                    vec![self.heap.root_value(key).unwrap(), item],
                )
            }
            EnumerableOwnPropertyKind::Key | EnumerableOwnPropertyKind::Value => item,
        }
    }

}
