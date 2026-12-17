//! Lua 5.0-5.4 50%-occupancy array/hash rehash for mixed and sparse-init Lua tables.

use super::*;

pub(super) const MAX_REHASH_ARRAY_LEN: usize = 1 << 20;
const REHASH_BUCKETS: usize = 21;
const REHASH_OCCUPANCY_DIVISOR: usize = 2;

const _: () = assert!((1usize << (REHASH_BUCKETS - 1)) == MAX_REHASH_ARRAY_LEN);

fn optimal_rehash_len(buckets: &[usize; REHASH_BUCKETS]) -> usize {
    let (mut total, mut best_len) = (0usize, 0usize);
    for (bucket, &count) in buckets.iter().enumerate() {
        let size = 1usize << bucket;
        total += count;
        if total > size / REHASH_OCCUPANCY_DIVISOR {
            best_len = size;
        }
    }
    best_len
}

impl Vm {
    /// Promotes positive integer keys `1..=2^b` from `ValueKeyMap` into dense 1-based storage
    /// whenever the combined dense + hash occupancy exceeds `50%` (`Lua rehash()`).
    pub(super) fn try_rehash_dense_part(&mut self, target: Value) {
        let mut buckets = [0usize; REHASH_BUCKETS];
        let Some(dense_len) = self.count_dense_one_based_buckets(target, &mut buckets) else {
            return;
        };
        self.heap
            .object_value_key_buckets(target, MAX_REHASH_ARRAY_LEN, &mut buckets);
        let new_len = optimal_rehash_len(&buckets);
        if new_len > dense_len {
            self.heap.promote_one_based_from_map(target, new_len);
        }
    }

    fn count_dense_one_based_buckets(
        &self,
        target: Value,
        buckets: &mut [usize; REHASH_BUCKETS],
    ) -> Option<usize> {
        let object = self.heap.object(target)?;
        let is_array = object.is_array();
        let dense_len = object.element_len_where(
            is_array,
            &self.heap.extras_arena,
            &self.heap.element_arena,
        );
        if dense_len != 0
            && !object.is_one_based_array(&self.heap.extras_arena, &self.heap.element_arena)
        {
            return None;
        }
        let limit = dense_len.min(MAX_REHASH_ARRAY_LEN);
        for slot in 0..limit {
            if object
                .element_at_where(
                    is_array,
                    slot,
                    &self.heap.extras_arena,
                    &self.heap.element_arena,
                )
                .is_some_and(|value| !value.is_deleted())
            {
                buckets[crate::heap::bucket_of_one_based_key(slot + 1)] += 1;
            }
        }
        Some(dense_len)
    }
}
