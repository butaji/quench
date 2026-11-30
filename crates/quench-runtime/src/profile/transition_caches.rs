//! Execution profiling: transition caches.

use super::*;

impl Profile {
    #[inline(always)]
    pub fn shape_transition(&mut self, hit: bool) {
        #[cfg(feature = "profile-aggregate")]
        if hit {
            self.shape_transition_hits += 1;
        } else {
            self.shape_transition_misses += 1;
        }
        #[cfg(not(feature = "profile-aggregate"))]
        let _ = hit;
    }

    #[inline(always)]
    pub fn dictionary_transition(&mut self, trigger: crate::vm::DictionaryTrigger) {
        #[cfg(feature = "profile-aggregate")]
        {
            self.dictionary_transitions[trigger.index()] += 1;
        }
        #[cfg(not(feature = "profile-aggregate"))]
        let _ = trigger;
    }

    #[inline(always)]
    pub fn dynamic_atom(&mut self) {
        #[cfg(feature = "profile-aggregate")]
        {
            self.dynamic_atoms += 1;
        }
    }

    #[cfg(feature = "profile-aggregate")]
    #[inline(always)]
    pub fn dynamic_string(&mut self, hit: bool) {
        if hit {
            self.dynamic_string_hits += 1;
        } else {
            self.dynamic_string_misses += 1;
        }
    }

    #[cfg(feature = "profile-aggregate")]
    #[inline(always)]
    pub fn string_concat(&mut self, both_strings: bool) {
        self.string_concats[usize::from(both_strings)] += 1;
    }

    #[cfg(feature = "profile-aggregate")]
    #[inline(always)]
    pub fn string_concat_shapes(&mut self, left: usize, right: usize, result_is_flat: bool) {
        self.concat_operand_shapes[0][left] += 1;
        self.concat_operand_shapes[1][right] += 1;
        self.concat_result_shapes[usize::from(!result_is_flat)] += 1;
    }

    #[cfg(feature = "profile-aggregate")]
    #[inline(always)]
    pub fn string_concat_size(&mut self, bytes: usize) {
        self.concat_size_buckets[size_bucket(bytes)] += 1;
        self.max_concat_bytes = self.max_concat_bytes.max(bytes as u64);
    }

    #[cfg(feature = "profile-aggregate")]
    #[inline(always)]
    pub fn concat_cache(&mut self, hit: bool) {
        if hit {
            self.concat_cache_hits += 1;
        } else {
            self.concat_cache_misses += 1;
        }
    }

    #[inline(always)]
    pub fn field_cache(&mut self, hit: bool) {
        #[cfg(feature = "profile-aggregate")]
        if hit {
            self.field_cache_hits += 1;
        } else {
            self.field_cache_misses += 1;
        }
        #[cfg(not(feature = "profile-aggregate"))]
        let _ = hit;
    }

    #[inline(always)]
    pub fn field_cache_hit(&mut self, tier: usize, depth: u16) {
        #[cfg(feature = "profile-aggregate")]
        {
            self.field_cache_hits += 1;
            self.field_cache_tiers[tier] += 1;
            self.field_cache_depths[usize::from(depth).min(2)] += 1;
        }
        #[cfg(not(feature = "profile-aggregate"))]
        let _ = (tier, depth);
    }

    #[inline(always)]
    pub fn method_cache(&mut self, hit: bool) {
        #[cfg(feature = "profile-aggregate")]
        if hit {
            self.method_cache_hits += 1;
        } else {
            self.method_cache_misses += 1;
        }
        #[cfg(not(feature = "profile-aggregate"))]
        let _ = hit;
    }

    #[cfg(feature = "profile-aggregate")]
    #[inline(always)]
    pub fn method_cache_tier(&mut self, tier: Option<usize>) {
        if let Some(tier) = tier {
            self.method_cache_tiers[tier] += 1;
        }
    }
}
