//! A map from small dense ids (atoms, function and register indices) to values, kept as one flat
//! vector indexed by the id: a lookup is an index, never a hash or a tree walk. Iteration runs in
//! ascending id order, the order a `BTreeMap` over the same ids gives.

/// Values by dense `u32` id; an id with no entry holds `None`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DenseMap<V> {
    slots: Vec<Option<V>>,
    len: usize,
}

impl<V> Default for DenseMap<V> {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            len: 0,
        }
    }
}

impl<V> DenseMap<V> {
    pub fn get(&self, id: &u32) -> Option<&V> {
        self.slots.get(*id as usize)?.as_ref()
    }

    pub fn get_mut(&mut self, id: &u32) -> Option<&mut V> {
        self.slots.get_mut(*id as usize)?.as_mut()
    }

    pub fn contains_key(&self, id: &u32) -> bool {
        self.get(id).is_some()
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn slot(&mut self, id: u32) -> &mut Option<V> {
        let index = id as usize;
        if index >= self.slots.len() {
            self.slots.resize_with(index + 1, || None);
        }
        &mut self.slots[index]
    }

    /// Sets `id`'s value, returning the one it replaced.
    pub fn insert(&mut self, id: u32, value: V) -> Option<V> {
        let previous = self.slot(id).replace(value);
        self.len += usize::from(previous.is_none());
        previous
    }

    pub fn remove(&mut self, id: &u32) -> Option<V> {
        let removed = self.slots.get_mut(*id as usize)?.take();
        self.len -= usize::from(removed.is_some());
        removed
    }

    /// `id`'s value, made by `make` where it has none.
    pub fn get_or_insert_with(&mut self, id: u32, make: impl FnOnce() -> V) -> &mut V {
        let len = &mut self.len;
        let index = id as usize;
        if index >= self.slots.len() {
            self.slots.resize_with(index + 1, || None);
        }
        self.slots[index].get_or_insert_with(|| {
            *len += 1;
            make()
        })
    }

    pub fn clear(&mut self) {
        self.slots.clear();
        self.len = 0;
    }

    /// The slots the table holds room for, ids with no entry included.
    pub fn capacity(&self) -> usize {
        self.slots.capacity()
    }

    /// Keeps the entries `keep` accepts.
    pub fn retain(&mut self, mut keep: impl FnMut(u32, &mut V) -> bool) {
        for (id, slot) in self.slots.iter_mut().enumerate() {
            if slot.as_mut().is_some_and(|value| !keep(id as u32, value)) {
                *slot = None;
                self.len -= 1;
            }
        }
    }

    /// The entries, by ascending id.
    pub fn iter(&self) -> impl Iterator<Item = (u32, &V)> + '_ {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(id, slot)| Some((id as u32, slot.as_ref()?)))
    }

    /// The entries mutably, by ascending id.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (u32, &mut V)> + '_ {
        self.slots
            .iter_mut()
            .enumerate()
            .filter_map(|(id, slot)| Some((id as u32, slot.as_mut()?)))
    }

    /// The ids with an entry, ascending.
    pub fn keys(&self) -> impl Iterator<Item = u32> + '_ {
        self.iter().map(|(id, _)| id)
    }

    pub fn values(&self) -> impl Iterator<Item = &V> + '_ {
        self.iter().map(|(_, value)| value)
    }
}

impl<V: Default> DenseMap<V> {
    /// `id`'s value, its default where it has none.
    pub fn entry_or_default(&mut self, id: u32) -> &mut V {
        self.get_or_insert_with(id, V::default)
    }
}

impl<V> FromIterator<(u32, V)> for DenseMap<V> {
    fn from_iter<I: IntoIterator<Item = (u32, V)>>(entries: I) -> Self {
        let mut map = Self::default();
        for (id, value) in entries {
            map.insert(id, value);
        }
        map
    }
}

impl<V> std::ops::Index<&u32> for DenseMap<V> {
    type Output = V;

    /// `id`'s value; an id with no entry panics, as a map's index does.
    fn index(&self, id: &u32) -> &V {
        self.get(id).expect("the dense map holds the id")
    }
}

impl<V> IntoIterator for DenseMap<V> {
    type Item = (u32, V);
    type IntoIter = std::iter::FilterMap<
        std::iter::Enumerate<std::vec::IntoIter<Option<V>>>,
        fn((usize, Option<V>)) -> Option<(u32, V)>,
    >;

    /// The entries, by ascending id.
    fn into_iter(self) -> Self::IntoIter {
        self.slots
            .into_iter()
            .enumerate()
            .filter_map(occupied_slot as fn(_) -> _)
    }
}

/// An owned slot's entry, where it holds one.
fn occupied_slot<V>((id, slot): (usize, Option<V>)) -> Option<(u32, V)> {
    Some((id as u32, slot?))
}
