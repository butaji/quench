//! The arguments map and window depth of an object, and its arguments object.

use super::*;

impl Object {
    #[inline]
    pub(crate) fn arguments_map<'a>(&'a self, extras: &'a impl ExtrasRead) -> Option<&'a BitSet> {
        self.rare(extras)?.arguments_map.as_deref()
    }
    pub(crate) fn arguments_map_mut<'a>(&'a mut self, extras: &'a mut ExtrasArena) -> Option<&'a mut BitSet> {
        self.rare_existing_mut(extras)?.arguments_map.as_deref_mut()
    }
    pub(crate) fn window_depth(&self, extras: &impl ExtrasRead) -> Option<usize> {
        self.rare(extras)?.window_depth.map(|depth| depth as usize)
    }
    /// The raw window-depth write; `Mutation::set_window_depth` routes it. No cached proof reads it:
    /// `LaneStack::window_parameter` checks the depth's activation against the object on each use.
    pub(in crate::heap) fn set_window_depth(&mut self, extras: &mut ExtrasArena, depth: usize) {
        if let Some(rare) = self.rare_existing_mut(extras) {
            rare.window_depth = u32::try_from(depth).ok();
        }
    }
    /// The parameter argument `index` aliases, which is `index` itself while it stays mapped.
    pub(crate) fn mapped_argument_slot(&self, extras: &impl ExtrasRead, index: usize) -> Option<usize> {
        self.arguments_map(extras)?.contains(index).then_some(index)
    }
    /// Maps the first `count` arguments to the parameters of the same index.
    pub(crate) fn set_arguments_map(&mut self, extras: &mut ExtrasArena, elements: &mut ElementArena, count: usize) {
        super::super::array_proofs::retire_array_storage_proofs();
        crate::code_dependencies::retire_integrity();
        self.rare_mut(extras, elements).arguments_map =
            Some(Box::new(BitSet::from_fn(count, |_| true)));
    }
    pub(crate) fn set_arguments_object(&mut self, extras: &mut ExtrasArena, elements: &mut ElementArena) {
        crate::code_dependencies::retire_integrity();
        self.rare_mut(extras, elements).brand = ObjectBrand::Arguments;
        self.set_aux(self.aux() | crate::value_vec::EXOTIC_ACCESS);
    }

}
