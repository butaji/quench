//! `Snap` for the primitives and containers a snapshot writes: lengths, strings, vectors, maps,
//! tuples and boxed values.

use super::*;

macro_rules! snap_primitive {
    ($($ty:ty: $write:ident, $read:ident;)*) => {$(
        impl Snap for $ty {
            fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
                writer.$write(*self);
                Ok(())
            }
            fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
                reader.$read()
            }
        }
    )*};
}

snap_primitive! {
    u8: u8, u8;
    u16: u16, u16;
    u32: u32, u32;
    u64: u64, u64;
    i32: i32, i32;
    f64: f64, f64;
    bool: bool, bool;
    crate::value::Value: value, value;
}

impl Snap for usize {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        writer.u64(*self as u64);
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        usize::try_from(reader.u64()?).map_err(|_| SnapshotError("snapshot size overflow".into()))
    }
}

impl Snap for i64 {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        writer.u64(*self as u64);
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok(reader.u64()? as i64)
    }
}

impl Snap for String {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        writer.str(self);
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        reader.string()
    }
}

impl Snap for Box<str> {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        writer.str(self);
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok(reader.string()?.into_boxed_str())
    }
}

impl Snap for std::rc::Rc<str> {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        writer.str(self);
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok(std::rc::Rc::from(reader.str()?))
    }
}

impl Snap for std::path::PathBuf {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        writer.bytes(self.as_os_str().as_encoded_bytes());
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        // SAFETY: the bytes came from `as_encoded_bytes` of this platform's paths.
        Ok(unsafe { std::ffi::OsStr::from_encoded_bytes_unchecked(reader.bytes()?) }.into())
    }
}

impl<T: Snap> Snap for Vec<T> {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        writer.len(self.len());
        self.iter().try_for_each(|item| item.snap(writer))
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        read_list(reader, T::unsnap)
    }
}

/// A bitset as its bound and one flag per position, the bytes a `Vec<bool>` of the same
/// members writes.
impl Snap for crate::bitset::BitSet {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        writer.len(self.len());
        (0..self.len()).for_each(|index| writer.bool(self.contains(index)));
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        let flags = read_list(reader, |reader| reader.bool())?;
        Ok(Self::from_fn(flags.len(), |index| flags[index]))
    }
}

impl<T: Snap> Snap for Box<[T]> {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        writer.len(self.len());
        self.iter().try_for_each(|item| item.snap(writer))
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok(read_list(reader, T::unsnap)?.into_boxed_slice())
    }
}

impl<T: Snap> Snap for std::collections::VecDeque<T> {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        writer.len(self.len());
        self.iter().try_for_each(|item| item.snap(writer))
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok(read_list(reader, T::unsnap)?.into())
    }
}

impl<T: Snap> Snap for Option<T> {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        writer.bool(self.is_some());
        self.as_ref().map_or(Ok(()), |value| value.snap(writer))
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok(if reader.bool()? {
            Some(T::unsnap(reader)?)
        } else {
            None
        })
    }
}

impl<T: Snap> Snap for Box<T> {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        (**self).snap(writer)
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok(Box::new(T::unsnap(reader)?))
    }
}

impl<T: Snap, const N: usize> Snap for [T; N] {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        self.iter().try_for_each(|item| item.snap(writer))
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        let items = (0..N)
            .map(|_| T::unsnap(reader))
            .collect::<SnapshotResult<Vec<T>>>()?;
        Ok(items
            .try_into()
            .unwrap_or_else(|_| unreachable!("N items were read")))
    }
}

impl<A: Snap, B: Snap> Snap for (A, B) {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        self.0.snap(writer)?;
        self.1.snap(writer)
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok((A::unsnap(reader)?, B::unsnap(reader)?))
    }
}

impl<A: Snap, B: Snap, C: Snap> Snap for (A, B, C) {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        self.0.snap(writer)?;
        self.1.snap(writer)?;
        self.2.snap(writer)
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok((A::unsnap(reader)?, B::unsnap(reader)?, C::unsnap(reader)?))
    }
}

fn snap_entries<'a, K: Snap + 'a, V: Snap + 'a>(
    writer: &mut Writer,
    len: usize,
    mut entries: impl Iterator<Item = (&'a K, &'a V)>,
) -> SnapshotResult<()> {
    writer.len(len);
    entries.try_for_each(|(key, value)| {
        key.snap(writer)?;
        value.snap(writer)
    })
}

macro_rules! snap_map {
    ($($map:ident)::+) => {
        impl<K: Snap + Eq + std::hash::Hash, V: Snap, S: std::hash::BuildHasher + Default> Snap for $($map)::+<K, V, S> {
            fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
                snap_entries(writer, self.len(), self.iter())
            }
            fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
                let len = reader.len()?;
                let mut map = Self::with_capacity_and_hasher(len.min(MAX_PREALLOCATED_ITEMS), S::default());
                for _ in 0..len {
                    map.insert(K::unsnap(reader)?, V::unsnap(reader)?);
                }
                Ok(map)
            }
        }
    };
}
snap_map!(std::collections::HashMap);
snap_map!(indexmap::IndexMap);

impl<K: Snap + Eq + std::hash::Hash, S: std::hash::BuildHasher + Default> Snap
    for std::collections::HashSet<K, S>
{
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        writer.len(self.len());
        self.iter().try_for_each(|key| key.snap(writer))
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        let len = reader.len()?;
        let mut set = Self::with_capacity_and_hasher(len.min(MAX_PREALLOCATED_ITEMS), S::default());
        for _ in 0..len {
            set.insert(K::unsnap(reader)?);
        }
        Ok(set)
    }
}

impl<K: Snap + Ord, V: Snap> Snap for std::collections::BTreeMap<K, V> {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        snap_entries(writer, self.len(), self.iter())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        let len = reader.len()?;
        let mut map = Self::new();
        for _ in 0..len {
            let key = K::unsnap(reader)?;
            map.insert(key, V::unsnap(reader)?);
        }
        Ok(map)
    }
}

impl<K: Snap + Ord, V: Snap> Snap for crate::dense_map::FlatMap<K, V> {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        snap_entries(writer, self.len(), self.iter())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        let len = reader.len()?;
        let mut map = Self::with_capacity(len.min(MAX_PREALLOCATED_ITEMS));
        for _ in 0..len {
            let key = K::unsnap(reader)?;
            map.insert(key, V::unsnap(reader)?);
        }
        Ok(map)
    }
}
