//! Keys stay sorted so iteration matches `BTreeMap` without its recursive tree machinery.

pub(crate) struct Groups<K, V>(Vec<(K, V)>);

impl<K: Ord, V: Default> Groups<K, V> {
    pub(crate) fn with_capacity(capacity: usize) -> Self {
        Self(Vec::with_capacity(capacity))
    }

    pub(crate) fn get_or_default(&mut self, key: K) -> &mut V {
        let index = match self.0.binary_search_by(|(existing, _)| existing.cmp(&key)) {
            Ok(index) => index,
            Err(index) => {
                self.0.insert(index, (key, V::default()));
                index
            }
        };
        &mut self.0[index].1
    }

    pub(crate) fn into_entries(self) -> Vec<(K, V)> {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::Groups;

    #[test]
    fn groups_keep_sorted_keys_and_accumulate_values() {
        let mut groups: Groups<&str, Vec<i32>> = Groups::with_capacity(0);
        groups.get_or_default("c").push(3);
        groups.get_or_default("a").push(1);
        groups.get_or_default("b").push(2);
        groups.get_or_default("a").push(4);
        assert_eq!(
            groups.into_entries(),
            [("a", vec![1, 4]), ("b", vec![2]), ("c", vec![3])]
        );

        let mut counts: Groups<&str, [usize; 4]> = Groups::with_capacity(0);
        counts.get_or_default("HOLE_NEXT")[0] += 1;
        counts.get_or_default("HOLE_NEXT")[3] += 1;
        assert_eq!(counts.into_entries(), [("HOLE_NEXT", [1, 0, 0, 1])]);
    }
}
