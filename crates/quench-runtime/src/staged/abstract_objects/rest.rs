//! An activation owns a fresh array of its trailing arguments. All
//! activations share an abstract site. Keep the positions only while
//! every construction agrees and the array stays private and unchanged.
use super::*;
use crate::staged::abstract_calls::Passed;
use crate::staged::abstract_word::AbstractWord;

impl Abstract {
    /// The arguments an `apply` passes from `list`: its elements, or none where it is `null` or
    /// `undefined`.
    #[cold]
    pub(in crate::staged) fn listed(&mut self, list: Slot) -> Passed {
        if let Some(listed) = self.rest_values(list) {
            return Passed {
                listed,
                rest: undefined(),
            };
        }
        let rest = match list.ty.is_subtype(Type::NULLISH) {
            true => undefined(),
            false => self.element_of(list),
        };
        Passed {
            listed: Vec::new(),
            rest,
        }
    }

    #[cold]
    pub(in crate::staged) fn rest_array(
        &mut self,
        owner: u32,
        fixed: usize,
        passed: &Passed,
    ) -> Slot {
        let site = self.site_at(
            Position::Rest(owner),
            Allocation::Array {
                length: 0,
                numbers: false,
                one_based: false,
            },
        );
        let array = Slot {
            value: self.record_of(site, AbstractWord::TOP),
            ty: Type::language(ValueType::Object),
        };
        let tail = passed.listed.get(fixed..).unwrap_or_default();
        for &arg in tail {
            self.store_property(array, ELEMENTS, arg, true);
        }
        if passed.rest != undefined() {
            self.named_store(array, ELEMENTS, passed.rest);
        } else if !self.objects.modified.contains(site as usize) {
            match self.objects.rest.get(&site) {
                None => {
                    self.objects.rest.insert(site, tail.to_vec());
                }
                Some(previous) if previous != tail => {
                    self.objects.modified.insert_growing(site as usize);
                    self.changed(Location::Object(site));
                }
                _ => {}
            }
        }
        array
    }

    fn rest_values(&mut self, array: Slot) -> Option<Vec<Slot>> {
        if self.escaped() || array.ty != Type::language(ValueType::Object) {
            return None;
        }
        let &[site] = self.sites(array.value) else {
            return None;
        };
        self.watch(Location::Object(site));
        let objects = &self.objects;
        if objects.released.contains(site as usize)
            || objects.modified.contains(site as usize)
            || objects.links.contains_key(&site)
        {
            return None;
        }
        objects.rest.get(&site).cloned()
    }
}
